#!/usr/bin/env python3
"""Packages the aoclang VS Code / Antigravity IDE syntax extension into a .vsix and installs it."""

from __future__ import annotations

import argparse
import glob
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from xml.sax.saxutils import escape as xml_escape
import zipfile

if sys.version_info < (3, 9):
    raise SystemExit("Требуется Python 3.9 или новее для запуска editors/vscode/install.py.")

ROOT = pathlib.Path(__file__).resolve().parent

EXTENSION_FILES = (
    "package.json",
    "README.md",
    "extension.js",
    "language-configuration.json",
    "syntaxes/aoclang.injection.json",
    "syntaxes/aoclang.markdown.injection.json",
    "syntaxes/aoclang.tmLanguage.json",
)

CONTENT_TYPES = """<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension=".js" ContentType="application/javascript"/>
  <Default Extension=".json" ContentType="application/json"/>
  <Default Extension=".md" ContentType="text/markdown"/>
  <Default Extension=".vsixmanifest" ContentType="text/xml"/>
</Types>
"""


def xml_attr(value: str) -> str:
    return xml_escape(str(value), {'"': "&quot;", "'": "&apos;"})


def build_manifest(pkg: dict) -> str:
    categories = ",".join(str(c) for c in pkg.get("categories", []))
    return f"""<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011" xmlns:d="http://schemas.microsoft.com/developer/vsx-schema-design/2011">
  <Metadata>
    <Identity Language="en-US" Id="{xml_attr(pkg['name'])}" Version="{xml_attr(pkg['version'])}" Publisher="{xml_attr(pkg['publisher'])}"/>
    <DisplayName>{xml_escape(str(pkg['displayName']))}</DisplayName>
    <Description xml:space="preserve">{xml_escape(str(pkg['description']))}</Description>
    <Categories>{xml_escape(categories)}</Categories>
  </Metadata>
  <Installation>
    <InstallationTarget Id="Microsoft.VisualStudio.Code"/>
  </Installation>
  <Dependencies/>
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/>
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true"/>
  </Assets>
</PackageManifest>
"""


def load_and_validate() -> tuple[dict, dict]:
    pkg = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))
    for key in ("name", "displayName", "description", "version", "publisher"):
        if not isinstance(pkg.get(key), str) or not pkg[key].strip():
            raise SystemExit(f"package.json: обязательное поле {key!r} отсутствует или пусто.")

    for grammar_name in (
        "aoclang.injection.json",
        "aoclang.markdown.injection.json",
        "aoclang.tmLanguage.json",
    ):
        grammar_path = ROOT / "syntaxes" / grammar_name
        grammar = json.loads(grammar_path.read_text(encoding="utf-8"))
        if not isinstance(grammar.get("scopeName"), str) or not grammar.get("repository"):
            raise SystemExit(
                f"syntaxes/{grammar_name}: некорректная структура TextMate-грамматики."
            )

    lang_cfg = json.loads((ROOT / "language-configuration.json").read_text(encoding="utf-8"))
    if not isinstance(lang_cfg.get("comments"), dict):
        raise SystemExit("language-configuration.json: некорректная конфигурация языка.")

    ext_js = ROOT / "extension.js"
    if not ext_js.is_file() or not ext_js.read_text(encoding="utf-8").strip():
        raise SystemExit("extension.js отсутствует или пуст.")

    return pkg, grammar


