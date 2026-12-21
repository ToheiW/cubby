#!/usr/bin/env python3
"""Path-scoped pre-commit and working-tree checks for Cubby.

Modes:
- default (staged): checks staged index blobs (never unrelated dirty WIP files).
- --changed: checks all uncommitted working-tree & staged changes (including untracked files).
- --audit-head: audits all tracked files in HEAD to verify zero false positives.

Zero external dependencies (Python 3 stdlib only).
"""

from __future__ import annotations

import argparse
import fnmatch
import json
import os
import re
import subprocess
import sys
import time
from dataclasses import dataclass, field
from typing import Iterable

MAX_FILE_BYTES = 5 * 1024 * 1024  # 5 MiB
LARGE_FILE_ALLOWLIST = (
    "ios/Sources/CubbyFaceCoreML/Resources/Models/*.mlpackage/*",
)

FORBIDDEN_BASENAMES = {
    ".DS_Store",
    "Thumbs.db",
}

ENV_ALLOWLIST_BASENAMES = {
    ".env.example",
    ".env.sample",
    ".env.template",
}

FORBIDDEN_EXTENSIONS = {
    ".db",
    ".db-wal",
    ".db-shm",
    ".sqlite",
    ".sqlite3",
    ".sqlite-wal",
    ".sqlite-shm",
    ".p12",
    ".pfx",
    ".mobileprovision",
    ".cer",
    ".key",
    ".pem",
}

FORBIDDEN_ROOT_PREFIXES = ("vault/", "inbox/")

SHELL_HOOK_PATHS = {
    ".githooks/pre-commit",
    ".githooks/pre-push",
}

ALLOWED_SESSION_FILES = {"mod.rs", "lifecycle.rs", "protocol.rs"}

SECRET_PATTERNS: list[tuple[str, re.Pattern[str]]] = [
    ("Google/Gemini API key", re.compile(r"AIza[0-9A-Za-z_-]{35}")),
    ("API secret key (sk-...)", re.compile(r"(?<![A-Za-z0-9_-])sk-[A-Za-z0-9]{20,}")),
    ("GitHub PAT", re.compile(r"\b(?:ghp_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{20,})\b")),
    ("AWS Access Key ID", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
]

PEM_KEY_BLOCK_RE = re.compile(
    r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |ENCRYPTED )?PRIVATE KEY-----\r?\n[A-Za-z0-9+/=]{16,}"
)

CONFLICT_START_END_RE = re.compile(r"^(?:<{7} |>{7} )")
CONFLICT_MID_RE = re.compile(r"^={7}$")

# Desktop (Svelte 5 / TypeScript) patterns
SVELTE_RAW_HTML_RE = re.compile(r"\{@html\b")
DOM_XSS_RE = re.compile(r"\b(?:innerHTML|outerHTML)\b|\beval\s*\(|\bnew\s+Function\b")
TS_DIRECTIVE_ESCAPE_RE = re.compile(r"@ts-(?:ignore|expect-error|nocheck)\b")
TS_ANY_ESCAPE_RE = re.compile(r"\bas\s+any\b|:\s*any\b")
SVELTE4_LEGACY_RE = re.compile(
    r"(?:^\s*export\s+let\b|^\s*\$:|\bcreateEventDispatcher\b|<slot\b|svelte/legacy|\$\$props\b|\$\$restProps\b|"
    r"\bon:(?:click|change|input|submit|keydown|keyup|focus|blur|mousedown|mouseup|pointerdown|dragstart|drop|dragover)\b)",
    re.MULTILINE,
)
STRAY_DEBUG_RE = re.compile(
    r"\bconsole\.(?:log|debug|warn|error)\s*\(|\b(?:window\.)?(?:alert|confirm|prompt)\s*\("
)
FOCUSED_TEST_RE = re.compile(r"\b(?:test|it|describe)\.(?:only|skip)\s*\(")
TAURI_IMPORT_RE = re.compile(r"""from\s+['"]@tauri-apps/""")

# Rust backend patterns
RUST_PANIC_DEBUG_RE = re.compile(
    r"\.unwrap\s*\(|\b(?:panic|todo|unimplemented|dbg|println)\s*!\s*\("
)
RUST_RAW_SQL_RE = re.compile(
    r"\b(?:INSERT\s+INTO|UPDATE\s+[A-Za-z_][A-Za-z0-9_]*\s+SET|DELETE\s+FROM|SELECT\s+[^\n;]+?\s+FROM)\b",
    re.IGNORECASE,
)

# iOS / Swift patterns
SWIFT_OBSERVABLE_LEGACY_RE = re.compile(r"\bObservableObject\b|@Published\b")
SWIFT_UNCHECKED_SENDABLE_RE = re.compile(r"@unchecked\s+Sendable\b")
SWIFT_PRINT_RE = re.compile(r"\bprint\s*\(")
SWIFT_ADAPTER_DOWNCAST_RE = re.compile(
    r"\b(?:is|as\?|as!)\s+"
    r"(?:URLSessionGeminiTransport|WebKitA4PdfRenderer|SecurityKeychainStore|"
    r"RustDirectPrinterTransport|AVAudioPlaybackAdapter|NWPeerDiscoveryAdapter)\b"
)
SWIFT_KEYCHAIN_GROUP_RE = re.compile(r"\bkSecAttrAccessGroup\b")
SWIFT_SHARE_BANNED_IMPORT_RE = re.compile(
    r"\bimport\s+(?:CubbyCoreFFI|CubbyCoreFFIInternal|CubbyClient|CubbySync|"
    r"CubbyGemini|CubbyAppCore|CubbyFaceCoreML|CoreML|Security)\b"
)
SWIFT_DATA_CONTENTS_RE = re.compile(r"\bData\s*\(\s*contentsOf\s*:")
SWIFT_XCTEST_RE = re.compile(r"\bimport\s+XCTest\b|\bXCTestCase\b")
PLIST_ATS_RE = re.compile(r"NSAllowsArbitraryLoads")

