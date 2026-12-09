#!/usr/bin/env node
// Synchronizes and verifies the aoclang-wasm bundle between docs/public/wasm/
// and devtools/{public/wasm,src/adapters/wasm-pkg}, stamping a deterministic
// SHA-256 fingerprint of aoclang-core + aoclang-wasm Rust sources and verifying
// both binary provenance (embedded AOCLANG_WASM_SRC_SHA256 marker) and absence
// of leaked Unix/Windows checkout or home paths (Н-19, Н-23, К-14).

import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const devtoolsDir = path.resolve(scriptDir, '..');
const repoRoot = path.resolve(devtoolsDir, '..');
const docsWasmDir = path.join(repoRoot, 'docs', 'public', 'wasm');
const devtoolsPublicWasmDir = path.join(devtoolsDir, 'public', 'wasm');
const devtoolsPkgDir = path.join(devtoolsDir, 'src', 'adapters', 'wasm-pkg');

const STAMP_FILE = 'aoclang_wasm.src-sha256';
export const EMBEDDED_STAMP_PREFIX = 'AOCLANG_WASM_SRC_SHA256=';
const PUBLIC_FILES = ['aoclang_wasm_bg.wasm', 'aoclang_wasm.js', 'aoclang_wasm.d.ts'];
const PKG_FILES = ['aoclang_wasm.js', 'aoclang_wasm.d.ts'];

