// @vitest-environment happy-dom
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { CompletionContext } from '@codemirror/autocomplete';
import { EditorState } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { describe, expect, it } from 'vitest';
import { MEMBERS_BY_RECEIVER, VIS_MODULE_FUNCTIONS } from '../../src/core/advisor/builtinsCatalog';
import type { CompileProfile, WasmSymbolInfo } from '../../src/core/domain/schemas';
import { aoclangCompletionSource } from '../../src/editor/aoclangCompletion';
import { resolveHoverInfo } from '../../src/editor/aoclangHover';
import { aoclangLanguage } from '../../src/editor/aoclangLanguage';
import {
  buildTypeEnvironment,
  detectCursorScope,
  formatAocType,
  isReceiverKindWithMembers,
  parseAocType,
  receiverSectionLabel,
  resolveReceiverType,
} from '../../src/editor/typeResolver';
import {
  highlightAocCode as docsHighlightAocCode,
  highlightAocLine as docsHighlightAocLine,
} from '../../../docs/src/data/highlight';
import {
  highlightAocCode as pluginHighlightAocCode,
  highlightAocLine as pluginHighlightAocLine,
} from '../../../editors/antigravity-plugin/ui/src/highlight';

const EXPECTED_SCENE_METHODS = [
  'step',
  'caption',
  'clear',
  'point',
  'points',
  'segment',
  'midpoint',
  'arrow',
  'measure',
  'poly',
  'rect',
  'grid',
  'cell',
  'cells',
  'path',
  'graph',
  'node',
  'edge',
  'chart',
  'intervals',
] as const;

const EXPECTED_ALL_VIS_FNS = ['title', 'scene', 'view', ...EXPECTED_SCENE_METHODS] as const;

function completeAt(
  codeWithCaret: string,
  symbols: WasmSymbolInfo[] = [],
  explicit = false,
  profile: CompileProfile = 'aoc',
) {
  const pos = codeWithCaret.indexOf('¦');
  if (pos < 0) throw new Error('Test fixture must contain a ¦ caret marker');
  const doc = codeWithCaret.slice(0, pos) + codeWithCaret.slice(pos + 1);
  const state = EditorState.create({ doc });
  const ctx = new CompletionContext(state, pos, explicit);
  return aoclangCompletionSource(ctx, () => symbols, profile);
}

function labelsOf(res: ReturnType<typeof completeAt>): string[] {
  return res ? res.options.map((o) => o.label) : [];
}

function renderHoverCardAt(
  code: string,
  needle: string,
  tokenOffset = 0,
  symbols: WasmSymbolInfo[] = [],
): { signature: string; description: string; dom: HTMLElement } | null {
  const idx = code.indexOf(needle);
  if (idx < 0) throw new Error(`Needle not found: ${needle}`);
  const pos = idx + tokenOffset;
  const info = resolveHoverInfo(code, pos, symbols);
  if (!info) return null;

  const dom = document.createElement('div');
  dom.className = 'aoc-cm-hover';
  const sig = document.createElement('div');
  sig.className = 'aoc-cm-hover-sig';
  sig.textContent = info.signature;
  dom.appendChild(sig);
  const desc = document.createElement('div');
  desc.className = 'aoc-cm-hover-desc';
  desc.textContent = info.description;
  dom.appendChild(desc);

  return { signature: info.signature, description: info.description, dom };
}