IOS_UI_PREFIXES = (
    "ios/Sources/CubbyGemini/",
    "ios/Sources/CubbyAppCore/Views/",
    "ios/Sources/CubbySync/Views/",
    "ios/Apps/CubbyApp/",
    "ios/Apps/CubbyShareExtension/",
)

SHARE_ALL_PREFIXES = (
    "ios/Sources/CubbyShareExtensionCore/",
    "ios/Sources/CubbyShareStaging/",
    "ios/Apps/CubbyShareExtension/",
)

SHARE_EXT_ONLY_PREFIXES = (
    "ios/Sources/CubbyShareExtensionCore/",
    "ios/Apps/CubbyShareExtension/",
)


@dataclass
class CheckResult:
    name: str
    errors: list[str] = field(default_factory=list)
    warnings: list[str] = field(default_factory=list)
    elapsed_ms: float = 0.0


def run_git(args: list[str], *, check: bool = True, text: bool = False) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["git", *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=check,
        text=text,
    )


def git_read_blob(path: str, *, mode: str) -> bytes | None:
    if mode == "changed":
        try:
            with open(path, "rb") as f:
                return f.read()
        except OSError:
            return None
    ref = f"HEAD:{path}" if mode == "audit_head" else f":{path}"
    res = run_git(["show", ref], check=False)
    if res.returncode != 0:
        return None
    return res.stdout


