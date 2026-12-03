import { hoverTooltip, type Tooltip } from '@codemirror/view';
import { BUILTIN_BY_NAME } from '../core/advisor/builtinsCatalog';
import type { WasmSymbolInfo } from '../core/domain/schemas';

export function createAoclangHover(getSymbols: () => WasmSymbolInfo[]) {
  return hoverTooltip((view, pos): Tooltip | null => {
    const line = view.state.doc.lineAt(pos);
    const offset = pos - line.from;
    const text = line.text;

    let start = offset;
    let end = offset;
    while (start > 0 && /[A-Za-z0-9_!]/.test(text[start - 1] ?? '')) start -= 1;
    while (end < text.length && /[A-Za-z0-9_!]/.test(text[end] ?? '')) end += 1;
    if (start === end) return null;

    const token = text.slice(start, end);
    const localSym = getSymbols().find((s) => s.name === token);
    const builtin = BUILTIN_BY_NAME.get(token);

    if (!localSym && !builtin) return null;

    return {
      pos: line.from + start,
      end: line.from + end,
      above: true,
      create() {
        const dom = document.createElement('div');
        dom.className = 'aoc-cm-hover';

        const header = document.createElement('div');
        header.className = 'aoc-cm-hover-sig';
        header.textContent = localSym
          ? `${localSym.name}: ${localSym.detail}`
          : builtin!.signature;
        dom.appendChild(header);

        const body = document.createElement('div');
        body.className = 'aoc-cm-hover-desc';
        body.textContent = localSym
          ? `${localSym.ru_type} · секция ${localSym.scope}`
          : builtin!.summaryRu;
        dom.appendChild(body);

        return { dom };
      },
    };
  });
}
