#!/usr/bin/env node
// Ensures docs/public/wasm/ contains the aoclang-wasm bundle before `astro dev` / `astro build`.
// On a clean clone / git archive (where docs/public/wasm/ is untracked), copies the committed
// bundle from ../devtools/public/wasm/ so Playground and TryInPlayground work with zero 404s.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REQUIRED_FILES = [
  'aoclang_wasm.js',
  'aoclang_wasm.d.ts',
  'aoclang_wasm_bg.wasm',
];

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const docsDir = path.resolve(scriptDir, '..');
const targetDir = path.join(docsDir, 'public', 'wasm');
const fallbackDir = path.resolve(docsDir, '..', 'devtools', 'public', 'wasm');
const forceSync = process.argv.includes('--sync');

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

if (!forceSync && hasValidBundle(targetDir)) {
  process.exit(0);
}

if (!hasValidBundle(fallbackDir)) {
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

fs.mkdirSync(targetDir, { recursive: true });
for (const name of REQUIRED_FILES) {
  fs.copyFileSync(path.join(fallbackDir, name), path.join(targetDir, name));
}
// Match wasm-pack's generated .gitignore so synced WASM artifacts stay untracked in docs/public/wasm/.
fs.writeFileSync(path.join(targetDir, '.gitignore'), '*\n', 'utf-8');

console.log(
  `[ensure-wasm] ${forceSync ? 'Synced' : 'Populated'} docs/public/wasm/ from devtools/public/wasm/.`
);
