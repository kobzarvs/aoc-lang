#!/usr/bin/env node
// Ensures docs/public/wasm/ contains the aoclang-wasm bundle before `astro dev` / `astro build`.
// On a clean clone / git archive (where docs/public/wasm/ is untracked), copies the committed
// bundle from ../devtools/public/wasm/ so Playground and TryInPlayground work with zero 404s.
// Also checks the source SHA-256 fingerprint against aoclang-core/aoclang-wasm sources so
// stale local bundles are refreshed from devtools/ or flagged with a clear rebuild hint (Н-23).

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REQUIRED_FILES = [
  'aoclang_wasm.js',
  'aoclang_wasm.d.ts',
  'aoclang_wasm_bg.wasm',
];
const STAMP_FILE = 'aoclang_wasm.src-sha256';
const SOURCE_INPUTS = [
  'aoclang-core/Cargo.toml',
  'aoclang-core/src',
  'aoclang-wasm/Cargo.toml',
  'aoclang-wasm/build.rs',
  'aoclang-wasm/src',
];

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const docsDir = path.resolve(scriptDir, '..');
const repoRoot = path.resolve(docsDir, '..');
const targetDir = path.join(docsDir, 'public', 'wasm');
const fallbackDir = path.join(repoRoot, 'devtools', 'public', 'wasm');
const forceSync = process.argv.includes('--sync');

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

function computeSourceSha256() {
  const files = [];
  for (const rel of SOURCE_INPUTS) {
    const abs = path.join(repoRoot, rel);
    if (fs.existsSync(abs)) {
      collectFiles(abs, files);
    }
  }
  if (files.length === 0) return null;
  const relFiles = files
    .map((abs) => path.relative(repoRoot, abs).split(path.sep).join('/'))
    .sort();
  const hash = crypto.createHash('sha256');
  for (const rel of relFiles) {
    const content = fs.readFileSync(path.join(repoRoot, rel), 'utf-8').replace(/\r\n/g, '\n');
    hash.update(`FILE:${rel}\n`);
    hash.update(content, 'utf-8');
    hash.update('\0');
  }
  return hash.digest('hex');
}

function readStamp(dir) {
  try {
    return fs.readFileSync(path.join(dir, STAMP_FILE), 'utf-8').trim() || null;
  } catch {
    return null;
  }
}

function hasValidBundle(dir) {
  return REQUIRED_FILES.every((name) => {
    const filePath = path.join(dir, name);
    try {
      const stat = fs.statSync(filePath);
      return stat.isFile() && stat.size > 0;
    } catch {
      return false;
    }
  });
}

function copyFallback(reason) {
  fs.mkdirSync(targetDir, { recursive: true });
  for (const name of REQUIRED_FILES) {
    fs.copyFileSync(path.join(fallbackDir, name), path.join(targetDir, name));
  }
  const fallbackStamp = readStamp(fallbackDir);
  if (fallbackStamp) {
    fs.writeFileSync(path.join(targetDir, STAMP_FILE), `${fallbackStamp}\n`, 'utf-8');
  }
  // Match wasm-pack's generated .gitignore so synced WASM artifacts stay untracked in docs/public/wasm/.
  fs.writeFileSync(path.join(targetDir, '.gitignore'), '*\n', 'utf-8');
  console.log(`[ensure-wasm] ${reason}`);
}

const currentSrcSha = computeSourceSha256();
const targetValid = hasValidBundle(targetDir);
const fallbackValid = hasValidBundle(fallbackDir);

if (!forceSync && targetValid) {
  const targetStamp = readStamp(targetDir);
  const fallbackStamp = readStamp(fallbackDir);
  if (currentSrcSha && targetStamp === currentSrcSha) {
    process.exit(0);
  }
  if (currentSrcSha && fallbackValid && fallbackStamp === currentSrcSha) {
    copyFallback(
      `Refreshed stale docs/public/wasm/ from devtools/public/wasm/ (SHA ${currentSrcSha.slice(0, 12)}).`
    );
    process.exit(0);
  }
  if (currentSrcSha && targetStamp !== currentSrcSha) {
    const label = targetStamp ? targetStamp.slice(0, 12) : 'missing-stamp';
    console.warn(
      `[ensure-wasm] WARNING: docs/public/wasm/ (${label}) may be stale compared to ` +
        `aoclang-core/aoclang-wasm sources (${currentSrcSha.slice(0, 12)}).\n` +
        '  Rebuild & sync with: (cd aoclang-wasm && wasm-pack build --target web --release --out-dir ../docs/public/wasm --out-name aoclang_wasm) && npm --prefix devtools run sync:wasm'
    );
  }
  process.exit(0);
}

if (!fallbackValid) {
  console.error(
    [
      'ERROR: aoclang-wasm bundle is missing in docs/public/wasm/ and no fallback was found in devtools/public/wasm/.',
      'Build it first with:',
      '  npm --prefix docs run build:wasm',
      'or:',
      '  cd aoclang-wasm && wasm-pack build --target web --release --out-dir ../docs/public/wasm --out-name aoclang_wasm',
    ].join('\n')
  );
  process.exit(1);
}

copyFallback(`${forceSync ? 'Synced' : 'Populated'} docs/public/wasm/ from devtools/public/wasm/.`);
const syncedStamp = readStamp(targetDir);
if (currentSrcSha && syncedStamp !== currentSrcSha) {
  console.warn(
    `[ensure-wasm] WARNING: fallback bundle in devtools/public/wasm/ (${(syncedStamp || 'missing-stamp').slice(0, 12)}) ` +
      `does not match current Rust sources (${currentSrcSha.slice(0, 12)}). Rebuild WASM and run sync:wasm.`
  );
}
