import {
  autocompletion,
  snippetCompletion,
  type Completion,
  type CompletionContext,
  type CompletionResult,
} from '@codemirror/autocomplete';
import type { EditorView } from '@codemirror/view';
import {
  AOCLANG_BUILTINS,
  VIS_FUNCTION_BY_NAME,
  VIS_MODULE_FUNCTIONS,
  formatVisDocWithKwargs,
} from '../core/advisor/builtinsCatalog';
import type {
  BuiltinDoc,
  CompileProfile,
  MemberDoc,
  WasmSymbolInfo,
} from '../core/domain/schemas';
import {
  buildTypeEnvironment,
  collectNominalMembers,
  detectCursorScope,
  extractDotContext,
  extractPipeContext,
  formatAocType,
  getMembersForType,
  isInsideCommentOrString,
  isSymbolVisibleInScope,
  receiverSectionLabel,
  resolveReceiverType,
  symbolScopePriority,
  unwrapOpt,
  type ResolvedMember,
} from './typeResolver';

interface StaticCompletionEntry {
  doc: BuiltinDoc;
  option: Completion;
}

const STATIC_COMPLETION_ENTRIES: StaticCompletionEntry[] = AOCLANG_BUILTINS.filter(
  (doc) => doc.kind !== 'method',
).map((doc) => {
  if (doc.kind === 'snippet' && doc.snippet) {
    return {
      doc,
      option: snippetCompletion(doc.snippet, {
        label: doc.name,
        type: 'keyword',
        detail: doc.signature,
        info: doc.summaryRu,
        boost: 5,
      }),
    };
  }
  const cmType =
    doc.kind === 'fn' ? 'function' : doc.kind === 'const' ? 'constant' : 'keyword';
  return {
    doc,
    option: {
      label: doc.name,
      type: cmType,
      detail: doc.signature,
      info: doc.summaryRu,
    },
  };
});

const AOC_PROLOGUE_ONLY_DECLS = new Set([
  'import',
  'use',
  'use vis',
  'import vis',
  'extern',
  'program!',
  'module!',
  'tests!',
]);

const SECTION_TYPE_KEYWORDS = new Set(['pub', 'struct', 'enum', 'impl', 'type']);

function isBuiltinVisibleInProfile(
  doc: BuiltinDoc,
  profile: CompileProfile,
  hasStdAocImport: boolean,
  inAocSection: boolean,
  sectionTopLevel: boolean,
): boolean {
  const docProfile = doc.profile ?? 'std';
  if (profile === 'core') {
    if (docProfile === 'aoc' && !hasStdAocImport) return false;
    return true;
  }
  if (inAocSection && SECTION_TYPE_KEYWORDS.has(doc.name)) return sectionTopLevel;
  // Default 'aoc' profile
  if (inAocSection && docProfile === 'core' && AOC_PROLOGUE_ONLY_DECLS.has(doc.name)) {
    return false;
  }
  return true;
}

function createCallableApply(
  name: string,
  takesArgs: 'none' | 'optional' | 'required' | undefined,
): (view: EditorView, completion: Completion, from: number, to: number) => void {
  return (view, _completion, from, to) => {
    const nextChar = view.state.doc.sliceString(to, to + 1);
    if (nextChar === '(') {
      view.dispatch({
        changes: { from, to, insert: name },
        selection: { anchor: from + name.length },
      });
      return;
    }
    const insert = `${name}()`;
    const cursorPos = takesArgs === 'none' ? from + insert.length : from + name.length + 1;
    view.dispatch({
      changes: { from, to, insert },
      selection: { anchor: cursorPos },
    });
  };
}

function createMemberApply(
  doc: MemberDoc,
): string | ((view: EditorView, completion: Completion, from: number, to: number) => void) {
  if (doc.kind === 'property') {
    return doc.name;
  }
  return createCallableApply(doc.name, doc.takesArgs);
}

function buildVisModuleCompletions(moduleLabel: string): Completion[] {
  return VIS_MODULE_FUNCTIONS.map((fn) => ({
    label: fn.name,
    type: 'function',
    detail: `${fn.params} -> ${fn.returnType}`,
    info: formatVisDocWithKwargs(fn),
    section: `Визуализация · ${moduleLabel}`,
    boost: fn.boost,
    apply: createCallableApply(fn.name, fn.takesArgs),
  }));
}

