import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { editedPayload } from '../ui/src/revisions.ts';
import { normalizePayload } from '../ui/src/types.ts';
import {
  escapeHtml as pluginEscapeHtml,
  highlightAocLineRaw as pluginHighlightAocLineRaw,
  highlightRustCode as pluginHighlightRustCode,
} from '../ui/src/highlight.ts';
import {
  escapeHtml as docsEscapeHtml,
  highlightAocLineRaw as docsHighlightAocLineRaw,
  highlightRustCode as docsHighlightRustCode,
} from '../../../docs/src/data/highlight.ts';
import { buildShareUrl, parseShareUrl } from '../../../docs/src/lib/shareCodec.ts';
import { handleEditorKeydown, renderPartOutputs } from '../../../docs/src/lib/editorUi.ts';
import { createWasmRunner } from '../../../docs/src/lib/wasmRunner.ts';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '../../..');

// 1. Existing revision tests
const old = {
  code: 'old',
  input: '1',
  ok: true,
  ran: true,
  part1: { output: 'old value' },
  diagnostics: [{ message: 'old' }],
  generatedRust: 'old rust',
};
for (const [code, input] of [
  ['new', '1'],
  ['old', '2'],
]) {
  const current = editedPayload(old, code, input);
  assert.equal(current.code, code);
  assert.equal(current.input, input);
  assert.equal(current.ran, false);
  assert.equal(current.part1, null);
  assert.equal(current.diagnostics.length, 0);
  assert.equal(current.generatedRust, '');
}

// 2. #70: escapeHtml escapes quotes & main.ts avoids data-copy-value
for (const fn of [pluginEscapeHtml, docsEscapeHtml]) {
  assert.equal(fn(`a"b'c<>&`), 'a&quot;b&#39;c&lt;&gt;&amp;');
}
const pluginMainSrc = fs.readFileSync(path.join(repoRoot, 'editors/antigravity-plugin/ui/src/main.ts'), 'utf8');
assert.equal(pluginMainSrc.includes('data-copy-value'), false, 'main.ts must not serialize copy value into data-copy-value');
assert.ok(pluginMainSrc.includes('data-copy-id'), 'main.ts must use data-copy-id + Map');

// 3. #173: normalizePayload honors explicit null filePath/file_path
assert.equal(
  normalizePayload({ filePath: null, code: 'x' }, { filePath: '/old/sol.aoc' }).filePath,
  null
);
assert.equal(
  normalizePayload({ file_path: null, code: 'x' }, { filePath: '/old/sol.aoc' }).filePath,
  null
);
assert.equal(
  normalizePayload({ code: 'x' }, { filePath: '/kept/sol.aoc' }).filePath,
  '/kept/sol.aoc'
);
assert.ok(
  pluginMainSrc.includes("filePath: typeof a.file_path === 'string' ? a.file_path : null"),
  'ontoolinput must clear stale filePath when a.file_path is absent'
);

// 4. #223: mode === 'code' guards in runProgram & keydown
assert.ok(pluginMainSrc.includes("if (state.payload.mode === 'code') return;"));

// 5. #217: highlightRustCode handles '\'' and 5-6 digit \u{...} without spanning newline
for (const hlRust of [pluginHighlightRustCode, docsHighlightRustCode]) {
  const escQuote = hlRust(`let c = '\\''; let x = 1;`);
  assert.ok(escQuote.includes(`<span class="tok-str">&#39;\\&#39;&#39;</span>`), `broken '\\'' highlight: ${escQuote}`);
  const emojiChar = hlRust(`let c = '\\u{1F600}';`);
  assert.ok(emojiChar.includes(`<span class="tok-str">&#39;\\u{1F600}&#39;</span>`), `broken \\u{1F600} highlight: ${emojiChar}`);
  const maxUnicode = hlRust(`let c = '\\u{10FFFF}';`);
  assert.ok(maxUnicode.includes(`<span class="tok-str">&#39;\\u{10FFFF}&#39;</span>`), `broken \\u{10FFFF} highlight: ${maxUnicode}`);
  const crossLine = hlRust(`let a = '\\\n';`);
  assert.ok(!crossLine.includes(`<span class="tok-str">&#39;\\\n&#39;</span>`), 'char literal must not span newline');
}

// 6. #220: highlightAocLineRaw handles case-insensitive & spaced # directives
for (const hlAoc of [pluginHighlightAocLineRaw, docsHighlightAocLineRaw]) {
  assert.equal(hlAoc('#DEFINE N 5'), '<span class="tok-sec">#DEFINE</span> <span class="tok-type">N</span> <span class="tok-num">5</span>');
  assert.equal(hlAoc('  # ifdef FOO'), '  <span class="tok-sec"># ifdef</span> <span class="tok-type">FOO</span>');
}

// 7. #221: shareCodec decodes empty code & empty files
{
  const shareUrl = buildShareUrl(
    'https://example.com/playground/',
    {
      code: '',
      input: '1\n2\n3',
      profile: 'core',
      files: { './helper.aoc': 'pub fn f(): pass' },
    },
    'https://example.com'
  );
  const parsed = parseShareUrl(new URL(shareUrl));
  assert.ok(parsed && parsed.kind === 'hash', 'empty code share URL must parse');
  assert.equal(parsed.code, '');
  assert.equal(parsed.input, '1\n2\n3');
  assert.equal(parsed.profile, 'core');
  assert.equal(parsed.files['./helper.aoc'], 'pub fn f(): pass');
}

