import path from 'node:path';
import { fileURLToPath } from 'node:url';

export function resolveRepoRoot(): string {
  return path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
}

export function resolveBridgeBinaryPath(repoRoot: string = resolveRepoRoot()): string {
  const targetDir = process.env.CARGO_TARGET_DIR
    ? path.resolve(repoRoot, process.env.CARGO_TARGET_DIR)
    : path.join(repoRoot, 'src-tauri', 'target');
  const ext = process.platform === 'win32' ? '.exe' : '';
  return path.join(targetDir, 'debug', `vault_test_bridge${ext}`);
}

export function resolveDefaultBridgeBinaryPath(): string {
  return process.env.VAULT_TEST_BRIDGE_BIN || resolveBridgeBinaryPath();
}
