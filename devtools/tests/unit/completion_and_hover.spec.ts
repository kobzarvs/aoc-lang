import { MATH_FUNCTIONS } from '@/core/advisor/mathCatalog';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { CompletionContext } from '@codemirror/autocomplete';
import { EditorState } from '@codemirror/state';
import { EditorView } from '@codemirror/view';
import { beforeAll, describe, expect, it } from 'vitest';
import { initSync, lint_program } from '@/adapters/wasm-pkg/aoclang_wasm';
import {
  LintResultSchema,
  type CompileProfile,
  type WasmSymbolInfo,
} from '@/core/domain/schemas';
import { aoclangCompletionSource } from '@/editor/aoclangCompletion';
import { resolveHoverInfo } from '@/editor/aoclangHover';
import { NON_RECEIVER_KEYWORDS, formatAocType, parseAocType } from '@/editor/typeResolver';

function completeAt(
  codeWithCaret: string,
  symbols: WasmSymbolInfo[] = [],
  explicit = false,
  profile: CompileProfile = 'aoc',
) {
  const pos = codeWithCaret.indexOf('|');
  if (pos < 0) throw new Error('Test fixture must contain a | caret marker');
  const doc = codeWithCaret.slice(0, pos) + codeWithCaret.slice(pos + 1);
  const state = EditorState.create({ doc });
  const ctx = new CompletionContext(state, pos, explicit);
  return aoclangCompletionSource(ctx, () => symbols, profile);
}

function optionLabels(res: ReturnType<typeof completeAt>): string[] {
  return res ? res.options.map((o) => o.label) : [];
}

