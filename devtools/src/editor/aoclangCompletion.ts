import {
  autocompletion,
  snippetCompletion,
  type Completion,
  type CompletionContext,
  type CompletionResult,
} from '@codemirror/autocomplete';
import type { EditorView } from '@codemirror/view';
import { AOCLANG_BUILTINS } from '../core/advisor/builtinsCatalog';
import type { MemberDoc, WasmSymbolInfo } from '../core/domain/schemas';
import {
  buildTypeEnvironment,
  detectCursorScope,
  extractDotContext,
  formatAocType,
  getMembersForType,
  isInsideCommentOrString,
  isSymbolVisibleInScope,
  receiverSectionLabel,
  resolveReceiverType,
  symbolScopePriority,
} from './typeResolver';

const STATIC_COMPLETIONS: Completion[] = AOCLANG_BUILTINS.filter((doc) => doc.kind !== 'method').map(
  (doc) => {
    if (doc.kind === 'snippet' && doc.snippet) {
      return snippetCompletion(doc.snippet, {
        label: doc.name,
        type: 'keyword',
        detail: doc.signature,
        info: doc.summaryRu,
        boost: 5,
      });
    }
    const cmType =
      doc.kind === 'fn' ? 'function' : doc.kind === 'const' ? 'constant' : 'keyword';
    return {
      label: doc.name,
      type: cmType,
      detail: doc.signature,
      info: doc.summaryRu,
    };
  },
);

function createMemberApply(
  doc: MemberDoc,
): string | ((view: EditorView, completion: Completion, from: number, to: number) => void) {
  if (doc.kind === 'property') {
    return doc.name;
  }
  return (view, _completion, from, to) => {
    const nextChar = view.state.doc.sliceString(to, to + 1);
    if (nextChar === '(') {
      view.dispatch({
        changes: { from, to, insert: doc.name },
        selection: { anchor: from + doc.name.length },
      });
      return;
    }
    const insert = `${doc.name}()`;
    const cursorPos =
      doc.takesArgs === 'none' ? from + insert.length : from + doc.name.length + 1;
    view.dispatch({
      changes: { from, to, insert },
      selection: { anchor: cursorPos },
    });
  };
}

export function aoclangCompletionSource(
  context: CompletionContext,
  getSymbols: () => WasmSymbolInfo[],
): CompletionResult | null {
  const docText = context.state.doc.toString();
  const pos = context.pos;

  if (isInsideCommentOrString(docText, pos)) return null;

  const scope = detectCursorScope(docText, pos);
  const wasmSymbols = getSymbols();

  // 1. Context-aware member completion after `.`
  const dot = extractDotContext(docText, pos);
  if (dot) {
    // Avoid interrupting float literals (`3.14`) or range typing (`0..10`) unless explicit or letters typed
    if (dot.isBareNumberLiteral && dot.partial.length === 0 && !context.explicit) {
      return null;
    }

    const receiverType = resolveReceiverType(docText, pos, dot.receiverExpr, wasmSymbols, scope);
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
    const { resolvedReceiver, wasOpt, members } = getMembersForType(receiverType);
    if (members.length === 0) return null;

    const baseHeader = receiverSectionLabel(resolvedReceiver);
    const sectionHeader = wasOpt ? `${baseHeader} (нужна проверка null или !)` : baseHeader;

    const options: Completion[] = members.map((m) => ({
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

  // 2. Scope-aware standalone completion (variables, functions, builtins, keywords, snippets)
  const word = context.matchBefore(/[A-Za-z_][A-Za-z0-9_]*!?/);
  if (!word) return null;
  if (word.from === word.to && !context.explicit) return null;

  const bestDynamic = new Map<string, { priority: number; option: Completion }>();
  for (const sym of wasmSymbols) {
    if (!isSymbolVisibleInScope(sym, scope)) continue;
    const priority = symbolScopePriority(sym, scope);
    const prev = bestDynamic.get(sym.name);
    if (prev && prev.priority > priority) continue;
    bestDynamic.set(sym.name, {
      priority,
      option: {
        label: sym.name,
        type: sym.kind === 'fn' ? 'function' : sym.kind === 'const' ? 'constant' : 'variable',
        detail: `${sym.detail} (${sym.scope})`,
        info: sym.ru_type,
        boost: 10 + priority,
      },
    });
  }

  // Also surface freshly typed local bindings before WASM debounce settles
  const { env } = buildTypeEnvironment(docText, pos, wasmSymbols, scope);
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

  const dynamicOptions = Array.from(bestDynamic.values()).map((entry) => entry.option);

  return {
    from: word.from,
    options: [...dynamicOptions, ...STATIC_COMPLETIONS],
    validFor: /^[A-Za-z0-9_!]*$/,
  };
}

export function createAoclangCompletion(getSymbols: () => WasmSymbolInfo[]) {
  return autocompletion({
    activateOnTyping: true,
    activateOnTypingDelay: 50,
    override: [(context) => aoclangCompletionSource(context, getSymbols)],
  });
}
