#!/usr/bin/env python3
"""Compiles tree-sitter-aoclang into Helix runtime/grammars/aoclang.so and installs queries + languages.toml entry."""

from __future__ import annotations

import pathlib
import platform
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
GRAMMAR_DIR = ROOT / "tree-sitter-aoclang"
PARSER_C = GRAMMAR_DIR / "src" / "parser.c"
HIGHLIGHTS_SCM = GRAMMAR_DIR / "queries" / "highlights.scm"

HELIX_CONFIG_DIR = pathlib.Path.home() / ".config" / "helix"
HELIX_LANGUAGES_TOML = HELIX_CONFIG_DIR / "languages.toml"
HELIX_GRAMMARS_DIR = HELIX_CONFIG_DIR / "runtime" / "grammars"
HELIX_QUERIES_DIR = HELIX_CONFIG_DIR / "runtime" / "queries" / "aoclang"

LANGUAGE_BLOCK = """
[[language]]
name = "aoclang"
scope = "source.aoclang"
injection-regex = "^(aoc|aoclang)$"
file-types = ["aoc"]
roots = [".aocbuild", ".git"]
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


def ensure_languages_toml() -> bool:
    HELIX_CONFIG_DIR.mkdir(parents=True, exist_ok=True)
    existing = (
        HELIX_LANGUAGES_TOML.read_text(encoding="utf-8")
        if HELIX_LANGUAGES_TOML.is_file()
        else ""
    )
    if 'name = "aoclang"' in existing:
        return False
    sep = "\n" if existing and not existing.endswith("\n") else ""
    HELIX_LANGUAGES_TOML.write_text(existing + sep + LANGUAGE_BLOCK, encoding="utf-8")
    return True


def main() -> None:
    out_so = compile_grammar()
    dest_q = install_queries()
    added = ensure_languages_toml()
    print(f"Helix grammar compiled: {out_so}")
    print(f"Helix highlights installed: {dest_q}")
    if added:
        print(f"Added aoclang to {HELIX_LANGUAGES_TOML}")
    else:
        print(f"aoclang already configured in {HELIX_LANGUAGES_TOML}")


if __name__ == "__main__":
    main()
