#!/usr/bin/env bash
# Wire Cubby's versioned Git hooks (.githooks/) into this repository's local git config.
# Idempotent; applies automatically across the main checkout and all git worktrees.
set -euo pipefail

if [[ -z "${DEVELOPER_DIR:-}" && -d "/Applications/Xcode.app/Contents/Developer" ]]; then
  export DEVELOPER_DIR="/Applications/Xcode.app/Contents/Developer"
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

chmod +x .githooks/pre-commit .githooks/pre-push
git config core.hooksPath .githooks

CONFIGURED="$(git config --get core.hooksPath || true)"
if [[ "$CONFIGURED" != ".githooks" ]]; then
  echo "ERROR: failed to set core.hooksPath to .githooks (got: '${CONFIGURED}')" >&2
  exit 1
fi

echo "Cubby Git hooks enabled (core.hooksPath=.githooks)."
echo "  - pre-commit: fast, path-scoped staged-index checks"
echo "  - pre-push:   path-scoped typecheck / sync invariants / bindings / compile checks"
echo "Bypass in emergencies: CUBBY_SKIP_HOOKS=1 git commit|push (or --no-verify)"
