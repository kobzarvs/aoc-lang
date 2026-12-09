import { hoverTooltip, type Tooltip } from '@codemirror/view';
import {
  BUILTIN_BY_NAME,
  VIS_FUNCTION_BY_NAME,
  formatVisDocWithKwargs,
} from '../core/advisor/builtinsCatalog';
import type { BuiltinDoc, CompileProfile, WasmSymbolInfo } from '../core/domain/schemas';
import {
  buildTypeEnvironment,
  collectNominalMembers,
  detectCursorScope,
  extractPipeContext,
  extractReceiverBeforeDot,
  findMemberDocForType,
  formatAocType,
  isInsideCommentOrString,
  isSymbolVisibleInScope,
  parseVisImports,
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

function describeBuiltinWithProfileHint(
  builtin: BuiltinDoc,
  profile: CompileProfile,
  hasStdAocImport: boolean,
): string {
  if (profile === 'core' && builtin.profile === 'aoc' && !hasStdAocImport) {
    return `${builtin.summaryRu} (профиль AoC · в Core подключите import std::aoc::*)`;
  }
  return builtin.summaryRu;
}

export function resolveHoverInfo(
  docText: string,
  pos: number,
  symbols: readonly WasmSymbolInfo[],
  profile: CompileProfile = 'aoc',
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
  const hasStdAocImport = /\b(?:import|use)\s+std::aoc\b/.test(docText);
  const visImports = parseVisImports(docText, profile);

  // 0a. Top-level / prologue `use` and `import` module declarations
  const lineCodeTrimmed = text
    .replace(/\/\/.*$/, '')
    .trim()
    .replace(/^(?:(?:aoc|program|module|tests)!\s*\{\s*(?:[A-Za-z_][A-Za-z0-9_]*\s*\{\s*)?)/, '')
    .trim();
  if (/^(?:pub\s+)?(?:use|import)\s+(?:\.\.?\/|[A-Za-z_])/.test(lineCodeTrimmed)) {
    const isVisDecl = /^(?:pub\s+)?(?:use|import)\s+(?:std::)?vis\b/.test(lineCodeTrimmed);
    if (token === 'use' || token === 'import') {
      if (isVisDecl) {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: `${token} vis | ${token} std::vis [as alias]`,
          description:
            'Подключает встроенный модуль интерактивной визуализации std::vis (сцены VisScene, кадры step, 2D-геометрия, Grid, графы, диаграммы и интервалы).',
        };
      }
      if (token === 'use') {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: 'use vis | use std::vis [as v] | use ./helper',
          description:
            'Контекстный синоним import в прологе файла: подключает модуль стандартной библиотеки или локальный файл .aoc.',
        };
      }
    }
    if (isVisDecl && token === 'vis') {
      return {
        from: lineStart + start,
        to: lineStart + end,
        signature: 'module std::vis',
        description:
          'Встроенный модуль интерактивной визуализации std::vis: создание сцен vis.scene(...) -> VisScene, кадры vis.step(...), примитивы point/points/segment/midpoint/arrow/measure/poly/rect, сетки grid/cell/cells/path, графы graph/node/edge, диаграммы chart и интервалы intervals.',
      };
    }
    if (isVisDecl) {
      const visFn = VIS_FUNCTION_BY_NAME.get(token);
      if (visFn) {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: `vis.${visFn.name}${visFn.params} -> ${visFn.returnType}`,
          description: formatVisDocWithKwargs(visFn),
        };
      }
    }
  }

  // 0. Static associated item hover (`vis::arrow`, `std::vis::scene`, `Bytes::new`, `Bytes::from`)
  if (start >= 2 && text.slice(start - 2, start) === '::') {
    const beforePath = text.slice(0, start - 2);
    const modMatch = beforePath.match(/((?:std::)?[A-Za-z_][A-Za-z0-9_]*)$/);
    const modHead = modMatch?.[1];
    if (
      modHead &&
      (visImports.moduleAliases.has(modHead) || (modHead === 'std::vis' && visImports.hasVisImport))
    ) {
      const visFn = VIS_FUNCTION_BY_NAME.get(token);
      if (visFn) {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: `${modHead}::${visFn.name}${visFn.params} -> ${visFn.returnType}`,
          description: formatVisDocWithKwargs(visFn),
        };
      }
    }
    const typeMatch = beforePath.match(/([A-Za-z_][A-Za-z0-9_]*)$/);
    if (typeMatch?.[1] === 'Bytes') {
      if (token === 'new') {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: 'Bytes::new() -> Bytes',
          description: 'Создаёт пустой байтовый буфер Bytes.',
        };
      }
      if (token === 'from') {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: 'Bytes::from(src) -> Bytes',
          description: 'Создаёт Bytes из строки или последовательности байтов.',
        };
      }
      if (token === 'from_static') {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: 'Bytes::from_static(s: str) -> Bytes',
          description: 'Создаёт Bytes из статического строкового литерала (zero-copy в Core/no_std).',
        };
      }
    }
  }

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
        profile,
      );
      if (visImports.moduleAliases.has(extracted.receiverExpr) && receiverType.kind === 'Unknown') {
        const visFn = VIS_FUNCTION_BY_NAME.get(token);
        if (visFn) {
          return {
            from: lineStart + start,
            to: lineStart + end,
            signature: `${extracted.receiverExpr}.${visFn.name}${visFn.params} -> ${visFn.returnType}`,
            description: formatVisDocWithKwargs(visFn),
          };
        }
        return null;
      }
      if (
        extracted.receiverExpr === 'vis' &&
        !visImports.moduleAliases.has('vis') &&
        receiverType.kind === 'Unknown'
      ) {
        return null;
      }
      if (extracted.receiverExpr === 'Ray' && token === 'through' && receiverType.kind === 'Unknown') {
        return {
          from: lineStart + start,
          to: lineStart + end,
          signature: 'Ray.through(a, b) -> Ray | Ray3',
          description: 'Создаёт луч из точки a, проходящий через точку b (dir = b - a).',
        };
      }
      const { type: unwrappedReceiver } = unwrapOpt(receiverType);
      if (unwrappedReceiver.kind === 'Struct' || unwrappedReceiver.kind === 'Enum') {
        const nominal = collectNominalMembers(docText, unwrappedReceiver.name).find(
          (m) => m.doc.name === token,
        );
        if (nominal) {
          return {
            from: lineStart + start,
            to: lineStart + end,
            signature: nominal.signature,
            description: nominal.doc.summaryRu,
          };
        }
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
    const pipeCtx = extractPipeContext(docText, lineStart + end, symbols, scope, profile);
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
    if (bestSym.kind === 'module' && visImports.moduleAliases.has(token)) {
      return {
        from: lineStart + start,
        to: lineStart + end,
        signature: token === 'vis' ? 'module std::vis' : `module ${token} = std::vis`,
        description:
          'Встроенный модуль интерактивной визуализации std::vis (vis.scene, vis.step, point, segment, midpoint, arrow, grid, cell, cells, path, graph, chart, intervals).',
      };
    }
    return {
      from: lineStart + start,
      to: lineStart + end,
      signature: `${bestSym.name}: ${bestSym.detail}`,
      description: bestSym.file
        ? `${bestSym.ru_type} · секция ${bestSym.scope} (${bestSym.file})`
        : `${bestSym.ru_type} · секция ${bestSym.scope}`,
    };
  }

  // 3. Fallback to synchronous local inference (for newly typed variables before lint finishes)
  const { env } = buildTypeEnvironment(docText, lineStart + end, symbols, scope, profile);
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

  // 3b. Imported `vis` module alias, selectively imported `vis` function, or `VisScene` type name
  if (visImports.moduleAliases.has(token)) {
    return {
      from: lineStart + start,
      to: lineStart + end,
      signature: token === 'vis' ? 'module std::vis' : `module ${token} = std::vis`,
      description:
        'Встроенный модуль интерактивной визуализации std::vis (vis.scene, vis.step, point, segment, midpoint, arrow, grid, cell, cells, path, graph, chart, intervals).',
    };
  }
  if (visImports.directFns.has(token)) {
    const visFn = VIS_FUNCTION_BY_NAME.get(visImports.directFns.get(token)!);
    if (visFn) {
      return {
        from: lineStart + start,
        to: lineStart + end,
        signature: `vis::${visFn.name}${visFn.params} -> ${visFn.returnType}`,
        description: formatVisDocWithKwargs(visFn),
      };
    }
  }
  if (token === 'VisScene' || visImports.sceneTypes.has(token)) {
    return {
      from: lineStart + start,
      to: lineStart + end,
      signature: 'VisScene',
      description:
        'Дескриптор сцены интерактивной визуализации (создаётся через vis.scene(...) или vis.view(...)).',
    };
  }

  // 4. Standalone builtin / keyword hover
  if (token === 'use' && scope.section !== null && profile === 'aoc') {
    return null;
  }
  const builtin = BUILTIN_BY_NAME.get(token);
  if (builtin) {
    return {
      from: lineStart + start,
      to: lineStart + end,
      signature: builtin.signature,
      description: describeBuiltinWithProfileHint(builtin, profile, hasStdAocImport),
    };
  }

  return null;
}

export function createAoclangHover(
  getSymbols: () => WasmSymbolInfo[],
  getProfile: () => CompileProfile = () => 'aoc',
) {
  return hoverTooltip((view, pos): Tooltip | null => {
    const info = resolveHoverInfo(view.state.doc.toString(), pos, getSymbols(), getProfile());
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
