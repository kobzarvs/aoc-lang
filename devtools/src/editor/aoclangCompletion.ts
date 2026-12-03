import {
  autocompletion,
  snippetCompletion,
  type Completion,
  type CompletionContext,
  type CompletionResult,
} from '@codemirror/autocomplete';
import { AOCLANG_BUILTINS } from '../core/advisor/builtinsCatalog';
import type { WasmSymbolInfo } from '../core/domain/schemas';

const STATIC_COMPLETIONS: Completion[] = AOCLANG_BUILTINS.map((doc) => {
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
    doc.kind === 'fn'
      ? 'function'
      : doc.kind === 'method'
        ? 'method'
        : doc.kind === 'const'
          ? 'constant'
          : 'keyword';
  return {
    label: doc.name,
    type: cmType,
    detail: doc.signature,
    info: doc.summaryRu,
  };
});

export function createAoclangCompletion(getSymbols: () => WasmSymbolInfo[]) {
  return autocompletion({
    override: [
      (context: CompletionContext): CompletionResult | null => {
        const word = context.matchBefore(/[A-Za-z_][A-Za-z0-9_]*!?/);
        if (!word) return null;
        if (word.from === word.to && !context.explicit) return null;

        const dynamicOptions: Completion[] = getSymbols().map((sym) => ({
          label: sym.name,
          type: sym.kind === 'fn' ? 'function' : sym.kind === 'const' ? 'constant' : 'variable',
          detail: `${sym.detail} (${sym.scope})`,
          info: sym.ru_type,
          boost: 10,
        }));

        return {
          from: word.from,
          options: [...dynamicOptions, ...STATIC_COMPLETIONS],
          validFor: /^[A-Za-z0-9_!]*$/,
        };
      },
    ],
  });
}