// 8. #218: Shift+Tab at position 0 on empty first line does not unindent line 2
{
  const ta = {
    value: '\n    abc',
    selectionStart: 0,
    selectionEnd: 0,
  };
  let mutated = false;
  handleEditorKeydown(
    {
      key: 'Tab',
      shiftKey: true,
      ctrlKey: false,
      metaKey: false,
      altKey: false,
      preventDefault: () => {},
    },
    ta,
    { onRun: () => {}, onCodeMutated: () => { mutated = true; } }
  );
  assert.equal(ta.value, '\n    abc');
  assert.equal(ta.selectionStart, 0);
  assert.equal(mutated, false);
}

// 9. #216: renderPartOutputs hides commonBox on Core runtime error when coreDirectOutput is null
{
  const makeEl = () => ({
    hidden: false,
    textContent: '',
    classList: {
      set: new Set(),
      add(c) { this.set.add(c); },
      remove(c) { this.set.delete(c); },
      toggle(c, force) { if (force) this.set.add(c); else this.set.delete(c); },
    },
    querySelector: () => null,
  });
  const commonLabel = makeEl();
  const commonBox = { ...makeEl(), querySelector: () => commonLabel };
  const els = {
    partsGrid: makeEl(),
    commonBox,
    commonOut: makeEl(),
    part1Box: makeEl(),
    part1Label: makeEl(),
    part1Out: makeEl(),
    part1Ms: makeEl(),
    part2Box: makeEl(),
    part2Label: makeEl(),
    part2Out: makeEl(),
    part2Ms: makeEl(),
    timingBadge: makeEl(),
  };
  renderPartOutputs(els, { setup_output: null, main_output: null, stdout: null, output: null, part1: null, part2: null }, 'core');
  assert.equal(commonBox.hidden, true);
  assert.equal(els.partsGrid.hidden, true);

  renderPartOutputs(els, { setup_output: null, main_output: 'hello\n', stdout: null, output: null, part1: null, part2: null }, 'core');
  assert.equal(commonBox.hidden, false);
  assert.equal(commonLabel.textContent, 'main() · stdout');
  assert.equal(els.commonOut.textContent, 'hello');
}

// 10. #219: createWasmRunner ignores late error/message events from terminated worker
{
  const workers = [];
  class MockWorker {
    constructor() {
      this.listeners = new Map();
      this.terminated = false;
      workers.push(this);
    }
    addEventListener(type, fn) {
      if (!this.listeners.has(type)) this.listeners.set(type, []);
      this.listeners.get(type).push(fn);
    }
    emit(type, ev) {
      for (const fn of this.listeners.get(type) ?? []) fn(ev);
    }
    postMessage() {}
    terminate() {
      this.terminated = true;
    }
  }
  const origWorker = globalThis.Worker;
  const origFetch = globalThis.fetch;
  const origCompile = WebAssembly.compile;
  const origCompileStreaming = WebAssembly.compileStreaming;
  try {
    globalThis.Worker = MockWorker;
    globalThis.fetch = async () => ({
      ok: true,
      clone() { return this; },
      arrayBuffer: async () => new ArrayBuffer(8),
    });
    WebAssembly.compileStreaming = undefined;
    WebAssembly.compile = async () => ({});

    const runner = createWasmRunner({
      wasmJsHref: 'https://example.com/wasm.js',
      wasmBgHref: 'https://example.com/wasm.wasm',
      wasmWorkerHref: 'https://example.com/worker.js',
    });

    const ac1 = new AbortController();
    const p1 = runner.call({ kind: 'check', name: 'a', source: 'part1:\n    pass' }, ac1.signal);
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(workers.length, 1);
    const w1 = workers[0];
    ac1.abort();
    await assert.rejects(p1, (e) => e.stage === 'cancelled');
    assert.equal(w1.terminated, true);

    let p2Settled = false;
    const p2 = runner.call({ kind: 'check', name: 'b', source: 'part1:\n    pass' }).then(
      (v) => { p2Settled = true; return v; },
      (e) => { p2Settled = true; throw e; }
    );
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(workers.length, 2);
    const w2 = workers[1];

    // Emit late error & late message from w1: must NOT affect w2 or p2!
    w1.emit('error', { preventDefault() {}, message: 'late error from w1' });
    w1.emit('message', { data: { id: 2, ok: false, errorMessage: 'late msg from w1' } });
    assert.equal(w2.terminated, false);
    assert.equal(p2Settled, false);

    w2.emit('message', { data: { id: 2, ok: true, json: '{"ok":true}' } });
    assert.equal(await p2, '{"ok":true}');
  } finally {
    globalThis.Worker = origWorker;
    globalThis.fetch = origFetch;
    WebAssembly.compile = origCompile;
    WebAssembly.compileStreaming = origCompileStreaming;
  }
}

console.log('editors/antigravity-plugin/test/revisions.mjs: all 10 regression groups passed');
