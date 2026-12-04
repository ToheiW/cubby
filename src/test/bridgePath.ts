import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export function resolveRepoRoot(): string {
  return path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
}

function readConfiguredTargetDir(repoRoot: string): string | null {
  const candidates = [
    path.join(repoRoot, 'src-tauri', '.cargo', 'config.toml'),
    path.join(repoRoot, '.cargo', 'config.toml'),
  ];

  for (const configPath of candidates) {
    if (!fs.existsSync(configPath)) {
      continue;
    }
    const content = fs.readFileSync(configPath, 'utf8');
    let inBuildSection = false;
    for (const rawLine of content.split(/\r?\n/)) {
      const line = rawLine.replace(/#.*$/, '').trim();
      if (!line) {
        continue;
      }
      if (line.startsWith('[')) {
        inBuildSection = line === '[build]';
        continue;
      }
      if (inBuildSection) {
        const match = /^target-dir\s*=\s*"([^"]+)"/.exec(line);
        if (match) {
          const configBaseDir = path.dirname(path.dirname(configPath));
          return path.resolve(configBaseDir, match[1]);
        }
      }
    }
  }

  return null;
}

export function resolveBridgeBinaryPath(repoRoot: string = resolveRepoRoot()): string {
  const targetDir = process.env.CARGO_TARGET_DIR
    ? path.resolve(repoRoot, process.env.CARGO_TARGET_DIR)
    : (readConfiguredTargetDir(repoRoot) ?? path.join(repoRoot, 'src-tauri', 'target'));
  const ext = process.platform === 'win32' ? '.exe' : '';
  return path.join(targetDir, 'debug', `vault_test_bridge${ext}`);
}

export function resolveDefaultBridgeBinaryPath(): string {
  return process.env.VAULT_TEST_BRIDGE_BIN || resolveBridgeBinaryPath();
}
