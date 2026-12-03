#!/usr/bin/env python3
"""Packages the aoclang VS Code / Antigravity IDE syntax extension into a .vsix and installs it."""

import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent

CONTENT_TYPES = """<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension=".json" ContentType="application/json"/>
  <Default Extension=".md" ContentType="text/markdown"/>
  <Default Extension=".vsixmanifest" ContentType="text/xml"/>
</Types>
"""


def build_manifest(pkg: dict) -> str:
    return f"""<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011" xmlns:d="http://schemas.microsoft.com/developer/vsx-schema-design/2011">
  <Metadata>
    <Identity Language="en-US" Id="{pkg['name']}" Version="{pkg['version']}" Publisher="{pkg['publisher']}"/>
    <DisplayName>{pkg['displayName']}</DisplayName>
    <Description xml:space="preserve">{pkg['description']}</Description>
    <Categories>{",".join(pkg.get("categories", []))}</Categories>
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


def find_cli() -> str:
    if len(sys.argv) > 1:
        return sys.argv[1]
    candidates = [
        "/Applications/Antigravity IDE.app/Contents/Resources/app/bin/antigravity-ide",
        shutil.which("antigravity-ide"),
        shutil.which("code"),
    ]
    for path in candidates:
        if path and pathlib.Path(path).exists():
            return path
    raise SystemExit("CLI редактора не найден; передайте путь первым аргументом.")


def main() -> None:
    pkg = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))
    # Проверяем валидность JSON грамматики перед упаковкой.
    json.loads((ROOT / "syntaxes" / "aoclang.injection.json").read_text(encoding="utf-8"))

    cli = find_cli()
    with tempfile.TemporaryDirectory() as tmp:
        vsix = pathlib.Path(tmp) / f"{pkg['publisher']}.{pkg['name']}-{pkg['version']}.vsix"
        with zipfile.ZipFile(vsix, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            zf.writestr("[Content_Types].xml", CONTENT_TYPES)
            zf.writestr("extension.vsixmanifest", build_manifest(pkg))
            for rel in ("package.json", "README.md", "syntaxes/aoclang.injection.json"):
                zf.write(ROOT / rel, f"extension/{rel}")
        subprocess.run([cli, "--install-extension", str(vsix), "--force"], check=True)


if __name__ == "__main__":
    main()
