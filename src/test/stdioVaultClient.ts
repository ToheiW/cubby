import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import { fileURLToPath } from 'node:url';
import type {
  VaultMutation,
  VaultQuery,
  VaultReply,
  VaultRequest,
  VaultSessionCmd,
} from '$lib/bindings';
import {
  createVaultClientFromTransport,
  type VaultClient,
  type VaultMutationData,
  type VaultQueryData,
  type VaultSessionData,
} from '$lib/adapter/vaultClient';

export interface BridgeSessionPaths {
  rootDir: string;
  configDir: string;
  vaultsDir: string;
  fixturesDir: string;
  exportsDir: string;
}

export interface SparseFileResult {
  path: string;
  sizeBytes: number;
}

export type CorruptVaultMode = 'corruptDb' | 'missingDb';

type HarnessCommand =
  | { op: 'resetSession'; exportDate?: string | null }
  | { op: 'trashedPaths' }
  | { op: 'createSparseFile'; path: string; sizeBytes: number; content?: string }
  | { op: 'unlinkVaultFile'; path: string }
  | { op: 'setLastVaultPath'; path: string }
  | { op: 'writeCorruptVault'; path: string; mode?: CorruptVaultMode };

interface HarnessReplyMap {
  resetSession: BridgeSessionPaths;
  trashedPaths: string[];
  createSparseFile: SparseFileResult;
  unlinkVaultFile: null;
  setLastVaultPath: string;
  writeCorruptVault: string;
}

type HarnessReply = {
  [K in keyof HarnessReplyMap]: { op: K; data: HarnessReplyMap[K] };
}[keyof HarnessReplyMap];

type BridgeResponse =
  | { id: number; status: 'ok'; data: VaultReply | HarnessReply }
  | { id: number; status: 'error'; error: string };

interface PendingRequest {
  resolve: (data: unknown) => void;
  reject: (err: Error) => void;
}

function resolveDefaultBinaryPath(): string {
  if (process.env.VAULT_TEST_BRIDGE_BIN) {
    return process.env.VAULT_TEST_BRIDGE_BIN;
  }
  const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
  const targetDir = process.env.CARGO_TARGET_DIR
    ? path.resolve(repoRoot, process.env.CARGO_TARGET_DIR)
    : path.join(repoRoot, 'src-tauri', 'target');
  const ext = process.platform === 'win32' ? '.exe' : '';
  return path.join(targetDir, 'debug', `vault_test_bridge${ext}`);
}

/**
 * `local-substitutable` test client implementing `VaultClient` over NDJSON stdio
 * against the real Rust `vault_test_bridge` binary (ADR-0004).
 */
export class StdioVaultClient implements VaultClient {
  private readonly binaryPath: string;
  private readonly client: VaultClient;
  private child: ChildProcessWithoutNullStreams | null = null;
  private rl: readline.Interface | null = null;
  private readonly pending = new Map<number, PendingRequest>();
  private readonly stderrChunks: string[] = [];
  private nextId = 1;
  private closed = false;
  private readonly onProcessExit: () => void;

  constructor(binaryPath: string = resolveDefaultBinaryPath()) {
    this.binaryPath = binaryPath;
    this.client = createVaultClientFromTransport((request) => this.sendVault(request));
    this.onProcessExit = () => {
      if (this.child && this.child.exitCode === null && !this.child.killed) {
        this.child.stdin.end();
        this.child.kill();
      }
    };
  }

  session<C extends VaultSessionCmd>(cmd: C): Promise<VaultSessionData<C['op']>> {
    return this.client.session(cmd);
  }

  query<Q extends VaultQuery>(query: Q): Promise<VaultQueryData<Q['op']>> {
    return this.client.query(query);
  }

  mutate<M extends VaultMutation>(mutation: M): Promise<VaultMutationData<M['op']>> {
    return this.client.mutate(mutation);
  }

  async resetSession(options: { exportDate?: string | null } = {}): Promise<BridgeSessionPaths> {
    return this.sendHarness<'resetSession'>({
      op: 'resetSession',
      exportDate: options.exportDate ?? null,
    });
  }

  async trashedPaths(): Promise<string[]> {
    return this.sendHarness<'trashedPaths'>({ op: 'trashedPaths' });
  }

  async createSparseFile(options: {
    path: string;
    sizeBytes?: number;
    content?: string;
  }): Promise<SparseFileResult> {
    return this.sendHarness<'createSparseFile'>({
      op: 'createSparseFile',
      path: options.path,
      sizeBytes: options.sizeBytes ?? 0,
      content: options.content,
    });
  }

  async unlinkVaultFile(filePath: string): Promise<void> {
    await this.sendHarness<'unlinkVaultFile'>({
      op: 'unlinkVaultFile',
      path: filePath,
    });
  }

  async setLastVaultPath(vaultPath: string): Promise<string> {
    return this.sendHarness<'setLastVaultPath'>({
      op: 'setLastVaultPath',
      path: vaultPath,
    });
  }

  async writeCorruptVault(
    vaultPath: string,
    mode: CorruptVaultMode = 'corruptDb'
  ): Promise<string> {
    return this.sendHarness<'writeCorruptVault'>({
      op: 'writeCorruptVault',
      path: vaultPath,
      mode,
    });
  }

