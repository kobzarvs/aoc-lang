#!/usr/bin/env python3
"""Compiles tree-sitter-aoclang into Helix runtime/grammars/aoclang.so and installs queries + languages.toml entry."""

from __future__ import annotations

import pathlib
import platform
import re
import shutil
import subprocess
import sys
import tempfile

try:
    import tomllib
except ImportError:
    try:
        import tomli as tomllib
    except ImportError:
        tomllib = None  # type: ignore[assignment]

ROOT = pathlib.Path(__file__).resolve().parent.parent
GRAMMAR_DIR = ROOT / "tree-sitter-aoclang"
PARSER_C = GRAMMAR_DIR / "src" / "parser.c"
HIGHLIGHTS_SCM = GRAMMAR_DIR / "queries" / "highlights.scm"

HELIX_CONFIG_DIR = pathlib.Path.home() / ".config" / "helix"
HELIX_LANGUAGES_TOML = HELIX_CONFIG_DIR / "languages.toml"
HELIX_GRAMMARS_DIR = HELIX_CONFIG_DIR / "runtime" / "grammars"
HELIX_QUERIES_DIR = HELIX_CONFIG_DIR / "runtime" / "queries" / "aoclang"

LSP_SERVER_BLOCK = """[language-server.aoclang-lsp]
command = "aoclang-lsp"
"""

LANGUAGE_BLOCK = """
[language-server.aoclang-lsp]
command = "aoclang-lsp"

[[language]]
name = "aoclang"
scope = "source.aoclang"
injection-regex = "^(aoc|aoclang)$"
file-types = ["aoc"]
roots = ["aoclang.toml", ".aocbuild", ".git"]
language-servers = ["aoclang-lsp"]
comment-token = "//"
indent = { tab-width = 4, unit = "    " }
"""


def compile_grammar() -> pathlib.Path:
    if not PARSER_C.is_file():
        raise SystemExit(f"Не найден {PARSER_C}. Сначала сгенерируйте парсер (tree-sitter generate).")

    cc = shutil.which("cc") or shutil.which("clang") or shutil.which("gcc")
    if not cc:
        raise SystemExit("Не найден компилятор C (cc / clang / gcc).")

    HELIX_GRAMMARS_DIR.mkdir(parents=True, exist_ok=True)
    ext = ".dll" if platform.system() == "Windows" else ".so"
    out_so = HELIX_GRAMMARS_DIR / f"aoclang{ext}"

    cmd = [
        cc,
        "-shared",
        "-fPIC",
        "-O2",
        "-std=c11",
        f"-I{GRAMMAR_DIR / 'src'}",
        str(PARSER_C),
        "-o",
        str(out_so),
    ]
    if platform.system() == "Darwin":
        cmd.insert(1, "-Wl,-undefined,dynamic_lookup")

    subprocess.run(cmd, check=True)
    return out_so


def install_queries() -> pathlib.Path:
    if not HIGHLIGHTS_SCM.is_file():
        raise SystemExit(f"Не найден {HIGHLIGHTS_SCM}.")
    HELIX_QUERIES_DIR.mkdir(parents=True, exist_ok=True)
    dest = HELIX_QUERIES_DIR / "highlights.scm"
    shutil.copyfile(HIGHLIGHTS_SCM, dest)
    return dest


def _has_lsp_server_section(text: str) -> bool:
    return "aoclang-lsp" in tomllib.loads(text).get("language-server", {})


def _key(key: str) -> str:
    return rf"""(?:{key}|'{key}'|"{key}")"""


def _find_toml_array_end(section: list[str], start_idx: int) -> int | None:
    """Return the last line index of a TOML array value starting on `section[start_idx]`.

    Returns `start_idx` for non-array single-line values, or `None` if an array
    or string is malformed / unclosed so callers never insert mid-expression.
    """
    depth = 0
    seen_open = False
    string_mode: str | None = None

    for line_idx in range(start_idx, len(section)):
        text = section[line_idx]
        pos = text.index("=") + 1 if line_idx == start_idx else 0
        length = len(text)
        while pos < length:
            if string_mode is not None:
                if string_mode == '"""':
                    if text[pos] == "\\":
                        pos += 2
                        continue
                    if text.startswith('"""', pos):
                        string_mode = None
                        pos += 3
                        continue
                    pos += 1
                    continue
                if string_mode == "'''":
                    if text.startswith("'''", pos):
                        string_mode = None
                        pos += 3
                        continue
                    pos += 1
                    continue
                if string_mode == '"':
                    if text[pos] == "\\":
                        pos += 2
                        continue
                    if text[pos] == '"':
                        string_mode = None
                    pos += 1
                    continue
                if text[pos] == "'":
                    string_mode = None
                pos += 1
                continue

            ch = text[pos]
            if ch == "#":
                break
            if text.startswith('"""', pos):
                string_mode = '"""'
                pos += 3
                continue
            if text.startswith("'''", pos):
                string_mode = "'''"
                pos += 3
                continue
            if ch in ('"', "'"):
                string_mode = ch
                pos += 1
                continue
            if ch == "[":
                depth += 1
                seen_open = True
                pos += 1
                continue
            if ch == "]":
                depth -= 1
                pos += 1
                if depth < 0:
                    return None
                if seen_open and depth == 0:
                    return line_idx
                continue
            pos += 1

        if string_mode in ('"', "'"):
            return None
        if line_idx == start_idx and not seen_open:
            return start_idx if string_mode is None else None

    return None


