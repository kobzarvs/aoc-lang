#!/usr/bin/env node
// Synchronizes and verifies the aoclang-wasm bundle between docs/public/wasm/
// and devtools/{public/wasm,src/adapters/wasm-pkg}, stamping a deterministic
// SHA-256 fingerprint of aoclang-core + aoclang-wasm Rust sources so CI and
// local dev builds catch any stale WASM artifacts immediately (Н-19, Н-23).

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const devtoolsDir = path.resolve(scriptDir, '..');
const repoRoot = path.resolve(devtoolsDir, '..');
const docsWasmDir = path.join(repoRoot, 'docs', 'public', 'wasm');
const devtoolsPublicWasmDir = path.join(devtoolsDir, 'public', 'wasm');
const devtoolsPkgDir = path.join(devtoolsDir, 'src', 'adapters', 'wasm-pkg');

const STAMP_FILE = 'aoclang_wasm.src-sha256';
const PUBLIC_FILES = ['aoclang_wasm_bg.wasm', 'aoclang_wasm.js', 'aoclang_wasm.d.ts'];
const PKG_FILES = ['aoclang_wasm.js', 'aoclang_wasm.d.ts'];

const SOURCE_INPUTS = [
  'aoclang-core/Cargo.toml',
  'aoclang-core/src',
  'aoclang-wasm/Cargo.toml',
  'aoclang-wasm/build.rs',
  'aoclang-wasm/src',
];

function collectFiles(absPath, out) {
  const stat = fs.statSync(absPath);
  if (stat.isFile()) {
    out.push(absPath);
    return;
  }
  if (!stat.isDirectory()) return;
  const entries = fs.readdirSync(absPath, { withFileTypes: true });
  entries.sort((a, b) => a.name.localeCompare(b.name));
  for (const entry of entries) {
    collectFiles(path.join(absPath, entry.name), out);
  }
}

export function computeWasmSourceSha256(root = repoRoot) {
  const files = [];
  for (const rel of SOURCE_INPUTS) {
    const abs = path.join(root, rel);
    if (fs.existsSync(abs)) {
      collectFiles(abs, files);
    }
  }
  const relFiles = files
    .map((abs) => path.relative(root, abs).split(path.sep).join('/'))
    .sort();
  const hash = crypto.createHash('sha256');
  for (const rel of relFiles) {
    const content = fs.readFileSync(path.join(root, rel), 'utf-8').replace(/\r\n/g, '\n');
    hash.update(`FILE:${rel}\n`);
    hash.update(content, 'utf-8');
    hash.update('\0');
  }
  return hash.digest('hex');
}

function isValidWasmBinary(filePath) {
  try {
    const buf = fs.readFileSync(filePath);
    return (
      buf.length > 8 &&
      buf[0] === 0x00 &&
      buf[1] === 0x61 &&
      buf[2] === 0x73 &&
      buf[3] === 0x6d
    );
  } catch {
    return false;
  }
}

function readNormalizedText(filePath) {
  return fs.readFileSync(filePath, 'utf-8').replace(/\r\n/g, '\n');
}

function syncBundle() {
  for (const name of PUBLIC_FILES) {
    const src = path.join(docsWasmDir, name);
    if (!fs.existsSync(src)) {
      console.error(`[sync-wasm] Missing built artifact: ${path.relative(repoRoot, src)}`);
      console.error(
        'Build it first with: (cd aoclang-wasm && wasm-pack build --target web --release --out-dir ../docs/public/wasm --out-name aoclang_wasm)'
      );
      process.exit(1);
    }
  }
  if (!isValidWasmBinary(path.join(docsWasmDir, 'aoclang_wasm_bg.wasm'))) {
    console.error('[sync-wasm] Invalid WebAssembly binary in docs/public/wasm/aoclang_wasm_bg.wasm');
    process.exit(1);
  }

  fs.mkdirSync(devtoolsPublicWasmDir, { recursive: true });
  fs.mkdirSync(devtoolsPkgDir, { recursive: true });

  for (const name of PUBLIC_FILES) {
    fs.copyFileSync(path.join(docsWasmDir, name), path.join(devtoolsPublicWasmDir, name));
  }
  for (const name of PKG_FILES) {
    fs.copyFileSync(path.join(docsWasmDir, name), path.join(devtoolsPkgDir, name));
  }

  const sha = computeWasmSourceSha256(repoRoot);
  fs.writeFileSync(path.join(devtoolsPublicWasmDir, STAMP_FILE), `${sha}\n`, 'utf-8');
  fs.writeFileSync(path.join(docsWasmDir, STAMP_FILE), `${sha}\n`, 'utf-8');

  console.log(`[sync-wasm] Synced WASM bundle and stamped source SHA-256: ${sha.slice(0, 12)}`);
}

function verifyBundle() {
  const errors = [];
  const expectedSha = computeWasmSourceSha256(repoRoot);

  const stampPath = path.join(devtoolsPublicWasmDir, STAMP_FILE);
  if (!fs.existsSync(stampPath)) {
    errors.push(
      `Missing ${path.relative(repoRoot, stampPath)} (run wasm-pack build + npm --prefix devtools run sync:wasm).`
    );
  } else {
    const actualSha = fs.readFileSync(stampPath, 'utf-8').trim();
    if (actualSha !== expectedSha) {
      errors.push(
        `Stale devtools WASM bundle: ${STAMP_FILE} is ${actualSha.slice(0, 12)}, ` +
          `but current aoclang-core/aoclang-wasm sources hash to ${expectedSha.slice(0, 12)}.`
      );
    }
  }

  if (!isValidWasmBinary(path.join(devtoolsPublicWasmDir, 'aoclang_wasm_bg.wasm'))) {
    errors.push('devtools/public/wasm/aoclang_wasm_bg.wasm is missing or not a valid .wasm binary.');
  }

  // If docs/public/wasm was freshly built (e.g. in CI), verify JS/TS bindings match byte-for-byte.
  if (fs.existsSync(path.join(docsWasmDir, 'aoclang_wasm.js'))) {
    for (const [label, targetDir] of [
      ['devtools/public/wasm', devtoolsPublicWasmDir],
      ['devtools/src/adapters/wasm-pkg', devtoolsPkgDir],
    ]) {
      for (const name of PKG_FILES) {
        const builtPath = path.join(docsWasmDir, name);
        const committedPath = path.join(targetDir, name);
        if (!fs.existsSync(committedPath)) {
          errors.push(`Missing ${label}/${name}.`);
          continue;
        }
        if (readNormalizedText(builtPath) !== readNormalizedText(committedPath)) {
          errors.push(`${label}/${name} differs from freshly built docs/public/wasm/${name}.`);
        }
      }
    }
  }

  if (errors.length > 0) {
    console.error('[verify-wasm] FAILED:');
    for (const err of errors) {
      console.error(`  - ${err}`);
    }
    console.error(
      'Rebuild and sync with:\n' +
        '  (cd aoclang-wasm && wasm-pack build --target web --release --out-dir ../docs/public/wasm --out-name aoclang_wasm)\n' +
        '  npm --prefix devtools run sync:wasm'
    );
    process.exit(1);
  }

  console.log(`[verify-wasm] OK: WASM bundle and bindings match source SHA-256 ${expectedSha.slice(0, 12)}.`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv.includes('--check')) {
    verifyBundle();
  } else {
    syncBundle();
  }
}
