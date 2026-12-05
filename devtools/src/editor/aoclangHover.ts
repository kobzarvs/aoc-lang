import { hoverTooltip, type Tooltip } from '@codemirror/view';
import { BUILTIN_BY_NAME } from '../core/advisor/builtinsCatalog';
import type { WasmSymbolInfo } from '../core/domain/schemas';
import {
  buildTypeEnvironment,
  detectCursorScope,
  extractPipeContext,
  extractReceiverBeforeDot,
  findMemberDocForType,
  formatAocType,
  isInsideCommentOrString,
  isSymbolVisibleInScope,
  resolveReceiverType,
  symbolScopePriority,
  unwrapOpt,
} from './typeResolver';

export interface HoverInfo {
  from: number;
  to: number;
  signature: string;
  description: string;
}

export function resolveHoverInfo(
  docText: string,
  pos: number,
  symbols: readonly WasmSymbolInfo[],
): HoverInfo | null {
  if (isInsideCommentOrString(docText, pos)) return null;

  const lineStart = docText.lastIndexOf('\n', pos - 1) + 1;
  const lineEndRaw = docText.indexOf('\n', pos);
  const lineEnd = lineEndRaw < 0 ? docText.length : lineEndRaw;
  const text = docText.slice(lineStart, lineEnd);
  const offset = pos - lineStart;

  let start = offset;
  let end = offset;
  while (start > 0 && /[A-Za-z0-9_!]/.test(text[start - 1] ?? '')) start -= 1;
  while (end < text.length && /[A-Za-z0-9_!]/.test(text[end] ?? '')) end += 1;
  if (start === end) return null;

  const token = text.slice(start, end);
  const scope = detectCursorScope(docText, lineStart + start);

  // 1. Member hover: `<receiver>.<token>`
  if (start > 0 && text[start - 1] === '.' && (start < 2 || text[start - 2] !== '.')) {
    const extracted = extractReceiverBeforeDot(text.slice(0, start - 1));
    if (extracted) {
      const receiverType = resolveReceiverType(
        docText,
        lineStart + start - 1,
        extracted.receiverExpr,
        symbols,
        scope,
      );
      if (extracted.receiverExpr === 'Ray' && token === 'through' && receiverType.kind === 'Unknown') {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: 'Ray.through(a, b) -> Ray | Ray3',
          description: 'Создаёт луч из точки a, проходящий через точку b (dir = b - a).',
        };
      }
      const exactMember = findMemberDocForType(receiverType, token);
      const unwrappedMember =
        !exactMember && token.endsWith('!')
          ? findMemberDocForType(receiverType, token.slice(0, -1))
          : null;
      const member = exactMember ?? unwrappedMember;
      if (member) {
        return {
          from: lineStart + start,
          to: lineStart + (unwrappedMember ? end - 1 : end),
          signature: member.signature,
          description: member.doc.mutates
            ? `${member.doc.summaryRu} (изменяет на месте)`
            : member.doc.summaryRu,
        };
      }
    }
    return null;
  }

  // 1b. Pipe UFCS step hover: `<lhs> |> <token>` (excluding `it`, which resolves below as a typed topic)
  if (token !== 'it') {
    const pipeCtx = extractPipeContext(docText, lineStart + end, symbols, scope);
    if (pipeCtx && pipeCtx.partial === token) {
      // User-defined `fn` or `Func`-typed variable takes precedence over UFCS members
      let bestCallable: WasmSymbolInfo | null = null;
      let bestCallablePrio = -1;
      for (const sym of symbols) {
        if (sym.name !== token) continue;
        if (!isSymbolVisibleInScope(sym, scope)) continue;
        if (sym.kind !== 'fn' && !sym.detail.includes('->')) continue;
        const prio = symbolScopePriority(sym, scope);
        if (prio > bestCallablePrio) {
          bestCallablePrio = prio;
          bestCallable = sym;
        }
      }
      if (bestCallable) {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: `${bestCallable.name}: ${bestCallable.detail}`,
          description: `${bestCallable.ru_type} · секция ${bestCallable.scope}`,
        };
      }

      const unwrappedIn = unwrapOpt(pipeCtx.stepInputType).type;
      const followedByParen = /^\s*\(/.test(text.slice(end));
      const isZeroArgMaskBuiltin =
        !followedByParen &&
        (token === 'find' || token === 'any' || token === 'all' || token === 'count') &&
        unwrappedIn.kind === 'List' &&
        unwrappedIn.item.kind === 'Bool';

      if (!isZeroArgMaskBuiltin && unwrappedIn.kind !== 'Unknown') {
        const member = findMemberDocForType(pipeCtx.stepInputType, token);
        if (member) {
          return {
            from: lineStart + start,
            to: lineStart + end,
            signature: member.signature,
            description: member.doc.mutates
              ? `${member.doc.summaryRu} (изменяет на месте)`
              : member.doc.summaryRu,
          };
        }
      }

      const builtin = BUILTIN_BY_NAME.get(token);
      if (builtin) {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: builtin.signature,
          description: builtin.summaryRu,
        };
      }
      if (unwrappedIn.kind === 'Unknown') {
        const member = findMemberDocForType(pipeCtx.stepInputType, token);
        if (member) {
          return {
            from: lineStart + start,
            to: lineStart + end,
            signature: member.signature,
            description: member.doc.summaryRu,
          };
        }
      }
    }
  }

  // 2. Scope-aware local/WASM symbol hover
  let bestSym: WasmSymbolInfo | null = null;
  let bestPriority = -1;
  for (const sym of symbols) {
    if (sym.name !== token) continue;
    if (!isSymbolVisibleInScope(sym, scope)) continue;
    const prio = symbolScopePriority(sym, scope);
    if (prio > bestPriority) {
      bestPriority = prio;
      bestSym = sym;
    }
  }
  if (bestSym) {
    return {
      from: lineStart + start,
      to: lineStart + end,
      signature: `${bestSym.name}: ${bestSym.detail}`,
      description: `${bestSym.ru_type} · секция ${bestSym.scope}`,
    };
  }

  // 3. Fallback to synchronous local inference (for newly typed variables before lint finishes)
  const { env } = buildTypeEnvironment(docText, lineStart + end, symbols, scope);
  const inferred = env.get(token);
  if (inferred && inferred.kind !== 'Unknown') {
    const formatted = formatAocType(inferred);
    return {
      from: lineStart + start,
      to: lineStart + end,
      signature: `${token}: ${formatted}`,
      description: scope.section
        ? `переменная типа ${formatted} · секция ${scope.section}`
        : `переменная типа ${formatted}`,
    };
  }

  // 4. Standalone builtin / keyword hover
  const builtin = BUILTIN_BY_NAME.get(token);
  if (builtin) {
    return {
      from: lineStart + start,
      to: lineStart + end,
      signature: builtin.signature,
      description: builtin.summaryRu,
    };
  }

  return null;
}

export function createAoclangHover(getSymbols: () => WasmSymbolInfo[]) {
  return hoverTooltip((view, pos): Tooltip | null => {
    const info = resolveHoverInfo(view.state.doc.toString(), pos, getSymbols());
    if (!info) return null;

    return {
      pos: info.from,
      end: info.to,
      above: true,
      create() {
        const dom = document.createElement('div');
        dom.className = 'aoc-cm-hover';

        const header = document.createElement('div');
        header.className = 'aoc-cm-hover-sig';
        header.textContent = info.signature;
        dom.appendChild(header);

        const body = document.createElement('div');
        body.className = 'aoc-cm-hover-desc';
        body.textContent = info.description;
        dom.appendChild(body);

        return { dom };
      },
    };
  });
}
