// Run the same programs as the native CLI and host interpreter in actual wasm32.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const bundle = process.argv.includes('--built') ? '../../docs/public/wasm' : '../public/wasm';
const { initSync, run_project_json } = await import(`${bundle}/aoclang_wasm.js`);

const read = path => readFileSync(new URL(path, import.meta.url));
initSync({ module: read(`${bundle}/aoclang_wasm_bg.wasm`) });
const cases = JSON.parse(read('../../tests/parity.json'));
for (const { name, code, output, policy, line, profile } of cases) {
  const files = policy ? { 'aoclang.toml': `[codegen]\noverflow = "${policy}"\n` } : {};
  const run = JSON.parse(run_project_json('main.aoc', code, JSON.stringify(files), '', 500000, profile));
  const detail = `${name}: ${JSON.stringify(run.diagnostics)} ${run.runtime_error ?? ''}`;
  assert.equal(run.ok, line === null, detail);
  if (line === null) {
    assert.equal(run.part1?.output, output, detail);
  } else {
    assert.equal(run.runtime_error_line, line, detail);
    assert.ok(run.runtime_error.includes(output), detail);
  }
}
console.log(`wasm32: ${cases.length} parity checks passed (${bundle})`);