const SOURCE_INPUTS = [
  'aoclang-core/Cargo.toml',
  'aoclang-core/src',
  'aoclang-wasm/Cargo.toml',
  'aoclang-wasm/build.rs',
  'aoclang-wasm/build-web.sh',
  'aoclang-wasm/Cargo.lock',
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

function isValidWasmBytes(buf) {
  return (
    buf.length > 8 &&
    buf[0] === 0x00 &&
    buf[1] === 0x61 &&
    buf[2] === 0x73 &&
    buf[3] === 0x6d
  );
}

function isValidWasmBinary(filePath) {
  try {
    return isValidWasmBytes(fs.readFileSync(filePath));
  } catch {
    return false;
  }
}

export function findPathLeaks(bytes, root = repoRoot, homeDir = os.homedir()) {
  const buf = Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes);
  const literalChecks = [
    '/Users/',
    '/home/',
    '/root/',
    ':\\Users\\',
    ':/Users/',
    ':\\users\\',
    ':/users/',
    '\\aoc-lang\\',
    '\\.cargo\\registry\\src\\',
    '/.cargo/registry/src/',
    '\\.cargo\\git\\',
    '/.cargo/git/',
  ];

  const addDirForms = (dir, skipSet) => {
    if (!dir) return;
    const posix = dir.replace(/\\/g, '/').replace(/\/+$/, '');
    if (posix && !skipSet.has(posix)) {
      literalChecks.push(`${posix}/`);
    }
    const win = dir.replace(/\//g, '\\').replace(/\\+$/, '');
    if (win && win !== posix && !skipSet.has(win)) {
      literalChecks.push(`${win}\\`);
    }
  };
  addDirForms(root, new Set(['/', '/aoc-lang']));
  addDirForms(homeDir, new Set(['/', '/user']));

  const leaks = [];
  for (const needle of literalChecks) {
    if (buf.includes(needle)) {
      leaks.push(needle);
    }
  }

  const text = buf.toString('latin1');
  const winDrivePatterns = [
    /[A-Za-z]:[\\/](?:Users|Documents and Settings|a[\\/]|cargo|\.cargo|rustup|home|work|projects|src|repos)[\\/]/i,
    /[A-Za-z]:\\[^\x00-\x1f"<>|]{1,120}\\aoc-lang\\/i,
  ];
  for (const re of winDrivePatterns) {
    const m = text.match(re);
    if (m) {
      leaks.push(m[0]);
    }
  }
  return [...new Set(leaks)];
}

export function extractEmbeddedSourceSha256(bytes) {
  const buf = Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes);
  const prefix = Buffer.from(EMBEDDED_STAMP_PREFIX, 'ascii');
  const idx = buf.indexOf(prefix);
  if (idx < 0 || idx + prefix.length + 64 > buf.length) {
    return null;
  }
  const sha = buf.subarray(idx + prefix.length, idx + prefix.length + 64).toString('ascii');
  return /^[0-9a-f]{64}$/.test(sha) ? sha : null;
}

export function compareWasmExports(bytesA, bytesB) {
  const modA = new WebAssembly.Module(bytesA);
  const modB = new WebAssembly.Module(bytesB);
  const expA = new Set(WebAssembly.Module.exports(modA).map((e) => `${e.kind}:${e.name}`));
  const expB = new Set(WebAssembly.Module.exports(modB).map((e) => `${e.kind}:${e.name}`));
  const onlyInA = [...expA].filter((x) => !expB.has(x)).sort();
  const onlyInB = [...expB].filter((x) => !expA.has(x)).sort();
  return { ok: onlyInA.length === 0 && onlyInB.length === 0, onlyInA, onlyInB };
}

function readNormalizedText(filePath) {
  return fs.readFileSync(filePath, 'utf-8').replace(/\r\n/g, '\n');
}

function syncBundle() {
  for (const name of PUBLIC_FILES) {
    const src = path.join(docsWasmDir, name);
    if (!fs.existsSync(src)) {
      console.error(`[sync-wasm] Missing built artifact: ${path.relative(repoRoot, src)}`);
      console.error('Build it first with: make build-wasm');
      process.exit(1);
    }
  }
  const builtWasmPath = path.join(docsWasmDir, 'aoclang_wasm_bg.wasm');
  const wasmBytes = fs.readFileSync(builtWasmPath);
  if (!isValidWasmBytes(wasmBytes)) {
    console.error('[sync-wasm] Invalid WebAssembly binary in docs/public/wasm/aoclang_wasm_bg.wasm');
    process.exit(1);
  }

  const leaks = findPathLeaks(wasmBytes, repoRoot);
  if (leaks.length > 0) {
    console.error(
      `[sync-wasm] Refusing to sync docs/public/wasm/aoclang_wasm_bg.wasm: leaked path(s): ${leaks.join(', ')}`
    );
    console.error('Build with: make build-wasm');
    process.exit(1);
  }

  const sha = computeWasmSourceSha256(repoRoot);
  const embeddedSha = extractEmbeddedSourceSha256(wasmBytes);
  if (embeddedSha !== sha) {
    console.error(
      `[sync-wasm] Refusing to stamp stale or foreign docs/public/wasm/aoclang_wasm_bg.wasm: ` +
        `embedded source SHA-256 is ${embeddedSha ? embeddedSha.slice(0, 12) : 'missing'}, ` +
        `expected ${sha.slice(0, 12)}.`
    );
    console.error('Rebuild first with: make build-wasm');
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

  fs.writeFileSync(path.join(devtoolsPublicWasmDir, STAMP_FILE), `${sha}\n`, 'utf-8');
  fs.writeFileSync(path.join(docsWasmDir, STAMP_FILE), `${sha}\n`, 'utf-8');

  console.log(`[sync-wasm] Synced WASM bundle and stamped source SHA-256: ${sha.slice(0, 12)}`);
}

function verifyBundle() {
  const errors = [];
  const expectedSha = computeWasmSourceSha256(repoRoot);

  const stampPath = path.join(devtoolsPublicWasmDir, STAMP_FILE);
  if (!fs.existsSync(stampPath)) {
    errors.push(`Missing ${path.relative(repoRoot, stampPath)} (run make build-wasm).`);
  } else {
    const actualSha = fs.readFileSync(stampPath, 'utf-8').trim();
    if (actualSha !== expectedSha) {
      errors.push(
        `Stale devtools WASM bundle: ${STAMP_FILE} is ${actualSha.slice(0, 12)}, ` +
          `but current aoclang-core/aoclang-wasm sources hash to ${expectedSha.slice(0, 12)}.`
      );
    }
  }

  const devtoolsWasmPath = path.join(devtoolsPublicWasmDir, 'aoclang_wasm_bg.wasm');
  const docsWasmPath = path.join(docsWasmDir, 'aoclang_wasm_bg.wasm');
  let devtoolsWasmBytes = null;
  let docsWasmBytes = null;

  if (!isValidWasmBinary(devtoolsWasmPath)) {
    errors.push('devtools/public/wasm/aoclang_wasm_bg.wasm is missing or not a valid .wasm binary.');
  } else {
    devtoolsWasmBytes = fs.readFileSync(devtoolsWasmPath);
    const embedded = extractEmbeddedSourceSha256(devtoolsWasmBytes);
    if (embedded !== expectedSha) {
      errors.push(
        `devtools/public/wasm/aoclang_wasm_bg.wasm embedded source SHA-256 is ` +
          `${embedded ? embedded.slice(0, 12) : 'missing'}, expected ${expectedSha.slice(0, 12)}.`
      );
    }
  }

  for (const [label, filePath] of [
    ['devtools/public/wasm/aoclang_wasm_bg.wasm', devtoolsWasmPath],
    ['docs/public/wasm/aoclang_wasm_bg.wasm', docsWasmPath],
  ]) {
    if (!fs.existsSync(filePath)) continue;
    const bytes = fs.readFileSync(filePath);
    if (filePath === docsWasmPath) {
      if (!isValidWasmBytes(bytes)) {
        errors.push(`${label} is not a valid .wasm binary.`);
      } else {
        docsWasmBytes = bytes;
        const embedded = extractEmbeddedSourceSha256(bytes);
        if (embedded !== expectedSha) {
          errors.push(
            `${label} embedded source SHA-256 is ` +
              `${embedded ? embedded.slice(0, 12) : 'missing'}, expected ${expectedSha.slice(0, 12)}.`
          );
        }
      }
    }
    const leaks = findPathLeaks(bytes, repoRoot);
    if (leaks.length > 0) {
      errors.push(`${label} contains leaked absolute/home path(s): ${leaks.join(', ')}.`);
    }
  }

  if (docsWasmBytes && devtoolsWasmBytes) {
    try {
      const cmp = compareWasmExports(docsWasmBytes, devtoolsWasmBytes);
      if (!cmp.ok) {
        errors.push(
          `WASM export surface mismatch between docs/public/wasm and devtools/public/wasm ` +
            `(only in docs: [${cmp.onlyInA.join(', ')}], only in devtools: [${cmp.onlyInB.join(', ')}]).`
        );
      }
    } catch (err) {
      errors.push(`Failed to inspect WebAssembly exports: ${err instanceof Error ? err.message : String(err)}`);
    }
    if (
      process.env.AOCLANG_WASM_STRICT_BYTES === '1' &&
      Buffer.compare(docsWasmBytes, devtoolsWasmBytes) !== 0
    ) {
      errors.push(
        'devtools/public/wasm/aoclang_wasm_bg.wasm differs byte-for-byte from docs/public/wasm/aoclang_wasm_bg.wasm (AOCLANG_WASM_STRICT_BYTES=1).'
      );
    }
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
    console.error('Rebuild and sync with: make build-wasm');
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