def git_blob_sizes(paths: list[str], *, mode: str) -> dict[str, int]:
    """Batch-fetch blob sizes via git cat-file (or os.path.getsize in changed mode)."""
    if not paths:
        return {}
    if mode == "changed":
        sizes: dict[str, int] = {}
        for p in paths:
            try:
                sizes[p] = os.path.getsize(p)
            except OSError:
                pass
        return sizes
    prefix = "HEAD:" if mode == "audit_head" else ":"
    payload = ("\n".join(f"{prefix}{p}" for p in paths) + "\n").encode("utf-8", errors="surrogateescape")
    proc = subprocess.run(
        ["git", "cat-file", "--batch-check=%(objecttype) %(objectsize)"],
        input=payload,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    if proc.returncode != 0:
        return {}
    sizes: dict[str, int] = {}
    lines = proc.stdout.decode("utf-8", errors="replace").splitlines()
    for path, line in zip(paths, lines):
        parts = line.split()
        if len(parts) == 2 and parts[0] == "blob":
            try:
                sizes[path] = int(parts[1])
            except ValueError:
                pass
    return sizes


def git_file_mode(path: str, *, mode: str) -> str | None:
    if mode == "changed":
        if not os.path.isfile(path):
            return None
        return "100755" if os.access(path, os.X_OK) else "100644"
    res = run_git(["ls-files", "-s", "-z", "--", path], check=False)
    if res.returncode != 0 or not res.stdout:
        return None
    entry = res.stdout.split(b"\x00")[0].decode("utf-8", errors="replace")
    parts = entry.split()
    return parts[0] if parts else None


def is_binary_bytes(data: bytes) -> bool:
    return b"\x00" in data[:8192]


def decode_text(data: bytes) -> str:
    return data.decode("utf-8", errors="replace")


def line_number_at(text: str, index: int) -> int:
    return text.count("\n", 0, index) + 1


def line_text_at(text: str, line_no: int) -> str:
    lines = text.splitlines()
    if 1 <= line_no <= len(lines):
        return lines[line_no - 1].strip()
    return ""


def _parse_name_status_z(stdout: bytes) -> tuple[list[tuple[str, str]], list[str]]:
    tokens = [t.decode("utf-8", errors="surrogateescape") for t in stdout.split(b"\x00")]
    active: list[tuple[str, str]] = []
    deleted: list[str] = []
    i = 0
    n = len(tokens)
    while i < n:
        status = tokens[i]
        if not status:
            i += 1
            continue
        code = status[0]
        if code in ("R", "C"):
            if i + 2 < n:
                old_path = tokens[i + 1]
                new_path = tokens[i + 2]
                active.append((code, new_path))
                if code == "R":
                    deleted.append(old_path)
            i += 3
        elif code == "D":
            if i + 1 < n:
                deleted.append(tokens[i + 1])
            i += 2
        else:
            if i + 1 < n:
                active.append((code, tokens[i + 1]))
            i += 2
    return active, deleted


def collect_files(mode: str) -> tuple[list[tuple[str, str]], list[str]]:
    """Return (active_entries[(status, path)], deleted_paths)."""
    if mode == "audit_head":
        res = run_git(["ls-files", "-z"])
        paths = [p.decode("utf-8", errors="surrogateescape") for p in res.stdout.split(b"\x00") if p]
        return ([("M", p) for p in paths], [])

    if mode == "changed":
        res = run_git(["diff", "HEAD", "--name-status", "-z"], check=False)
        active, deleted = _parse_name_status_z(res.stdout) if res.returncode == 0 else ([], [])
        seen = {p for _, p in active}
        untracked = run_git(["ls-files", "--others", "--exclude-standard", "-z"], check=False)
        if untracked.returncode == 0:
            for raw_p in untracked.stdout.split(b"\x00"):
                if not raw_p:
                    continue
                p = raw_p.decode("utf-8", errors="surrogateescape")
                if p not in seen and os.path.isfile(p):
                    active.append(("A", p))
                    seen.add(p)
        return active, deleted

    res = run_git(["diff", "--cached", "--name-status", "-z"])
    return _parse_name_status_z(res.stdout)


def collect_added_lines(
    mode: str,
    active: list[tuple[str, str]],
    blob_cache: dict[str, bytes | None],
) -> dict[str, list[tuple[int, str]]]:
    """Parse added lines into {path: [(line_no, line_text), ...]}."""
    diff_args = (
        ["diff", "HEAD", "--unified=0", "--no-color", "--diff-filter=ACM"]
        if mode == "changed"
        else ["diff", "--cached", "--unified=0", "--no-color", "--diff-filter=ACM"]
    )
    res = run_git(diff_args, check=False)
    added: dict[str, list[tuple[int, str]]] = {}
    if res.returncode == 0:
        diff_text = res.stdout.decode("utf-8", errors="replace")
        current_file: str | None = None
        current_line = 0
        hunk_re = re.compile(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@")

        for raw_line in diff_text.splitlines():
            if raw_line.startswith("+++ b/"):
                current_file = raw_line[6:]
                added.setdefault(current_file, [])
            elif raw_line.startswith("+++ /dev/null"):
                current_file = None
            elif raw_line.startswith("@@ "):
                m = hunk_re.match(raw_line)
                if m:
                    current_line = int(m.group(1))
            elif current_file is not None and raw_line.startswith("+") and not raw_line.startswith("+++"):
                added[current_file].append((current_line, raw_line[1:]))
                current_line += 1

    if mode == "changed":
        for status, path in active:
            if status == "A" and path not in added:
                data = _get_blob(path, mode=mode, cache=blob_cache)
                if data is not None and not is_binary_bytes(data):
                    added[path] = [
                        (ln, line) for ln, line in enumerate(decode_text(data).splitlines(), 1)
                    ]
    return added


# ---------------------------------------------------------------------------
# Comment / string / #[cfg(test)] strippers (preserve exact line numbers)
# ---------------------------------------------------------------------------

def _blank_preserving_newlines(segment: str) -> str:
    return "".join("\n" if ch == "\n" else " " for ch in segment)


def strip_js_ts_svelte_comments(src: str) -> str:
    """Strip //, /* */, and <!-- --> comments while respecting string literals."""
    out: list[str] = []
    i = 0
    n = len(src)
    while i < n:
        ch = src[i]
        # HTML comment
        if src.startswith("<!--", i):
            end = src.find("-->", i + 4)
            if end == -1:
                out.append(_blank_preserving_newlines(src[i:]))
                break
            out.append(_blank_preserving_newlines(src[i : end + 3]))
            i = end + 3
            continue
        # Line comment
        if ch == "/" and i + 1 < n and src[i + 1] == "/":
            end = src.find("\n", i + 2)
            if end == -1:
                out.append(" " * (n - i))
                break
            out.append(" " * (end - i))
            i = end
            continue
        # Block comment
        if ch == "/" and i + 1 < n and src[i + 1] == "*":
            end = src.find("*/", i + 2)
            if end == -1:
                out.append(_blank_preserving_newlines(src[i:]))
                break
            out.append(_blank_preserving_newlines(src[i : end + 2]))
            i = end + 2
            continue
        # String literals (keep intact so URLs like "https://..." aren't treated as comments)
        if ch in ("'", '"', "`"):
            quote = ch
            out.append(ch)
            i += 1
            while i < n:
                c = src[i]
                out.append(c)
                if c == "\\" and i + 1 < n:
                    out.append(src[i + 1])
                    i += 2
                    continue
                if c == quote:
                    i += 1
                    break
                if quote != "`" and c == "\n":
                    i += 1
                    break
                i += 1
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def strip_swift_comments(src: str) -> str:
    """Strip Swift // and nested /* */ comments while preserving strings and line numbers."""
    out: list[str] = []
    i = 0
    n = len(src)
    while i < n:
        ch = src[i]
        if ch == "/" and i + 1 < n and src[i + 1] == "/":
            end = src.find("\n", i + 2)
            if end == -1:
                out.append(" " * (n - i))
                break
            out.append(" " * (end - i))
            i = end
            continue
        if ch == "/" and i + 1 < n and src[i + 1] == "*":
            depth = 1
            start = i
            i += 2
            while i < n and depth > 0:
                if src[i] == "/" and i + 1 < n and src[i + 1] == "*":
                    depth += 1
                    i += 2
                elif src[i] == "*" and i + 1 < n and src[i + 1] == "/":
                    depth -= 1
                    i += 2
                else:
                    i += 1
            out.append(_blank_preserving_newlines(src[start:i]))
            continue
        if src.startswith('"""', i):
            start = i
            i += 3
            while i < n and not src.startswith('"""', i):
                if src[i] == "\\" and i + 1 < n:
                    i += 2
                else:
                    i += 1
            if src.startswith('"""', i):
                i += 3
            out.append(src[start:i])
            continue
        if ch == '"':
            start = i
            i += 1
            while i < n:
                if src[i] == "\\" and i + 1 < n:
                    i += 2
                    continue
                if src[i] == '"':
                    i += 1
                    break
                if src[i] == "\n":
                    i += 1
                    break
                i += 1
            out.append(src[start:i])
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _match_rust_raw_string(src: str, pos: int) -> int | None:
    """If a Rust raw string (r#*"..."#*) starts at pos, return end index; else None."""
    n = len(src)
    i = pos
    if i < n and src[i] == "b":
        i += 1
    if i >= n or src[i] != "r":
        return None
    i += 1
    hashes = 0
    while i < n and src[i] == "#":
        hashes += 1
        i += 1
    if i >= n or src[i] != '"':
        return None
    i += 1
    closing = '"' + ("#" * hashes)
    end = src.find(closing, i)
    if end == -1:
        return n
    return end + len(closing)


def _scan_rust_token_end(src: str, i: int) -> tuple[str, int]:
    """Return (kind, end_idx) for a comment/string/char token starting at i, else ('code', i+1)."""
    n = len(src)
    ch = src[i]
    # Line comment
    if ch == "/" and i + 1 < n and src[i + 1] == "/":
        end = src.find("\n", i + 2)
        return ("comment", n if end == -1 else end)
    # Nested block comment
    if ch == "/" and i + 1 < n and src[i + 1] == "*":
        depth = 1
        j = i + 2
        while j < n and depth > 0:
            if src[j] == "/" and j + 1 < n and src[j + 1] == "*":
                depth += 1
                j += 2
            elif src[j] == "*" and j + 1 < n and src[j + 1] == "/":
                depth -= 1
                j += 2
            else:
                j += 1
        return ("comment", j)
    # Raw string (r"...", r#"..."#, br#"..."#)
    if ch in ("r", "b") and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")):
        raw_end = _match_rust_raw_string(src, i)
        if raw_end is not None:
            return ("string", raw_end)
        if ch == "b" and i + 1 < n and src[i + 1] == '"':
            j = i + 2
            while j < n:
                if src[j] == "\\" and j + 1 < n:
                    j += 2
                    continue
                if src[j] == '"':
                    return ("string", j + 1)
                j += 1
            return ("string", n)
    # Normal string literal
    if ch == '"':
        j = i + 1
        while j < n:
            if src[j] == "\\" and j + 1 < n:
                j += 2
                continue
            if src[j] == '"':
                return ("string", j + 1)
            j += 1
        return ("string", n)
    # Char literal (distinguish from lifetime like 'a or 'static)
    if ch == "'":
        if i + 2 < n and src[i + 1] == "\\":
            j = i + 3
            while j < n and src[j] not in ("'", "\n") and j - i <= 10:
                j += 1
            if j < n and src[j] == "'":
                return ("char", j + 1)
        elif i + 2 < n and src[i + 2] == "'" and src[i + 1] != "\n":
            return ("char", i + 3)
    return ("code", i + 1)


def _skip_rust_cfg_test_item(src: str, attr_start: int) -> int:
    """Given the start of #[cfg(...test...)], return index right after the guarded item."""
    n = len(src)
    # Advance past the #[...] attribute itself
    i = attr_start + 1
    bracket_depth = 0
    while i < n:
        kind, end = _scan_rust_token_end(src, i)
        if kind != "code":
            i = end
            continue
        c = src[i]
        if c == "[":
            bracket_depth += 1
        elif c == "]":
            bracket_depth -= 1
            if bracket_depth == 0:
                i += 1
                break
        i += 1

    # Skip any whitespace, comments, or subsequent #[...] attributes attached to the same item
    while i < n:
        kind, end = _scan_rust_token_end(src, i)
        if kind == "comment":
            i = end
            continue
        if src[i].isspace():
            i += 1
            continue
        if src[i] == "#" and i + 1 < n and src[i + 1] == "[":
            j = i + 1
            bd = 0
            while j < n:
                k2, e2 = _scan_rust_token_end(src, j)
                if k2 != "code":
                    j = e2
                    continue
                if src[j] == "[":
                    bd += 1
                elif src[j] == "]":
                    bd -= 1
                    if bd == 0:
                        j += 1
                        break
                j += 1
            i = j
            continue
        break

    # Now skip the item body until matching '}' or terminating ';' at brace depth 0
    brace_depth = 0
    paren_depth = 0
    while i < n:
        kind, end = _scan_rust_token_end(src, i)
        if kind != "code":
            i = end
            continue
        c = src[i]
        if c == "{":
            brace_depth += 1
        elif c == "}":
            brace_depth -= 1
            if brace_depth <= 0:
                return i + 1
        elif c == "(":
            paren_depth += 1
        elif c == ")":
            paren_depth = max(0, paren_depth - 1)
        elif c == ";" and brace_depth == 0 and paren_depth == 0:
            return i + 1
        i += 1
    return n


CFG_TEST_RE = re.compile(r"#\[\s*cfg\s*\([^]]*\btest\b[^]]*\)\s*\]")


def strip_rust_for_lint(src: str) -> tuple[str, str]:
    """Return (code_no_strings, code_with_strings), both with comments & #[cfg(test)] blanked."""
    out_no_str: list[str] = []
    out_with_str: list[str] = []
    i = 0
    n = len(src)
    while i < n:
        kind, end = _scan_rust_token_end(src, i)
        if kind == "comment":
            blank = _blank_preserving_newlines(src[i:end])
            out_no_str.append(blank)
            out_with_str.append(blank)
            i = end
            continue
        if kind in ("string", "char"):
            seg = src[i:end]
            out_no_str.append(_blank_preserving_newlines(seg))
            out_with_str.append(seg)
            i = end
            continue
        if src[i] == "#" and i + 1 < n and src[i + 1] == "[":
            m = CFG_TEST_RE.match(src, i)
            if m:
                item_end = _skip_rust_cfg_test_item(src, i)
                blank = _blank_preserving_newlines(src[i:item_end])
                out_no_str.append(blank)
                out_with_str.append(blank)
                i = item_end
                continue
        ch = src[i]
        out_no_str.append(ch)
        out_with_str.append(ch)
        i += 1
    return ("".join(out_no_str), "".join(out_with_str))


# ---------------------------------------------------------------------------
# Individual checks
# ---------------------------------------------------------------------------

def check_hygiene(
    active: list[tuple[str, str]],
    *,
    mode: str,
    blob_cache: dict[str, bytes | None],
) -> CheckResult:
    t0 = time.perf_counter()
    res = CheckResult("Repo hygiene (paths, size, conflicts, secrets, shell)")

    # 1. Forbidden paths & large files
    size_targets = [
        path
        for _status, path in active
        if not any(fnmatch.fnmatch(path, pat) for pat in LARGE_FILE_ALLOWLIST)
    ]
    sizes = git_blob_sizes(size_targets, mode=mode)

    for _status, path in active:
        base = os.path.basename(path)
        lower_base = base.lower()

        if base in FORBIDDEN_BASENAMES:
            res.errors.append(f"{path}: forbidden OS metadata file")
        elif (lower_base == ".env" or lower_base.startswith(".env.")) and lower_base not in ENV_ALLOWLIST_BASENAMES:
            res.errors.append(f"{path}: forbidden .env file (use .env.example for templates)")
        elif any(path.startswith(prefix) for prefix in FORBIDDEN_ROOT_PREFIXES):
            res.errors.append(f"{path}: forbidden local vault/inbox directory path")
        else:
            for ext in FORBIDDEN_EXTENSIONS:
                if lower_base.endswith(ext):
                    res.errors.append(f"{path}: forbidden Vault/secret/certificate artifact ({ext})")
                    break

        size = sizes.get(path)
        if size is not None and size > MAX_FILE_BYTES:
            mb = size / (1024 * 1024)
            res.errors.append(
                f"{path}: file is {mb:.2f} MB (limit 5.00 MB; move large binaries out of git or allowlist)"
            )

    # 2. Shell script executable bit & bash -n syntax
    shell_paths = [
        p
        for _s, p in active
        if (p.startswith("scripts/") and p.endswith(".sh")) or p in SHELL_HOOK_PATHS
    ]
    for path in shell_paths:
        fmode = git_file_mode(path, mode=mode)
        if fmode is not None and fmode != "100755":
            res.errors.append(f"{path}: shell script must be executable (mode {fmode}; run chmod +x {path})")
        data = _get_blob(path, mode=mode, cache=blob_cache)
        if data is not None:
            proc = subprocess.run(
                ["bash", "-n"],
                input=data,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
            )
            if proc.returncode != 0:
                err_msg = proc.stderr.decode("utf-8", errors="replace").strip().splitlines()
                first = err_msg[0] if err_msg else "syntax error"
                res.errors.append(f"{path}: bash -n failed: {first}")

    # 3. Conflict markers & secrets
    if mode == "audit_head":
        for _status, path in active:
            if path.startswith(".githooks/"):
                continue
            data = _get_blob(path, mode="audit_head", cache=blob_cache)
            if data is None or is_binary_bytes(data):
                continue
            text = decode_text(data)
            _scan_conflicts_and_secrets_full(path, text, res)
    else:
        added_map = collect_added_lines(mode, active, blob_cache)
        for path, added_lines in added_map.items():
            data = _get_blob(path, mode=mode, cache=blob_cache)
            if data is None or is_binary_bytes(data):
                continue
            is_hook_self = path == ".githooks/lib/pre_commit_checks.py"
            is_md = path.lower().endswith(".md")
            text = decode_text(data)
            has_start_or_end = bool(
                re.search(r"^(?:<{7} |>{7} )", text, re.MULTILINE)
            )
            for line_no, line in added_lines:
                if not is_hook_self:
                    if CONFLICT_START_END_RE.match(line):
                        res.errors.append(f"{path}:{line_no}: merge conflict marker detected")
                    elif CONFLICT_MID_RE.match(line) and (not is_md or has_start_or_end):
                        res.errors.append(f"{path}:{line_no}: merge conflict marker (=======) detected")
                    for label, pat in SECRET_PATTERNS:
                        if pat.search(line):
                            res.errors.append(f"{path}:{line_no}: possible {label} detected")
            if not is_hook_self:
                m = PEM_KEY_BLOCK_RE.search(text)
                if m:
                    line_no = line_number_at(text, m.start())
                    res.errors.append(f"{path}:{line_no}: PEM private key block detected")

    res.elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return res


def _scan_conflicts_and_secrets_full(path: str, text: str, res: CheckResult) -> None:
    is_md = path.lower().endswith(".md")
    has_start_or_end = bool(re.search(r"^(?:<{7} |>{7} )", text, re.MULTILINE))
    for line_no, line in enumerate(text.splitlines(), 1):
        if CONFLICT_START_END_RE.match(line):
            res.errors.append(f"{path}:{line_no}: merge conflict marker detected")
        elif CONFLICT_MID_RE.match(line) and (not is_md or has_start_or_end):
            res.errors.append(f"{path}:{line_no}: merge conflict marker (=======) detected")
        for label, pat in SECRET_PATTERNS:
            if pat.search(line):
                res.errors.append(f"{path}:{line_no}: possible {label} detected")
    m = PEM_KEY_BLOCK_RE.search(text)
    if m:
        line_no = line_number_at(text, m.start())
        res.errors.append(f"{path}:{line_no}: PEM private key block detected")


def check_desktop(
    active: list[tuple[str, str]],
    *,
    mode: str,
    blob_cache: dict[str, bytes | None],
) -> CheckResult | None:
    src_files = [
        p
        for _s, p in active
        if p.startswith("src/") and p.endswith((".svelte", ".ts", ".js"))
    ]
    if not src_files:
        return None

    t0 = time.perf_counter()
    res = CheckResult(f"Desktop Svelte 5 lint ({len(src_files)} file{'s' if len(src_files) != 1 else ''})")

    for path in src_files:
        data = _get_blob(path, mode=mode, cache=blob_cache)
        if data is None or is_binary_bytes(data):
            continue
        raw = decode_text(data)
        stripped = strip_js_ts_svelte_comments(raw)
        is_test = (
            path.endswith(".test.ts")
            or path.endswith(".spec.ts")
            or path.startswith("src/test/")
        )
        is_bindings = path == "src/lib/bindings.ts"

        # 1. {@html XSS ban everywhere in src/
        for m in SVELTE_RAW_HTML_RE.finditer(stripped):
            ln = line_number_at(stripped, m.start())
            res.errors.append(f"{path}:{ln}: avoid {{@html}} (XSS risk; render structured markup)")

        # 2. innerHTML / outerHTML / eval / new Function in non-test src/
        if not is_test:
            for m in DOM_XSS_RE.finditer(stripped):
                ln = line_number_at(stripped, m.start())
                res.errors.append(f"{path}:{ln}: banned DOM/JS execution primitive ({m.group(0).strip()})")

        # 3. Type escapes (excluding generated bindings.ts)
        if not is_bindings:
            for m in TS_DIRECTIVE_ESCAPE_RE.finditer(raw):
                ln = line_number_at(raw, m.start())
                res.errors.append(f"{path}:{ln}: avoid {m.group(0)} type suppression")
            for m in TS_ANY_ESCAPE_RE.finditer(stripped):
                ln = line_number_at(stripped, m.start())
                res.errors.append(f"{path}:{ln}: avoid `any` ({m.group(0).strip()})")

        # 4. Svelte 4 legacy syntax in *.svelte
        if path.endswith(".svelte"):
            for m in SVELTE4_LEGACY_RE.finditer(stripped):
                ln = line_number_at(stripped, m.start())
                res.errors.append(f"{path}:{ln}: Svelte 4 legacy syntax ({m.group(0).strip()}); use Svelte 5 runes/props")

        # 5. Stray console.* / alert / confirm / prompt in non-test src/
        if not is_test:
            for m in STRAY_DEBUG_RE.finditer(stripped):
                ln = line_number_at(stripped, m.start())
                res.errors.append(f"{path}:{ln}: stray debug/dialog call ({m.group(0).strip()})")

        # 6. Focused / skipped tests
        if is_test:
            for m in FOCUSED_TEST_RE.finditer(stripped):
                ln = line_number_at(stripped, m.start())
                res.errors.append(f"{path}:{ln}: remove focused/skipped test ({m.group(0).strip()})")

        # 7. Tauri adapter boundary
        if not is_bindings and not path.startswith("src/lib/adapter/"):
            for m in TAURI_IMPORT_RE.finditer(stripped):
                ln = line_number_at(stripped, m.start())
                res.errors.append(f"{path}:{ln}: import @tauri-apps/* only inside src/lib/adapter/ or bindings.ts")

    res.elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return res


def _parse_major_minor(ver: str) -> tuple[int, int] | None:
    m = re.search(r"(\d+)\.(\d+)", ver)
    if not m:
        return None
    return (int(m.group(1)), int(m.group(2)))


def check_tauri_version_parity(
    active: list[tuple[str, str]],
    *,
    mode: str,
    blob_cache: dict[str, bytes | None],
) -> CheckResult | None:
    triggers = {"Cargo.lock", "package.json", "package-lock.json", "src-tauri/Cargo.toml"}
    if mode != "audit_head" and not any(p in triggers for _s, p in active):
        return None

    t0 = time.perf_counter()
    res = CheckResult("Tauri major.minor parity (Cargo.lock vs @tauri-apps/api)")

    cargo_lock = _get_blob("Cargo.lock", mode=mode, cache=blob_cache)
    pkg_lock = _get_blob("package-lock.json", mode=mode, cache=blob_cache)
    pkg_json = _get_blob("package.json", mode=mode, cache=blob_cache)

    tauri_ver: str | None = None
    if cargo_lock:
        m = re.search(r'(?m)^name = "tauri"\nversion = "([^"]+)"', decode_text(cargo_lock))
        if m:
            tauri_ver = m.group(1)

    js_ver: str | None = None
    if pkg_lock:
        try:
            lock_data = json.loads(decode_text(pkg_lock))
            js_ver = lock_data.get("packages", {}).get("node_modules/@tauri-apps/api", {}).get("version")
        except json.JSONDecodeError:
            res.errors.append("package-lock.json: invalid JSON")
    if not js_ver and pkg_json:
        try:
            pkg_data = json.loads(decode_text(pkg_json))
            js_ver = pkg_data.get("dependencies", {}).get("@tauri-apps/api")
        except json.JSONDecodeError:
            res.errors.append("package.json: invalid JSON")

    if tauri_ver and js_ver:
        rust_mm = _parse_major_minor(tauri_ver)
        js_mm = _parse_major_minor(js_ver)
        if rust_mm and js_mm and rust_mm != js_mm:
            res.errors.append(
                f"Tauri version mismatch: Cargo.lock has tauri {tauri_ver} ({rust_mm[0]}.{rust_mm[1]}) "
                f"but @tauri-apps/api is {js_ver} ({js_mm[0]}.{js_mm[1]})"
            )

    res.elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return res


def _is_rust_non_lib_exempt(path: str) -> bool:
    base = os.path.basename(path)
    return (
        base == "tests.rs"
        or base == "build.rs"
        or base.endswith("_tests.rs")
        or "/tests/" in path
        or "/examples/" in path
        or path.startswith("src-tauri/src/bin/")
    )


def check_rust(
    active: list[tuple[str, str]],
    deleted: list[str],
    *,
    mode: str,
    blob_cache: dict[str, bytes | None],
) -> CheckResult | None:
    audit_head = mode == "audit_head"
    rust_touched = [
        (s, p)
        for s, p in active
        if p.startswith(("crates/", "src-tauri/"))
    ]
    rust_deleted = [p for p in deleted if p.startswith(("crates/", "src-tauri/"))]
    if not rust_touched and not rust_deleted:
        return None

    t0 = time.perf_counter()
    rs_files = [(s, p) for s, p in rust_touched if p.endswith(".rs")]
    res = CheckResult(f"Rust backend checks ({len(rs_files)} .rs file{'s' if len(rs_files) != 1 else ''})")

    # 1. Non-test panic/debug lint & adapter raw-SQL lint
    for _status, path in rs_files:
        if _is_rust_non_lib_exempt(path):
            continue
        data = _get_blob(path, mode=mode, cache=blob_cache)
        if data is None or is_binary_bytes(data):
            continue
        code_no_str, code_with_str = strip_rust_for_lint(decode_text(data))

        for m in RUST_PANIC_DEBUG_RE.finditer(code_no_str):
            ln = line_number_at(code_no_str, m.start())
            res.errors.append(
                f"{path}:{ln}: avoid `{m.group(0).strip()}` in non-test Rust (use Result/? or .expect(\"reason\"))"
            )

        if path.startswith(("crates/cubby-ffi/src/", "src-tauri/src/")):
            for m in RUST_RAW_SQL_RE.finditer(code_with_str):
                ln = line_number_at(code_with_str, m.start())
                res.errors.append(
                    f"{path}:{ln}: raw SQL belongs in crates/cubby-core/src/vault/, not adapter crates"
                )

    # 2. session/ 3-file seam check
    session_prefix = "crates/cubby-core/src/session/"
    if audit_head or any(p.startswith(session_prefix) for _, p in rust_touched) or any(
        p.startswith(session_prefix) for p in rust_deleted
    ):
        if mode == "changed" and os.path.isdir(session_prefix):
            session_entries = [
                f"{session_prefix}{name}"
                for name in sorted(os.listdir(session_prefix))
                if name not in FORBIDDEN_BASENAMES
            ]
        else:
            ls_res = run_git(["ls-files", "-z", "--", session_prefix], check=False)
            session_entries = [
                e.decode("utf-8", errors="replace")
                for e in ls_res.stdout.split(b"\x00")
                if e
            ]
        for entry in session_entries:
            rel = entry[len(session_prefix) :]
            if rel not in ALLOWED_SESSION_FILES:
                res.errors.append(
                    f"{entry}: crates/cubby-core/src/session/ must contain only mod.rs, lifecycle.rs, protocol.rs"
                )

    # 3. Migration registration & immutability
    mig_dir = "crates/cubby-core/src/vault/migrations/"
    mig_rs = "crates/cubby-core/src/vault/migrations.rs"
    mig_touched = (
        audit_head
        or any(p.startswith(mig_dir) or p == mig_rs for _, p in rust_touched)
        or any(p.startswith(mig_dir) or p == mig_rs for p in rust_deleted)
    )
    if mig_touched:
        if mode == "changed" and os.path.isdir(mig_dir):
            sql_files = sorted(name for name in os.listdir(mig_dir) if name.endswith(".sql"))
        else:
            ls_mig = run_git(["ls-files", "-z", "--", mig_dir], check=False)
            sql_files = sorted(
                os.path.basename(e.decode("utf-8", errors="replace"))
                for e in ls_mig.stdout.split(b"\x00")
                if e and e.decode("utf-8", errors="replace").endswith(".sql")
            )
        mig_rs_data = _get_blob(mig_rs, mode=mode, cache=blob_cache)
        if mig_rs_data is None:
            res.errors.append(f"{mig_rs}: missing migration registry file")
        else:
            included = sorted(
                re.findall(r'include_str!\(\s*"migrations/([^"]+\.sql)"\s*\)', decode_text(mig_rs_data))
            )
            missing_in_rs = sorted(set(sql_files) - set(included))
            missing_on_disk = sorted(set(included) - set(sql_files))
            if missing_in_rs:
                res.errors.append(
                    f"{mig_rs}: unregistered migration SQL file(s): {', '.join(missing_in_rs)}"
                )
            if missing_on_disk:
                res.errors.append(
                    f"{mig_rs}: registered migration SQL missing from index: {', '.join(missing_on_disk)}"
                )

        if not audit_head:
            # Block editing or deleting already-committed migration SQL files
            for status, path in rust_touched:
                if path.startswith(mig_dir) and path.endswith(".sql") and status == "M":
                    if run_git(["cat-file", "-e", f"HEAD:{path}"], check=False).returncode == 0:
                        res.errors.append(
                            f"{path}: existing Vault migration modified (migrations are append-only; "
                            f"add a new numbered migration or pass CUBBY_SKIP_HOOKS=1 if amending unreleased work)"
                        )
            for path in rust_deleted:
                if path.startswith(mig_dir) and path.endswith(".sql"):
                    if run_git(["cat-file", "-e", f"HEAD:{path}"], check=False).returncode == 0:
                        res.errors.append(
                            f"{path}: existing Vault migration deleted (migrations are append-only)"
                        )

    # 4. Non-blocking reminders (staged mode only)
    if not audit_head:
        staged_set = {p for _, p in active}
        if "crates/cubby-core/src/session/protocol.rs" in staged_set and "src/lib/bindings.ts" not in staged_set:
            res.warnings.append(
                "protocol.rs changed without src/lib/bindings.ts — if IPC types changed, regenerate bindings via: "
                "cargo test --manifest-path src-tauri/Cargo.toml --lib regenerate_typescript_bindings -- --ignored"
            )
        if any(p.startswith("crates/cubby-ffi/") for p in staged_set):
            res.warnings.append(
                "crates/cubby-ffi/ changed — remember to refresh iOS XCFramework: scripts/verify-ios.sh --rebuild-xcframework"
            )

    res.elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return res


def check_ios(
    active: list[tuple[str, str]],
    *,
    mode: str,
    blob_cache: dict[str, bytes | None],
) -> CheckResult | None:
    audit_head = mode == "audit_head"
    ios_files = [p for _s, p in active if p.startswith("ios/")]
    if not ios_files:
        return None

    t0 = time.perf_counter()
    res = CheckResult(f"iOS Swift standards ({len(ios_files)} file{'s' if len(ios_files) != 1 else ''})")

    for path in ios_files:
        data = _get_blob(path, mode=mode, cache=blob_cache)
        if data is None or is_binary_bytes(data):
            continue
        raw = decode_text(data)

        if path.endswith(".swift"):
            stripped = strip_swift_comments(raw)

            if path.startswith(("ios/Sources/", "ios/Apps/")):
                for m in SWIFT_OBSERVABLE_LEGACY_RE.finditer(stripped):
                    ln = line_number_at(stripped, m.start())
                    res.errors.append(f"{path}:{ln}: use @Observable instead of {m.group(0)}")
                for m in SWIFT_UNCHECKED_SENDABLE_RE.finditer(stripped):
                    ln = line_number_at(stripped, m.start())
                    res.errors.append(f"{path}:{ln}: avoid ad-hoc @unchecked Sendable")
                for m in SWIFT_PRINT_RE.finditer(stripped):
                    ln = line_number_at(stripped, m.start())
                    res.errors.append(f"{path}:{ln}: use os.Logger instead of print()")
                for m in SWIFT_ADAPTER_DOWNCAST_RE.finditer(stripped):
                    ln = line_number_at(stripped, m.start())
                    res.errors.append(f"{path}:{ln}: never downcast port protocol to concrete adapter ({m.group(0)})")

            if path.startswith("ios/Sources/"):
                for m in SWIFT_KEYCHAIN_GROUP_RE.finditer(stripped):
                    ln = line_number_at(stripped, m.start())
                    res.errors.append(f"{path}:{ln}: omit kSecAttrAccessGroup so secrets stay unshared with Share Extension")

            if path.startswith(SHARE_ALL_PREFIXES):
                for m in SWIFT_SHARE_BANNED_IMPORT_RE.finditer(stripped):
                    ln = line_number_at(stripped, m.start())
                    res.errors.append(f"{path}:{ln}: Share Extension/Staging must stay pure Swift ({m.group(0)})")

            if path.startswith(SHARE_EXT_ONLY_PREFIXES):
                for m in SWIFT_DATA_CONTENTS_RE.finditer(stripped):
                    ln = line_number_at(stripped, m.start())
                    res.errors.append(f"{path}:{ln}: avoid Data(contentsOf:) in Share Extension (120 MB memory cap)")

            if path.startswith("ios/Tests/"):
                for m in SWIFT_XCTEST_RE.finditer(stripped):
                    ln = line_number_at(stripped, m.start())
                    res.errors.append(f"{path}:{ln}: use Swift Testing (@Test/#expect) in ios/Tests/, not XCTest")

        elif path.endswith(".plist"):
            for m in PLIST_ATS_RE.finditer(raw):
                ln = line_number_at(raw, m.start())
                res.errors.append(f"{path}:{ln}: NSAllowsArbitraryLoads is forbidden in iOS plists")

        elif path == "ios/Cubby.xcodeproj/project.pbxproj":
            expected = {
                "SWIFT_VERSION": "6.0",
                "SWIFT_DEFAULT_ACTOR_ISOLATION": "MainActor",
                "SWIFT_APPROACHABLE_CONCURRENCY": "YES",
            }
            for key, want in expected.items():
                matches = re.findall(rf"\b{key}\s*=\s*([^;]+);", raw)
                if not matches:
                    res.errors.append(f"{path}: missing required Swift 6 setting {key} = {want}")
                else:
                    bad = [v.strip() for v in matches if v.strip() != want]
                    if bad:
                        res.errors.append(f"{path}: {key} must be {want} (found {', '.join(sorted(set(bad)))})")

    if not audit_head and any(p.startswith(IOS_UI_PREFIXES) for p in ios_files):
        res.warnings.append(
            "iOS UI files changed — remember to run CubbyAppUITests on an iOS Simulator (docs/agents/ios-ui-verification.md)"
        )

    res.elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return res


def _get_blob(path: str, *, mode: str, cache: dict[str, bytes | None]) -> bytes | None:
    if path not in cache:
        cache[path] = git_read_blob(path, mode=mode)
    return cache[path]


def main(argv: Iterable[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Cubby pre-commit checks")
    group = parser.add_mutually_exclusive_group()
    group.add_argument(
        "--audit-head",
        action="store_true",
        help="Audit all tracked files in HEAD to verify zero false positives",
    )
    group.add_argument(
        "--changed",
        action="store_true",
        help="Check all uncommitted working-tree, staged, and untracked changes against HEAD",
    )
    args = parser.parse_args(list(argv) if argv is not None else None)
    mode = "audit_head" if args.audit_head else ("changed" if args.changed else "staged")

    active, deleted = collect_files(mode)
    if not active and not deleted:
        return 0

    blob_cache: dict[str, bytes | None] = {}
    results: list[CheckResult] = []

    for maybe in (
        check_hygiene(active, mode=mode, blob_cache=blob_cache),
        check_desktop(active, mode=mode, blob_cache=blob_cache),
        check_tauri_version_parity(active, mode=mode, blob_cache=blob_cache),
        check_rust(active, deleted, mode=mode, blob_cache=blob_cache),
        check_ios(active, mode=mode, blob_cache=blob_cache),
    ):
        if maybe is not None:
            results.append(maybe)

    failed = False
    for r in results:
        status = "FAIL" if r.errors else "PASS"
        print(f"  [{status}] {r.name} ({r.elapsed_ms:.0f}ms)")
        for err in r.errors:
            print(f"         ERROR: {err}", file=sys.stderr)
            failed = True
        for warn in r.warnings:
            print(f"         NOTE:  {warn}")

    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
