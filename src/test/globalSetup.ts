import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

function resolveRepoRoot(): string {
  return path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
}

function resolveBridgeBinaryPath(repoRoot: string): string {
  const targetDir = process.env.CARGO_TARGET_DIR
    ? path.resolve(repoRoot, process.env.CARGO_TARGET_DIR)
    : path.join(repoRoot, 'src-tauri', 'target');
  const ext = process.platform === 'win32' ? '.exe' : '';
  return path.join(targetDir, 'debug', `vault_test_bridge${ext}`);
}

export default function globalSetup(): void {
  const repoRoot = resolveRepoRoot();
  const manifestPath = path.join(repoRoot, 'src-tauri', 'Cargo.toml');

  const result = spawnSync(
    'cargo',
    [
      'build',
      '--manifest-path',
      manifestPath,
      '--bin',
      'vault_test_bridge',
      '--features',
      'test-bridge',
    ],
    {
      cwd: repoRoot,
      env: process.env,
      encoding: 'utf8',
    }
  );

  if (result.error) {
    throw new Error(
      `Failed to invoke cargo to build vault_test_bridge: ${result.error.message}`
    );
  }

  if (result.status !== 0) {
    const output = [result.stdout, result.stderr].filter(Boolean).join('\n').trim();
    throw new Error(
      `cargo build for vault_test_bridge failed (exit ${result.status ?? 'unknown'}):\n${output}`
    );
  }

  const binaryPath = resolveBridgeBinaryPath(repoRoot);
  if (!fs.existsSync(binaryPath)) {
    throw new Error(
      `vault_test_bridge build succeeded, but binary was not found at expected path: ${binaryPath}`
    );
  }

  process.env.VAULT_TEST_BRIDGE_BIN = binaryPath;
}