def ensure_languages_toml() -> str:
    HELIX_CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    existing = (
        HELIX_LANGUAGES_TOML.read_text(encoding="utf-8")
        if HELIX_LANGUAGES_TOML.is_file()
        else ""
    )

    if tomllib is None:
        raise RuntimeError("Для проверки languages.toml нужен Python 3.11+ или tomli")
    tomllib.loads(existing)
    lines = existing.splitlines(keepends=True)
    lang_start: int | None = None
    lang_end: int | None = None

    i = 0
    while i < len(lines):
        if re.match(rf"^\s*\[\[\s*{_key('language')}\s*\]\]\s*(?:#.*)?$", lines[i]):
            j = i + 1
            while j < len(lines) and not re.match(r"^\s*\[", lines[j]):
                j += 1
            if any(
                re.match(rf"""^\s*{_key('name')}\s*=\s*["']aoclang["']\s*(?:#.*)?$""", line)
                for line in lines[i + 1 : j]
            ):
                lang_start, lang_end = i, j
                break
            i = j
        else:
            i += 1

    if lang_start is None or lang_end is None:
        sep = "\n" if existing and not existing.endswith("\n") else ""
        block = LANGUAGE_BLOCK
        if _has_lsp_server_section(existing):
            block = block.replace(LSP_SERVER_BLOCK + "\n", "", 1)
        updated = existing + sep + block
        status = "added"
    else:
        section = list(lines[lang_start:lang_end])
        changed = False

        for idx, line in enumerate(section):
            if re.match(rf"^\s*{_key('roots')}\s*=",line):
                end = _find_toml_array_end(section, idx)
                if end is not None and tomllib.loads("".join(section[idx:end+1])).get("roots") == [".aocbuild", ".git"]:
                    section[idx] = line.replace("[", '["aoclang.toml", ', 1)
                    changed = True

        has_ls = any(re.match(rf"^\s*{_key('language-servers')}\s*=", line) for line in section)
        if not has_ls:
            insert_at = len(section)
            while insert_at > 1 and not section[insert_at - 1].strip():
                insert_at -= 1
            for idx, line in enumerate(section):
                if re.match(rf"^\s*{_key('roots')}\s*=", line):
                    end_idx = _find_toml_array_end(section, idx)
                    if end_idx is not None:
                        insert_at = end_idx + 1
                    break
            if insert_at > 0 and not section[insert_at - 1].endswith("\n"):
                section[insert_at - 1] += "\n"
            section.insert(insert_at, 'language-servers = ["aoclang-lsp"]\n')
            changed = True

        prefix = list(lines[:lang_start])
        suffix = list(lines[lang_end:])
        if not _has_lsp_server_section(existing):
            if prefix and prefix[-1].strip():
                prefix.append("\n")
            prefix.append(LSP_SERVER_BLOCK + "\n")
            changed = True

        if not changed:
            return "unchanged"
        updated = "".join(prefix + section + suffix)
        status = "updated"

    tomllib.loads(updated)
    target_path = HELIX_LANGUAGES_TOML.resolve()
    target_path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=target_path.parent, delete=False) as tmp:
        tmp.write(updated)
    pending = pathlib.Path(tmp.name)
    try:
        if target_path.exists():
            shutil.copymode(target_path, pending)
        pending.replace(target_path)
    finally:
        pending.unlink(missing_ok=True)
    return status


def main() -> None:
    out_so = compile_grammar()
    dest_q = install_queries()
    status = ensure_languages_toml()
    print(f"Helix grammar compiled: {out_so}")
    print(f"Helix highlights installed: {dest_q}")
    if status == "added":
        print(f"Added aoclang + aoclang-lsp to {HELIX_LANGUAGES_TOML}")
    elif status == "updated":
        print(f"Updated aoclang entry with aoclang-lsp in {HELIX_LANGUAGES_TOML}")
    else:
        print(f"aoclang + aoclang-lsp already configured in {HELIX_LANGUAGES_TOML}")
    if shutil.which("aoclang-lsp") is None:
        print(
            "Warning: aoclang-lsp not found in PATH; install it with `make install-bins`.",
            file=sys.stderr,
        )


if __name__ == "__main__":
    main()