describe('vis module & VisScene editor parity (catalog, typeResolver, completion, hover, highlighters)', () => {
  it('registers VisScene type metadata and all 20 VisScene methods + 23 vis module functions', () => {
    const parsed = parseAocType('VisScene');
    expect(parsed).toEqual({ kind: 'VisScene' });
    expect(formatAocType(parsed)).toBe('VisScene');
    expect(isReceiverKindWithMembers(parsed)).toBe(true);
    expect(receiverSectionLabel(parsed)).toBe('Сцена визуализации (VisScene)');

    const sceneMembers = MEMBERS_BY_RECEIVER.get('VisScene') ?? [];
    expect(sceneMembers.map((m) => m.name)).toEqual([...EXPECTED_SCENE_METHODS]);
    expect(VIS_MODULE_FUNCTIONS.map((f) => f.name)).toEqual([...EXPECTED_ALL_VIS_FNS]);
  });

  it('shows kind-dependent scene scale and both positional forms for segments and rectangles', () => {
    for (const name of ['scene', 'view']) {
      const hover = renderHoverCardAt(`use vis\npart1:\n    vis.${name}("trace")`, `vis.${name}`, 4);
      expect(hover?.signature).toContain('[scale=...]');
      expect(hover?.description).toContain('"auto" для chart, "1:1" для plane, grid и graph');
    }
    const members = MEMBERS_BY_RECEIVER.get('VisScene') ?? [];
    expect(members.find((m) => m.name === 'segment')?.params).toContain('(seg | a, b,');
    expect(members.find((m) => m.name === 'rect')?.params).toContain('(box | a, b,');
  });

  it('offers imported scene type aliases and resolves methods on annotated parameters', () => {
    for (const header of ['use vis::{VisScene as Scene}', 'import std::vis::VisScene as Scene']) {
      const code = header + '\ncommon:\n    fn trace(s: Scene):\n        s.¦';
      expect(labelsOf(completeAt(code, [], true))).toContain('point');
      expect(labelsOf(completeAt(header + '\npart1:\n    Sc¦', [], true))).toContain('Scene');
    }
    const glob = 'use vis::*\n';
    const explicit = 'use vis::path\n';
    for (const header of [glob + explicit, explicit + glob]) {
      const res = completeAt(header + 'part1:\n    pa¦', [], true);
      expect(res?.options.find(o => o.label === 'path')?.detail).toContain('Unit');
    }
    const core = completeAt(glob + 'fn main():\n    pa¦', [], true, 'core');
    expect(core?.options.find(o => o.label === 'path')?.detail).toContain('Unit');
  });

  it('resolves sc = vis.scene("Цепочка к X") to VisScene across use/import/std::vis/alias/selective/glob forms', () => {
    const cases: Array<{ label: string; header: string; callExpr: string }> = [
      { label: 'use vis', header: 'use vis', callExpr: 'vis.scene("Цепочка к X")' },
      { label: 'import vis', header: 'import vis', callExpr: 'vis.scene("Цепочка к X")' },
      { label: 'import std::vis', header: 'import std::vis', callExpr: 'vis.scene("Цепочка к X")' },
      { label: 'use std::vis', header: 'use std::vis', callExpr: 'vis.scene("Цепочка к X")' },
      { label: 'use vis (:: path)', header: 'use vis', callExpr: 'vis::scene("Цепочка к X")' },
      { label: 'import std::vis (full path)', header: 'import std::vis', callExpr: 'std::vis::scene("Цепочка к X")' },
      { label: 'use vis as v (dot)', header: 'use vis as v', callExpr: 'v.scene("Цепочка к X")' },
      { label: 'use vis as v (path)', header: 'use vis as v', callExpr: 'v::scene("Цепочка к X")' },
      { label: 'import std::vis as v (view)', header: 'import std::vis as v', callExpr: 'v.view("Цепочка к X")' },
      { label: 'use vis::*', header: 'use vis::*', callExpr: 'scene("Цепочка к X")' },
      { label: 'import std::vis::*', header: 'import std::vis::*', callExpr: 'scene("Цепочка к X")' },
      { label: 'use vis::{scene, step}', header: 'use vis::{scene, step}', callExpr: 'scene("Цепочка к X")' },
      { label: 'import vis.{scene as mk, arrow}', header: 'import vis.{scene as mk, arrow}', callExpr: 'mk("Цепочка к X")' },
    ];

    for (const c of cases) {
      const code = [
        c.header,
        'part1:',
        `    sc = ${c.callExpr}`,
        '    sc.step("Кадр 1")',
      ].join('\n');
      const cursorPos = code.lastIndexOf('sc.step');
      const scope = detectCursorScope(code, cursorPos);
      const moduleSymbols: WasmSymbolInfo[] = [
        { name: 'vis', scope: 'module', kind: 'module', detail: 'module', ru_type: 'модуль' },
      ];
      const { env } = buildTypeEnvironment(code, cursorPos, moduleSymbols, scope);
      expect(env.get('sc'), `Failed for ${c.label}`).toEqual({ kind: 'VisScene' });
      expect(resolveReceiverType(code, cursorPos, 'sc', moduleSymbols, scope), `Receiver failed for ${c.label}`).toEqual({
        kind: 'VisScene',
      });
    }

    // Without importing vis, `sc = vis.scene("Цепочка к X")` does NOT infer VisScene
    const unimported = ['part1:', '    sc = vis.scene("Цепочка к X")', '    sc.'].join('\n');
    const unimportedPos = unimported.lastIndexOf('sc.');
    const unimportedScope = detectCursorScope(unimported, unimportedPos);
    expect(buildTypeEnvironment(unimported, unimportedPos, [], unimportedScope).env.get('sc')).toBeUndefined();

    // `use vis::*` preserves AoC `graph(edges) -> Dict` and `path(...) -> List?`
    const globWithAoc = [
      'use vis::*',
      'part1:',
      '    adj = graph([(1, 2)])',
      '    sc = scene("Граф")',
      '    pass',
    ].join('\n');
    const globPos = globWithAoc.lastIndexOf('pass');
    const globEnv = buildTypeEnvironment(globWithAoc, globPos, [], detectCursorScope(globWithAoc, globPos)).env;
    expect(globEnv.get('sc')).toEqual({ kind: 'VisScene' });
    expect(globEnv.get('adj')?.kind).toBe('Dict');
  });

  it('completes vis., vis::, v., sc. and prologue use/import vis while gating unimported vis', () => {
    // 1. Prologue completion at top of `.aoc` file offers `use`, `use vis`, `import`, `import vis`
    const topUse = completeAt('us¦\npart1:\n    pass');
    expect(labelsOf(topUse)).toEqual(expect.arrayContaining(['use', 'use vis']));
    const topImport = completeAt('im¦\npart1:\n    pass');
    expect(labelsOf(topImport)).toEqual(expect.arrayContaining(['import', 'import vis']));
    const afterUseTarget = completeAt('use v¦\npart1:\n    pass');
    expect(labelsOf(afterUseTarget)).toEqual(expect.arrayContaining(['vis', 'std::vis']));

    expect(labelsOf(completeAt('part1:\n    st¦', [], true))).toContain('struct');
    expect(labelsOf(completeAt('part1:\n    if true:\n        st¦', [], true))).not.toContain('struct');
    // Inside `part1:`, prologue-only `use`, `use vis`, `import`, `import vis` are hidden
    const insideSectionUse = completeAt('part1:\n    us¦');
    expect(labelsOf(insideSectionUse)).not.toContain('use');
    expect(labelsOf(insideSectionUse)).not.toContain('use vis');
    const insideSectionImport = completeAt('part1:\n    im¦');
    expect(labelsOf(insideSectionImport)).not.toContain('import');
    expect(labelsOf(insideSectionImport)).not.toContain('import vis');

    // 2. Gating when `vis` is NOT imported
    expect(completeAt('part1:\n    vis.¦')).toBeNull();
    expect(completeAt('part1:\n    vis::¦', [], true)).toBeNull();
    expect(completeAt('part1:\n    vis::sc¦')).toBeNull();

    // 3. `vis.` and `vis::` completions when `use vis` is present
    const visDot = completeAt('use vis\npart1:\n    vis.¦');
    expect(labelsOf(visDot)).toEqual(expect.arrayContaining([...EXPECTED_ALL_VIS_FNS]));
    expect(visDot?.options).toHaveLength(EXPECTED_ALL_VIS_FNS.length);

    const visPath = completeAt('import std::vis\npart1:\n    vis::¦');
    expect(labelsOf(visPath)).toEqual(expect.arrayContaining([...EXPECTED_ALL_VIS_FNS]));
    expect(visPath?.options).toHaveLength(EXPECTED_ALL_VIS_FNS.length);

    // 4. Aliased `use vis as v`: `v.` and `v::` work, while unimported `vis.` and `vis::` stay gated
    expect(labelsOf(completeAt('use vis as v\npart1:\n    v.¦'))).toEqual(
      expect.arrayContaining([...EXPECTED_ALL_VIS_FNS]),
    );
    expect(labelsOf(completeAt('use vis as v\npart1:\n    v::¦'))).toEqual(
      expect.arrayContaining([...EXPECTED_ALL_VIS_FNS]),
    );
    expect(completeAt('use vis as v\npart1:\n    vis.¦')).toBeNull();
    expect(completeAt('use vis as v\npart1:\n    vis::¦', [], true)).toBeNull();

    // 5. `sc.` completions on `VisScene` return all 20 scene methods (excluding module-only `title`/`scene`/`view`)
    const scDot = completeAt('use vis\npart1:\n    sc = vis.scene("Цепочка к X")\n    sc.¦');
    expect(scDot).not.toBeNull();
    expect(labelsOf(scDot)).toEqual(expect.arrayContaining([...EXPECTED_SCENE_METHODS]));
    expect(scDot?.options).toHaveLength(EXPECTED_SCENE_METHODS.length);
    expect(labelsOf(scDot)).not.toContain('scene');
    expect(labelsOf(scDot)).not.toContain('view');
    expect(labelsOf(scDot)).not.toContain('title');
    expect(scDot?.options[0]?.section).toBe('Сцена визуализации (VisScene)');

    // 6. Apply behavior on 0-arg `clear` vs arg-taking `step` / `arrow`
    const applyOnView = (srcWithCaret: string, label: string): string => {
      const pos = srcWithCaret.indexOf('¦');
      const doc = srcWithCaret.slice(0, pos) + srcWithCaret.slice(pos + 1);
      const view = new EditorView({ state: EditorState.create({ doc, selection: { anchor: pos } }) });
      try {
        const res = aoclangCompletionSource(new CompletionContext(view.state, pos, true), () => []);
        const opt = res?.options.find((o) => o.label === label);
        expect(opt).toBeDefined();
        if (typeof opt!.apply === 'function') {
          opt!.apply(view, opt!, res!.from, pos);
        }
        const out = view.state.doc.toString();
        const head = view.state.selection.main.head;
        return out.slice(0, head) + '¦' + out.slice(head);
      } finally {
        view.destroy();
      }
    };
    expect(applyOnView('use vis\npart1:\n    sc = vis.scene("S")\n    sc.¦', 'clear')).toBe(
      'use vis\npart1:\n    sc = vis.scene("S")\n    sc.clear()¦',
    );
    expect(applyOnView('use vis\npart1:\n    sc = vis.scene("S")\n    sc.¦', 'step')).toBe(
      'use vis\npart1:\n    sc = vis.scene("S")\n    sc.step(¦)',
    );
    expect(applyOnView('use vis\npart1:\n    vis.¦', 'arrow')).toBe(
      'use vis\npart1:\n    vis.arrow(¦)',
    );
  });

  it('renders Russian hover cards with signatures and kwargs for vis.arrow, vis.midpoint, vis::scene, sc.step, and use vis', () => {
    const code = [
      'use vis',
      'common:',
      '    fn helper(s: VisScene):',
      '        s.clear()',
      'part1:',
      '    sc = vis.scene("Цепочка к X", kind="plane")',
      '    vis.arrow((0, 0), (3, 4), delta=true, curve=0.2)',
      '    vis.midpoint((0, 0), (4, 6), label="M")',
      '    vis::point((1, 2), target=true)',
      '    sc.step("Шаг 1", ms=600)',
    ].join('\n');

    const arrowCard = renderHoverCardAt(code, 'vis.arrow', 5);
    expect(arrowCard).not.toBeNull();
    expect(arrowCard!.signature).toContain('vis.arrow(from: Pt, to: Pt');
    expect(arrowCard!.description).toContain('стрелку');
    expect(arrowCard!.description).toContain('delta=false');
    expect(arrowCard!.description).toContain('curve=0.0');
    expect(arrowCard!.dom.querySelector('.aoc-cm-hover-sig')?.textContent).toBe(arrowCard!.signature);
    expect(arrowCard!.dom.querySelector('.aoc-cm-hover-desc')?.textContent).toBe(arrowCard!.description);

    const midCard = renderHoverCardAt(code, 'vis.midpoint', 6);
    expect(midCard).not.toBeNull();
    expect(midCard!.signature).toContain('vis.midpoint(a: Pt, b: Pt');
    expect(midCard!.description).toContain('середину');
    expect(midCard!.description).toContain('label="середина"');

    const pathPointCard = renderHoverCardAt(code, 'vis::point', 6);
    expect(pathPointCard).not.toBeNull();
    expect(pathPointCard!.signature).toContain('vis::point(p: Pt');
    expect(pathPointCard!.description).toContain('target=false');

    const stepCard = renderHoverCardAt(code, 'sc.step', 4);
    expect(stepCard).not.toBeNull();
    expect(stepCard!.signature).toBe('VisScene.step([caption], [focus=...], [ms=800]) -> Unit');
    expect(stepCard!.description).toContain('кадр анимации');
    expect(stepCard!.description).toContain('ms=800');
    expect(stepCard!.description).toContain('focus');

    const useCard = renderHoverCardAt(code, 'use vis', 1);
    expect(useCard).not.toBeNull();
    expect(useCard!.signature).toContain('use vis');
    expect(useCard!.description).toContain('std::vis');

    const visModCard = renderHoverCardAt(code, 'use vis', 5);
    expect(visModCard?.signature).toBe('module std::vis');

    const scVarCard = renderHoverCardAt(code, 'sc.step', 1);
    expect(scVarCard?.signature).toBe('sc: VisScene');

    const typeCard = renderHoverCardAt(code, 'VisScene', 2);
    expect(typeCard?.signature).toBe('VisScene');
  });

  it('tokenizes top-level use/import vis and VisScene across CodeMirror, docs/plugin highlighters, TextMate, and tree-sitter', () => {
    const sample = [
      'use vis',
      'use std::vis as v',
      'import vis',
      'common:',
      '    fn draw(sc: VisScene):',
      '        sc.step("ok")',
      'part1:',
      '    use = 42',
    ].join('\n');

    // 1. CodeMirror 6 StreamLanguage
    const tree = aoclangLanguage.parser.parse(sample);
    const cmTokenAt = (needle: string, offset = 1): string => {
      const idx = sample.indexOf(needle);
      expect(idx).toBeGreaterThanOrEqual(0);
      return tree.resolveInner(idx + offset, 1).type.name.toLowerCase();
    };
    expect(cmTokenAt('use vis', 1)).toContain('keyword');
    expect(cmTokenAt('use std::vis as v', 1)).toContain('keyword');
    expect(cmTokenAt('as v', 1)).toContain('keyword');
    expect(cmTokenAt('import vis', 1)).toContain('keyword');
    expect(cmTokenAt('VisScene', 2)).toContain('type');
    // Contextual rule: `use = 42` inside `part1:` is an identifier, NOT a keyword!
    expect(cmTokenAt('use = 42', 1)).not.toContain('keyword');

    // 2. docs/src/data/highlight.ts and editors/antigravity-plugin/ui/src/highlight.ts 100% parity
    const docsHighlightRaw = readFileSync(resolve(__dirname, '../../../docs/src/data/highlight.ts'), 'utf8');
    const pluginHighlightRaw = readFileSync(
      resolve(__dirname, '../../../editors/antigravity-plugin/ui/src/highlight.ts'),
      'utf8',
    );
    expect(pluginHighlightRaw).toBe(docsHighlightRaw);

    expect(docsHighlightAocCode(sample)).toBe(pluginHighlightAocCode(sample));
    expect(docsHighlightAocLine('use vis')).toBe('<span class="tok-kw">use</span> vis');
    expect(docsHighlightAocLine('use std::vis as v')).toContain('<span class="tok-kw">use</span>');
    expect(docsHighlightAocLine('import vis')).toBe('<span class="tok-kw">import</span> vis');
    expect(docsHighlightAocLine('fn draw(sc: VisScene):')).toContain('<span class="tok-type">VisScene</span>');
    expect(docsHighlightAocLine('    use = 42')).not.toContain('tok-kw');

    // 3. TextMate grammars & tree-sitter highlights query validity and VisScene/use coverage
    const grammarPaths = [
      resolve(__dirname, '../../../docs/src/grammars/aoclang.tmLanguage.json'),
      resolve(__dirname, '../../../editors/vscode/syntaxes/aoclang.injection.json'),
      resolve(__dirname, '../../../editors/vscode/syntaxes/aoclang.tmLanguage.json'),
    ];
    for (const gPath of grammarPaths) {
      const raw = readFileSync(gPath, 'utf8');
      const parsedJson = JSON.parse(raw) as Record<string, unknown>;
      expect(parsedJson.repository, `Invalid TextMate grammar: ${gPath}`).toBeDefined();
      expect(raw, `Missing VisScene in ${gPath}`).toContain('VisScene');
      expect(raw, `Missing contextual use rule in ${gPath}`).toContain('(use)');
    }

    const tsHighlights = readFileSync(
      resolve(__dirname, '../../../editors/tree-sitter-aoclang/queries/highlights.scm'),
      'utf8',
    );
    expect(tsHighlights).toContain('VisScene');
    for (const token of ['use', 'import', 'pub', 'struct', 'enum', 'impl', 'type', 'let', 'mut', 'async', 'await', 'test', 'int', 'Bytes', 'Result', 'Ok', 'Err']) {
      expect(tsHighlights, `Missing ${token} in tree-sitter highlights.scm`).toContain(token);
    }
  });
});