def build_and_verify_vsix(pkg: dict, vsix_path: pathlib.Path) -> None:
    manifest_xml = build_manifest(pkg)
    ET.fromstring(CONTENT_TYPES)
    ET.fromstring(manifest_xml)

    with zipfile.ZipFile(vsix_path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("[Content_Types].xml", CONTENT_TYPES)
        zf.writestr("extension.vsixmanifest", manifest_xml)
        for rel in EXTENSION_FILES:
            zf.write(ROOT / rel, f"extension/{rel}")

    with zipfile.ZipFile(vsix_path, "r") as zf:
        bad = zf.testzip()
        if bad is not None:
            raise SystemExit(f"Повреждённый файл внутри VSIX: {bad}")
        expected = {
            "[Content_Types].xml",
            "extension.vsixmanifest",
            *(f"extension/{rel}" for rel in EXTENSION_FILES),
        }
        actual = set(zf.namelist())
        missing = sorted(expected - actual)
        if missing:
            raise SystemExit(f"В VSIX не хватает файлов: {', '.join(missing)}")


def find_cli(explicit_cli: str | None = None) -> str | None:
    if explicit_cli:
        resolved = shutil.which(explicit_cli) or explicit_cli
        if pathlib.Path(resolved).exists():
            return resolved
        raise SystemExit(f"Указанный CLI редактора не найден: {explicit_cli}")

    home = pathlib.Path.home()
    remote_patterns = [
        str(home / ".vscode-server" / "bin" / "*" / "bin" / "remote-cli" / "code"),
        str(home / ".vscode-server" / "cli" / "servers" / "*" / "server" / "bin" / "remote-cli" / "code"),
        str(home / ".vscode-server-insiders" / "bin" / "*" / "bin" / "remote-cli" / "code-insiders"),
    ]
    remote_clis: list[str] = []
    for pattern in remote_patterns:
        remote_clis.extend(sorted(glob.glob(pattern)))

    candidates = [
        "/Applications/Antigravity IDE.app/Contents/Resources/app/bin/antigravity-ide",
        shutil.which("antigravity-ide"),
        shutil.which("code"),
        shutil.which("code-insiders"),
        shutil.which("cursor"),
        shutil.which("codium"),
        *remote_clis,
    ]
    for path in candidates:
        if path and pathlib.Path(path).exists():
            return path
    return None


def install_into_remote_server_dir(pkg: dict, vsix_path: pathlib.Path) -> pathlib.Path:
    home = pathlib.Path.home()
    server_root = home / ".vscode-remote" if (home / ".vscode-remote").exists() else home / ".vscode-server"
    ext_dir = server_root / "extensions" / f"{pkg['publisher']}.{pkg['name']}-{pkg['version']}"
    if ext_dir.exists():
        shutil.rmtree(ext_dir)
    ext_dir.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(vsix_path, "r") as zf:
        for member in zf.namelist():
            if not member.startswith("extension/") or member.endswith("/"):
                continue
            rel = member[len("extension/"):]
            dest = ext_dir / rel
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(zf.read(member))
    return ext_dir


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Собирает и устанавливает расширение подсветки синтаксиса aoclang (.vsix)."
    )
    parser.add_argument(
        "cli",
        nargs="?",
        help="Необязательный путь или имя CLI редактора (antigravity-ide, code, cursor, codium, code-insiders).",
    )
    parser.add_argument(
        "--verify-only",
        action="store_true",
        help="Только проверить JSON, XML-манифест и упаковку .vsix без установки в IDE (для CI).",
    )
    parser.add_argument(
        "--allow-headless",
        action="store_true",
        help="Если CLI редактора недоступен (например, в Dev Container), распаковать расширение напрямую в ~/.vscode-server/extensions/.",
    )
    return parser.parse_args(argv)


def main() -> None:
    args = parse_args(sys.argv[1:])
    pkg, _ = load_and_validate()

    with tempfile.TemporaryDirectory() as tmp:
        vsix = pathlib.Path(tmp) / f"{pkg['publisher']}.{pkg['name']}-{pkg['version']}.vsix"
        build_and_verify_vsix(pkg, vsix)

        if args.verify_only:
            print(f"VSIX verified OK: {vsix.name}")
            return

        cli = find_cli(args.cli)
        if cli is not None:
            subprocess.run([cli, "--install-extension", str(vsix), "--force"], check=True)
            return

        if args.allow_headless:
            dest = install_into_remote_server_dir(pkg, vsix)
            print(f"Headless install unpacked to {dest}")
            return

        raise SystemExit(
            "CLI редактора не найден (проверены antigravity-ide, code, code-insiders, cursor, codium, remote-cli); "
            "передайте путь первым аргументом или используйте --allow-headless / --verify-only."
        )


if __name__ == "__main__":
    main()