function createPipeMemberApply(
  doc: MemberDoc,
): string | ((view: EditorView, completion: Completion, from: number, to: number) => void) {
  if (doc.kind === 'property' || doc.takesArgs === 'none') {
    return doc.name;
  }
  return createMemberApply(doc);
}

export function aoclangCompletionSource(
  context: CompletionContext,
  getSymbols: () => WasmSymbolInfo[],
  profile: CompileProfile = 'aoc',
): CompletionResult | null {
  const docText = context.state.doc.toString();
  const pos = context.pos;

  if (isInsideCommentOrString(docText, pos)) return null;

  const scope = detectCursorScope(docText, pos);
  const wasmSymbols = getSymbols();
  const hasStdAocImport = /\b(?:import|use)\s+std::aoc\b/.test(docText);
  const inAocSection = scope.section !== null;
  const { env, visImports } = buildTypeEnvironment(docText, pos, wasmSymbols, scope, profile);
  const visibleStaticCompletions = STATIC_COMPLETION_ENTRIES.filter((entry) =>
    isBuiltinVisibleInProfile(entry.doc, profile, hasStdAocImport, inAocSection, Boolean(scope.atSectionTopLevel)),
  ).map((entry) => entry.option);

  // 0. Prologue import/use target completion (`use |`, `import v|`, `use std::|`, `use vis::{|}`)
  const lineStart = docText.lastIndexOf('\n', pos - 1) + 1;
  const linePrefix = docText.slice(lineStart, pos);
  if (!inAocSection || profile === 'core') {
    const visListImportMatch = linePrefix.match(
      /^\s*(?:pub\s+)?(?:use|import)\s+(?:std::)?vis(?:::|\.)\{[^}]*?([A-Za-z0-9_]*)$/,
    );
    if (visListImportMatch) {
      const partial = visListImportMatch[1] ?? '';
      return {
        from: pos - partial.length,
        options: [{ label: 'VisScene', type: 'type' }, ...VIS_MODULE_FUNCTIONS.map((fn) => ({
          label: fn.name,
          type: 'function',
          detail: `${fn.params} -> ${fn.returnType}`,
          info: formatVisDocWithKwargs(fn),
          section: 'Визуализация · std::vis',
          boost: fn.boost,
        }))],
        validFor: /^[A-Za-z0-9_]*$/,
      };
    }

    const stdModImportMatch = linePrefix.match(/^\s*(?:pub\s+)?(?:use|import)\s+std::([A-Za-z0-9_]*)$/);
    if (stdModImportMatch) {
      const partial = stdModImportMatch[1] ?? '';
      return {
        from: pos - partial.length,
        options: [
          {
            label: 'vis',
            type: 'namespace',
            detail: 'std::vis',
            info: 'Встроенный модуль интерактивной визуализации (сцены, шаги, 2D-геометрия, сетки, графы, диаграммы).',
            boost: 25,
          },
          {
            label: 'aoc::*',
            type: 'namespace',
            detail: 'std::aoc::*',
            info: 'Прелюдия алгоритмов и коллекций AoC для профиля Core.',
            boost: 20,
          },
        ],
        validFor: /^[A-Za-z0-9_]*$/,
      };
    }

    const bareModImportMatch = linePrefix.match(/^\s*(?:pub\s+)?(?:use|import)\s+([A-Za-z0-9_]*)$/);
    if (bareModImportMatch) {
      const partial = bareModImportMatch[1] ?? '';
      if (partial.length > 0 || context.explicit) {
        return {
          from: pos - partial.length,
          options: [
            {
              label: 'vis',
              type: 'namespace',
              detail: 'std::vis',
              info: 'Встроенный модуль интерактивной визуализации (сцены, шаги, 2D-геометрия, сетки, графы, диаграммы).',
              boost: 25,
            },
            {
              label: 'std::vis',
              type: 'namespace',
              detail: 'std::vis',
              info: 'Полный путь к модулю интерактивной визуализации std::vis.',
              boost: 22,
            },
          ],
          validFor: /^[A-Za-z0-9_]*$/,
        };
      }
    }
  }

  // 1. Context-aware member completion after `.`
  const dot = extractDotContext(docText, pos);
  if (dot) {
    // Avoid interrupting float literals (`3.14`) or range typing (`0..10`) unless explicit or letters typed
    if (dot.isBareNumberLiteral && dot.partial.length === 0 && !context.explicit) {
      return null;
    }

    // Imported `vis.` (or aliased `v.`) module completions
    const shadowedByLocal = env.get(dot.receiverExpr);
    const isShadowed = shadowedByLocal !== undefined && shadowedByLocal.kind !== 'Unknown';
    if (!isShadowed && visImports.moduleAliases.has(dot.receiverExpr)) {
      return {
        from: dot.from,
        options: buildVisModuleCompletions(dot.receiverExpr),
        validFor: /^[A-Za-z0-9_!]*$/,
      };
    }
    // Gate unimported `vis.` when `vis` is neither imported nor bound as a local variable/symbol
    if (
      dot.receiverExpr === 'vis' &&
      !visImports.moduleAliases.has('vis') &&
      !isShadowed &&
      !wasmSymbols.some((s) => s.name === 'vis' && isSymbolVisibleInScope(s, scope))
    ) {
      return null;
    }

    const receiverType = resolveReceiverType(docText, pos, dot.receiverExpr, wasmSymbols, scope, profile);
    if (dot.receiverExpr === 'Ray' && receiverType.kind === 'Unknown') {
      const staticRayThrough: MemberDoc = {
        name: 'through',
        receiver: 'Ray',
        kind: 'method',
        params: '(a, b)',
        returnType: 'Ray | Ray3',
        takesArgs: 'required',
        summaryRu: 'Создаёт луч из точки a, проходящий через точку b (dir = b - a).',
      };
      return {
        from: dot.from,
        options: [
          {
            label: 'through',
            type: 'method',
            detail: '(a, b) -> Ray | Ray3',
            info: staticRayThrough.summaryRu,
            section: 'Конструктор луча · Ray',
            boost: 20,
            apply: createMemberApply(staticRayThrough),
          },
        ],
        validFor: /^[A-Za-z0-9_!]*$/,
      };
    }
    const { type: unwrappedReceiverType } = unwrapOpt(receiverType);
    const { resolvedReceiver, wasOpt, members } = getMembersForType(receiverType, profile);
    const nominalMembers: ResolvedMember[] =
      unwrappedReceiverType.kind === 'Struct' || unwrappedReceiverType.kind === 'Enum'
        ? collectNominalMembers(docText, unwrappedReceiverType.name)
        : [];
    const allMembers = [...nominalMembers, ...members];
    if (allMembers.length === 0) return null;

    const baseHeader =
      unwrappedReceiverType.kind === 'Struct'
        ? `Поля и методы · ${unwrappedReceiverType.name}`
        : unwrappedReceiverType.kind === 'Enum'
          ? `Методы · ${unwrappedReceiverType.name}`
          : receiverSectionLabel(resolvedReceiver);
    const sectionHeader = wasOpt ? `${baseHeader} (нужна проверка null или !)` : baseHeader;

    const options: Completion[] = allMembers.map((m) => ({
      label: m.doc.name,
      type: m.doc.kind === 'property' ? 'property' : 'method',
      detail: m.detail,
      info: m.doc.mutates ? `${m.doc.summaryRu} (изменяет на месте)` : m.doc.summaryRu,
      section: sectionHeader,
      boost: m.doc.boost ?? 0,
      apply: createMemberApply(m.doc),
    }));

    return {
      from: dot.from,
      options,
      validFor: /^[A-Za-z0-9_!]*$/,
    };
  }

  // 2. Context-aware UFCS completion right after a pipeline operator (`|>`, `|?>`, `|>>`, `|?>>`)
  const pipeCtx = extractPipeContext(docText, pos, wasmSymbols, scope, profile);
  if (pipeCtx) {
    if (pipeCtx.partial.length === 0 && !context.explicit) return null;
    const { resolvedReceiver, wasOpt, members } = getMembersForType(pipeCtx.stepInputType, profile);
    const baseHeader = receiverSectionLabel(resolvedReceiver);
    const sectionHeader =
      pipeCtx.op === '|>' && wasOpt ? `${baseHeader} (используйте |?> для Opt)` : baseHeader;

    const pipeMemberOptions: Completion[] =
      unwrapOpt(pipeCtx.stepInputType).type.kind !== 'Unknown'
        ? members.map((m) => ({
            label: m.doc.name,
            type: m.doc.kind === 'property' ? 'property' : 'method',
            detail: m.detail,
            info: m.doc.mutates ? `${m.doc.summaryRu} (изменяет на месте)` : m.doc.summaryRu,
            section: sectionHeader,
            boost: 25 + (m.doc.boost ?? 0),
            apply: createPipeMemberApply(m.doc),
          }))
        : [];
    const memberNames = new Set(pipeMemberOptions.map((o) => o.label));

    const fnAndConstOptions: Completion[] = [];
    const seenDyn = new Set<string>();
    for (const sym of wasmSymbols) {
      if (!isSymbolVisibleInScope(sym, scope)) continue;
      if (sym.kind !== 'fn' && !sym.detail.includes('->')) continue;
      if (seenDyn.has(sym.name)) continue;
      seenDyn.add(sym.name);
      fnAndConstOptions.push({
        label: sym.name,
        type: 'function',
        detail: `${sym.detail} (${sym.scope})`,
        info: sym.ru_type,
        boost: 30,
      });
    }

    const itFormatted = formatAocType(pipeCtx.stepInputType);
    const itOption: Completion = {
      label: 'it',
      type: 'keyword',
      detail: itFormatted !== '?' ? `it: ${itFormatted}` : 'lhs |> expr(it)',
      info:
        itFormatted !== '?'
          ? `текущее значение шага конвейера типа ${itFormatted}`
          : 'Текущее значение шага конвейера (|>, |?>, |>>, |?>>).',
      boost: 28,
    };

    const staticPipeOptions = visibleStaticCompletions.filter(
      (opt) =>
        opt.label !== 'it' &&
        !memberNames.has(opt.label) &&
        !seenDyn.has(opt.label) &&
        opt.type === 'function',
    );

    return {
      from: pipeCtx.from,
      options: [itOption, ...pipeMemberOptions, ...fnAndConstOptions, ...staticPipeOptions],
      validFor: /^[A-Za-z0-9_!]*$/,
    };
  }

  // 2.5 Static path completion (`vis::scene`, `std::vis::scene`, `Bytes::new`, `Bytes::from`)
  const pathMatch = context.matchBefore(/((?:std::)?[A-Za-z_][A-Za-z0-9_]*)::([A-Za-z0-9_]*)$/);
  if (pathMatch) {
    const [, typePath, memberPrefix] =
      pathMatch.text.match(/^((?:std::)?[A-Za-z_][A-Za-z0-9_]*)::([A-Za-z0-9_]*)$/) ?? [];
    const fromPos = pathMatch.to - (memberPrefix?.length ?? 0);
    if (typePath) {
      const existingPathVar = env.get(typePath);
      const isShadowed = existingPathVar !== undefined && existingPathVar.kind !== 'Unknown';
      if (
        (!isShadowed && visImports.moduleAliases.has(typePath)) ||
        (typePath === 'std::vis' && visImports.hasVisImport)
      ) {
        return {
          from: fromPos,
          options: buildVisModuleCompletions(typePath),
          validFor: /^[A-Za-z0-9_]*$/,
        };
      }
      if (typePath === 'vis' || typePath === 'std::vis') {
        return null;
      }
    }
    if (typePath === 'Bytes') {
      return {
        from: fromPos,
        options: [
          {
            label: 'new',
            type: 'method',
            detail: '() -> Bytes',
            info: 'Создаёт пустой байтовый буфер Bytes.',
            section: 'Байтовый буфер · Bytes',
            boost: 20,
            apply: createMemberApply({
              name: 'new',
              receiver: 'Bytes',
              kind: 'method',
              params: '()',
              returnType: 'Bytes',
              takesArgs: 'none',
              summaryRu: 'Создаёт пустой байтовый буфер Bytes.',
            }),
          },
          {
            label: 'from',
            type: 'method',
            detail: '(s_or_bytes) -> Bytes',
            info: 'Создаёт Bytes из строки или последовательности байтов.',
            section: 'Байтовый буфер · Bytes',
            boost: 19,
            apply: createMemberApply({
              name: 'from',
              receiver: 'Bytes',
              kind: 'method',
              params: '(src)',
              returnType: 'Bytes',
              takesArgs: 'required',
              summaryRu: 'Создаёт Bytes из строки или последовательности байтов.',
            }),
          },
          {
            label: 'from_static',
            type: 'method',
            detail: '(s: str) -> Bytes',
            info: 'Создаёт Bytes из статического строкового литерала (zero-copy в Core/no_std).',
            section: 'Байтовый буфер · Bytes',
            boost: 18,
            apply: createMemberApply({
              name: 'from_static',
              receiver: 'Bytes',
              kind: 'method',
              params: '(s)',
              returnType: 'Bytes',
              takesArgs: 'required',
              summaryRu: 'Создаёт Bytes из статического строкового литерала.',
            }),
          },
        ],
        validFor: /^[A-Za-z0-9_]*$/,
      };
    }
  }

  // 3. Scope-aware standalone completion (variables, functions, builtins, keywords, snippets)
  const word = context.matchBefore(/[A-Za-z_][A-Za-z0-9_]*!?/);
  if (!word) return null;
  if (word.from === word.to && !context.explicit) return null;

  const bestDynamic = new Map<string, { priority: number; option: Completion }>();
  for (const sym of wasmSymbols) {
    if (!isSymbolVisibleInScope(sym, scope)) continue;
    const priority = symbolScopePriority(sym, scope);
    const prev = bestDynamic.get(sym.name);
    if (prev && prev.priority > priority) continue;
    const symType =
      sym.kind === 'fn'
        ? 'function'
        : sym.kind === 'const'
          ? 'constant'
          : sym.kind === 'struct' || sym.kind === 'enum'
            ? 'type'
            : sym.kind === 'module'
              ? 'namespace'
              : 'variable';
    bestDynamic.set(sym.name, {
      priority,
      option: {
        label: sym.name,
        type: symType,
        detail: `${sym.detail} (${sym.scope})`,
        info: sym.ru_type,
        boost: 10 + priority,
      },
    });
  }

  // Also surface freshly typed local bindings before WASM debounce settles
  for (const [name, ty] of env.entries()) {
    if (bestDynamic.has(name)) continue;
    const formatted = formatAocType(ty);
    bestDynamic.set(name, {
      priority: 3,
      option: {
        label: name,
        type: 'variable',
        detail: scope.section ? `${formatted} (${scope.section})` : formatted,
        info: `локальная переменная типа ${formatted}`,
        boost: 12,
      },
    });
  }

  // Surface imported `vis` module aliases (`vis` or `as alias`) and selective/glob `vis` functions
  for (const alias of visImports.moduleAliases) {
    if (bestDynamic.has(alias)) continue;
    bestDynamic.set(alias, {
      priority: 2,
      option: {
        label: alias,
        type: 'namespace',
        detail: alias === 'vis' ? 'module std::vis' : 'module std::vis (alias)',
        info: 'Встроенный модуль интерактивной визуализации std::vis.',
        boost: 15,
      },
    });
  }
  for (const alias of visImports.sceneTypes) {
    if (!bestDynamic.has(alias)) {
      bestDynamic.set(alias, { priority: 2, option: { label: alias, type: 'type', detail: 'VisScene' } });
    }
  }
  for (const [localName, canonicalName] of visImports.directFns.entries()) {
    if (bestDynamic.has(localName)) continue;
    const visFn = VIS_FUNCTION_BY_NAME.get(canonicalName);
    if (!visFn) continue;
    bestDynamic.set(localName, {
      priority: 2,
      option: {
        label: localName,
        type: 'function',
        detail: `${visFn.params} -> ${visFn.returnType}`,
        info: formatVisDocWithKwargs(visFn),
        boost: 14,
        apply: createCallableApply(localName, visFn.takesArgs),
      },
    });
  }

  const dynamicOptions = Array.from(bestDynamic.values()).map((entry) => entry.option);
  const filteredStatic = bestDynamic.has('it')
    ? visibleStaticCompletions.filter((opt) => opt.label !== 'it')
    : visibleStaticCompletions;

  return {
    from: word.from,
    options: [...dynamicOptions, ...filteredStatic],
    validFor: /^[A-Za-z0-9_!]*$/,
  };
}

export function createAoclangCompletion(
  getSymbols: () => WasmSymbolInfo[],
  getProfile: () => CompileProfile = () => 'aoc',
) {
  return autocompletion({
    activateOnTyping: true,
    activateOnTypingDelay: 25,
    interactionDelay: 0,
    override: [(context) => aoclangCompletionSource(context, getSymbols, getProfile())],
  });
}