describe('Context-aware aoc-lang completion, hover & WASM symbol recovery', () => {
  beforeAll(() => {
    const wasmPath = resolve(__dirname, '../../public/wasm/aoclang_wasm_bg.wasm');
    const wasmBytes = readFileSync(wasmPath);
    initSync({ module: wasmBytes });
  });

  const SCREENSHOT_CODE = [
    '// AoC 2026 · Day 3',
    'common:',
    '    g = Grid(input(2026))',
    '',
    'part1:',
    '    pts = g.find_all("#")',
    '    squares = []',
    '',
    '    for cur in pts:',
    '        for corner in pts:',
    '            continue if cur == corner',
    '            delta = corner - cur',
    '            if delta[0] == delta[1]:',
    '                squares.|',
    '            print(cur, corner, delta)',
    '',
    'part2:',
    '    pass',
  ].join('\n');

  it('recovers full symbols (including loop vars) from real WASM lint_program on incomplete `squares.`', () => {
    const rawCode = SCREENSHOT_CODE.replace('|', '');
    const lint = LintResultSchema.parse(JSON.parse(lint_program('day03', rawCode)));

    expect(lint.ok).toBe(false);
    expect(lint.diagnostics.length).toBeGreaterThan(0);
    expect(lint.symbols).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ name: 'g', scope: 'common', detail: 'Grid' }),
        expect.objectContaining({ name: 'pts', scope: 'part1', detail: 'List<(Int, Int)>' }),
        expect.objectContaining({ name: 'squares', scope: 'part1', detail: 'List<?>' }),
        expect.objectContaining({ name: 'cur', scope: 'part1', detail: '(Int, Int)' }),
        expect.objectContaining({ name: 'delta', scope: 'part1', detail: '(Int, Int)' }),
      ]),
    );

    // Works with recovered WASM symbols
    const resWithWasm = completeAt(SCREENSHOT_CODE, lint.symbols);
    const labels = optionLabels(resWithWasm);
    expect(labels).toContain('append');
    expect(labels).toContain('extend');
    expect(labels).toContain('pop');
    expect(labels).toContain('sort');
    expect(labels).toContain('map');
    expect(labels).toContain('filter');
    expect(labels).toContain('to_set');
    expect(labels).toContain('nums'); // allowed on List<?>
    expect(labels).not.toContain('find_all');
    expect(labels).not.toContain('lines');
    expect(labels).not.toContain('keys');
    expect(labels).not.toContain('add');
    expect(labels).not.toContain('if');

    // Also works instantaneously with empty WASM symbols (before debounce fires)
    const resSync = completeAt(SCREENSHOT_CODE, []);
    expect(optionLabels(resSync)).toContain('append');
    expect(optionLabels(resSync)).not.toContain('find_all');
  });

  it('instantiates generic types for List<(Int, Int)> and enforces List<Str>.nums constraint', () => {
    const ptsCode = [
      'common:',
      '    g = Grid(input())',
      'part1:',
      '    pts = g.find_all("#")',
      '    pts.|',
    ].join('\n');
    const ptsRes = completeAt(ptsCode, []);
    expect(ptsRes).not.toBeNull();
    const labels = optionLabels(ptsRes);
    expect(labels).toContain('append');
    expect(labels).toContain('to_set');
    expect(labels).not.toContain('nums'); // pts is List<(Int, Int)>, not List<Str>

    const popOpt = ptsRes!.options.find((o) => o.label === 'pop');
    const toSetOpt = ptsRes!.options.find((o) => o.label === 'to_set');
    const findOpt = ptsRes!.options.find((o) => o.label === 'find');
    expect(popOpt?.detail).toBe('([idx]) -> (Int, Int)');
    expect(toSetOpt?.detail).toBe('() -> Set<(Int, Int)>');
    expect(findOpt?.detail).toBe('(pred) -> (Int, Int)?');

    const linesCode = [
      'part1:',
      '    lines = input().lines()',
      '    lines.|',
    ].join('\n');
    expect(optionLabels(completeAt(linesCode, []))).toContain('nums');
  });

  it('offers receiver-specific members for Grid, Str, Dict, Set, Char, Int, and Opt', () => {
    // Grid properties + methods
    const gridRes = completeAt('common:\n    g = Grid(input())\npart1:\n    g.|', []);
    const gridLabels = optionLabels(gridRes);
    expect(gridLabels).toEqual(
      expect.arrayContaining(['w', 'h', 'rows', 'cols', 'find_all', 'neighbors', 'bfs', 'path']),
    );
    expect(gridLabels).not.toContain('append');
    expect(gridLabels).not.toContain('lines');
    expect(gridRes!.options.find((o) => o.label === 'w')?.type).toBe('property');

    // Str via chain & indexing
    const strRes = completeAt('part1:\n    input().lines()[0].|', []);
    expect(optionLabels(strRes)).toEqual(
      expect.arrayContaining(['split', 'nums', 'strip', 'replace', 'parse', 'starts', 'ends']),
    );
    expect(optionLabels(strRes)).not.toContain('append');

    // Dict<Str, Int> vs Dict<Str, List<Str>> (most_common constraint)
    const countDictRes = completeAt('part1:\n    d = {"a": 1}\n    d.|', []);
    expect(optionLabels(countDictRes)).toEqual(
      expect.arrayContaining(['get', 'keys', 'values', 'items', 'pop', 'update', 'most_common', 'least_common']),
    );
    expect(countDictRes!.options.find((o) => o.label === 'items')?.detail).toBe(
      '() -> List<(Str, Int)>',
    );

    const adjDictRes = completeAt('part1:\n    adj = {"a": ["b"]}\n    adj.|', []);
    expect(optionLabels(adjDictRes)).toContain('keys');
    expect(optionLabels(adjDictRes)).not.toContain('most_common');

    // Set
    const setRes = completeAt('part1:\n    seen = set()\n    seen.|', []);
    expect(optionLabels(setRes)).toEqual(
      expect.arrayContaining(['add', 'discard', 'remove', 'extend', 'to_list', 'map', 'filter', 'sorted']),
    );
    expect(optionLabels(setRes)).not.toContain('append');
    expect(optionLabels(setRes)).not.toContain('pop');

    // Char via Grid indexing
    const charRes = completeAt('common:\n    g = Grid(input())\npart1:\n    g[0, 0].|', []);
    expect(optionLabels(charRes)).toEqual(['code']);

    // Int via tuple indexing & parenthesized int
    const intRes = completeAt('part1:\n    p = (65, 66)\n    p[0].|', []);
    expect(optionLabels(intRes)).toEqual(['chr']);
    expect(optionLabels(completeAt('part1:\n    (65).|', []))).toEqual(['chr']);

    // Opt<List<...>> both unwrapped (`!`) and narrowed
    const optUnwrapped = completeAt(
      'common:\n    g = Grid(input())\npart1:\n    route = g.path((0, 0), (1, 1))\n    route!.|',
      [],
    );
    expect(optionLabels(optUnwrapped)).toContain('append');
    expect(String(optUnwrapped!.options[0]!.section)).not.toContain('null');

    const optNarrowed = completeAt(
      'common:\n    g = Grid(input())\npart1:\n    route = g.path((0, 0), (1, 1))\n    if route != null:\n        route.|',
      [],
    );
    expect(optionLabels(optNarrowed)).toContain('append');
    expect(String(optNarrowed!.options[0]!.section)).toContain('null');
  });

  it('infers loop variables (including implicit enumerate and shadowing) and inline lambda params', () => {
    // Implicit enumerate: `for i, line in input().lines():` -> i: Int, line: Str
    const enumLine = completeAt(
      'part1:\n    for i, line in input().lines():\n        line.|',
      [],
    );
    expect(optionLabels(enumLine)).toContain('split');
    expect(optionLabels(enumLine)).not.toContain('append');

    const enumIdx = completeAt(
      'part1:\n    for i, line in input().lines():\n        i.|',
      [],
    );
    expect(optionLabels(enumIdx)).toEqual(['chr']);

    // Shadowing inside loop and restoration after loop
    const insideShadow = completeAt(
      'part1:\n    x = "abc"\n    for x in [1, 2, 3]:\n        x.|',
      [],
    );
    expect(optionLabels(insideShadow)).toEqual(['chr']);

    const afterShadow = completeAt(
      'part1:\n    x = "abc"\n    for x in [1, 2, 3]:\n        pass\n    x.|',
      [],
    );
    expect(optionLabels(afterShadow)).toContain('strip');

    // Inline lambda `lines.filter(s => s.`
    const lambdaRes = completeAt(
      'part1:\n    lines = input().lines()\n    lines.filter(s => s.|)',
      [],
    );
    expect(optionLabels(lambdaRes)).toContain('starts');
    expect(optionLabels(lambdaRes)).not.toContain('append');
  });

  it('suppresses completion on memberless types, ranges, bare numbers, strings, and comments', () => {
    // Tuple has no dot methods
    expect(completeAt('part1:\n    p = (1, 2)\n    p.|', [])).toBeNull();
    // Bool has no dot methods
    expect(completeAt('part1:\n    ok = true\n    ok.|', [])).toBeNull();
    // Range operator `..`
    expect(completeAt('part1:\n    for i in 0..|', [])).toBeNull();
    // Bare number literal `3.` should not auto-pop during float/range typing
    expect(completeAt('part1:\n    x = 3.|', [], false)).toBeNull();
    // Explicit Ctrl+Space on `65.` or typing `65.c` DOES offer `chr`
    expect(optionLabels(completeAt('part1:\n    x = 65.|', [], true))).toEqual(['chr']);
    expect(optionLabels(completeAt('part1:\n    x = 65.c|', [], false))).toEqual(['chr']);
    // Inside string literal
    expect(completeAt('part1:\n    s = "squares.|"', [])).toBeNull();
    // Inside line comment
    expect(completeAt('part1:\n    // squares.|', [])).toBeNull();
    // Inside block comment
    expect(completeAt('part1:\n    /* squares.| */', [])).toBeNull();
  });

  it('keeps non-dot completion scope-aware and excludes dot-only methods', () => {
    const symbols: WasmSymbolInfo[] = [
      { name: 'SHARED', scope: 'const', kind: 'const', detail: 'Int', ru_type: 'целое число' },
      { name: 'grid_g', scope: 'common', kind: 'var', detail: 'Grid', ru_type: 'сетка' },
      { name: 'p1_only', scope: 'part1', kind: 'var', detail: 'List<Int>', ru_type: 'список' },
      { name: 'p2_only', scope: 'part2', kind: 'var', detail: 'Str', ru_type: 'строка' },
    ];

    const res = completeAt('part1:\n    p|', symbols);
    const labels = optionLabels(res);
    expect(labels).toContain('p1_only');
    expect(labels).toContain('SHARED');
    expect(labels).toContain('grid_g');
    expect(labels).not.toContain('p2_only');
    // Dot-only methods must not pollute global completion
    expect(labels).not.toContain('append');
    expect(labels).not.toContain('find_all');
    expect(labels).not.toContain('lines');
    // Real standalone builtins ARE included
    expect(labels).toContain('print');
    expect(labels).toContain('len');
    expect(labels).toContain('sorted');
  });

  it('inserts parens cleanly on method apply without duplicating existing `(`', () => {
    const applyOption = (docWithCaret: string, label: string) => {
      const pos = docWithCaret.indexOf('|');
      const doc = docWithCaret.slice(0, pos) + docWithCaret.slice(pos + 1);
      const view = new EditorView({ state: EditorState.create({ doc, selection: { anchor: pos } }) });
      try {
        const ctx = new CompletionContext(view.state, pos, true);
        const res = aoclangCompletionSource(ctx, () => []);
        const opt = res?.options.find((o) => o.label === label);
        expect(opt, `Missing option ${label}`).toBeDefined();
        if (typeof opt!.apply === 'function') {
          opt!.apply(view, opt!, res!.from, pos);
        } else {
          const text = opt!.apply ?? opt!.label;
          view.dispatch({
            changes: { from: res!.from, to: pos, insert: text },
            selection: { anchor: res!.from + text.length },
          });
        }
        const out = view.state.doc.toString();
        const head = view.state.selection.main.head;
        return out.slice(0, head) + '|' + out.slice(head);
      } finally {
        view.destroy();
      }
    };

    // Method with required arg -> cursor inside `()`
    expect(applyOption('part1:\n    xs = []\n    xs.|', 'append')).toBe(
      'part1:\n    xs = []\n    xs.append(|)',
    );
    // Method with zero args -> cursor AFTER `()`
    expect(applyOption('part1:\n    s = input()\n    s.|', 'lines')).toBe(
      'part1:\n    s = input()\n    s.lines()|',
    );
    // Property -> no parens
    expect(applyOption('common:\n    g = Grid(input())\npart1:\n    g.|', 'w')).toBe(
      'common:\n    g = Grid(input())\npart1:\n    g.w|',
    );
    // Existing `(` right after partial -> no duplicate parens
    expect(applyOption('part1:\n    xs = []\n    xs.app|(1)', 'append')).toBe(
      'part1:\n    xs = []\n    xs.append|(1)',
    );
  });

  it('provides receiver-aware and scope-aware hover tooltips', () => {
    const code = [
      'common:',
      '    g = Grid(input())',
      'part1:',
      '    x = "hello"',
      '    pts = g.find_all("#")',
      '    p = g.find("#")',
      '    idx = x.find("e")',
      '    hit = pts.find(pt => pt[0] > 0)',
      '    w = g.w',
      '    pts.append((1, 2))',
      '    ms = find([true, false])',
      'part2:',
      '    x = 42',
      '    print(x)',
    ].join('\n');

    const hoverOn = (needle: string, tokenOffset = 0, symbols: WasmSymbolInfo[] = []) => {
      const idx = code.indexOf(needle);
      expect(idx, `Needle not found: ${needle}`).toBeGreaterThanOrEqual(0);
      return resolveHoverInfo(code, idx + tokenOffset, symbols);
    };

    expect(hoverOn('g.find("#")', 2)?.signature).toBe('Grid.find(ch) -> (Int, Int)?');
    expect(hoverOn('x.find("e")', 2)?.signature).toBe('Str.find(sub) -> Int');
    expect(hoverOn('pts.find(pt', 4)?.signature).toBe('List<(Int, Int)>.find(pred) -> (Int, Int)?');
    expect(hoverOn('g.w', 2)?.signature).toBe('Grid.w -> Int');
    expect(hoverOn('pts.append', 4)?.signature).toBe('List<(Int, Int)>.append(x) -> Unit');
    expect(hoverOn('find([true', 1)?.signature).toBe('find(mask) -> List<Int>');

    const scopedSymbols: WasmSymbolInfo[] = [
      { name: 'x', scope: 'part1', kind: 'var', detail: 'Str', ru_type: 'строка' },
      { name: 'x', scope: 'part2', kind: 'var', detail: 'Int', ru_type: 'целое число' },
    ];
    expect(hoverOn('x.find', 0, scopedSymbols)?.signature).toBe('x: Str');
    expect(hoverOn('print(x)', 6, scopedSymbols)?.signature).toBe('x: Int');
  });

  it('infers 2D/3D geometry receivers, Ray.through, and if/elif/while unwrap bindings', () => {
    // Static Ray.through completion & resulting Ray instance completion
    const rayStatic = completeAt('part1:\n    r = Ray.|', []);
    expect(optionLabels(rayStatic)).toEqual(['through']);

    const rayInst = completeAt(
      'part1:\n    r = Ray.through((0, 0), (3, 4))\n    r.|',
      [],
    );
    expect(optionLabels(rayInst)).toEqual(
      expect.arrayContaining(['origin', 'dir', 'at', 'project', 'dist', 'perp_at', 'intersect', 'intersects']),
    );

    // 3D Box -> Box3 members (`volume`, `surface`, `resize`), not 2D `perimeter`
    const box3Res = completeAt(
      'part1:\n    b = Box((0, 0, 0), (2, 3, 4))\n    b.|',
      [],
    );
    expect(optionLabels(box3Res)).toEqual(
      expect.arrayContaining(['lo', 'hi', 'size', 'volume', 'surface', 'cells', 'resize', 'shift', 'corners']),
    );
    expect(optionLabels(box3Res)).not.toContain('perimeter');

    // Circle tangent lines -> List<Line> -> indexing gives Line
    const tangentLineRes = completeAt(
      'part1:\n    c = Circle((0, 0), 5)\n    ls = c.tangent_lines((10, 0))\n    ls[0].|',
      [],
    );
    expect(optionLabels(tangentLineRes)).toEqual(
      expect.arrayContaining(['a', 'dir', 'perp_at', 'intersect', 'dist']),
    );

    // `if hit = r1.intersect(r2):` unwraps Opt<Rectangle> -> Rectangle inside branch, restores outer after
    const ifLetInside = [
      'part1:',
      '    hit = "outer"',
      '    r1 = Rectangle((0, 0), (10, 10))',
      '    r2 = r1.resize([(-1, -1), (1, 1)])',
      '    if hit = r1.intersect(r2):',
      '        hit.|',
    ].join('\n');
    const insideLabels = optionLabels(completeAt(ifLetInside, []));
    expect(insideLabels).toEqual(
      expect.arrayContaining(['lo', 'hi', 'w', 'h', 'area', 'resize', 'contains', 'overlaps']),
    );
    expect(insideLabels).not.toContain('strip');

    // Real WASM lint recovery on `if hit = r1.intersect(r2):\n        hit.`
    const lint = LintResultSchema.parse(JSON.parse(lint_program('day_geom', ifLetInside.replace('|', ''))));
    expect(lint.symbols).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ name: 'r1', scope: 'part1', detail: 'Rectangle' }),
        expect.objectContaining({ name: 'r2', scope: 'part1', detail: 'Rectangle' }),
      ]),
    );

    const ifLetAfter = [
      'part1:',
      '    hit = "outer"',
      '    r1 = Rectangle((0, 0), (10, 10))',
      '    if hit = r1.intersect(r1):',
      '        pass',
      '    hit.|',
    ].join('\n');
    expect(optionLabels(completeAt(ifLetAfter, []))).toContain('strip');

    // Tuple destructuring in `elif (x, y) = g.find("#"):` and ensuring `border=true` named arg is NOT unwrap
    const elifDestructure = [
      'common:',
      '    g = Grid(input())',
      'part1:',
      '    border = "keep_str"',
      '    if in_rect((1, 1), (0, 0), (5, 5), border=true):',
      '        border.|',
    ].join('\n');
    expect(optionLabels(completeAt(elifDestructure, []))).toContain('strip');

    const elifCoord = [
      'common:',
      '    g = Grid(input())',
      'part1:',
      '    if false:',
      '        pass',
      '    elif (x, y) = g.find("#"):',
      '        x.|',
    ].join('\n');
    expect(optionLabels(completeAt(elifCoord, []))).toEqual(['chr']);
  });

  it('infers multiline pipelines, pipe UFCS completion & hover, `it`, tuple lambdas, dbg/tap, and WASM lint recovery', () => {
    const CARET = '¦';
    const completeAtPipe = (
      codeWithCaret: string,
      symbols: WasmSymbolInfo[] = [],
      explicit = false,
    ) => {
      const pos = codeWithCaret.indexOf(CARET);
      if (pos < 0) throw new Error('Test fixture must contain a ¦ caret marker');
      const doc = codeWithCaret.slice(0, pos) + codeWithCaret.slice(pos + 1);
      const state = EditorState.create({ doc });
      const ctx = new CompletionContext(state, pos, explicit);
      return aoclangCompletionSource(ctx, () => symbols);
    };

    // 1. Multiline pipeline assignment: `calories` is List<Int> (so `append` is offered, `nums` is NOT)
    const pipeAssign = [
      'common:',
      '    calories = input()',
      '        |> blocks',
      '        |>> nums',
      '        |>> sum',
      'part1:',
      '    calories.¦',
    ].join('\n');
    const calLabels = optionLabels(completeAtPipe(pipeAssign, []));
    expect(calLabels).toContain('append');
    expect(calLabels).toContain('sorted');
    expect(calLabels).not.toContain('nums');
    expect(calLabels).not.toContain('lines');

    // 2. Pipe UFCS completion right after `|>`, `|>>`, `|?>`
    const strPipe = completeAtPipe('part1:\n    input() |> bl¦', []);
    expect(optionLabels(strPipe)).toEqual(expect.arrayContaining(['blocks', 'lines', 'nums', 'sum', 'dbg', 'tap', 'it']));

    const mapPipe = completeAtPipe('part1:\n    lines = input().lines()\n    lines |>> st¦', []);
    expect(optionLabels(mapPipe)).toEqual(expect.arrayContaining(['strip', 'starts', 'split', 'parse']));
    expect(optionLabels(mapPipe)).not.toContain('append');

    const optPipe = completeAtPipe('common:\n    g = Grid(input())\npart1:\n    g.path((0, 0), (1, 1)) |?> ¦', [], true);
    expect(optionLabels(optPipe)).toEqual(expect.arrayContaining(['take', 'drop', 'len', 'it']));

    // 3. Pipe completion apply: paren-less for 0-arg methods/properties (`blocks`), parens for required args (`parse(¦)`)
    const applyPipe = (docWithCaret: string, label: string) => {
      const pos = docWithCaret.indexOf(CARET);
      const doc = docWithCaret.slice(0, pos) + docWithCaret.slice(pos + 1);
      const view = new EditorView({ state: EditorState.create({ doc, selection: { anchor: pos } }) });
      try {
        const ctx = new CompletionContext(view.state, pos, true);
        const res = aoclangCompletionSource(ctx, () => []);
        const opt = res?.options.find((o) => o.label === label);
        expect(opt, `Missing pipe option ${label}`).toBeDefined();
        if (typeof opt!.apply === 'function') {
          opt!.apply(view, opt!, res!.from, pos);
        } else {
          const text = opt!.apply ?? opt!.label;
          view.dispatch({
            changes: { from: res!.from, to: pos, insert: text },
            selection: { anchor: res!.from + text.length },
          });
        }
        const out = view.state.doc.toString();
        const head = view.state.selection.main.head;
        return out.slice(0, head) + CARET + out.slice(head);
      } finally {
        view.destroy();
      }
    };
    expect(applyPipe('part1:\n    input() |> bl¦', 'blocks')).toBe('part1:\n    input() |> blocks¦');
    expect(applyPipe('part1:\n    input() |> pa¦', 'parse')).toBe('part1:\n    input() |> parse(¦)');

    // 4. `it.` member completion and `it` hover inside a pipeline
    const itDot = completeAtPipe('part1:\n    "hello" |> it.¦', []);
    expect(optionLabels(itDot)).toEqual(expect.arrayContaining(['strip', 'upper', 'chars']));
    const itHoverDoc = 'part1:\n    x = input()\n        |> lines\n        |> len(it)\n';
    const itPos = itHoverDoc.indexOf('len(it)') + 4;
    expect(resolveHoverInfo(itHoverDoc, itPos, [])?.signature).toBe('it: List<Str>');

    // 5. Pipe UFCS hover: `Segment |> len` vs `List |> len`, `Grid |> neighbors`, `dbg`, `tap`
    const hoverDoc = [
      'common:',
      '    g = Grid(input())',
      'part1:',
      '    seg = Segment((0, 0), (3, 4))',
      '    xs = [1, 2, 3]',
      '    a = seg |> len',
      '    b = xs |> len |> dbg |> tap(print)',
      '    c = g |> neighbors((0, 0))',
      '    d = "1,2\\n3,4" |> lines |?>> parse("{int},{int}")',
      '    d.¦',
    ].join('\n');
    const hoverDocClean = hoverDoc.replace(CARET, '');
    const hoverAt = (needle: string, offset: number) => {
      const idx = hoverDocClean.indexOf(needle);
      expect(idx, `Needle not found: ${needle}`).toBeGreaterThanOrEqual(0);
      return resolveHoverInfo(hoverDocClean, idx + offset, []);
    };
    expect(hoverAt('seg |> len', 7)?.signature).toBe('Segment.len -> Float');
    expect(hoverAt('xs |> len', 6)?.signature).toBe('len(xs) -> Int');
    expect(hoverAt('|> dbg', 3)?.signature).toBe('dbg(x) -> T | dbg(a, b, ...) -> Str');
    expect(hoverAt('tap(print)', 1)?.signature).toBe('tap(x, f) -> T');
    expect(hoverAt('g |> neighbors', 5)?.signature).toBe('Grid.neighbors(pos, [diag=false]) -> List<(Int, Int)>');
    // `d` inferred via `|?>> parse("{int},{int}")` as `List<(Int, Int)>`
    expect(completeAtPipe(hoverDoc, [])?.options.find((o) => o.label === 'pop')?.detail).toBe(
      '([idx]) -> (Int, Int)',
    );

    // 6. Tuple auto-unpacking lambda params in pipe (`pairs(lines) |>> (a, b) => a.`)
    const tupLam = completeAtPipe(
      'part1:\n    lines = input().lines()\n    pairs(lines) |>> (a, b) => a.¦',
      [],
    );
    expect(optionLabels(tupLam)).toEqual(expect.arrayContaining(['strip', 'split', 'starts']));

    // 7. Real WASM lint_program symbol recovery on incomplete multiline pipeline
    const incompletePipe = [
      'common:',
      '    calories = input()',
      '        |> blocks',
      '        |>> nums',
      '        |>> sum',
      'part1:',
      '    calories',
      '        |> sorted',
      '        |> ',
    ].join('\n');
    const pipeLint = LintResultSchema.parse(JSON.parse(lint_program('day_pipe', incompletePipe)));
    expect(pipeLint.ok).toBe(false);
    expect(pipeLint.symbols).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ name: 'calories', scope: 'common', detail: 'List<Int>' }),
      ]),
    );
  });

  it('supports axis constant keywords X=0, Y=1, Z=2 in completion, hover, and tuple indexing', () => {
    // 1. Standalone completion and hover for X, Y, Z
    const compX = completeAt('part1:\n    p = (1, 2, 3)\n    a = p[X|]', []);
    expect(compX?.options).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ label: 'X', type: 'constant', detail: 'Int = 0' }),
      ]),
    );

    const doc = 'part1:\n    p = ("hi", [1, 2], Grid("ab"))\n    a = p[X]\n    b = p[Y]\n    c = p[Z]\n';
    expect(resolveHoverInfo(doc, doc.indexOf('p[X]') + 2, [])?.signature).toBe('Int = 0');
    expect(resolveHoverInfo(doc, doc.indexOf('p[Y]') + 2, [])?.signature).toBe('Int = 1');
    expect(resolveHoverInfo(doc, doc.indexOf('p[Z]') + 2, [])?.signature).toBe('Int = 2');

    // 2. Heterogeneous tuple indexing `p[X].`, `p[Y].`, `p[Z].` resolves exact slot types
    const slotX = completeAt(
      'part1:\n    p = ("hi", [1, 2], Grid("ab"))\n    p[X].|',
      [],
    );
    expect(optionLabels(slotX)).toEqual(expect.arrayContaining(['upper', 'strip', 'split']));
    expect(optionLabels(slotX)).not.toContain('append');

    const slotY = completeAt(
      'part1:\n    p = ("hi", [1, 2], Grid("ab"))\n    p[Y].|',
      [],
    );
    expect(optionLabels(slotY)).toEqual(expect.arrayContaining(['append', 'sorted', 'pop']));
    expect(optionLabels(slotY)).not.toContain('find_all');

    const slotZ = completeAt(
      'part1:\n    p = ("hi", [1, 2], Grid("ab"))\n    p[Z].|',
      [],
    );
    expect(optionLabels(slotZ)).toEqual(expect.arrayContaining(['find_all', 'neighbors', 'rows']));

    // 3. Pipeline tuple indexing `pts |>> it[X]` resolves List<Str>
    const CARET = '¦';
    const pipeSrc = 'part1:\n    pts = [("a", 1), ("b", 2)]\n    names = pts |>> it[X]\n    names.¦';
    const pos = pipeSrc.indexOf(CARET);
    const pipeDoc = pipeSrc.slice(0, pos) + pipeSrc.slice(pos + 1);
    const pipeRes = aoclangCompletionSource(
      new CompletionContext(EditorState.create({ doc: pipeDoc }), pos, false),
      () => [],
    );
    expect(pipeRes?.options.find((o) => o.label === 'pop')?.detail).toBe('([idx]) -> Str');
  });

  it('resolves bound method steps in pipelines and callbacks ("".join, g.find!) for completion, hover, and WASM lint', () => {
    const CARET = '¦';
    const completeWithCaret = (src: string, explicit = false) => {
      const pos = src.indexOf(CARET);
      const doc = src.slice(0, pos) + src.slice(pos + 1);
      return aoclangCompletionSource(
        new CompletionContext(EditorState.create({ doc }), pos, explicit),
        () => [],
      );
    };

    // 1. `digits(9, 8) |>> str |> "".join |> ` infers Str
    const afterJoin = completeWithCaret('part1:\n    digits(9, 8) |>> str |> "".join |> ¦', true);
    expect(optionLabels(afterJoin)).toEqual(expect.arrayContaining(['int', 'upper', 'strip']));
    expect(optionLabels(afterJoin)).not.toContain('append');

    // 2. `rows.map("".join)` infers List<Str>, `chars |>> g.find!` infers List<(Int, Int)>
    const mappedJoin = completeWithCaret(
      'part1:\n    rows = [["a", "b"]]\n    joined = rows.map("".join)\n    joined.¦',
    );
    expect(mappedJoin?.options.find((o) => o.label === 'pop')?.detail).toBe('([idx]) -> Str');

    const gridFindBang = completeWithCaret(
      'part1:\n    g = Grid("S#")\n    pts = ["S", "#"] |>> g.find!\n    pts.¦',
    );
    expect(gridFindBang?.options.find((o) => o.label === 'pop')?.detail).toBe('([idx]) -> (Int, Int)');

    // 3. Hover on `"".join` and `g.find!`
    const hoverDoc = [
      'part1:',
      '    g = Grid("S#")',
      '    s = digits(9, 8) |>> str |> "".join',
      '    pts = ["S"] |>> g.find!',
    ].join('\n');
    const joinIdx = hoverDoc.indexOf('"".join') + 4;
    expect(resolveHoverInfo(hoverDoc, joinIdx, [])?.signature).toContain('join(');
    const findIdx = hoverDoc.indexOf('g.find!') + 3;
    expect(resolveHoverInfo(hoverDoc, findIdx, [])?.signature).toContain('find(');

    // 4. Real WASM lint_program accepts bound method pipelines and infers exact symbol types
    const lintRes = LintResultSchema.parse(JSON.parse(lint_program('day_bound', hoverDoc)));
    expect(lintRes.ok).toBe(true);
    expect(lintRes.symbols).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ name: 's', scope: 'part1', detail: 'Str' }),
        expect.objectContaining({ name: 'pts', scope: 'part1', detail: 'List<(Int, Int)>' }),
      ]),
    );

    // 5. `List.join([sep=""])` completion, pipe UFCS inference, hover, and WASM lint
    const listDotJoin = completeWithCaret('part1:\n    xs = digits(9, 8)\n    xs.jo¦');
    expect(optionLabels(listDotJoin)).toContain('join');

    const afterListJoinPipe = completeWithCaret('part1:\n    digits(9, 8) |> join |> ¦', true);
    expect(optionLabels(afterListJoinPipe)).toEqual(expect.arrayContaining(['int', 'upper', 'strip']));
    expect(optionLabels(afterListJoinPipe)).not.toContain('append');

    const listJoinHoverDoc = 'part1:\n    a = digits(9, 8).join(",")\n    b = digits(9, 8) |> join\n';
    expect(resolveHoverInfo(listJoinHoverDoc, listJoinHoverDoc.indexOf('.join') + 2, [])?.signature).toBe(
      'List<Int>.join([sep=""]) -> Str',
    );
    expect(resolveHoverInfo(listJoinHoverDoc, listJoinHoverDoc.indexOf('|> join') + 4, [])?.signature).toBe(
      'List<Int>.join([sep=""]) -> Str',
    );
    const listJoinLint = LintResultSchema.parse(JSON.parse(lint_program('day_list_join', listJoinHoverDoc)));
    expect(listJoinLint.ok).toBe(true);
    expect(listJoinLint.symbols).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ name: 'a', scope: 'part1', detail: 'Str' }),
        expect.objectContaining({ name: 'b', scope: 'part1', detail: 'Str' }),
      ]),
    );
  });

  it('infers deep 14-step |>> pipelines with comprehensions, tuple lambdas, flat_map(divisors), and range exclusion', () => {
    const deepPipeDoc = [
      'common:',
      '    lines = input().lines()',
      'part1:',
      '    ans = lines',
      '        |>> [(i, c) for i, c in it if c != "?"]',
      '        |>> all_pairs',
      '        |>> filter((p, q) => p[1] != q[1])',
      '        |>> map((p, q) => q[0] - p[0])',
      '        |> tap(print)',
      '        |>> unique',
      '        |>> flat_map(divisors)',
      '        |> tap(print)',
      '        |>> 1..=(len(it) + 1) -- it',
      '        |>> min',
      '        |> tap(print)',
      '        |> sum',
    ].join('\n');

    const lintRes = LintResultSchema.parse(JSON.parse(lint_program('day_deep_pipe', deepPipeDoc)));
    expect(lintRes.ok).toBe(true);
    expect(lintRes.symbols).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ name: 'ans', scope: 'part1', detail: 'Int' }),
      ]),
    );

    const sumIdx = deepPipeDoc.indexOf('|> sum') + 4;
    expect(resolveHoverInfo(deepPipeDoc, sumIdx, lintRes.symbols)?.signature).toContain('sum(');
  });

  it('supports Set<T> sequence methods, list() builtin, and |>> pipelines in completion, hover, and WASM lint', () => {
    const CARET = '¦';
    const completeWithCaret = (src: string, explicit = false) => {
      const pos = src.indexOf(CARET);
      const doc = src.slice(0, pos) + src.slice(pos + 1);
      return aoclangCompletionSource(
        new CompletionContext(EditorState.create({ doc }), pos, explicit),
        () => [],
      );
    };

    const intSetDot = completeWithCaret('part1:\n    s = {3, 1, 2}\n    s.¦');
    expect(optionLabels(intSetDot)).toEqual(
      expect.arrayContaining([
        'add',
        'discard',
        'remove',
        'extend',
        'to_list',
        'map',
        'filter',
        'sorted',
        'partition',
        'join',
      ]),
    );
    expect(optionLabels(intSetDot)).not.toContain('nums');

    const strSetDot = completeWithCaret('part1:\n    s = {"10 20", "30"}\n    s.¦');
    expect(optionLabels(strSetDot)).toContain('nums');

    // `Set.filter` keeps `Set<T>` while `Set |>> ...` produces `List<U>`
    const afterSetFilter = completeWithCaret('part1:\n    {1, 2, 3} |> filter(x => x > 1) |> ¦', true);
    expect(optionLabels(afterSetFilter)).toEqual(expect.arrayContaining(['to_list', 'discard', 'sum']));
    expect(optionLabels(afterSetFilter)).not.toContain('append');

    const afterSetMapPipe = completeWithCaret('part1:\n    {1, 2, 3} |>> it * 10 |> ¦', true);
    expect(optionLabels(afterSetMapPipe)).toEqual(expect.arrayContaining(['append', 'reverse', 'sum']));

    const setDoc = [
      'part1:',
      '    s = {3, 1, 2}',
      '    xs = list(s)',
      '    ev = s.filter(x => x > 1)',
      '    tot = s |>> it * 2 |> sum',
    ].join('\n');
    const lintRes = LintResultSchema.parse(JSON.parse(lint_program('day_set_parity', setDoc)));
    expect(lintRes.ok).toBe(true);
    expect(lintRes.symbols).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ name: 's', scope: 'part1', detail: 'Set<Int>' }),
        expect.objectContaining({ name: 'xs', scope: 'part1', detail: 'List<Int>' }),
        expect.objectContaining({ name: 'ev', scope: 'part1', detail: 'Set<Int>' }),
        expect.objectContaining({ name: 'tot', scope: 'part1', detail: 'Int' }),
      ]),
    );

    const filterHoverIdx = setDoc.indexOf('.filter') + 3;
    expect(resolveHoverInfo(setDoc, filterHoverIdx, lintRes.symbols)?.signature).toBe(
      'Set<Int>.filter(pred) -> Set<Int>',
    );
  });

  it('supports Result<T, E>, Bytes, sized integers, nominal struct/impl, NON_RECEIVER_KEYWORDS, and Core/AoC profiles', () => {
    const completeProfile = (src: string, profile: CompileProfile = 'core', symbols: WasmSymbolInfo[] = []) => {
      const pos = src.indexOf('¦');
      const doc = src.slice(0, pos) + src.slice(pos + 1);
      return aoclangCompletionSource(
        new CompletionContext(EditorState.create({ doc }), pos, false),
        () => symbols,
        profile,
      );
    };

    // 1. NON_RECEIVER_KEYWORDS includes Core keywords so `<kw> <ident>.` never treats keyword as receiver
    for (const kw of [
      'import',
      'pub',
      'struct',
      'enum',
      'impl',
      'unsafe',
      'extern',
      'when',
      'type',
      'as',
      'let',
      'mut',
      'async',
      'await',
      'test',
    ]) {
      expect(NON_RECEIVER_KEYWORDS.has(kw)).toBe(true);
    }

    // 2. Result<T, E> dot completion & hover + postfix `?` unwrapping
    const resultDot = completeProfile('fn main() -> Result<i64, str>:\n    let r = Ok(42)\n    r.¦');
    expect(optionLabels(resultDot)).toEqual(
      expect.arrayContaining(['unwrap', 'unwrap_or', 'is_ok', 'is_err', 'ok', 'err']),
    );
    expect(optionLabels(resultDot)).not.toContain('map');
    expect(optionLabels(resultDot)).not.toContain('map_err');
    const resultHoverDoc = 'fn main():\n    let r = Ok(42)\n    let v = r.unwrap()\n    let p = Err("bad")';
    expect(resolveHoverInfo(resultHoverDoc, resultHoverDoc.indexOf('unwrap') + 2, [], 'core')?.signature).toContain(
      'Result<Int, ?>.unwrap() -> Int',
    );
    expect(resolveHoverInfo(resultHoverDoc, resultHoverDoc.indexOf('Ok('), [], 'core')?.signature).toContain(
      'Ok(val)',
    );
    expect(resolveHoverInfo(resultHoverDoc, resultHoverDoc.indexOf('Err('), [], 'core')?.signature).toContain(
      'Err(err)',
    );

    const tryUnwrapDot = completeProfile('fn parse_buf(r: Result<Bytes, str>):\n    let b = r?\n    b.¦');
    expect(optionLabels(tryUnwrapDot)).toEqual(
      expect.arrayContaining(['len', 'is_empty', 'get', 'push', 'as_slice', 'as_bytes', 'split_at_checked']),
    );

    // 3. Bytes:: static completion/hover and Bytes dot completion
    const bytesStatic = completeProfile('fn main():\n    Bytes::¦');
    expect(optionLabels(bytesStatic)).toEqual(expect.arrayContaining(['new', 'from', 'from_static']));
    const bytesHoverDoc = 'fn main():\n    let b = Bytes::new()\n    let s = Bytes::from_static("hi")\n    b.as_slice()';
    expect(resolveHoverInfo(bytesHoverDoc, bytesHoverDoc.indexOf('new'), [], 'core')?.signature).toBe(
      'Bytes::new() -> Bytes',
    );
    expect(resolveHoverInfo(bytesHoverDoc, bytesHoverDoc.indexOf('from_static') + 2, [], 'core')?.signature).toBe(
      'Bytes::from_static(s: str) -> Bytes',
    );
    expect(resolveHoverInfo(bytesHoverDoc, bytesHoverDoc.indexOf('as_slice') + 2, [], 'core')?.signature).toBe(
      'Bytes.as_slice() -> [u8]',
    );

    // 4. Sized integer methods (`u32`, `usize`, Core `i64`, etc.) without cluttering AoC `Int` (`['chr']`)
    const u32Dot = completeProfile('fn calc(x: u32):\n    x.¦');
    expect(optionLabels(u32Dot)).toEqual(
      expect.arrayContaining(['checked_add', 'checked_div', 'checked_rem', 'wrapping_add', 'saturating_add']),
    );
    expect(optionLabels(u32Dot)).not.toContain('div_trunc');
    expect(optionLabels(u32Dot)).not.toContain('rem_trunc');
    const i32Dot = completeProfile('fn calc(x: i32):\n    x.¦');
    expect(optionLabels(i32Dot)).toEqual(
      expect.arrayContaining(['checked_div', 'checked_rem', 'div_trunc', 'rem_trunc']),
    );
    const coreI64Dot = completeProfile('fn calc(x: i64):\n    x.¦');
    expect(optionLabels(coreI64Dot)).toEqual(
      expect.arrayContaining([
        'chr',
        'checked_add',
        'checked_sub',
        'checked_mul',
        'checked_div',
        'checked_rem',
        'wrapping_add',
        'saturating_add',
        'div_trunc',
        'rem_trunc',
      ]),
    );
    const coreStrDot = completeProfile('fn calc(s: Str):\n    s.¦');
    expect(optionLabels(coreStrDot)).toEqual(expect.arrayContaining(['as_bytes', 'as_str']));
    const u32HoverDoc = 'fn calc(x: u32):\n    x.checked_add(1)';
    expect(resolveHoverInfo(u32HoverDoc, u32HoverDoc.indexOf('checked_add') + 2, [], 'core')?.signature).toContain(
      'u32.checked_add',
    );
    const intOnly = completeAt('part1:\n    x = 42\n    x.|');
    expect(optionLabels(intOnly)).toEqual(['chr']);

    // 5. Nominal `struct` + `impl` field and method completion & hover
    const structDoc = [
      'struct Pt { x: i32, y: i32 }',
      'impl Pt:',
      '    fn norm(self) -> i32:',
      '        self.x + self.y',
      'fn main():',
      '    let p = Pt { x: 1, y: 2 }',
      '    p.¦',
    ].join('\n');
    const ptDot = completeProfile(structDoc);
    expect(optionLabels(ptDot)).toEqual(expect.arrayContaining(['x', 'y', 'norm']));
    const ptHoverDoc = structDoc.replace('p.¦', 'p.norm()');
    expect(resolveHoverInfo(ptHoverDoc, ptHoverDoc.indexOf('p.norm') + 3, [], 'core')?.signature).toBe(
      'Pt.norm() -> i32',
    );

    // 6. Profile-aware completion & hover (`core` hides AoC builtins unless `import std::aoc::*`)
    const coreStandalone = completeProfile('fn main():\n    bf¦', 'core');
    expect(optionLabels(coreStandalone)).not.toContain('bfs');
    expect(optionLabels(coreStandalone)).not.toContain('common');

    const coreKeywords = completeProfile('im¦', 'core');
    expect(optionLabels(coreKeywords)).toContain('import');

    const coreWithAocImport = completeProfile('import std::aoc::*\nfn main():\n    bf¦', 'core');
    expect(optionLabels(coreWithAocImport)).toContain('bfs');

    const aocBfsHover = resolveHoverInfo('fn main():\n    bfs', 18, [], 'core');
    expect(aocBfsHover?.description).toContain('import std::aoc::*');

    const aocStandalone = completeProfile('fn main():\n    bf¦', 'aoc');
    expect(optionLabels(aocStandalone)).toContain('bfs');
  });

  it('К-11: nested generics (`>>`), optional generics (`int?>`), default params, expr `<`, and spaced `impl <T>` parse cleanly', () => {
    // 1. Nested `>>` (`List<List<int>>`) followed by `VisScene` parameter
    const nestedDoc = [
      'use vis',
      'common:',
      '    fn draw(grid: List<List<int>>, sc: VisScene):',
      '        sc.|',
    ].join('\n');
    const nestedComp = completeAt(nestedDoc, []);
    const nestedLabels = optionLabels(nestedComp);
    expect(nestedLabels).toContain('point');
    expect(nestedLabels).toContain('step');
    expect(nestedLabels).not.toContain('append');
    expect(nestedLabels).toHaveLength(20);
    const nestedHoverDoc = nestedDoc.replace('sc.|', 'sc.step()');
    expect(resolveHoverInfo(nestedHoverDoc, nestedHoverDoc.indexOf('sc.step') + 1, [], 'aoc')?.signature).toBe(
      'sc: VisScene',
    );

    // 2. Sibling: optional element inside generic (`List<int?>` and `Dict<List<int?>, List<List<int>>>`)
    const optGenericDoc = [
      'use vis',
      'common:',
      '    fn draw(xs: List<int?>, m: Dict<List<int?>, List<List<int>>>, sc: VisScene):',
      '        sc.|',
    ].join('\n');
    expect(optionLabels(completeAt(optGenericDoc, []))).toHaveLength(20);
    expect(optionLabels(completeAt(optGenericDoc, []))).toContain('point');

    // 3. Default-valued annotated parameter + qualified `vis::VisScene` & `std::vis::VisScene` + aliased `v::VisScene`
    const defaultParamDoc = [
      'use vis as v',
      'common:',
      '    fn draw(grid: List<List<int>> = [], flag: bool = a < b, sc: v::VisScene, s2: std::vis::VisScene):',
      '        sc.|',
    ].join('\n');
    expect(optionLabels(completeAt(defaultParamDoc, []))).toHaveLength(20);
    expect(optionLabels(completeAt(defaultParamDoc.replace('sc.|', 's2.|'), []))).toHaveLength(20);

    // 4. Function types with nested generics (`parseAocType`)
    expect(formatAocType(parseAocType('fn(List<List<int>>, List<int?>) -> VisScene'))).toBe(
      '(List<List<Int>>, List<Int?>) -> VisScene',
    );
    expect(formatAocType(parseAocType('Dict<List<int?>, List<List<int>>>'))).toBe(
      'Dict<List<Int?>, List<List<Int>>>',
    );
    expect(formatAocType(parseAocType('Result<List<List<int>>, Str>'))).toBe(
      'Result<List<List<Int>>, Str>',
    );

    // 5. Expression splitting with `<`, `<=`, `<<` must not treat `<` as an unclosed generic bracket
    const exprCmpDoc = [
      'part1:',
      '    t = (1 < 2, "abc")',
      '    a, s = t',
      '    s.|',
    ].join('\n');
    expect(optionLabels(completeAt(exprCmpDoc, []))).toContain('lines');

    // 6. Spaced `impl <T> Pair<List<T>>:` + generic method with tuple return `-> (int, int)`
    const genericImplDoc = [
      'struct Pair<T>:',
      '    first: T',
      'impl <T> Pair<List<T>>:',
      '    fn coords<U>(self, other: List<List<U>>) -> (int, int):',
      '        return (0, 0)',
      'fn main():',
      '    let p = Pair { first: [1] }',
      '    p.|',
    ].join('\n');
    const genericImplLabels = optionLabels(completeAt(genericImplDoc, [], false, 'core'));
    expect(genericImplLabels).toEqual(expect.arrayContaining(['first', 'coords']));
    const implHoverDoc = genericImplDoc.replace('p.|', 'p.coords([])');
    expect(
      resolveHoverInfo(implHoverDoc, implHoverDoc.indexOf('coords([])') + 2, [], 'core')?.signature,
    ).toBe('Pair.coords(other: List<List<U>>) -> (int, int)');
  });
});

it('suggests catalogue functions and infers Unicode character ranges', () => {
  for (const profile of ['aoc','core'] as const) {
    expect(optionLabels(completeAt('log2|',[],true,profile))).toContain('log2');
  }
  for(const expr of ["'а'..='я'", "range('A','Z',2)"]){
    const src = `part1:\n    for c in ${expr}:\n        print(c)`;
    expect(resolveHoverInfo(src,src.lastIndexOf('c'),[])?.signature).toBe('c: Char');
  }
});

it('matches the compiler math catalogue',()=>{
  const text = readFileSync(resolve(__dirname,'../../../aoclang-core/src/math.rs'),'utf8');
  const entries = [...text.matchAll(/^\s*"(\w+)"\(([^)]*)\) -> (\w+) = .*?, "(.*?)";/gm)];
  expect(MATH_FUNCTIONS).toEqual(entries.map(row=>row.slice(1)));
});