  async close(): Promise<void> {
    if (this.closed) {
      return;
    }
    this.closed = true;
    process.removeListener('exit', this.onProcessExit);

    const child = this.child;
    if (!child) {
      return;
    }

    this.rl?.close();
    this.rl = null;
    this.child = null;
    this.rejectAllPending(new Error('StdioVaultClient was closed while requests were in flight.'));

    if (child.exitCode !== null || child.killed) {
      return;
    }

    await new Promise<void>((resolve) => {
      const timer = setTimeout(() => {
        if (child.exitCode === null && !child.killed) {
          child.kill();
        }
        resolve();
      }, 2_000);

      child.once('exit', () => {
        clearTimeout(timer);
        resolve();
      });

      child.stdin.end();
    });
  }

  private ensureSpawned(): ChildProcessWithoutNullStreams {
    if (this.closed) {
      throw new Error('StdioVaultClient has already been closed.');
    }
    if (this.child) {
      return this.child;
    }

    if (!fs.existsSync(this.binaryPath)) {
      throw new Error(
        `vault_test_bridge binary not found at ${this.binaryPath}. ` +
          `Ensure Vitest globalSetup ran or build with: cargo build --manifest-path src-tauri/Cargo.toml --bin vault_test_bridge --features test-bridge`
      );
    }

    const child = spawn(this.binaryPath, [], {
      stdio: ['pipe', 'pipe', 'pipe'],
      env: process.env,
    });
    this.child = child;
    this.stderrChunks.length = 0;

    process.once('exit', this.onProcessExit);

    child.stderr.setEncoding('utf8');
    child.stderr.on('data', (chunk: string) => {
      this.stderrChunks.push(chunk);
      if (this.stderrChunks.length > 50) {
        this.stderrChunks.shift();
      }
    });

    const rl = readline.createInterface({
      input: child.stdout,
      crlfDelay: Infinity,
    });
    this.rl = rl;

    rl.on('line', (line: string) => {
      const trimmed = line.trim();
      if (!trimmed) {
        return;
      }

      let parsed: BridgeResponse;
      try {
        parsed = JSON.parse(trimmed) as BridgeResponse;
      } catch (err) {
        this.rejectAllPending(
          new Error(`Malformed JSON from vault_test_bridge: ${(err as Error).message} (${trimmed})`)
        );
        return;
      }

      const pending = this.pending.get(parsed.id);
      if (!pending) {
        return;
      }
      this.pending.delete(parsed.id);

      if (parsed.status === 'ok') {
        pending.resolve(parsed.data);
      } else {
        pending.reject(new Error(parsed.error));
      }
    });

    child.on('error', (err: Error) => {
      this.child = null;
      this.rl?.close();
      this.rl = null;
      this.rejectAllPending(new Error(`vault_test_bridge process error: ${err.message}`));
    });

    child.on('exit', (code: number | null, signal: string | null) => {
      if (this.child === child) {
        this.child = null;
      }
      this.rl?.close();
      this.rl = null;
      process.removeListener('exit', this.onProcessExit);

      if (!this.closed) {
        const stderrTail = this.stderrChunks.join('').trim();
        const details = stderrTail ? `\nstderr:\n${stderrTail}` : '';
        this.rejectAllPending(
          new Error(
            `vault_test_bridge exited unexpectedly (code=${code ?? 'null'}, signal=${signal ?? 'null'})${details}`
          )
        );
      }
    });

    return child;
  }

  private sendFrame<T>(frame: Record<string, unknown>): Promise<T> {
    const child = this.ensureSpawned();
    const id = this.nextId++;

    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, {
        resolve: resolve as (data: unknown) => void,
        reject,
      });

      const payload = `${JSON.stringify({ id, ...frame })}\n`;
      child.stdin.write(payload, (err) => {
        if (err) {
          this.pending.delete(id);
          reject(new Error(`Failed to write to vault_test_bridge stdin: ${err.message}`));
        }
      });
    });
  }

  private sendVault(request: VaultRequest): Promise<VaultReply> {
    return this.sendFrame<VaultReply>({
      kind: 'vault',
      payload: request,
    });
  }

  private async sendHarness<Op extends keyof HarnessReplyMap>(
    command: Extract<HarnessCommand, { op: Op }>
  ): Promise<HarnessReplyMap[Op]> {
    const reply = await this.sendFrame<HarnessReply>({
      kind: 'harness',
      payload: command,
    });
    if (reply.op !== command.op) {
      throw new Error(
        `vault_test_bridge harness op mismatch: expected "${command.op}", received "${reply.op}"`
      );
    }
    return reply.data as HarnessReplyMap[Op];
  }

  private rejectAllPending(err: Error): void {
    for (const pending of this.pending.values()) {
      pending.reject(err);
    }
    this.pending.clear();
  }
}

let sharedWorkerClient: StdioVaultClient | null = null;

/**
 * Returns the persistent per-worker `StdioVaultClient` instance.
 * Tests call `resetSession()` between cases for fast `< 1 ms` `TempDir` isolation.
 */
export function getSharedStdioVaultClient(): StdioVaultClient {
  if (!sharedWorkerClient) {
    sharedWorkerClient = new StdioVaultClient();
  }
  return sharedWorkerClient;
}

export async function closeSharedStdioVaultClient(): Promise<void> {
  if (!sharedWorkerClient) {
    return;
  }
  const client = sharedWorkerClient;
  sharedWorkerClient = null;
  await client.close();
}
