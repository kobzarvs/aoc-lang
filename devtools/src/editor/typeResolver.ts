import { MATH_FUNCTIONS } from '../core/advisor/mathCatalog';
import {
  MEMBERS_BY_NAME,
  MEMBERS_BY_RECEIVER,
  VIS_FUNCTION_BY_NAME,
  VIS_MODULE_FUNCTIONS,
} from '../core/advisor/builtinsCatalog';
import type { CompileProfile, MemberDoc, ReceiverKind, WasmSymbolInfo } from '../core/domain/schemas';

export interface VisImportBinding {
  /** Imported module namespace aliases in scope (`'vis'` for `use vis` / `import std::vis`, `'v'` for `use vis as v`). */
  moduleAliases: Set<string>;
  /** Directly imported `vis` functions (`localName -> canonicalVisName`) via `::*` / `::{...}` / `.{...}`. */
  directFns: Map<string, string>;
  sceneTypes: Set<string>;
  /** True when any `vis` / `std::vis` import or `use` declaration is present in the document. */
  hasVisImport: boolean;
}

export type AocType =
  | { kind: 'Int' }
  | { kind: 'i8' }
  | { kind: 'i16' }
  | { kind: 'i32' }
  | { kind: 'i128' }
  | { kind: 'isize' }
  | { kind: 'u8' }
  | { kind: 'u16' }
  | { kind: 'u32' }
  | { kind: 'u64' }
  | { kind: 'u128' }
  | { kind: 'usize' }
  | { kind: 'Float' }
  | { kind: 'f32' }
  | { kind: 'Bool' }
  | { kind: 'Char' }
  | { kind: 'Str' }
  | { kind: 'str' }
  | { kind: 'Bytes' }
  | { kind: 'Grid' }
  | { kind: 'RectIndex' }
  | { kind: 'Bits' }
  | { kind: 'Rectangle' }
  | { kind: 'Box3' }
  | { kind: 'Segment' }
  | { kind: 'Segment3' }
  | { kind: 'Ray' }
  | { kind: 'Ray3' }
  | { kind: 'Line' }
  | { kind: 'Line3' }
  | { kind: 'Circle' }
  | { kind: 'Sphere' }
  | { kind: 'VisScene' }
  | { kind: 'Unit' }
  | { kind: 'Null' }
  | { kind: 'Never' }
  | { kind: 'Unknown' }
  | { kind: 'List'; item: AocType }
  | { kind: 'Set'; item: AocType }
  | { kind: 'Dict'; key: AocType; value: AocType }
  | { kind: 'Result'; ok: AocType; err: AocType }
  | { kind: 'Slice'; elem: AocType }
  | { kind: 'Array'; elem: AocType; len: number }
  | { kind: 'Struct'; name: string; args: AocType[] }
  | { kind: 'Enum'; name: string; args: AocType[] }
  | { kind: 'Tuple'; items: AocType[] }
  | { kind: 'Opt'; inner: AocType }
  | { kind: 'Func'; params: AocType[]; ret: AocType };

export type SectionName = 'const' | 'common' | 'part1' | 'part2';

export interface CursorScope {
  atSectionTopLevel?: boolean;
  section: SectionName | null;
  fnName: string | null;
}

export type PipeOpStr = '|>' | '|?>' | '|>>' | '|?>>';

export interface PipeContext {
  op: PipeOpStr;
  from: number;
  partial: string;
  lhsExpr: string;
  stepInputType: AocType;
}

export interface DotContext {
  dotPos: number;
  from: number;
  partial: string;
  receiverExpr: string;
  isBareNumberLiteral: boolean;
}

export interface ResolvedMember {
  doc: MemberDoc;
  signature: string;
  detail: string;
  returnType: string;
}

const T_INT: AocType = { kind: 'Int' };
const T_I8: AocType = { kind: 'i8' };
const T_I16: AocType = { kind: 'i16' };
const T_I32: AocType = { kind: 'i32' };
const T_I128: AocType = { kind: 'i128' };
const T_ISIZE: AocType = { kind: 'isize' };
const T_U8: AocType = { kind: 'u8' };
const T_U16: AocType = { kind: 'u16' };
const T_U32: AocType = { kind: 'u32' };
const T_U64: AocType = { kind: 'u64' };
const T_U128: AocType = { kind: 'u128' };
const T_USIZE: AocType = { kind: 'usize' };
const T_FLOAT: AocType = { kind: 'Float' };
const T_F32: AocType = { kind: 'f32' };
const T_BOOL: AocType = { kind: 'Bool' };
const T_CHAR: AocType = { kind: 'Char' };
const T_STR: AocType = { kind: 'Str' };
const T_STR_SLICE: AocType = { kind: 'str' };
const T_BYTES: AocType = { kind: 'Bytes' };
const T_GRID: AocType = { kind: 'Grid' };
const T_RECT_INDEX: AocType = { kind: 'RectIndex' };
const T_BITS: AocType = { kind: 'Bits' };
const T_RECTANGLE: AocType = { kind: 'Rectangle' };
const T_BOX3: AocType = { kind: 'Box3' };
const T_SEGMENT: AocType = { kind: 'Segment' };
const T_SEGMENT3: AocType = { kind: 'Segment3' };
const T_RAY: AocType = { kind: 'Ray' };
const T_RAY3: AocType = { kind: 'Ray3' };
const T_LINE: AocType = { kind: 'Line' };
const T_LINE3: AocType = { kind: 'Line3' };
const T_CIRCLE: AocType = { kind: 'Circle' };
const T_SPHERE: AocType = { kind: 'Sphere' };
const T_VIS_SCENE: AocType = { kind: 'VisScene' };
const T_UNIT: AocType = { kind: 'Unit' };
const T_NULL: AocType = { kind: 'Null' };
const T_NEVER: AocType = { kind: 'Never' };
const T_UNKNOWN: AocType = { kind: 'Unknown' };
const T_POINT: AocType = { kind: 'Tuple', items: [T_INT, T_INT] };
const T_POINT3: AocType = { kind: 'Tuple', items: [T_INT, T_INT, T_INT] };
const T_FPOINT: AocType = { kind: 'Tuple', items: [T_FLOAT, T_FLOAT] };
const T_FPOINT3: AocType = { kind: 'Tuple', items: [T_FLOAT, T_FLOAT, T_FLOAT] };

export const NON_RECEIVER_KEYWORDS = new Set([
  'const',
  'common',
  'part1',
  'part2',
  'if',
  'elif',
  'else',
  'match',
  'case',
  'while',
  'for',
  'in',
  'fn',
  'return',
  'break',
  'continue',
  'pass',
  'assert',
  'and',
  'or',
  'not',
  'use',
  // Core profile keywords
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
]);

const BUILTIN_CONST_TYPES: Record<string, AocType> = {
  DIRS4: { kind: 'List', item: T_POINT },
  DIRS8: { kind: 'List', item: T_POINT },
  NORTH: T_POINT,
  EAST: T_POINT,
  SOUTH: T_POINT,
  WEST: T_POINT,
  LEFT: T_INT,
  RIGHT: T_INT,
  FORWARD: T_INT,
  BACK: T_INT,
  X: T_INT,
  Y: T_INT,
  Z: T_INT,
  true: T_BOOL,
  false: T_BOOL,
  null: T_NULL,
};

const RESERVED_CONST_KEYWORDS = new Set(['it', 'true', 'false', 'null', 'X', 'Y', 'Z']);

function parseTupleIndexConst(raw: string): number | null {
  const s = raw.trim();
  if (s === 'X') return 0;
  if (s === 'Y') return 1;
  if (s === 'Z') return 2;
  if (/^\d+$/.test(s)) return Number.parseInt(s, 10);
  return null;
}

function tList(item: AocType): AocType {
  return { kind: 'List', item };
}

function tSet(item: AocType): AocType {
  return { kind: 'Set', item };
}

function tDict(key: AocType, value: AocType): AocType {
  return { kind: 'Dict', key, value };
}

function tResult(ok: AocType, err: AocType): AocType {
  return { kind: 'Result', ok, err };
}

function tSlice(elem: AocType): AocType {
  return { kind: 'Slice', elem };
}

function tArray(elem: AocType, len: number): AocType {
  return { kind: 'Array', elem, len };
}

function tStruct(name: string, args: AocType[] = []): AocType {
  return { kind: 'Struct', name, args };
}

function tEnum(name: string, args: AocType[] = []): AocType {
  return { kind: 'Enum', name, args };
}

function isSizedIntKind(kind: AocType['kind']): kind is
  | 'i8'
  | 'i16'
  | 'i32'
  | 'i128'
  | 'isize'
  | 'u8'
  | 'u16'
  | 'u32'
  | 'u64'
  | 'u128'
  | 'usize' {
  return (
    kind === 'i8' ||
    kind === 'i16' ||
    kind === 'i32' ||
    kind === 'i128' ||
    kind === 'isize' ||
    kind === 'u8' ||
    kind === 'u16' ||
    kind === 'u32' ||
    kind === 'u64' ||
    kind === 'u128' ||
    kind === 'usize'
  );
}

function isAnyIntType(ty: AocType): boolean {
  return ty.kind === 'Int' || isSizedIntKind(ty.kind);
}

function tTuple(items: AocType[]): AocType {
  return { kind: 'Tuple', items };
}

function tOpt(inner: AocType): AocType {
  return inner.kind === 'Opt' ? inner : { kind: 'Opt', inner };
}

function splitTopLevel(input: string, sep: string, trackAngles = false): string[] {
  const parts: string[] = [];
  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let depthAngle = 0;
  let inString: false | '"' | "'" = false;
  let start = 0;

  for (let i = 0; i < input.length; i += 1) {
    const ch = input[i]!;
    if (inString) {
      if (ch === '\\') {
        i += 1;
      } else if (ch === inString) {
        inString = false;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = ch;
      continue;
    }
    if (ch === '(') depthParen += 1;
    else if (ch === ')') depthParen = Math.max(0, depthParen - 1);
    else if (ch === '[') depthBracket += 1;
    else if (ch === ']') depthBracket = Math.max(0, depthBracket - 1);
    else if (ch === '{') depthBrace += 1;
    else if (ch === '}') depthBrace = Math.max(0, depthBrace - 1);
    else if (trackAngles && ch === '<') {
      const prev = i > 0 ? input[i - 1]! : '';
      const next = i + 1 < input.length ? input[i + 1]! : '';
      // Ignore `<<`, `<=`, and binary comparison `a < b` (generic `<` follows an identifier char or nests inside `<>`)
      if (prev !== '<' && next !== '<' && next !== '=' && (depthAngle > 0 || /[A-Za-z0-9_]/.test(prev))) {
        depthAngle += 1;
      }
    } else if (trackAngles && ch === '>') {
      // Ignore exact operators `->`, `=>`, `|>`, `|?>`, `|>>`, `|?>>`, `>=` — NOT nested generic `>>` or `int?>`
      const prev = i > 0 ? input[i - 1]! : '';
      const prev2 = i > 1 ? input[i - 2]! : '';
      const prev3 = i > 2 ? input[i - 3]! : '';
      const next = i + 1 < input.length ? input[i + 1]! : '';
      const isOperator =
        prev === '-' ||
        prev === '=' ||
        prev === '|' ||
        (prev === '?' && prev2 === '|') ||
        (prev === '>' && prev2 === '|') ||
        (prev === '>' && prev2 === '?' && prev3 === '|') ||
        next === '=';
      if (!isOperator) {
        depthAngle = Math.max(0, depthAngle - 1);
      }
    }

    if (
      depthParen === 0 &&
      depthBracket === 0 &&
      depthBrace === 0 &&
      depthAngle === 0 &&
      input.startsWith(sep, i)
    ) {
      parts.push(input.slice(start, i));
      start = i + sep.length;
      i += sep.length - 1;
    }
  }
  parts.push(input.slice(start));
  return parts;
}

function skipBalancedAngles(text: string, startIdx: number): number {
  let i = startIdx;
  while (i < text.length && /\s/.test(text[i]!)) i += 1;
  if (i >= text.length || text[i] !== '<') return startIdx;
  let depth = 0;
  let inString: false | '"' | "'" = false;
  for (; i < text.length; i += 1) {
    const ch = text[i]!;
    if (inString) {
      if (ch === '\\') i += 1;
      else if (ch === inString) inString = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = ch;
      continue;
    }
    if (ch === '<') depth += 1;
    else if (ch === '>') {
      const prev = i > 0 ? text[i - 1]! : '';
      if (prev !== '-' && prev !== '=') {
        depth -= 1;
        if (depth === 0) return i + 1;
      }
    }
  }
  return -1;
}

function parseFnHeader(code: string): { name: string; openParen: number; closeParen: number } | null {
  const head = code.match(/^\s*(?:pub\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)/);
  if (!head) return null;
  const afterGenerics = skipBalancedAngles(code, head[0].length);
  if (afterGenerics < 0) return null;
  let p = afterGenerics;
  while (p < code.length && /\s/.test(code[p]!)) p += 1;
  if (code[p] !== '(') return null;
  const closeParen = findMatchingClose(code, p);
  return { name: head[1]!, openParen: p, closeParen };
}

function findMatchingOpen(text: string, closeIdx: number): number {
  const closeCh = text[closeIdx];
  const openCh = closeCh === ')' ? '(' : closeCh === ']' ? '[' : closeCh === '}' ? '{' : '';
  if (!openCh) return -1;

  let depth = 0;
  for (let i = closeIdx; i >= 0; i -= 1) {
    const ch = text[i]!;
    if (ch === '"' || ch === "'") {
      const quote = ch;
      // Walk backward over string literal
      i -= 1;
      while (i >= 0) {
        if (text[i] === quote) {
          let backslashes = 0;
          let k = i - 1;
          while (k >= 0 && text[k] === '\\') {
            backslashes += 1;
            k -= 1;
          }
          if (backslashes % 2 === 0) break;
        }
        i -= 1;
      }
      continue;
    }
    if (ch === closeCh) depth += 1;
    else if (ch === openCh) {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function findMatchingClose(text: string, openIdx: number): number {
  const openCh = text[openIdx];
  const closeCh = openCh === '(' ? ')' : openCh === '[' ? ']' : openCh === '{' ? '}' : '';
  if (!closeCh) return -1;

  let depth = 0;
  let inString: false | '"' | "'" = false;
  for (let i = openIdx; i < text.length; i += 1) {
    const ch = text[i]!;
    if (inString) {
      if (ch === '\\') i += 1;
      else if (ch === inString) inString = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = ch;
      continue;
    }
    if (ch === openCh) depth += 1;
    else if (ch === closeCh) {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return -1;
}

export function parseAocType(raw: string): AocType {
  const s = raw.trim();
  if (!s || s === '?' || s === 'Error') return T_UNKNOWN;

  // Function type: `fn(A, B) -> R` or `(A, B) -> R`
  const arrowParts = splitTopLevel(s, '->', true);
  if (arrowParts.length >= 2) {
    const left = arrowParts[0]!.trim();
    const right = arrowParts.slice(1).join('->').trim();
    const paramsRaw = left.startsWith('fn(') && left.endsWith(')')
      ? left.slice(3, -1).trim()
      : left.startsWith('(') && left.endsWith(')')
        ? left.slice(1, -1).trim()
        : null;
    if (paramsRaw !== null) {
      const params = paramsRaw.length === 0 ? [] : splitTopLevel(paramsRaw, ',', true).map(parseAocType);
      return { kind: 'Func', params, ret: parseAocType(right) };
    }
  }

  // Optional suffix: `T?`
  if (s.endsWith('?')) {
    return tOpt(parseAocType(s.slice(0, -1)));
  }

  switch (s) {
    case 'Int':
    case 'int':
    case 'i64':
      return T_INT;
    case 'i8':
      return T_I8;
    case 'i16':
      return T_I16;
    case 'i32':
      return T_I32;
    case 'i128':
      return T_I128;
    case 'isize':
      return T_ISIZE;
    case 'u8':
      return T_U8;
    case 'u16':
      return T_U16;
    case 'u32':
      return T_U32;
    case 'u64':
      return T_U64;
    case 'u128':
      return T_U128;
    case 'usize':
      return T_USIZE;
    case 'Float':
    case 'float':
    case 'f64':
      return T_FLOAT;
    case 'f32':
      return T_F32;
    case 'Bool':
    case 'bool':
      return T_BOOL;
    case 'Char':
    case 'char':
      return T_CHAR;
    case 'Str':
      return T_STR;
    case 'str':
    case '&str':
      return T_STR_SLICE;
    case 'Bytes':
      return T_BYTES;
    case 'Grid':
      return T_GRID;
    case 'RectIndex':
      return T_RECT_INDEX;
    case 'Bits':
      return T_BITS;
    case 'Rectangle':
    case 'Rect':
    case 'AABox<2>':
      return T_RECTANGLE;
    case 'Box3':
    case 'AABox<3>':
      return T_BOX3;
    case 'Segment':
    case 'Segment<2>':
      return T_SEGMENT;
    case 'Segment3':
    case 'Segment<3>':
      return T_SEGMENT3;
    case 'Ray':
    case 'Ray<2>':
      return T_RAY;
    case 'Ray3':
    case 'Ray<3>':
      return T_RAY3;
    case 'Line':
    case 'Line<2>':
      return T_LINE;
    case 'Line3':
    case 'Line<3>':
      return T_LINE3;
    case 'Circle':
    case 'Ball<2>':
      return T_CIRCLE;
    case 'Sphere':
    case 'Ball<3>':
      return T_SPHERE;
    case 'VisScene':
    case 'vis::VisScene':
    case 'std::vis::VisScene':
      return T_VIS_SCENE;
    case 'Unit':
    case '()':
      return T_UNIT;
    case 'Null':
      return T_NULL;
    case 'Never':
      return T_NEVER;
    default:
      break;
  }

  if (s.startsWith('List<') && s.endsWith('>')) {
    return tList(parseAocType(s.slice(5, -1)));
  }
  if (s.startsWith('Set<') && s.endsWith('>')) {
    return tSet(parseAocType(s.slice(4, -1)));
  }
  if (s.startsWith('Dict<') && s.endsWith('>')) {
    const inner = splitTopLevel(s.slice(5, -1), ',', true);
    if (inner.length === 2) {
      return tDict(parseAocType(inner[0]!), parseAocType(inner[1]!));
    }
    return tDict(T_UNKNOWN, T_UNKNOWN);
  }
  if (s.startsWith('Result<') && s.endsWith('>')) {
    const inner = splitTopLevel(s.slice(7, -1), ',', true);
    if (inner.length === 2) {
      return tResult(parseAocType(inner[0]!), parseAocType(inner[1]!));
    }
    return tResult(T_UNKNOWN, T_UNKNOWN);
  }
  if (s.startsWith('Opt<') && s.endsWith('>')) {
    return tOpt(parseAocType(s.slice(4, -1)));
  }
  if ((s.startsWith('&[') || s.startsWith('&mut [')) && s.endsWith(']')) {
    const open = s.indexOf('[');
    return tSlice(parseAocType(s.slice(open + 1, -1)));
  }
  if (s.startsWith('[') && s.endsWith(']')) {
    const inner = s.slice(1, -1).trim();
    const semiParts = splitTopLevel(inner, ';', true);
    if (semiParts.length === 2 && /^\d+$/.test(semiParts[1]!.trim())) {
      return tArray(parseAocType(semiParts[0]!), Number.parseInt(semiParts[1]!.trim(), 10));
    }
    return tSlice(parseAocType(inner));
  }
  if (s.startsWith('(') && s.endsWith(')')) {
    const closeIdx = findMatchingClose(s, 0);
    if (closeIdx === s.length - 1) {
      const parts = splitTopLevel(s.slice(1, -1), ',', true);
      if (parts.length >= 2) {
        return tTuple(parts.map(parseAocType));
      }
      if (parts.length === 1) {
        return parseAocType(parts[0]!);
      }
    }
  }
  const enumPrefixed = s.match(/^enum\s+([A-Za-z_][A-Za-z0-9_#]*)(?:<([\s\S]+)>)?$/);
  if (enumPrefixed) {
    const args = enumPrefixed[2] ? splitTopLevel(enumPrefixed[2], ',', true).map(parseAocType) : [];
    return tEnum(enumPrefixed[1]!, args);
  }
  const structPrefixed = s.match(/^struct\s+([A-Za-z_][A-Za-z0-9_#]*)(?:<([\s\S]+)>)?$/);
  if (structPrefixed) {
    const args = structPrefixed[2] ? splitTopLevel(structPrefixed[2], ',', true).map(parseAocType) : [];
    return tStruct(structPrefixed[1]!, args);
  }
  const nominalMatch = s.match(/^(Type#\d+|[A-Z][A-Za-z0-9_]*)(?:<([\s\S]+)>)?$/);
  if (nominalMatch && nominalMatch[1] !== 'Unknown' && nominalMatch[1] !== 'Self') {
    const args = nominalMatch[2] ? splitTopLevel(nominalMatch[2], ',', true).map(parseAocType) : [];
    return tStruct(nominalMatch[1]!, args);
  }
  return T_UNKNOWN;
}

export function formatAocType(ty: AocType): string {
  switch (ty.kind) {
    case 'Int':
    case 'i8':
    case 'i16':
    case 'i32':
    case 'i128':
    case 'isize':
    case 'u8':
    case 'u16':
    case 'u32':
    case 'u64':
    case 'u128':
    case 'usize':
    case 'Float':
    case 'f32':
    case 'Bool':
    case 'Char':
    case 'Str':
    case 'str':
    case 'Bytes':
    case 'Grid':
    case 'RectIndex':
    case 'Bits':
    case 'Rectangle':
    case 'Box3':
    case 'Segment':
    case 'Segment3':
    case 'Ray':
    case 'Ray3':
    case 'Line':
    case 'Line3':
    case 'Circle':
    case 'Sphere':
    case 'VisScene':
    case 'Unit':
    case 'Null':
    case 'Never':
      return ty.kind;
    case 'Unknown':
      return '?';
    case 'List':
      return `List<${formatAocType(ty.item)}>`;
    case 'Set':
      return `Set<${formatAocType(ty.item)}>`;
    case 'Dict':
      return `Dict<${formatAocType(ty.key)}, ${formatAocType(ty.value)}>`;
    case 'Result':
      return `Result<${formatAocType(ty.ok)}, ${formatAocType(ty.err)}>`;
    case 'Slice':
      return `[${formatAocType(ty.elem)}]`;
    case 'Array':
      return `[${formatAocType(ty.elem)}; ${ty.len}]`;
    case 'Struct':
    case 'Enum':
      return ty.args.length === 0
        ? ty.name
        : `${ty.name}<${ty.args.map(formatAocType).join(', ')}>`;
    case 'Tuple':
      return `(${ty.items.map(formatAocType).join(', ')})`;
    case 'Opt':
      return `${formatAocType(ty.inner)}?`;
    case 'Func':
      return `(${ty.params.map(formatAocType).join(', ')}) -> ${formatAocType(ty.ret)}`;
  }
}

export function unwrapOpt(ty: AocType): { type: AocType; wasOpt: boolean } {
  if (ty.kind === 'Opt') {
    return { type: ty.inner, wasOpt: true };
  }
  return { type: ty, wasOpt: false };
}

export function typeSpecificity(ty: AocType): number {
  switch (ty.kind) {
    case 'Unknown':
    case 'Null':
    case 'Never':
      return 0;
    case 'List':
    case 'Set':
      return 1 + typeSpecificity(ty.item);
    case 'Slice':
    case 'Array':
      return 1 + typeSpecificity(ty.elem);
    case 'Opt':
      return 1 + typeSpecificity(ty.inner);
    case 'Dict':
      return 1 + typeSpecificity(ty.key) + typeSpecificity(ty.value);
    case 'Result':
      return 1 + typeSpecificity(ty.ok) + typeSpecificity(ty.err);
    case 'Struct':
    case 'Enum':
      return 2 + ty.args.reduce((acc, a) => acc + typeSpecificity(a), 0);
    case 'Tuple':
      return 1 + ty.items.reduce((acc, item) => acc + typeSpecificity(item), 0);
    case 'Func':
      return (
        1 +
        ty.params.reduce((acc, p) => acc + typeSpecificity(p), 0) +
        typeSpecificity(ty.ret)
      );
    default:
      return 2;
  }
}

export function moreSpecificType(a: AocType, b: AocType): AocType {
  if (a.kind === 'Unknown' || a.kind === 'Null' || a.kind === 'Never') return b;
  if (b.kind === 'Unknown' || b.kind === 'Null' || b.kind === 'Never') return a;
  if (a.kind === 'List' && b.kind === 'List') {
    return tList(moreSpecificType(a.item, b.item));
  }
  if (a.kind === 'Set' && b.kind === 'Set') {
    return tSet(moreSpecificType(a.item, b.item));
  }
  if (a.kind === 'Dict' && b.kind === 'Dict') {
    return tDict(moreSpecificType(a.key, b.key), moreSpecificType(a.value, b.value));
  }
  if (a.kind === 'Result' && b.kind === 'Result') {
    return tResult(moreSpecificType(a.ok, b.ok), moreSpecificType(a.err, b.err));
  }
  if (a.kind === 'Slice' && b.kind === 'Slice') {
    return tSlice(moreSpecificType(a.elem, b.elem));
  }
  if (a.kind === 'Array' && b.kind === 'Array' && a.len === b.len) {
    return tArray(moreSpecificType(a.elem, b.elem), a.len);
  }
  if (a.kind === 'Opt' && b.kind === 'Opt') {
    return tOpt(moreSpecificType(a.inner, b.inner));
  }
  if (a.kind === 'Tuple' && b.kind === 'Tuple' && a.items.length === b.items.length) {
    return tTuple(a.items.map((item, idx) => moreSpecificType(item, b.items[idx]!)));
  }
  return typeSpecificity(b) > typeSpecificity(a) ? b : a;
}

export function isInsideCommentOrString(docText: string, pos: number): boolean {
  let inBlockComment = false;
  let inLineComment = false;
  let inString: false | '"' | "'" = false;

  const limit = Math.min(pos, docText.length);
  for (let i = 0; i < limit; i += 1) {
    const ch = docText[i]!;
    const next = i + 1 < limit ? docText[i + 1] : '';

    if (inBlockComment) {
      if (ch === '*' && next === '/') {
        inBlockComment = false;
        i += 1;
      }
      continue;
    }
    if (inLineComment) {
      if (ch === '\n') inLineComment = false;
      continue;
    }
    if (inString) {
      if (ch === '\\') {
        i += 1;
      } else if (ch === inString || ch === '\n') {
        inString = false;
      }
      continue;
    }

    if (ch === '/' && next === '/') {
      inLineComment = true;
      i += 1;
    } else if (ch === '/' && next === '*') {
      inBlockComment = true;
      i += 1;
    } else if (ch === '"' || ch === "'") {
      inString = ch;
    }
  }

  return inBlockComment || inLineComment || inString !== false;
}

function stripLineComment(line: string): string {
  let inString: false | '"' | "'" = false;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i]!;
    if (inString) {
      if (ch === '\\') i += 1;
      else if (ch === inString) inString = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = ch;
      continue;
    }
    if (ch === '/' && line[i + 1] === '/') {
      return line.slice(0, i);
    }
  }
  return line;
}

export function parseVisImports(docText: string, profile: CompileProfile = 'aoc'): VisImportBinding {
  const moduleAliases = new Set<string>();
  const directFns = new Map<string, string>();
  const sceneTypes = new Set<string>();
  const aocNames = new Set<string>(profile === 'aoc' ? ['graph', 'path'] : []);
  let hasGlobImport = false;
  function bindItem(name: string, localName = name) {
    if (name === 'VisScene') sceneTypes.add(localName);
    else if (VIS_FUNCTION_BY_NAME.has(name)) directFns.set(localName, name);
  }

  let hasVisImport = false;

  const rawLines = docText.split('\n');
  for (let idx = 0; idx < rawLines.length; idx += 1) {
    let stmt = stripLineComment(rawLines[idx]!).trim();
    if (!stmt) continue;

    // Strip leading Rust macro wrapper prefix on one-liners like `aoc! { day01 { use vis`
    stmt = stmt.replace(/^(?:(?:aoc|program|module|tests)!\s*\{\s*(?:[A-Za-z_][A-Za-z0-9_]*\s*\{\s*)?)/, '').trim();

    const headMatch = stmt.match(/^(?:pub\s+)?(?:import|use)\s+([\s\S]+)$/);
    if (!headMatch) continue;

    let specRaw = headMatch[1]!.trim();
    // Join multiline selective import `{ ... }` blocks
    let openBraces = (specRaw.match(/\{/g) ?? []).length - (specRaw.match(/\}/g) ?? []).length;
    while (openBraces > 0 && idx + 1 < rawLines.length) {
      idx += 1;
      const nextPart = stripLineComment(rawLines[idx]!).trim();
      specRaw = `${specRaw} ${nextPart}`;
      openBraces = (specRaw.match(/\{/g) ?? []).length - (specRaw.match(/\}/g) ?? []).length;
    }
    specRaw = specRaw.replace(/;\s*$/, '').trim();

    const aocImport = specRaw.match(/^std::aoc(?:::|\.)(\*|\{(.*)\}|[\w\s]+)$/);
    if (aocImport) {
      for (const item of (aocImport[2] ?? aocImport[1]!).split(',')) {
        const [name, alias] = item.trim().split(/\s+as\s+/);
        if (name === '*') { aocNames.add('graph'); aocNames.add('path'); }
        else if (name) aocNames.add(alias ?? name);
      }
      continue;
    }

    // 1. `import vis`, `import std::vis`, `use vis`, `use std::vis` (+ optional `as alias`)
    const modMatch = specRaw.match(/^(?:std::)?vis(?:\s+as\s+([A-Za-z_][A-Za-z0-9_]*))?$/);
    if (modMatch) {
      hasVisImport = true;
      moduleAliases.add(modMatch[1] ?? 'vis');
      continue;
    }

    // 2. Glob import: `import/use (std::)?vis::*`
    if (/^(?:std::)?vis::\*$/.test(specRaw)) {
      hasVisImport = true;
      hasGlobImport = true;
      moduleAliases.add('vis');
      continue;
    }

    // 3. Selective list: `import/use (std::)?vis::{scene, step, point as pt}` or `.{...}`
    const listMatch = specRaw.match(/^(?:std::)?vis(?:::|\.)\{([\s\S]*)\}$/);
    if (listMatch) {
      hasVisImport = true;
      const items = listMatch[1]!.split(',');
      for (const rawItem of items) {
        const item = rawItem.trim();
        if (!item) continue;
        const itemMatch = item.match(/^([A-Za-z_][A-Za-z0-9_]*)(?:\s+as\s+([A-Za-z_][A-Za-z0-9_]*))?$/);
        if (itemMatch) {
          bindItem(itemMatch[1]!, itemMatch[2]);
        }
      }
      continue;
    }

    // 4. Single-item path import: `import/use (std::)?vis::scene [as make_scene]`
    const singleItemMatch = specRaw.match(
      /^(?:std::)?vis::([A-Za-z_][A-Za-z0-9_]*)(?:\s+as\s+([A-Za-z_][A-Za-z0-9_]*))?$/,
    );
    if (singleItemMatch) {
      hasVisImport = true;
      bindItem(singleItemMatch[1]!, singleItemMatch[2]);
    }
  }

  if (hasGlobImport) {
    sceneTypes.add('VisScene');
    for (const fn of VIS_MODULE_FUNCTIONS) {
      if (!aocNames.has(fn.name) && !directFns.has(fn.name)) directFns.set(fn.name, fn.name);
    }
  }
  return { moduleAliases, directFns, sceneTypes, hasVisImport };
}

function indentOf(line: string): number {
  let count = 0;
  while (count < line.length) {
    const ch = line[count];
    if (ch === ' ') count += 1;
    else if (ch === '\t') count += 4;
    else break;
  }
  return count;
}

function hasInlineFunctionBody(code: string, closeParen: number): boolean {
  if (closeParen < 0) return false;
  const suffix = code.slice(closeParen + 1);
  const colon = suffix.search(/(?<!:):(?!:)/);
  return colon >= 0 && suffix.slice(colon + 1).trim().length > 0;
}

export function detectCursorScope(docText: string, pos: number): CursorScope {
  const prefix = docText.slice(0, pos);
  const lines = prefix.split('\n');
  let section: SectionName | null = null;
  let bodyIndent: number | undefined;
  const fnStack: Array<{ name: string; indent: number }> = [];

  for (let idx = 0; idx < lines.length; idx += 1) {
    const rawLine = lines[idx]!;
    const isCursorLine = idx === lines.length - 1;
    const code = stripLineComment(rawLine);
    const trimmed = code.trim();
    const curIndent = indentOf(rawLine);

    if (trimmed.length === 0) {
      // On an indented blank cursor line, keep active fn scope if cursor indent > fn indent
      if (isCursorLine) {
        while (fnStack.length > 0 && curIndent <= fnStack[fnStack.length - 1]!.indent) {
          fnStack.pop();
        }
      }
      continue;
    }

    const secMatch = code.match(/^\s*(const|common|part1|part2)\s*:/);
    if (secMatch) {
      section = secMatch[1] as SectionName;
      fnStack.length = 0;
      bodyIndent = undefined;
      continue;
    }

    if (section !== null && curIndent > 0) bodyIndent ??= curIndent;
    while (fnStack.length > 0 && curIndent <= fnStack[fnStack.length - 1]!.indent) {
      fnStack.pop();
    }

    const fnHdr = parseFnHeader(code);
    if (fnHdr) {
      // Single-line function (`fn f(x): x + 1`) only owns its own line
      const isSingleLine = hasInlineFunctionBody(code, fnHdr.closeParen);
      if (isCursorLine || !isSingleLine) {
        fnStack.push({ name: fnHdr.name, indent: curIndent });
      }
    }
  }

  return {
    section,
    atSectionTopLevel: section !== null && indentOf(lines[lines.length - 1]!) === bodyIndent,
    fnName: fnStack.length > 0 ? fnStack[fnStack.length - 1]!.name : null,
  };
}

export function isSymbolVisibleInScope(sym: WasmSymbolInfo, scope: CursorScope): boolean {
  if (sym.scope === 'const' || sym.scope === 'module') return true;
  if (sym.scope === 'common') return scope.section !== 'const';
  if (sym.scope.startsWith('fn ')) {
    return scope.fnName !== null && sym.scope === `fn ${scope.fnName}`;
  }
  if (sym.scope === 'part1' || sym.scope === 'part2') {
    if (scope.section === null) return true;
    return scope.section === sym.scope;
  }
  return false;
}

export function symbolScopePriority(sym: WasmSymbolInfo, scope: CursorScope): number {
  if (scope.fnName && sym.scope === `fn ${scope.fnName}`) return 4;
  if (scope.section && sym.scope === scope.section) return 3;
  if (sym.scope === 'common' || sym.scope === 'module') return 2;
  if (sym.scope === 'const') return 1;
  return 0;
}

export function extractReceiverBeforeDot(lineBeforeDot: string): {
  receiverExpr: string;
  isBareNumberLiteral: boolean;
} | null {
  if (lineBeforeDot.length === 0) return null;
  if (/\s$/.test(lineBeforeDot)) return null;

  let i = lineBeforeDot.length - 1;
  let segmentCount = 0;

  while (i >= 0) {
    // Allow postfix `!` / `?` unwrap/try operator (but not `??`)
    while (
      i >= 0 &&
      (lineBeforeDot[i] === '!' ||
        (lineBeforeDot[i] === '?' && (i === 0 || lineBeforeDot[i - 1] !== '?')))
    ) {
      i -= 1;
    }
    if (i < 0) return null;

    const ch = lineBeforeDot[i]!;
    if (ch === ')' || ch === ']' || ch === '}') {
      const openIdx = findMatchingOpen(lineBeforeDot, i);
      if (openIdx < 0) return null;
      segmentCount += 1;
      i = openIdx - 1;
      // If `(...)` or `[...]` is immediately preceded by an identifier/chain/bracket/string,
      // absorb the callee or indexed object (unless the preceding identifier is a keyword like `if(...)`);
      // `{...}` is always a primary literal.
      if (ch !== '}' && i >= 0 && /[A-Za-z0-9_!)\]}"']/.test(lineBeforeDot[i]!)) {
        if (/[A-Za-z0-9_]/.test(lineBeforeDot[i]!)) {
          let kwStart = i;
          while (kwStart > 0 && /[A-Za-z0-9_]/.test(lineBeforeDot[kwStart - 1]!)) {
            kwStart -= 1;
          }
          const precedingWord = lineBeforeDot.slice(kwStart, i + 1);
          if (NON_RECEIVER_KEYWORDS.has(precedingWord)) {
            break;
          }
        }
        continue;
      }
      break;
    }

    if (ch === '"' || ch === "'") {
      const quote = ch;
      // Walk backward to matching opening quote
      let openQuote = i - 1;
      while (openQuote >= 0) {
        if (lineBeforeDot[openQuote] === quote) {
          let backslashes = 0;
          let k = openQuote - 1;
          while (k >= 0 && lineBeforeDot[k] === '\\') {
            backslashes += 1;
            k -= 1;
          }
          if (backslashes % 2 === 0) break;
        }
        openQuote -= 1;
      }
      if (openQuote < 0) return null;
      segmentCount += 1;
      i = openQuote - 1;
      break;
    }

    if (/[A-Za-z0-9_!]/.test(ch)) {
      const end = i + 1;
      while (i >= 0 && /[A-Za-z0-9_!]/.test(lineBeforeDot[i]!)) {
        i -= 1;
      }
      const token = lineBeforeDot.slice(i + 1, end);

      // Handle float literals like `3.14`
      if (/^\d[\d_]*$/.test(token) && i >= 0 && lineBeforeDot[i] === '.') {
        let k = i - 1;
        if (k >= 0 && /\d/.test(lineBeforeDot[k]!)) {
          while (k >= 0 && /[\d_]/.test(lineBeforeDot[k]!)) {
            k -= 1;
          }
          i = k;
          segmentCount += 1;
          break;
        }
      }

      if (segmentCount === 0 && NON_RECEIVER_KEYWORDS.has(token)) {
        return null;
      }

      segmentCount += 1;
      // If preceded by single `.` (not `..`), continue absorbing receiver chain
      if (i >= 0 && lineBeforeDot[i] === '.' && (i === 0 || lineBeforeDot[i - 1] !== '.')) {
        i -= 1;
        continue;
      }
      break;
    }

    return null;
  }

  const receiverExpr = lineBeforeDot.slice(i + 1).trim();
  if (!receiverExpr) return null;
  const isBareNumberLiteral = /^\d[\d_]*$/.test(receiverExpr);
  return { receiverExpr, isBareNumberLiteral };
}

export function extractDotContext(docText: string, pos: number): DotContext | null {
  if (isInsideCommentOrString(docText, pos)) return null;

  const lineStart = docText.lastIndexOf('\n', pos - 1) + 1;
  const linePrefix = docText.slice(lineStart, pos);
  const match = linePrefix.match(/\.([A-Za-z_][A-Za-z0-9_]*!?)?$/);
  if (!match) return null;

  const partial = match[1] ?? '';
  const dotPos = pos - match[0].length;
  // Reject range operators `..` and `..=`
  if (dotPos > lineStart && docText[dotPos - 1] === '.') return null;

  const lineBeforeDot = docText.slice(lineStart, dotPos);
  const extracted = extractReceiverBeforeDot(lineBeforeDot);
  if (!extracted) return null;

  return {
    dotPos,
    from: dotPos + 1,
    partial,
    receiverExpr: extracted.receiverExpr,
    isBareNumberLiteral: extracted.isBareNumberLiteral,
  };
}

function inferIntersectReturnType(leftRaw: AocType, rightRaw: AocType): AocType {
  const l = unwrapOpt(leftRaw).type;
  const r = unwrapOpt(rightRaw).type;
  if (l.kind === 'Rectangle') {
    if (r.kind === 'Rectangle' || r.kind === 'Unknown') return tOpt(T_RECTANGLE);
    return tList(T_FPOINT);
  }
  if (l.kind === 'Box3') {
    return tOpt(T_BOX3);
  }
  if (l.kind === 'Segment' || l.kind === 'Ray' || l.kind === 'Line') {
    if (r.kind === 'Rectangle' || r.kind === 'Circle') return tList(T_FPOINT);
    return tOpt(T_FPOINT);
  }
  if (l.kind === 'Circle') {
    return tList(T_FPOINT);
  }
  return T_UNKNOWN;
}

function inferParseTemplateType(argRaw: string | undefined, isScan: boolean): AocType {
  if (!argRaw) return isScan ? tList(T_UNKNOWN) : tOpt(T_UNKNOWN);
  const trimmed = argRaw.trim();
  const quote = trimmed[0];
  if ((quote !== '"' && quote !== "'") || !trimmed.endsWith(quote) || trimmed.length < 2) {
    return isScan ? tList(T_UNKNOWN) : tOpt(T_UNKNOWN);
  }
  const tpl = trimmed.slice(1, -1);
  const caps: AocType[] = [];
  for (let i = 0; i < tpl.length; i += 1) {
    const ch = tpl[i]!;
    if (ch === '\\') {
      i += 1;
      continue;
    }
    if (ch === '{') {
      if (tpl[i + 1] === '{') {
        i += 1;
        continue;
      }
      const close = tpl.indexOf('}', i + 1);
      if (close < 0) break;
      const spec = tpl.slice(i + 1, close);
      if (spec === 'int' || spec === 'uint') caps.push(T_INT);
      else if (spec === 'float') caps.push(T_FLOAT);
      else if (spec === 'ident' || spec === 'word' || spec === 'rest') caps.push(T_STR);
      else if (spec === 'char') caps.push(T_CHAR);
      i = close;
    }
  }
  if (isScan) {
    if (caps.length === 0) return tList(T_STR);
    if (caps.length === 1) return tList(caps[0]!);
    return tList(tTuple(caps));
  }
  if (caps.length === 0) return T_BOOL;
  if (caps.length === 1) return tOpt(caps[0]!);
  return tOpt(tTuple(caps));
}

function inferMethodReturnType(
  recv: AocType,
  methodName: string,
  firstArgTy: AocType = T_UNKNOWN,
  argExprs: string[] = [],
  secondArgTy: AocType = T_UNKNOWN,
): AocType {
  const { type } = unwrapOpt(recv);
  switch (type.kind) {
    case 'Str':
      switch (methodName) {
        case 'lines':
        case 'words':
        case 'split':
          return tList(T_STR);
        case 'chars':
          return tList(T_CHAR);
        case 'nums':
          return tList(T_INT);
        case 'blocks':
          return tList(tList(T_STR));
        case 'int':
        case 'find':
        case 'code':
        case 'rotate_to!':
        case 'roll_to!':
        case 'period_len':
          return T_INT;
        case 'float':
          return T_FLOAT;
        case 'strip':
        case 'upper':
        case 'lower':
        case 'replace':
        case 'join':
        case 'rotate':
        case 'roll':
        case 'repeat_to':
        case 'period':
          return T_STR;
        case 'starts':
        case 'ends':
        case 'matches':
          return T_BOOL;
        case 'rotate!':
        case 'roll!':
          return T_UNIT;
        case 'rotate_to':
        case 'roll_to':
          return tTuple([T_STR, T_INT]);
        case 'scan':
          return inferParseTemplateType(argExprs[0], true);
        case 'parse':
          return inferParseTemplateType(argExprs[0], false);
        case 'as_bytes':
          return tSlice(T_U8);
        case 'as_str':
          return T_STR_SLICE;
        default:
          return T_UNKNOWN;
      }

    case 'List':
      switch (methodName) {
        case 'append':
        case 'extend':
        case 'insert':
        case 'remove':
        case 'sort':
        case 'sorted!':
        case 'reverse':
        case 'rotate!':
        case 'roll!':
          return T_UNIT;
        case 'pop':
          return type.item;
        case 'index':
        case 'count':
        case 'count_if':
        case 'count_distinct_by':
        case 'rotate_to!':
        case 'roll_to!':
        case 'period_len':
          return T_INT;
        case 'sorted':
        case 'rotate':
        case 'roll':
        case 'repeat_to':
        case 'period':
        case 'filter':
        case 'take':
        case 'drop':
          return type;
        case 'rotate_to':
        case 'roll_to':
          return tTuple([type, T_INT]);
        case 'map':
        case 'flat_map':
        case 'filter_map':
          return tList(T_UNKNOWN);
        case 'scan':
          return tList(firstArgTy);
        case 'fold':
          return firstArgTy;
        case 'reduce':
          return secondArgTy;
        case 'windows':
        case 'chunks':
          return tList(type);
        case 'enumerate':
          return tList(tTuple([T_INT, type.item]));
        case 'indices':
        case 'nums':
          return tList(T_INT);
        case 'find':
          return tOpt(type.item);
        case 'partition':
          return tTuple([type, type]);
        case 'rle':
          return tList(tTuple([type.item, T_INT]));
        case 'any':
        case 'all':
          return T_BOOL;
        case 'to_set':
          return tSet(type.item);
        case 'to_list':
          return type;
        case 'join':
          return T_STR;
        default:
          return T_UNKNOWN;
      }

    case 'Dict':
      switch (methodName) {
        case 'get':
        case 'pop':
          return type.value;
        case 'keys':
          return tList(type.key);
        case 'values':
          return tList(type.value);
        case 'items':
          return tList(tTuple([type.key, type.value]));
        case 'most_common':
        case 'least_common':
          return tList(tTuple([type.key, T_INT]));
        case 'update':
          return T_UNIT;
        default:
          return T_UNKNOWN;
      }

    case 'Set':
      switch (methodName) {
        case 'add':
        case 'discard':
        case 'remove':
        case 'extend':
          return T_UNIT;
        case 'count':
        case 'count_if':
        case 'count_distinct_by':
          return T_INT;
        case 'filter':
        case 'to_set':
          return type;
        case 'partition':
          return tTuple([type, type]);
        case 'sorted':
        case 'take':
        case 'drop':
        case 'to_list':
          return tList(type.item);
        case 'map':
        case 'flat_map':
        case 'filter_map':
          return tList(T_UNKNOWN);
        case 'scan':
          return tList(firstArgTy);
        case 'windows':
        case 'chunks':
          return tList(tList(type.item));
        case 'enumerate':
          return tList(tTuple([T_INT, type.item]));
        case 'nums':
          return tList(T_INT);
        case 'find':
          return tOpt(type.item);
        case 'rle':
          return tList(tTuple([type.item, T_INT]));
        case 'any':
        case 'all':
          return T_BOOL;
        case 'join':
          return T_STR;
        case 'fold':
          return firstArgTy;
        case 'reduce':
          return secondArgTy;
        default:
          return T_UNKNOWN;
      }

    case 'Grid':
      switch (methodName) {
        case 'find':
          return tOpt(T_POINT);
        case 'find_all':
        case 'neighbors':
          return tList(T_POINT);
        case 'only':
          return T_POINT;
        case 'get':
          return T_CHAR;
        case 'count':
          return T_INT;
        case 'bfs':
        case 'bfs_multi':
        case 'dijkstra':
          return tDict(T_POINT, T_INT);
        case 'path':
          return tOpt(tList(T_POINT));
        case 'regions':
          return tList(tList(T_POINT));
        case 'rotate':
        case 'flip':
        case 'transpose':
          return T_GRID;
        case 'show':
          return T_UNIT;
        default:
          return T_UNKNOWN;
      }

    case 'RectIndex':
      switch (methodName) {
        case 'any':
          return T_BOOL;
        case 'count':
          return T_INT;
        default:
          return T_UNKNOWN;
      }

    case 'Bits':
      switch (methodName) {
        case 'with_bit':
        case 'without_bit':
        case 'flip_bit':
        case 'invert':
          return T_BITS;
        case 'get':
        case 'contains':
        case 'any':
        case 'overlaps':
          return T_BOOL;
        case 'count':
        case 'max_at':
        case 'min_at':
        case 'sum_at':
          return T_INT;
        case 'first':
        case 'last':
          return { kind: 'Opt', inner: T_INT };
        case 'bits':
          return { kind: 'List', item: T_INT };
        default:
          return T_UNKNOWN;
      }

    case 'Rectangle':
      switch (methodName) {
        case 'resize':
        case 'shift':
          return T_RECTANGLE;
        case 'corners':
          return tList(T_POINT);
        case 'contains':
        case 'overlaps':
        case 'intersects':
          return T_BOOL;
        case 'intersect':
          return inferIntersectReturnType(type, firstArgTy);
        default:
          return T_UNKNOWN;
      }

    case 'Box3':
      switch (methodName) {
        case 'resize':
        case 'shift':
          return T_BOX3;
        case 'corners':
          return tList(T_POINT3);
        case 'contains':
        case 'overlaps':
        case 'intersects':
          return T_BOOL;
        case 'intersect':
          return tOpt(T_BOX3);
        default:
          return T_UNKNOWN;
      }

    case 'Segment':
      switch (methodName) {
        case 'contains':
        case 'intersects':
          return T_BOOL;
        case 'at':
        case 'project':
          return T_FPOINT;
        case 'dist':
          return T_FLOAT;
        case 'perp_at':
          return T_LINE;
        case 'lattice_points':
          return tList(T_POINT);
        case 'intersect':
          return inferIntersectReturnType(type, firstArgTy);
        default:
          return T_UNKNOWN;
      }

    case 'Ray':
    case 'Line':
      switch (methodName) {
        case 'contains':
        case 'intersects':
          return T_BOOL;
        case 'at':
        case 'project':
          return T_FPOINT;
        case 'dist':
          return T_FLOAT;
        case 'perp_at':
          return T_LINE;
        case 'intersect':
          return inferIntersectReturnType(type, firstArgTy);
        default:
          return T_UNKNOWN;
      }

    case 'Segment3':
    case 'Ray3':
    case 'Line3':
      switch (methodName) {
        case 'contains':
          return T_BOOL;
        case 'at':
        case 'project':
          return T_FPOINT3;
        case 'dist':
          return T_FLOAT;
        default:
          return T_UNKNOWN;
      }

    case 'Circle':
      switch (methodName) {
        case 'contains':
        case 'intersects':
          return T_BOOL;
        case 'tangents_from':
        case 'intersect':
          return tList(T_FPOINT);
        case 'tangent_lines':
          return tList(T_LINE);
        default:
          return T_UNKNOWN;
      }

    case 'Sphere':
      switch (methodName) {
        case 'contains':
        case 'intersects':
          return T_BOOL;
        default:
          return T_UNKNOWN;
      }

    case 'VisScene': {
      const visFn = VIS_FUNCTION_BY_NAME.get(methodName);
      return visFn && !visFn.moduleOnly ? T_UNIT : T_UNKNOWN;
    }

    case 'Char':
      return methodName === 'code' ? T_INT : T_UNKNOWN;

    case 'Int':
    case 'i8':
    case 'i16':
    case 'i32':
    case 'i128':
    case 'isize':
    case 'u8':
    case 'u16':
    case 'u32':
    case 'u64':
    case 'u128':
    case 'usize':
      if (type.kind === 'Int' && methodName === 'chr') {
        return T_CHAR;
      }
      if (
        methodName === 'checked_add' ||
        methodName === 'checked_sub' ||
        methodName === 'checked_mul' ||
        methodName === 'checked_div' ||
        methodName === 'checked_rem'
      ) {
        return tOpt(type);
      }
      if (
        methodName === 'wrapping_add' ||
        methodName === 'wrapping_sub' ||
        methodName === 'wrapping_mul' ||
        methodName === 'saturating_add' ||
        methodName === 'saturating_sub' ||
        methodName === 'saturating_mul' ||
        ((type.kind === 'Int' ||
          type.kind === 'i8' ||
          type.kind === 'i16' ||
          type.kind === 'i32' ||
          type.kind === 'i128' ||
          type.kind === 'isize') &&
          (methodName === 'div_trunc' || methodName === 'rem_trunc'))
      ) {
        return type;
      }
      return T_UNKNOWN;

    case 'Result':
      switch (methodName) {
        case 'is_ok':
        case 'is_err':
          return T_BOOL;
        case 'unwrap':
        case 'unwrap_or':
          return type.ok;
        case 'ok':
          return tOpt(type.ok);
        case 'err':
          return tOpt(type.err);
        default:
          return T_UNKNOWN;
      }

    case 'Bytes':
      switch (methodName) {
        case 'len':
          return T_USIZE;
        case 'is_empty':
          return T_BOOL;
        case 'get':
          return tOpt(T_U8);
        case 'push':
          return T_UNIT;
        case 'as_slice':
        case 'as_bytes':
          return tSlice(T_U8);
        case 'split_at_checked':
          return tOpt(tTuple([tSlice(T_U8), tSlice(T_U8)]));
        default:
          return T_UNKNOWN;
      }

    case 'Slice':
    case 'Array':
      switch (methodName) {
        case 'len':
          return T_USIZE;
        case 'is_empty':
          return T_BOOL;
        case 'get':
          return tOpt(type.elem);
        case 'split_at_checked':
          return tOpt(tTuple([tSlice(type.elem), tSlice(type.elem)]));
        default:
          return T_UNKNOWN;
      }

    case 'str':
      if (methodName === 'as_bytes') return tSlice(T_U8);
      if (methodName === 'as_str') return T_STR_SLICE;
      return T_UNKNOWN;

    default:
      return T_UNKNOWN;
  }
}

function inferAttrType(recv: AocType, attrName: string): AocType {
  const { type } = unwrapOpt(recv);
  switch (type.kind) {
    case 'Grid':
      if (attrName === 'w' || attrName === 'h') return T_INT;
      if (attrName === 'rows' || attrName === 'cols') return tList(T_STR);
      return T_UNKNOWN;
    case 'Bits':
      if (attrName === 'empty') return T_BOOL;
      return T_UNKNOWN;
    case 'Rectangle':
      if (attrName === 'lo' || attrName === 'hi' || attrName === 'size') return T_POINT;
      if (
        attrName === 'left' ||
        attrName === 'top' ||
        attrName === 'right' ||
        attrName === 'bottom' ||
        attrName === 'w' ||
        attrName === 'h' ||
        attrName === 'area' ||
        attrName === 'perimeter' ||
        attrName === 'cells'
      ) {
        return T_INT;
      }
      if (attrName === 'center') return T_FPOINT;
      if (attrName === 'empty') return T_BOOL;
      return T_UNKNOWN;
    case 'Box3':
      if (attrName === 'lo' || attrName === 'hi' || attrName === 'size') return T_POINT3;
      if (attrName === 'volume' || attrName === 'surface' || attrName === 'cells') return T_INT;
      if (attrName === 'center') return T_FPOINT3;
      if (attrName === 'empty') return T_BOOL;
      return T_UNKNOWN;
    case 'Segment':
      if (attrName === 'a' || attrName === 'b' || attrName === 'dir' || attrName === 'mid') return T_FPOINT;
      if (attrName === 'len' || attrName === 'len2') return T_FLOAT;
      return T_UNKNOWN;
    case 'Segment3':
      if (attrName === 'a' || attrName === 'b' || attrName === 'dir' || attrName === 'mid') return T_FPOINT3;
      if (attrName === 'len' || attrName === 'len2') return T_FLOAT;
      return T_UNKNOWN;
    case 'Ray':
      if (attrName === 'origin' || attrName === 'dir') return T_FPOINT;
      return T_UNKNOWN;
    case 'Ray3':
      if (attrName === 'origin' || attrName === 'dir') return T_FPOINT3;
      return T_UNKNOWN;
    case 'Line':
      if (attrName === 'a' || attrName === 'dir') return T_FPOINT;
      return T_UNKNOWN;
    case 'Line3':
      if (attrName === 'a' || attrName === 'dir') return T_FPOINT3;
      return T_UNKNOWN;
    case 'Circle':
      if (attrName === 'center') return T_FPOINT;
      if (attrName === 'r' || attrName === 'area' || attrName === 'perimeter') return T_FLOAT;
      return T_UNKNOWN;
    case 'Sphere':
      if (attrName === 'center') return T_FPOINT3;
      if (attrName === 'r' || attrName === 'volume' || attrName === 'surface') return T_FLOAT;
      return T_UNKNOWN;
    default:
      return T_UNKNOWN;
  }
}

function listItemOf(ty: AocType): AocType {
  const { type } = unwrapOpt(ty);
  if (type.kind === 'List' || type.kind === 'Set') return type.item;
  if (type.kind === 'Slice' || type.kind === 'Array') return type.elem;
  if (type.kind === 'Bytes') return T_U8;
  if (type.kind === 'Str') return T_CHAR;
  return T_UNKNOWN;
}

function rangeItem(raw: string, ty: AocType): AocType {
  return ty.kind === 'Char' || /^(['"])(?:\\.|[^\\])\1$/u.test(raw.trim()) ? T_CHAR : T_INT;
}

function inferBuiltinCallReturnType(
  fname: string,
  argExprs: string[],
  env: ReadonlyMap<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
  depth: number,
): AocType {
  const userFn = fnEnv.get(fname);
  if (userFn && userFn.kind === 'Func') {
    return userFn.ret;
  }

  const argType = (idx: number): AocType => {
    const raw = argExprs[idx];
    if (!raw) return T_UNKNOWN;
    // Strip named arg prefix `key=...`
    const eqMatch = raw.match(/^[A-Za-z_][A-Za-z0-9_]*\s*=(?!=)\s*(.*)$/);
    return inferExprTypeInternal(eqMatch ? eqMatch[1]! : raw, env, fnEnv, depth + 1);
  };

  const math = MATH_FUNCTIONS.find(([name]) => name === fname);
  if (math) {
    const out = math[2] === 'Bool' ? T_BOOL : T_FLOAT;
    const first = unwrapOpt(argType(0)).type;
    return argExprs.length === 1 && (first.kind === 'List' || first.kind === 'Set') ? tList(out) : out;
  }

  switch (fname) {
    case 'range':
      return tList(rangeItem(argExprs[0] ?? '', argType(0)));
    case 'input':
    case 'str':
      return T_STR;
    case 'Bytes':
      return T_BYTES;
    case 'Ok':
      return tResult(argType(0), T_UNKNOWN);
    case 'Err':
      return tResult(T_UNKNOWN, argType(0));
    case 'i8':
      return T_I8;
    case 'i16':
      return T_I16;
    case 'i32':
      return T_I32;
    case 'i64':
      return T_INT;
    case 'i128':
      return T_I128;
    case 'isize':
      return T_ISIZE;
    case 'u8':
      return T_U8;
    case 'u16':
      return T_U16;
    case 'u32':
      return T_U32;
    case 'u64':
      return T_U64;
    case 'u128':
      return T_U128;
    case 'usize':
      return T_USIZE;
    case 'f32':
      return T_F32;
    case 'f64':
      return T_FLOAT;
    case 'Grid':
      return T_GRID;
    case 'RectIndex':
      return T_RECT_INDEX;
    case 'Bits':
      return T_BITS;
    case 'len':
    case 'int':
    case 'gcd':
    case 'lcm':
    case 'count':
    case 'count_in_rect':
    case 'bsearch':
    case 'covered_len':
    case 'manhattan':
    case 'count_paths':
    case 'choose':
    case 'factorial':
    case 'isqrt':
    case 'mod_pow':
    case 'from_digits':
    case 'shoelace2':
    case 'rotate_to!':
    case 'roll_to!':
    case 'period_len':
      return T_INT;
    case 'float':
    case 'mean':
    case 'shoelace':
    case 'extrapolate':
      return T_FLOAT;
    case 'all':
    case 'any':
    case 'in_rect':
      return T_BOOL;
    case 'print':
    case 'sorted!':
    case 'rotate!':
    case 'roll!':
      return T_UNIT;
    case 'dbg':
      return argExprs.length <= 1 ? argType(0) : T_STR;
    case 'tap':
      return argType(0);
    case 'set':
      return argExprs.length === 0 ? tSet(T_UNKNOWN) : tSet(listItemOf(argType(0)));
    case 'list':
      return argExprs.length === 0 ? tList(T_UNKNOWN) : tList(listItemOf(argType(0)));
    case 'digits':
    case 'divisors':
    case 'find':
      return tList(T_INT);
    case 'merge_intervals':
    case 'subtract_intervals':
      return tList(T_POINT);
    case 'turn_left':
    case 'turn_right':
    case 'turn_back':
    case 'divmod':
    case 'cycle':
      return T_POINT;
    case 'crt':
      return tOpt(T_POINT);
    case 'mod_inv':
      return tOpt(T_INT);
    case 'solve':
      return tOpt(tList(T_FLOAT));
    case 'sorted':
    case 'unique':
    case 'take':
    case 'drop':
    case 'cumsum':
    case 'diff': {
      const a0 = unwrapOpt(argType(0)).type;
      if (a0.kind === 'List') return a0;
      if (a0.kind === 'Set') return tList(a0.item);
      return tList(T_UNKNOWN);
    }
    case 'reversed': {
      const a0 = unwrapOpt(argType(0)).type;
      if (a0.kind === 'Set') return tList(a0.item);
      return a0.kind === 'Str' || a0.kind === 'List' ? a0 : T_UNKNOWN;
    }
    case 'rotate':
    case 'roll':
    case 'repeat_to':
    case 'period': {
      const a0 = unwrapOpt(argType(0)).type;
      return a0.kind === 'Str' || a0.kind === 'List' ? a0 : T_UNKNOWN;
    }
    case 'rotate_to':
    case 'roll_to':
      return tTuple([unwrapOpt(argType(0)).type, T_INT]);
    case 'pairs':
    case 'all_pairs': {
      const item = listItemOf(argType(0));
      return tList(tTuple([item, item]));
    }
    case 'triples': {
      const item = listItemOf(argType(0));
      return tList(tTuple([item, item, item]));
    }
    case 'windows':
    case 'chunks':
    case 'combinations':
    case 'comb_rep':
    case 'choices':
    case 'permutations':
    case 'subsets':
      return tList(tList(listItemOf(argType(0))));
    case 'enumerate':
      return tList(tTuple([T_INT, listItemOf(argType(0))]));
    case 'rle':
      return tList(tTuple([listItemOf(argType(0)), T_INT]));
    case 'zip':
    case 'product':
      return tList(tTuple(argExprs.map((_, idx) => listItemOf(argType(idx)))));
    case 'flatten':
      return tList(listItemOf(listItemOf(argType(0))));
    case 'transpose':
      return tList(tList(listItemOf(listItemOf(argType(0)))));
    case 'count_by':
      return tDict(listItemOf(argType(0)), T_INT);
    case 'group_by':
      return tDict(T_UNKNOWN, tList(listItemOf(argType(0))));
    case 'most_common':
    case 'least_common': {
      const a0 = unwrapOpt(argType(0)).type;
      if (a0.kind === 'Dict') return tList(tTuple([a0.key, T_INT]));
      return tList(tTuple([listItemOf(a0), T_INT]));
    }
    case 'graph':
    case 'digraph': {
      const edge = listItemOf(argType(0));
      const v = edge.kind === 'Tuple' && edge.items[0] ? edge.items[0] : T_UNKNOWN;
      return tDict(v, tList(v));
    }
    case 'wgraph':
    case 'wdigraph': {
      const edge = listItemOf(argType(0));
      const v = edge.kind === 'Tuple' && edge.items[0] ? edge.items[0] : T_UNKNOWN;
      return tDict(v, tList(tTuple([v, T_INT])));
    }
    case 'bfs':
    case 'dijkstra':
      return tDict(argType(0), T_INT);
    case 'bfs_multi':
      return tDict(listItemOf(argType(0)), T_INT);
    case 'dfs':
      return tList(argType(0));
    case 'components':
      return tList(tList(listItemOf(argType(0))));
    case 'max_clique': {
      const a0 = unwrapOpt(argType(0)).type;
      return tList(a0.kind === 'Dict' ? a0.key : T_UNKNOWN);
    }
    case 'path':
      return tOpt(tList(argType(0)));
    case 'toposort':
      return tOpt(tList(listItemOf(argType(0))));
    case 'dijkstra_path':
    case 'astar':
      return tOpt(tTuple([T_INT, tList(argType(0))]));
    case 'dijkstra_best':
      return tOpt(tTuple([T_INT, tSet(argType(0))]));
    case 'repeat':
      return argExprs.length === 3 ? argType(0) : tList(argType(0));
    case 'fixpoint':
      return tTuple([argType(0), T_INT]);
    case 'abs':
    case 'clamp':
    case 'min':
    case 'max': {
      const a0 = unwrapOpt(argType(0)).type;
      if (
        (fname === 'min' || fname === 'max') &&
        argExprs.length === 1 &&
        (a0.kind === 'List' || a0.kind === 'Set')
      ) {
        return a0.item;
      }
      if ((fname === 'min' || fname === 'max') && argExprs.length === 2) {
        if (a0.kind === 'List' || a0.kind === 'Set') return a0;
        const a1 = unwrapOpt(argType(1)).type;
        if (a1.kind === 'List' || a1.kind === 'Set') return a1;
      }
      return a0;
    }
    case 'sum':
    case 'prod':
    case 'median': {
      const item = listItemOf(argType(0));
      return item.kind === 'Bool' ? T_INT : item;
    }
    case 'sign':
    case 'floor':
    case 'ceil':
    case 'round': {
      const a0 = unwrapOpt(argType(0)).type;
      if (a0.kind === 'Set') return tSet(T_INT);
      return a0.kind === 'List' ? tList(T_INT) : T_INT;
    }
    case 'sqrt': {
      const a0 = unwrapOpt(argType(0)).type;
      return a0.kind === 'List' || a0.kind === 'Set' ? tList(T_FLOAT) : T_FLOAT;
    }
    case 'Rectangle':
    case 'Rect':
      return T_RECTANGLE;
    case 'Circle':
      return T_CIRCLE;
    case 'Sphere':
      return T_SPHERE;
    case 'Box': {
      const a0 = unwrapOpt(argType(0)).type;
      const a1 = unwrapOpt(argType(1)).type;
      const is3 =
        (a0.kind === 'Tuple' && a0.items.length === 3) ||
        (a1.kind === 'Tuple' && a1.items.length === 3);
      return is3 ? T_BOX3 : T_RECTANGLE;
    }
    case 'bbox': {
      const item = unwrapOpt(listItemOf(argType(0))).type;
      return item.kind === 'Tuple' && item.items.length === 3 ? T_BOX3 : T_RECTANGLE;
    }
    case 'Segment': {
      const a0 = unwrapOpt(argType(0)).type;
      const a1 = unwrapOpt(argType(1)).type;
      const is3 =
        (a0.kind === 'Tuple' && a0.items.length === 3) ||
        (a1.kind === 'Tuple' && a1.items.length === 3);
      return is3 ? T_SEGMENT3 : T_SEGMENT;
    }
    case 'Ray':
    case 'ray_through': {
      const a0 = unwrapOpt(argType(0)).type;
      const a1 = unwrapOpt(argType(1)).type;
      const is3 =
        (a0.kind === 'Tuple' && a0.items.length === 3) ||
        (a1.kind === 'Tuple' && a1.items.length === 3);
      return is3 ? T_RAY3 : T_RAY;
    }
    case 'Line': {
      const a0 = unwrapOpt(argType(0)).type;
      const a1 = unwrapOpt(argType(1)).type;
      const is3 =
        (a0.kind === 'Tuple' && a0.items.length === 3) ||
        (a1.kind === 'Tuple' && a1.items.length === 3);
      return is3 ? T_LINE3 : T_LINE;
    }
    case 'ccw':
      return T_INT;
    case 'dist':
      return T_FLOAT;
    case 'dot':
    case 'dist2': {
      const a0 = unwrapOpt(argType(0)).type;
      const a1 = unwrapOpt(argType(1)).type;
      const isF =
        (a0.kind === 'Tuple' && a0.items.some((it) => it.kind === 'Float')) ||
        (a1.kind === 'Tuple' && a1.items.some((it) => it.kind === 'Float'));
      return isF ? T_FLOAT : T_INT;
    }
    case 'cross': {
      const a0 = unwrapOpt(argType(0)).type;
      const a1 = unwrapOpt(argType(1)).type;
      const is3 =
        (a0.kind === 'Tuple' && a0.items.length === 3) ||
        (a1.kind === 'Tuple' && a1.items.length === 3);
      const isF =
        (a0.kind === 'Tuple' && a0.items.some((it) => it.kind === 'Float')) ||
        (a1.kind === 'Tuple' && a1.items.some((it) => it.kind === 'Float'));
      if (is3) return isF ? T_FPOINT3 : T_POINT3;
      return isF ? T_FLOAT : T_INT;
    }
    case 'perp': {
      const a0 = unwrapOpt(argType(0)).type;
      const isF = a0.kind === 'Tuple' && a0.items.some((it) => it.kind === 'Float');
      return isF ? T_FPOINT : T_POINT;
    }
    case 'unit_step': {
      const a0 = unwrapOpt(argType(0)).type;
      return a0.kind === 'Tuple' && a0.items.length === 3 ? T_POINT3 : T_POINT;
    }
    case 'is_parallel':
    case 'is_perp':
    case 'intersects':
      return T_BOOL;
    case 'intersect':
      return inferIntersectReturnType(argType(0), argType(1));
    default:
      return T_UNKNOWN;
  }
}

function findTopLevelBinaryOp(expr: string, ops: readonly string[]): { idx: number; op: string } | null {
  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let inString: false | '"' | "'" = false;

  // Scan right-to-left for left-associative split
  for (let i = expr.length - 1; i >= 0; i -= 1) {
    const ch = expr[i]!;
    if (ch === '"' || ch === "'") {
      let backslashes = 0;
      let k = i - 1;
      while (k >= 0 && expr[k] === '\\') {
        backslashes += 1;
        k -= 1;
      }
      if (backslashes % 2 === 0) {
        if (inString === false) inString = ch;
        else if (inString === ch) inString = false;
      }
      continue;
    }
    if (inString !== false) continue;
    if (ch === ')') depthParen += 1;
    else if (ch === '(') depthParen = Math.max(0, depthParen - 1);
    else if (ch === ']') depthBracket += 1;
    else if (ch === '[') depthBracket = Math.max(0, depthBracket - 1);
    else if (ch === '}') depthBrace += 1;
    else if (ch === '{') depthBrace = Math.max(0, depthBrace - 1);
    if (depthParen > 0 || depthBracket > 0 || depthBrace > 0) continue;

    for (const op of ops) {
      const start = i - op.length + 1;
      if (start <= 0) continue;
      if (!expr.startsWith(op, start)) continue;
      if (/^[a-z]+$/.test(op)) {
        const before = expr[start - 1] ?? ' ';
        const after = expr[i + 1] ?? ' ';
        if (/[A-Za-z0-9_]/.test(before) || /[A-Za-z0-9_]/.test(after)) continue;
      }
      // Avoid splitting unary +/- or compound operators (`->`, `=>`, `++`, `**`, `//`, `==`, `!=`, `<=`, `>=`)
      if (op === '+' || op === '-') {
        const prev = expr[start - 1] ?? '';
        const next = expr[i + 1] ?? '';
        if (prev === op || next === op || next === '=' || next === '>') continue;
        const leftTrim = expr.slice(0, start).trimEnd();
        if (!leftTrim || /[(\[{,=+\-*/%<>!&|^:.]/.test(leftTrim[leftTrim.length - 1]!)) continue;
      }
      if (op === '..' && expr[i + 1] === '=') {
        continue;
      }
      if (op === '*' || op === '/') {
        const prev = expr[start - 1] ?? '';
        const next = expr[i + 1] ?? '';
        if (prev === op || next === op || next === '=') continue;
      }
      if (op === '>') {
        const prev = expr[start - 1] ?? '';
        const next = expr[i + 1] ?? '';
        if (
          prev === '-' ||
          prev === '=' ||
          prev === '|' ||
          prev === '?' ||
          prev === '>' ||
          next === '=' ||
          next === '>'
        ) {
          continue;
        }
      }
      if (op === '<') {
        const prev = expr[start - 1] ?? '';
        const next = expr[i + 1] ?? '';
        if (prev === '<' || next === '=' || next === '<') continue;
      }
      if (op === '|') {
        const prev = expr[start - 1] ?? '';
        const next = expr[i + 1] ?? '';
        if (prev === '|' || next === '>' || next === '?' || next === '|') continue;
      }
      if (op === '|>' || op === '|?>') {
        const next = expr[i + 1] ?? '';
        if (next === '>') continue;
      }
      return { idx: start, op };
    }
  }
  return null;
}

const PIPE_OPS: readonly PipeOpStr[] = ['|?>>', '|?>', '|>>', '|>'];
const PIPE_CONT_OPS = ['|?>>', '|?>', '|>>', '|>', '??'] as const;

function startsWithPipeCont(trimmed: string): boolean {
  return PIPE_CONT_OPS.some((op) => trimmed.startsWith(op));
}

function endsWithPipeCont(trimmed: string): boolean {
  return PIPE_CONT_OPS.some((op) => trimmed.endsWith(op));
}

function containsPipeItOutsideStrings(expr: string): boolean {
  let inString: false | '"' | "'" = false;
  let parenDepth = 0;
  for (let i = 0; i < expr.length; i += 1) {
    const ch = expr[i]!;
    if (inString) {
      if (ch === '\\') i += 1;
      else if (ch === inString) inString = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = ch;
      continue;
    }
    if (ch === '(') {
      const close = findMatchingClose(expr, i);
      if (close > i) {
        const inner = expr.slice(i + 1, close);
        // Inside `(a |> b)`, `it` after the inner pipe belongs to the inner pipe, not outer
        const innerPipe = findTopLevelBinaryOp(inner, PIPE_OPS);
        if (innerPipe) {
          if (containsPipeItOutsideStrings(inner.slice(0, innerPipe.idx))) return true;
          i = close;
          continue;
        }
      }
      parenDepth += 1;
      continue;
    }
    if (ch === ')') {
      parenDepth = Math.max(0, parenDepth - 1);
      continue;
    }
    if (
      ch === 'i' &&
      expr[i + 1] === 't' &&
      !(i > 0 && /[A-Za-z0-9_.]/.test(expr[i - 1]!)) &&
      !(i + 2 < expr.length && /[A-Za-z0-9_]/.test(expr[i + 2]!))
    ) {
      void parenDepth;
      return true;
    }
  }
  return false;
}

function parseInlineLambda(
  raw: string,
): { params: string[]; body: string } | null {
  const s = raw.trim();
  const arrow = findTopLevelBinaryOp(s, ['=>']);
  if (!arrow) return null;
  const lhs = s.slice(0, arrow.idx).trim();
  const body = s.slice(arrow.idx + 2).trim();
  if (!body) return null;
  if (lhs.startsWith('(') && lhs.endsWith(')') && findMatchingClose(lhs, 0) === lhs.length - 1) {
    const inner = lhs.slice(1, -1).trim();
    const params =
      inner.length === 0
        ? []
        : splitTopLevel(inner, ',').map((p) => p.trim());
    if (params.every((p) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(p))) {
      return { params, body };
    }
    return null;
  }
  if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(lhs)) {
    return { params: [lhs], body };
  }
  return null;
}

function bindLambdaParamsForInput(
  targetEnv: Map<string, AocType>,
  params: string[],
  inputTy: AocType,
): void {
  const unwrapped = unwrapOpt(inputTy).type;
  if (params.length >= 2 && unwrapped.kind === 'Tuple' && unwrapped.items.length === params.length) {
    params.forEach((p, idx) => {
      if (p !== '_') targetEnv.set(p, unwrapped.items[idx]!);
    });
    return;
  }
  if (params[0] && params[0] !== '_') {
    targetEnv.set(params[0], inputTy);
  }
}

function inferBoundMethodStepType(
  stepIn: AocType,
  exprRaw: string,
  env: ReadonlyMap<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
  depth: number,
): AocType {
  if (depth > 48) return T_UNKNOWN;
  const expr = exprRaw.trim();
  if (!expr) return T_UNKNOWN;

  if (expr.startsWith('(') && expr.endsWith(')') && findMatchingClose(expr, 0) === expr.length - 1) {
    return inferBoundMethodStepType(stepIn, expr.slice(1, -1), env, fnEnv, depth + 1);
  }

  // Chained postfix method call after a bound method: `"".join.upper()`, `"-".join.split("-")`
  if (expr.endsWith(')')) {
    const openIdx = findMatchingOpen(expr, expr.length - 1);
    if (openIdx > 0) {
      const callee = expr.slice(0, openIdx).trim();
      const postMatch = callee.match(/^([\s\S]+)\.([A-Za-z_][A-Za-z0-9_]*!?)$/);
      if (postMatch && !postMatch[1]!.endsWith('.')) {
        const innerTy = inferBoundMethodStepType(stepIn, postMatch[1]!, env, fnEnv, depth + 1);
        if (innerTy.kind !== 'Unknown') {
          const argsRaw = expr.slice(openIdx + 1, -1).trim();
          const argExprs = argsRaw.length === 0 ? [] : splitTopLevel(argsRaw, ',').map((a) => a.trim());
          const firstArgTy =
            argExprs[0] !== undefined
              ? inferExprTypeInternal(
                  argExprs[0].replace(/^[A-Za-z_][A-Za-z0-9_]*\s*=(?!=)\s*/, ''),
                  env,
                  fnEnv,
                  depth + 1,
                )
              : T_UNKNOWN;
          return inferMethodReturnType(innerTy, postMatch[2]!, firstArgTy, argExprs);
        }
      }
    }
  }

  // Bound method reference `<target>.<method>` (where `<method>` is not an attribute on `<target>`)
  const boundMatch = expr.match(/^([\s\S]+)\.([A-Za-z_][A-Za-z0-9_]*)$/);
  if (boundMatch && !boundMatch[1]!.endsWith('.')) {
    const targetRaw = boundMatch[1]!.trim();
    const methodName = boundMatch[2]!;
    const existingTarget = env.get(targetRaw);
    if (!existingTarget || existingTarget.kind === 'Unknown') {
      const modFn = fnEnv.get(`${targetRaw}::${methodName}`);
      if (modFn && modFn.kind === 'Func') {
        return modFn.ret;
      }
    }
    const targetTy = inferExprTypeInternal(targetRaw, env, fnEnv, depth + 1);
    if (targetTy.kind !== 'Unknown' && inferAttrType(targetTy, methodName).kind === 'Unknown') {
      return inferMethodReturnType(targetTy, methodName, stepIn, []);
    }
  }

  return T_UNKNOWN;
}

function inferPipeStepOutput(
  stepIn: AocType,
  rhsRaw: string,
  env: ReadonlyMap<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
  depth: number,
): AocType {
  const rhs = rhsRaw.trim();
  if (!rhs) return T_UNKNOWN;

  // 1. Explicit `it` expression
  if (containsPipeItOutsideStrings(rhs)) {
    const pipeEnv = new Map(env);
    pipeEnv.set('it', stepIn);
    return inferExprTypeInternal(rhs, pipeEnv, fnEnv, depth + 1);
  }

  // 2. Inline lambda `x => ...` or `(a, b) => ...`
  const lam = parseInlineLambda(rhs);
  if (lam) {
    const lamEnv = new Map(env);
    bindLambdaParamsForInput(lamEnv, lam.params, stepIn);
    return inferExprTypeInternal(lam.body, lamEnv, fnEnv, depth + 1);
  }

  // 3. Explicitly parenthesized expression `(expr)` -> callable or parenthesized bound method
  if (rhs.startsWith('(') && rhs.endsWith(')') && findMatchingClose(rhs, 0) === rhs.length - 1) {
    const inner = rhs.slice(1, -1).trim();
    const calleeTy = inferExprTypeInternal(inner, env, fnEnv, depth + 1);
    if (calleeTy.kind === 'Func') return calleeTy.ret;
    return inferBoundMethodStepType(stepIn, inner, env, fnEnv, depth + 1);
  }

  // 4. Peel trailing `!` and `[...]` postfixes
  type Postfix = { kind: 'unwrap' } | { kind: 'index'; content: string };
  const postfixes: Postfix[] = [];
  let core = rhs;
  while (core.length > 0) {
    if (core.endsWith('!') && !core.endsWith('!=')) {
      postfixes.push({ kind: 'unwrap' });
      core = core.slice(0, -1).trimEnd();
      continue;
    }
    if (core.endsWith(']')) {
      const openIdx = findMatchingOpen(core, core.length - 1);
      if (openIdx > 0) {
        postfixes.push({ kind: 'index', content: core.slice(openIdx + 1, -1).trim() });
        core = core.slice(0, openIdx).trimEnd();
        continue;
      }
    }
    break;
  }

  let head = '';
  let argExprs: string[] = [];
  let hasParens = false;
  if (core.endsWith(')')) {
    const openIdx = findMatchingOpen(core, core.length - 1);
    if (openIdx > 0) {
      const callee = core.slice(0, openIdx).trim();
      if (/^(?:(?:std::)?[A-Za-z_][A-Za-z0-9_]*::)?[A-Za-z_][A-Za-z0-9_]*!?$/.test(callee)) {
        head = callee;
        hasParens = true;
        const argsRaw = core.slice(openIdx + 1, -1).trim();
        argExprs = argsRaw.length === 0 ? [] : splitTopLevel(argsRaw, ',').map((a) => a.trim());
      }
    }
  } else if (/^(?:(?:std::)?[A-Za-z_][A-Za-z0-9_]*::)?[A-Za-z_][A-Za-z0-9_]*!?$/.test(core)) {
    head = core;
  }

  let baseTy: AocType = T_UNKNOWN;
  if (head) {
    const varTy = env.get(head);
    const userFn = fnEnv.get(head);
    const SYNTH = '__pipe_synth__';
    const synthEnv = new Map(env);
    synthEnv.set(SYNTH, stepIn);

    if (varTy && varTy.kind === 'Func') {
      baseTy = varTy.ret;
    } else if (userFn && userFn.kind === 'Func') {
      baseTy = userFn.ret;
    } else {
      const unwrappedIn = unwrapOpt(stepIn).type;
      const isZeroArgMaskBuiltin =
        !hasParens &&
        ((head === 'find' && unwrappedIn.kind === 'List') ||
          ((head === 'any' || head === 'all' || head === 'count') &&
            (unwrappedIn.kind === 'List' || unwrappedIn.kind === 'Set')));

      if (!hasParens) {
        const attrTy = inferAttrType(stepIn, head);
        if (attrTy.kind !== 'Unknown') {
          baseTy = attrTy;
        }
      }
      if (baseTy.kind === 'Unknown' && !isZeroArgMaskBuiltin) {
        const firstArgTy =
          argExprs[0] !== undefined
            ? inferExprTypeInternal(
                argExprs[0].replace(/^[A-Za-z_][A-Za-z0-9_]*\s*=(?!=)\s*/, ''),
                env,
                fnEnv,
                depth + 1,
              )
            : T_UNKNOWN;
        const secondArgTy =
          argExprs[1] !== undefined
            ? inferExprTypeInternal(
                argExprs[1].replace(/^[A-Za-z_][A-Za-z0-9_]*\s*=(?!=)\s*/, ''),
                env,
                fnEnv,
                depth + 1,
              )
            : T_UNKNOWN;
        const methTy = inferMethodReturnType(stepIn, head, firstArgTy, argExprs, secondArgTy);
        if (methTy.kind !== 'Unknown') {
          baseTy = methTy;
          if (
            baseTy.kind === 'List' &&
            baseTy.item.kind === 'Unknown' &&
            (head === 'map' || head === 'filter_map' || head === 'flat_map') &&
            argExprs.length === 1 &&
            (unwrappedIn.kind === 'List' || unwrappedIn.kind === 'Set')
          ) {
            const mapped = inferPipeStepOutput(unwrappedIn.item, argExprs[0]!, env, fnEnv, depth + 1);
            baseTy = tList(
              head === 'flat_map'
                ? listItemOf(mapped)
                : head === 'filter_map'
                  ? unwrapOpt(mapped).type
                  : mapped,
            );
          }
        }
      }
      if (baseTy.kind === 'Unknown') {
        baseTy = inferBuiltinCallReturnType(head, [SYNTH, ...argExprs], synthEnv, fnEnv, depth + 1);
      }
    }
  } else {
    baseTy = inferBoundMethodStepType(stepIn, core, env, fnEnv, depth + 1);
  }

  for (let i = postfixes.length - 1; i >= 0; i -= 1) {
    const pf = postfixes[i]!;
    if (pf.kind === 'unwrap') {
      baseTy = unwrapOpt(baseTy).type;
    } else {
      const u = unwrapOpt(baseTy).type;
      const isSlice = splitTopLevel(pf.content, ':').length > 1;
      if (isSlice) {
        if (u.kind === 'List' || u.kind === 'Str') baseTy = u;
        else if (u.kind === 'Slice' || u.kind === 'Array') baseTy = tSlice(u.elem);
        else if (u.kind === 'Bytes') baseTy = tSlice(T_U8);
        else baseTy = T_UNKNOWN;
      } else if (u.kind === 'List') {
        const idxTy = inferExprTypeInternal(pf.content, env, fnEnv, depth + 1);
        baseTy = idxTy.kind === 'List' && idxTy.item.kind === 'Bool' ? u : u.item;
      } else if (u.kind === 'Slice' || u.kind === 'Array') {
        baseTy = u.elem;
      } else if (u.kind === 'Bytes') {
        baseTy = T_U8;
      } else if (u.kind === 'Str' || u.kind === 'Grid') {
        baseTy = T_CHAR;
      } else if (u.kind === 'Dict') {
        baseTy = u.value;
      } else if (u.kind === 'Tuple') {
        const tupleIdx = parseTupleIndexConst(pf.content);
        baseTy = tupleIdx !== null ? (u.items[tupleIdx] ?? T_UNKNOWN) : T_UNKNOWN;
      } else {
        baseTy = T_UNKNOWN;
      }
    }
  }

  return baseTy;
}

function inferPipeExprType(
  lhsRaw: string,
  op: PipeOpStr,
  rhsRaw: string,
  env: ReadonlyMap<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
  depth: number,
): AocType {
  const lhsTy = inferExprTypeInternal(lhsRaw, env, fnEnv, depth + 1);
  const stepIn =
    op === '|>'
      ? lhsTy
      : op === '|?>'
        ? unwrapOpt(lhsTy).type
        : listItemOf(lhsTy);
  const stepOut = inferPipeStepOutput(stepIn, rhsRaw, env, fnEnv, depth);
  if (op === '|>') return stepOut;
  if (op === '|?>') {
    return stepOut.kind === 'Unit' ? T_UNIT : tOpt(unwrapOpt(stepOut).type);
  }
  if (op === '|>>') return tList(stepOut);
  return tList(unwrapOpt(stepOut).type);
}

function inferExprTypeInternal(
  rawExpr: string,
  env: ReadonlyMap<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
  depth: number,
): AocType {
  if (depth > 48) return T_UNKNOWN;
  const expr = rawExpr.trim();
  if (!expr) return T_UNKNOWN;

  // Parenthesized expression or tuple literal
  if (expr.startsWith('(') && expr.endsWith(')') && findMatchingClose(expr, 0) === expr.length - 1) {
    const inner = expr.slice(1, -1).trim();
    if (!inner) return T_UNIT;
    const parts = splitTopLevel(inner, ',');
    if (parts.length >= 2) {
      return tTuple(parts.map((p) => inferExprTypeInternal(p, env, fnEnv, depth + 1)));
    }
    return inferExprTypeInternal(inner, env, fnEnv, depth + 1);
  }

  // Block expression `do { ... }`
  if (/^do\s*\{/.test(expr)) {
    const braceIdx = expr.indexOf('{');
    if (braceIdx !== -1 && findMatchingClose(expr, braceIdx) === expr.length - 1) {
      const body = expr.slice(braceIdx + 1, -1).trim();
      if (!body || body.endsWith(';')) return T_UNIT;
      const semiParts = splitTopLevel(body, ';').filter((p) => p.trim().length > 0);
      const lastChunk = (semiParts[semiParts.length - 1] ?? '').trim();
      const lastLines = lastChunk
        .split('\n')
        .map((l) => l.replace(/\/\/.*$/, '').trim())
        .filter((l) => l.length > 0);
      const tail = lastLines[lastLines.length - 1] ?? '';
      if (!tail || /^(?:if|elif|else|for|while|pass|break|continue|return|assert)\b/.test(tail)) {
        return T_UNIT;
      }
      if (/^[A-Za-z_][A-Za-z0-9_]*\s*(?:=(?!=)|[+\-*/%]=)/.test(tail)) {
        return T_UNIT;
      }
      return inferExprTypeInternal(tail, env, fnEnv, depth + 1);
    }
  }

  // Ternary expression `then_expr if cond else else_expr`
  const ternaryElse = findTopLevelBinaryOp(expr, ['else']);
  if (ternaryElse) {
    const beforeElse = expr.slice(0, ternaryElse.idx);
    const ternaryIf = findTopLevelBinaryOp(beforeElse, ['if']);
    if (ternaryIf) {
      const thenTy = inferExprTypeInternal(beforeElse.slice(0, ternaryIf.idx), env, fnEnv, depth + 1);
      const elseTy = inferExprTypeInternal(expr.slice(ternaryElse.idx + 4), env, fnEnv, depth + 1);
      return moreSpecificType(thenTy, elseTy);
    }
  }

  // Null coalescing `a ?? b`
  const coalesce = findTopLevelBinaryOp(expr, ['??']);
  if (coalesce) {
    const lhs = inferExprTypeInternal(expr.slice(0, coalesce.idx), env, fnEnv, depth + 1);
    const rhs = inferExprTypeInternal(expr.slice(coalesce.idx + 2), env, fnEnv, depth + 1);
    return moreSpecificType(unwrapOpt(lhs).type, rhs);
  }

  // Pipeline operators (`|>`, `|?>`, `|>>`, `|?>>`) — stronger than comparisons & `??` (with mid-pipe `??` handled below)
  // First check comparisons & boolean operators (which are weaker than pipelines)
  const cmpOp = findTopLevelBinaryOp(expr, ['or', 'and', '==', '!=', '<=', '>=', '<', '>', 'in']);
  if (cmpOp) {
    if (cmpOp.op !== 'or' && cmpOp.op !== 'and' && cmpOp.op !== 'in') {
      const lhs = inferExprTypeInternal(expr.slice(0, cmpOp.idx), env, fnEnv, depth + 1);
      const rhs = inferExprTypeInternal(expr.slice(cmpOp.idx + cmpOp.op.length), env, fnEnv, depth + 1);
      if (lhs.kind === 'List' || rhs.kind === 'List') return tList(T_BOOL);
    }
    return T_BOOL;
  }

  // Pipelines `lhs |> rhs`, `lhs |?> rhs`, `lhs |>> rhs`, `lhs |?>> rhs`
  const pipeOp = findTopLevelBinaryOp(expr, PIPE_OPS);
  if (pipeOp) {
    return inferPipeExprType(
      expr.slice(0, pipeOp.idx),
      pipeOp.op as PipeOpStr,
      expr.slice(pipeOp.idx + pipeOp.op.length),
      env,
      fnEnv,
      depth,
    );
  }

  // Type cast expression `expr as Type`
  const asMatch = findTopLevelBinaryOp(expr, ['as']);
  if (asMatch) {
    const targetTy = parseAocType(expr.slice(asMatch.idx + 2).trim());
    if (targetTy.kind !== 'Unknown') return targetTy;
  }

  // Concatenation/exclude `++`/`--`, arithmetic `+`/`-`, set/bitwise `|`/`^`/`&`/`<<`/`>>`, multiplicative `*`/`/`/`%`
  const arithOp = findTopLevelBinaryOp(expr, [
    '|',
    '^',
    '&',
    '<<',
    '>>',
    '++',
    '--',
    '+',
    '-',
    '*',
    '/',
    '%',
    '**',
  ]);
  if (arithOp) {
    const lhs = inferExprTypeInternal(expr.slice(0, arithOp.idx), env, fnEnv, depth + 1);
    const rhs = inferExprTypeInternal(
      expr.slice(arithOp.idx + arithOp.op.length),
      env,
      fnEnv,
      depth + 1,
    );
    if (arithOp.op === '++' || arithOp.op === '--') return moreSpecificType(lhs, rhs);
    if (arithOp.op === '<<' || arithOp.op === '>>') {
      const lu = unwrapOpt(lhs).type;
      if (lu.kind === 'Bits') return T_BITS;
      if (isAnyIntType(lu)) return lu;
    }
    if (arithOp.op === '&') {
      const lu = unwrapOpt(lhs).type;
      const ru = unwrapOpt(rhs).type;
      if (lu.kind === 'Rectangle' || ru.kind === 'Rectangle') return tOpt(T_RECTANGLE);
      if (lu.kind === 'Box3' || ru.kind === 'Box3') return tOpt(T_BOX3);
    }
    if (arithOp.op === '+' || arithOp.op === '-') {
      const lu = unwrapOpt(lhs).type;
      const ru = unwrapOpt(rhs).type;
      if (lu.kind === 'Rectangle' || ru.kind === 'Rectangle') return T_RECTANGLE;
      if (lu.kind === 'Box3' || ru.kind === 'Box3') return T_BOX3;
    }
    if ((arithOp.op === '*' || arithOp.op === '/') && (lhs.kind === 'Tuple' || rhs.kind === 'Tuple')) {
      const tup = lhs.kind === 'Tuple' ? lhs : (rhs as Extract<AocType, { kind: 'Tuple' }>);
      const isFloatScalar = lhs.kind === 'Float' || rhs.kind === 'Float';
      return isFloatScalar ? tTuple(tup.items.map(() => T_FLOAT)) : tup;
    }
    if (lhs.kind === 'Str' || rhs.kind === 'Str') return T_STR;
    if (lhs.kind === 'Set' || rhs.kind === 'Set') return moreSpecificType(lhs, rhs);
    if (lhs.kind === 'List' || rhs.kind === 'List') return lhs.kind === 'List' ? lhs : rhs;
    if (lhs.kind === 'Tuple' && rhs.kind === 'Tuple') return moreSpecificType(lhs, rhs);
    if (lhs.kind === 'f32' || rhs.kind === 'f32') return T_F32;
    if (lhs.kind === 'Float' || rhs.kind === 'Float') return T_FLOAT;
    if (isSizedIntKind(lhs.kind)) return lhs;
    if (isSizedIntKind(rhs.kind)) return rhs;
    if (lhs.kind === 'Int' || rhs.kind === 'Int') return T_INT;
    return moreSpecificType(lhs, rhs);
  }

  // Ranges `a..b` and `a..=b` bind tighter than binary arithmetic / set ops (`1..=len(s) -- it`)
  const rangeOp = findTopLevelBinaryOp(expr, ['..=', '..']);
  if (rangeOp) {
    const start = expr.slice(0,rangeOp.idx);
    return tList(rangeItem(start, inferExprTypeInternal(start,env,fnEnv,depth+1)));
  }

  // Unary minus `-v` on vector or number
  if (expr.startsWith('-') && !/^-\d/.test(expr)) {
    const inner = inferExprTypeInternal(expr.slice(1), env, fnEnv, depth + 1);
    if (inner.kind === 'Tuple' || isAnyIntType(inner) || inner.kind === 'Float' || inner.kind === 'f32') {
      return inner;
    }
  }

  // Postfix unwrap `!` or try `?`
  if (expr.endsWith('!') && !expr.endsWith('!=')) {
    const inner = inferExprTypeInternal(expr.slice(0, -1), env, fnEnv, depth + 1);
    return unwrapOpt(inner).type;
  }
  if (expr.endsWith('?') && !expr.endsWith('??')) {
    const inner = inferExprTypeInternal(expr.slice(0, -1), env, fnEnv, depth + 1);
    if (inner.kind === 'Result') return inner.ok;
    return unwrapOpt(inner).type;
  }

  // Literals (double-quoted and single-quoted strings)
  if (
    expr.length >= 2 &&
    ((expr.startsWith('"') && expr.endsWith('"')) || (expr.startsWith("'") && expr.endsWith("'")))
  ) {
    const quote = expr[0]!;
    // Verify it is a single string literal (not `"a" + "b"`, already handled above, or `"a".foo`)
    let endQuote = -1;
    for (let i = 1; i < expr.length; i += 1) {
      if (expr[i] === '\\') {
        i += 1;
      } else if (expr[i] === quote) {
        endQuote = i;
        break;
      }
    }
    if (endQuote === expr.length - 1) return T_STR;
  }

  if (expr.startsWith('[') && expr.endsWith(']') && findMatchingClose(expr, 0) === expr.length - 1) {
    const inner = expr.slice(1, -1).trim();
    if (!inner) return tList(T_UNKNOWN);
    // Comprehension `[body for pat in iter ...]`
    const compMatch = inner.match(/^([\s\S]+?)\s+for\s+([A-Za-z0-9_,\s()]+?)\s+in\s+([\s\S]+)$/);
    if (compMatch) {
      const compEnv = new Map(env);
      bindComprehensionClauses(compEnv, compMatch[2]!, compMatch[3]!, fnEnv, depth);
      const bodyTy = inferExprTypeInternal(compMatch[1]!, compEnv, fnEnv, depth + 1);
      return tList(bodyTy);
    }
    const items = splitTopLevel(inner, ',').filter((p) => p.trim().length > 0);
    if (items.length === 0) return tList(T_UNKNOWN);
    let itemTy: AocType = T_UNKNOWN;
    for (const item of items.slice(0, 4)) {
      itemTy = moreSpecificType(itemTy, inferExprTypeInternal(item, env, fnEnv, depth + 1));
    }
    return tList(itemTy);
  }

  if (expr.startsWith('{') && expr.endsWith('}') && findMatchingClose(expr, 0) === expr.length - 1) {
    const inner = expr.slice(1, -1).trim();
    if (!inner) return tDict(T_UNKNOWN, T_UNKNOWN);
    const items = splitTopLevel(inner, ',').filter((p) => p.trim().length > 0);
    const first = items[0] ?? '';
    const kv = splitTopLevel(first, ':');
    if (kv.length >= 2) {
      const kRaw = kv[0]!;
      const vRaw = kv.slice(1).join(':');
      const compMatch = vRaw.match(/^([\s\S]+?)\s+for\s+([A-Za-z0-9_,\s()]+?)\s+in\s+([\s\S]+)$/);
      if (compMatch) {
        const compEnv = new Map(env);
        bindComprehensionClauses(compEnv, compMatch[2]!, compMatch[3]!, fnEnv, depth);
        return tDict(
          inferExprTypeInternal(kRaw, compEnv, fnEnv, depth + 1),
          inferExprTypeInternal(compMatch[1]!, compEnv, fnEnv, depth + 1),
        );
      }
      return tDict(
        inferExprTypeInternal(kRaw, env, fnEnv, depth + 1),
        inferExprTypeInternal(vRaw, env, fnEnv, depth + 1),
      );
    }
    // Set literal or set comprehension
    const compMatch = inner.match(/^([\s\S]+?)\s+for\s+([A-Za-z0-9_,\s()]+?)\s+in\s+([\s\S]+)$/);
    if (compMatch) {
      const compEnv = new Map(env);
      bindComprehensionClauses(compEnv, compMatch[2]!, compMatch[3]!, fnEnv, depth);
      return tSet(inferExprTypeInternal(compMatch[1]!, compEnv, fnEnv, depth + 1));
    }
    return tSet(inferExprTypeInternal(first, env, fnEnv, depth + 1));
  }

  if (/^-?\d[\d_]*$/.test(expr)) return T_INT;
  if (
    /^-?\d[\d_]*\.\d[\d_]*(?:[eE][+-]?\d[\d_]*)?$/.test(expr) ||
    /^-?\d[\d_]*[eE][+-]?\d[\d_]*$/.test(expr)
  ) {
    return T_FLOAT;
  }

  // Postfix indexing `base[idx]` or slicing `base[a:b]`
  if (expr.endsWith(']')) {
    const openIdx = findMatchingOpen(expr, expr.length - 1);
    if (openIdx > 0) {
      const base = expr.slice(0, openIdx).trim();
      const idxContent = expr.slice(openIdx + 1, -1).trim();
      const baseTy = unwrapOpt(inferExprTypeInternal(base, env, fnEnv, depth + 1)).type;
      const isSlice = splitTopLevel(idxContent, ':').length > 1;
      if (isSlice) {
        if (baseTy.kind === 'List' || baseTy.kind === 'Str') return baseTy;
        if (baseTy.kind === 'Slice' || baseTy.kind === 'Array') return tSlice(baseTy.elem);
        if (baseTy.kind === 'Bytes') return tSlice(T_U8);
        return T_UNKNOWN;
      }
      if (baseTy.kind === 'List') {
        const idxTy = inferExprTypeInternal(idxContent, env, fnEnv, depth + 1);
        if (idxTy.kind === 'List' && idxTy.item.kind === 'Bool') return baseTy;
        return baseTy.item;
      }
      if (baseTy.kind === 'Slice' || baseTy.kind === 'Array') return baseTy.elem;
      if (baseTy.kind === 'Bytes') return T_U8;
      if (baseTy.kind === 'Str' || baseTy.kind === 'Grid') return T_CHAR;
      if (baseTy.kind === 'Dict') return baseTy.value;
      if (baseTy.kind === 'Tuple') {
        const tupleIdx = parseTupleIndexConst(idxContent);
        if (tupleIdx !== null) {
          return baseTy.items[tupleIdx] ?? T_UNKNOWN;
        }
      }
      return T_UNKNOWN;
    }
  }

  // Postfix call: either `base.method(args)` or `fn(args)`
  if (expr.endsWith(')')) {
    const openIdx = findMatchingOpen(expr, expr.length - 1);
    if (openIdx > 0) {
      const callee = expr.slice(0, openIdx).trim();
      const argsRaw = expr.slice(openIdx + 1, -1).trim();
      const argExprs = argsRaw.length === 0 ? [] : splitTopLevel(argsRaw, ',').map((a) => a.trim());

      // Check `base.method`
      const methodMatch = callee.match(/^([\s\S]+)\.([A-Za-z_][A-Za-z0-9_]*!?)$/);
      if (methodMatch && !methodMatch[1]!.endsWith('.')) {
        const recvRaw = methodMatch[1]!.trim();
        const methodName = methodMatch[2]!;
        if (recvRaw === 'Ray' && methodName === 'through' && !env.has('Ray')) {
          return inferBuiltinCallReturnType('ray_through', argExprs, env, fnEnv, depth);
        }
        const existingRecv = env.get(recvRaw);
        if (!existingRecv || existingRecv.kind === 'Unknown') {
          const modFn = fnEnv.get(`${recvRaw}::${methodName}`);
          if (modFn && modFn.kind === 'Func') {
            return modFn.ret;
          }
        }
        const baseTy = inferExprTypeInternal(recvRaw, env, fnEnv, depth + 1);
        const firstArgTy =
          (methodName === 'intersect' || methodName === 'fold' || methodName === 'scan') &&
          argExprs[0]
            ? inferExprTypeInternal(
                argExprs[0].replace(/^[A-Za-z_][A-Za-z0-9_]*\s*=(?!=)\s*/, ''),
                env,
                fnEnv,
                depth + 1,
              )
            : T_UNKNOWN;
        const secondArgTy =
          methodName === 'reduce' && argExprs[1]
            ? inferExprTypeInternal(
                argExprs[1].replace(/^[A-Za-z_][A-Za-z0-9_]*\s*=(?!=)\s*/, ''),
                env,
                fnEnv,
                depth + 1,
              )
            : T_UNKNOWN;
        const inferred = inferMethodReturnType(
          baseTy,
          methodName,
          firstArgTy,
          argExprs,
          secondArgTy,
        );
        // Refine `list/set.map(...)`, `filter_map(...)`, and `flat_map(...)` return type for lambdas and UFCS
        if (
          inferred.kind === 'List' &&
          inferred.item.kind === 'Unknown' &&
          (methodName === 'map' || methodName === 'filter_map' || methodName === 'flat_map') &&
          argExprs.length === 1
        ) {
          const unwrappedBase = unwrapOpt(baseTy).type;
          if (unwrappedBase.kind === 'List' || unwrappedBase.kind === 'Set') {
            const mapped = inferPipeStepOutput(unwrappedBase.item, argExprs[0]!, env, fnEnv, depth + 1);
            if (mapped.kind !== 'Unknown') {
              return tList(
                methodName === 'flat_map'
                  ? listItemOf(mapped)
                  : methodName === 'filter_map'
                    ? unwrapOpt(mapped).type
                    : mapped,
              );
            }
          }
        }
        return inferred;
      }

      // Check `vis::scene(...)` / `std::vis::scene(...)` / `Bytes::new()` / `Enum::Variant(...)`
      const pathCallMatch = callee.match(/^((?:std::)?[A-Za-z_][A-Za-z0-9_]*)::([A-Za-z_][A-Za-z0-9_]*)$/);
      if (pathCallMatch) {
        const typeHead = pathCallMatch[1]!;
        const memberTail = pathCallMatch[2]!;
        const existingHead = env.get(typeHead);
        if (!existingHead || existingHead.kind === 'Unknown') {
          const modFn = fnEnv.get(`${typeHead}::${memberTail}`);
          if (modFn && modFn.kind === 'Func') {
            return modFn.ret;
          }
        }
        if (typeHead === 'Bytes') return T_BYTES;
        if (/^[A-Z][A-Za-z0-9_]*$/.test(typeHead)) return tEnum(typeHead);
      }

      if (/^[A-Za-z_][A-Za-z0-9_]*!?$/.test(callee)) {
        const res = inferBuiltinCallReturnType(callee, argExprs, env, fnEnv, depth);
        if (res.kind !== 'Unknown') return res;
        if (/^[A-Z][A-Za-z0-9_]*$/.test(callee) && !RESERVED_CONST_KEYWORDS.has(callee)) {
          return tStruct(callee);
        }
        return res;
      }
    }
  }

  // Struct literal `StructName { field: value, ... }`
  const structLitMatch = expr.match(/^([A-Z][A-Za-z0-9_]*)\s*\{[\s\S]*\}$/);
  if (structLitMatch) {
    return tStruct(structLitMatch[1]!);
  }

  // Enum unit variant `EnumName::Variant`
  const enumUnitMatch = expr.match(/^([A-Z][A-Za-z0-9_]*)::[A-Za-z_][A-Za-z0-9_]*$/);
  if (enumUnitMatch) {
    return tEnum(enumUnitMatch[1]!);
  }

  // Postfix property access `base.prop`
  const attrMatch = expr.match(/^([\s\S]+)\.([A-Za-z_][A-Za-z0-9_]*)$/);
  if (attrMatch && !attrMatch[1]!.endsWith('.')) {
    const baseTy = inferExprTypeInternal(attrMatch[1]!, env, fnEnv, depth + 1);
    return inferAttrType(baseTy, attrMatch[2]!);
  }

  // Plain identifier lookup
  if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(expr)) {
    return env.get(expr) ?? BUILTIN_CONST_TYPES[expr] ?? T_UNKNOWN;
  }

  return T_UNKNOWN;
}

function inferIterableType(
  rawIter: string,
  env: ReadonlyMap<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
  depth: number,
): { kind: 'Range' } | { kind: 'Type'; ty: AocType } {
  const trimmed = rawIter.trim();
  const ty = unwrapOpt(inferExprTypeInternal(trimmed, env, fnEnv, depth)).type;
  if (ty.kind === 'Unknown' && splitTopLevel(trimmed, '..').length > 1) {
    return { kind: 'Range' };
  }
  return { kind: 'Type', ty };
}

function bindUnpackNames(env: Map<string, AocType>, rawPat: string, ty: AocType): void {
  const pat = rawPat.trim();
  if (!pat || pat === '_') return;
  if (
    ((pat.startsWith('(') && pat.endsWith(')')) || (pat.startsWith('[') && pat.endsWith(']'))) &&
    findMatchingClose(pat, 0) === pat.length - 1
  ) {
    bindUnpackNames(env, pat.slice(1, -1), ty);
    return;
  }
  const parts = splitTopLevel(pat, ',').map((p) => p.trim());
  if (parts.length === 1) {
    if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(parts[0]!)) {
      const prev = env.get(parts[0]!);
      env.set(parts[0]!, prev ? moreSpecificType(prev, ty) : ty);
    }
    return;
  }
  const unwrapped = unwrapOpt(ty).type;
  if (unwrapped.kind === 'Tuple' && unwrapped.items.length === parts.length) {
    parts.forEach((p, idx) => bindUnpackNames(env, p, unwrapped.items[idx]!));
  } else if (unwrapped.kind === 'List') {
    parts.forEach((p) => bindUnpackNames(env, p, unwrapped.item));
  } else if (unwrapped.kind === 'Unknown') {
    parts.forEach((p) => bindUnpackNames(env, p, T_UNKNOWN));
  }
}

function matchUnwrapCondHeader(trimmed: string): { pat: string; rhs: string } | null {
  const kwMatch = trimmed.match(/^(?:if|elif|else\s+if|while)\s+([\s\S]+?)\s*:\s*$/);
  if (!kwMatch) return null;
  const cond = kwMatch[1]!.trim();
  if (!cond) return null;

  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let inString: false | '"' | "'" = false;

  for (let i = 0; i < cond.length; i += 1) {
    const ch = cond[i]!;
    if (inString) {
      if (ch === '\\') i += 1;
      else if (ch === inString) inString = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = ch;
      continue;
    }
    if (ch === '(') depthParen += 1;
    else if (ch === ')') depthParen = Math.max(0, depthParen - 1);
    else if (ch === '[') depthBracket += 1;
    else if (ch === ']') depthBracket = Math.max(0, depthBracket - 1);
    else if (ch === '{') depthBrace += 1;
    else if (ch === '}') depthBrace = Math.max(0, depthBrace - 1);

    if (depthParen === 0 && depthBracket === 0 && depthBrace === 0 && ch === '=') {
      const prev = i > 0 ? cond[i - 1]! : '';
      const next = i + 1 < cond.length ? cond[i + 1]! : '';
      if ('=!<>+-*/%&|^'.includes(prev) || next === '=' || next === '>') {
        continue;
      }
      const pat = cond.slice(0, i).trim();
      const rhs = cond.slice(i + 1).trim();
      if (
        pat.length > 0 &&
        rhs.length > 0 &&
        /^[A-Za-z0-9_,\s()[\]]+$/.test(pat) &&
        !/[A-Za-z0-9_]\s*[([]/.test(pat) &&
        !/^\d/.test(pat)
      ) {
        return { pat, rhs };
      }
      return null;
    }
  }
  return null;
}

function bindSingleLineUnwrapCond(
  linePrefix: string,
  env: Map<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
): void {
  const code = stripLineComment(linePrefix);
  const trimmedStart = code.trimStart();
  if (!/^(?:if|elif|else\s+if|while)\s+/.test(trimmedStart)) return;

  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let inString: false | '"' | "'" = false;
  for (let i = 0; i < trimmedStart.length; i += 1) {
    const ch = trimmedStart[i]!;
    if (inString) {
      if (ch === '\\') i += 1;
      else if (ch === inString) inString = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = ch;
      continue;
    }
    if (ch === '(') depthParen += 1;
    else if (ch === ')') depthParen = Math.max(0, depthParen - 1);
    else if (ch === '[') depthBracket += 1;
    else if (ch === ']') depthBracket = Math.max(0, depthBracket - 1);
    else if (ch === '{') depthBrace += 1;
    else if (ch === '}') depthBrace = Math.max(0, depthBrace - 1);
    else if (ch === ':' && depthParen === 0 && depthBracket === 0 && depthBrace === 0) {
      const header = trimmedStart.slice(0, i + 1);
      const unwrapCond = matchUnwrapCondHeader(header);
      if (unwrapCond) {
        const rhsTy = inferExprTypeInternal(unwrapCond.rhs, env, fnEnv, 0);
        const unwrappedTy = rhsTy.kind === 'Opt' ? rhsTy.inner : T_UNKNOWN;
        const temp = new Map<string, AocType>();
        bindUnpackNames(temp, unwrapCond.pat, unwrappedTy);
        for (const [name, ty] of temp.entries()) {
          if (ty.kind !== 'Unknown') {
            env.set(name, ty);
          }
        }
      }
      return;
    }
  }
}

function bindLoopPattern(
  env: Map<string, AocType>,
  rawPat: string,
  iterable: { kind: 'Range' } | { kind: 'Type'; ty: AocType },
): void {
  const pat = rawPat.trim();
  if (!pat) return;

  const hasOuterParen =
    pat.startsWith('(') && pat.endsWith(')') && findMatchingClose(pat, 0) === pat.length - 1;
  const innerPat = hasOuterParen ? pat.slice(1, -1).trim() : pat;
  const parts = splitTopLevel(innerPat, ',').map((p) => p.trim());

  if (iterable.kind === 'Range') {
    if (parts.length === 1) bindUnpackNames(env, parts[0]!, T_INT);
    return;
  }

  const iterTy = iterable.ty;
  let elementTy: AocType = T_UNKNOWN;
  if (iterTy.kind === 'List' || iterTy.kind === 'Set') elementTy = iterTy.item;
  else if (iterTy.kind === 'Slice' || iterTy.kind === 'Array') elementTy = iterTy.elem;
  else if (iterTy.kind === 'Bytes') elementTy = T_U8;
  else if (iterTy.kind === 'Str') elementTy = T_CHAR;
  else if (iterTy.kind === 'Dict') elementTy = tTuple([iterTy.key, iterTy.value]);
  else if (iterTy.kind === 'Grid' || iterTy.kind === 'Rectangle') elementTy = T_POINT;
  else if (iterTy.kind === 'Bits') elementTy = T_INT;

  // Single name over Dict iterates keys (collections.rs:1106)
  if (parts.length === 1 && !hasOuterParen) {
    const ty = iterTy.kind === 'Dict' ? iterTy.key : elementTy;
    bindUnpackNames(env, parts[0]!, ty);
    return;
  }

  // Multiple names: tuple parts if matching length, else `(index, element)` for 2 names without parens
  if (elementTy.kind === 'Tuple' && elementTy.items.length === parts.length) {
    parts.forEach((p, idx) => bindUnpackNames(env, p, elementTy.items[idx]!));
    return;
  }
  if (!hasOuterParen && parts.length === 2) {
    const idxTy =
      iterTy.kind === 'Slice' || iterTy.kind === 'Array' || iterTy.kind === 'Bytes'
        ? T_USIZE
        : T_INT;
    bindUnpackNames(env, parts[0]!, idxTy);
    bindUnpackNames(env, parts[1]!, elementTy);
    return;
  }
  if (!hasOuterParen && elementTy.kind === 'List') {
    parts.forEach((p) => bindUnpackNames(env, p, elementTy.item));
  }
}

function bindComprehensionClauses(
  compEnv: Map<string, AocType>,
  firstPat: string,
  rest: string,
  fnEnv: ReadonlyMap<string, AocType>,
  depth: number,
): void {
  const clauseRe =
    /(?:^|\s+for\s+)([A-Za-z0-9_,\s()]+?)\s+in\s+([\s\S]+?)(?=\s+(?:for|if)\s+|$)/g;
  const synthetic = `${firstPat.trim()} in ${rest}`;
  let m: RegExpExecArray | null;
  while ((m = clauseRe.exec(synthetic)) !== null) {
    const iterTy = inferIterableType(m[2]!, compEnv, fnEnv, depth + 1);
    bindLoopPattern(compEnv, m[1]!, iterTy);
  }
}

function bindInlineLambdaParams(
  linePrefix: string,
  env: Map<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
): void {
  // Find rightmost `=>` on current line before cursor
  const arrowIdx = linePrefix.lastIndexOf('=>');
  if (arrowIdx < 0) return;

  const beforeArrow = linePrefix.slice(0, arrowIdx).trimEnd();
  // Extract parameter list immediately before `=>`: either `x` or `(a, b)`
  let params: string[] = [];
  let paramsStart = beforeArrow.length;
  if (beforeArrow.endsWith(')')) {
    const open = findMatchingOpen(beforeArrow, beforeArrow.length - 1);
    if (open < 0) return;
    paramsStart = open;
    params = splitTopLevel(beforeArrow.slice(open + 1, -1), ',')
      .map((p) => p.trim())
      .filter((p) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(p));
  } else {
    const m = beforeArrow.match(/([A-Za-z_][A-Za-z0-9_]*)$/);
    if (!m) return;
    paramsStart = beforeArrow.length - m[1]!.length;
    params = [m[1]!];
  }
  if (params.length === 0) return;

  // Check `passable=(a, b) =>`
  const beforeParams = beforeArrow.slice(0, paramsStart).trimEnd();
  if (/\bpassable\s*=$/.test(beforeParams)) {
    for (const p of params) {
      if (p !== '_') env.set(p, T_CHAR);
    }
    return;
  }

  // Check pipe lambda: `lhs |> (a, b) => ...`, `lhs |>> (a, b, c) => ...`, `lhs |?> (r, m) => ...`
  const pipeBeforeParams = beforeParams.match(/(\|\?>>|\|\?>|\|>>|\|>)$/);
  if (pipeBeforeParams) {
    const op = pipeBeforeParams[1] as PipeOpStr;
    const lhsRaw = stripLeadingStmtPrefix(beforeParams.slice(0, beforeParams.length - op.length));
    const lhsTy = inferExprTypeInternal(lhsRaw, env, fnEnv, 0);
    const stepIn =
      op === '|>'
        ? lhsTy
        : op === '|?>'
          ? unwrapOpt(lhsTy).type
          : listItemOf(lhsTy);
    bindLambdaParamsForInput(env, params, stepIn);
    return;
  }

  // Find enclosing `recv.method(` or `fn(` call
  let depth = 0;
  let callOpen = -1;
  for (let i = paramsStart - 1; i >= 0; i -= 1) {
    const ch = beforeArrow[i]!;
    if (ch === ')') depth += 1;
    else if (ch === '(') {
      if (depth === 0) {
        callOpen = i;
        break;
      }
      depth -= 1;
    }
  }
  if (callOpen < 0) return;

  const calleeBefore = beforeArrow.slice(0, callOpen);
  const methodMatch = calleeBefore.match(/\.([A-Za-z_][A-Za-z0-9_]*!?)$/);
  if (!methodMatch) {
    // Also support free call `count(xs, (a, b) => ...)` / `tap(x, v => ...)` / piped `xs |> count((a, b) => ...)`
    const fnMatch = calleeBefore.match(/([A-Za-z_][A-Za-z0-9_]*!?)$/);
    if (!fnMatch) return;
    const fnName = fnMatch[1]!;
    const beforeFn = calleeBefore.slice(0, calleeBefore.length - fnName.length).trimEnd();
    const pipeBeforeFn = beforeFn.match(/(\|\?>>|\|\?>|\|>>|\|>)$/);
    let firstArgTy: AocType = T_UNKNOWN;
    if (pipeBeforeFn) {
      const op = pipeBeforeFn[1] as PipeOpStr;
      const lhsRaw = stripLeadingStmtPrefix(beforeFn.slice(0, beforeFn.length - op.length));
      const lhsTy = inferExprTypeInternal(lhsRaw, env, fnEnv, 0);
      firstArgTy =
        op === '|>'
          ? lhsTy
          : op === '|?>'
            ? unwrapOpt(lhsTy).type
            : listItemOf(lhsTy);
    } else {
      const argsBeforeLambda = beforeArrow.slice(callOpen + 1, paramsStart).trim();
      const firstComma = splitTopLevel(argsBeforeLambda, ',');
      if (firstComma[0]?.trim()) {
        firstArgTy = inferExprTypeInternal(firstComma[0].trim(), env, fnEnv, 0);
      }
    }
    if (fnName === 'tap') {
      bindLambdaParamsForInput(env, params, firstArgTy);
      return;
    }
    const unwrapped = unwrapOpt(firstArgTy).type;
    if (
      (unwrapped.kind === 'List' || unwrapped.kind === 'Set') &&
      [
        'map',
        'filter',
        'flat_map',
        'filter_map',
        'find',
        'partition',
        'any',
        'all',
        'count',
        'count_if',
        'count_distinct_by',
        'sort',
        'sorted',
        'sorted!',
        'min',
        'max',
        'group_by',
      ].includes(fnName)
    ) {
      bindLambdaParamsForInput(env, params, unwrapped.item);
    }
    return;
  }
  const methodName = methodMatch[1]!;
  const dotIdx = calleeBefore.length - methodMatch[0].length;
  const recvExtracted = extractReceiverBeforeDot(calleeBefore.slice(0, dotIdx));
  if (!recvExtracted) return;

  const recvTy = unwrapOpt(inferExprTypeInternal(recvExtracted.receiverExpr, env, fnEnv, 0)).type;
  if (recvTy.kind === 'List' || recvTy.kind === 'Set') {
    if (
      [
        'map',
        'filter',
        'flat_map',
        'filter_map',
        'find',
        'partition',
        'any',
        'all',
        'count_if',
        'count_distinct_by',
        'sort',
        'sorted',
        'sorted!',
      ].includes(methodName)
    ) {
      bindLambdaParamsForInput(env, params, recvTy.item);
    } else if ((methodName === 'fold' || methodName === 'scan' || methodName === 'reduce') && params.length === 2) {
      const argsBeforeLambda = beforeArrow.slice(callOpen + 1, paramsStart).trim();
      if ((methodName === 'fold' || methodName === 'scan') && argsBeforeLambda.endsWith(',')) {
        const initExpr = argsBeforeLambda.slice(0, -1).trim();
        const initTy = inferExprTypeInternal(initExpr, env, fnEnv, 0);
        if (params[0] && params[0] !== '_') env.set(params[0], initTy);
      }
      if (params[1] && params[1] !== '_') {
        env.set(params[1], recvTy.item);
      }
    }
  } else if (recvTy.kind === 'Grid' && methodName === 'dijkstra') {
    for (const p of params) {
      if (p !== '_') env.set(p, T_CHAR);
    }
  }
}

function stripLeadingStmtPrefix(raw: string): string {
  const s = raw.trim();
  const kwMatch = s.match(/^(?:return|assert)\s+([\s\S]+)$/);
  if (kwMatch) return kwMatch[1]!.trim();
  // Strip top-level `lhs = rhs` (excluding `==`, `!=`, `<=`, `>=`, `=>`, `+=`, etc.)
  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let inString: false | '"' | "'" = false;
  for (let i = 0; i < s.length; i += 1) {
    const ch = s[i]!;
    if (inString) {
      if (ch === '\\') i += 1;
      else if (ch === inString) inString = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = ch;
      continue;
    }
    if (ch === '(') depthParen += 1;
    else if (ch === ')') depthParen = Math.max(0, depthParen - 1);
    else if (ch === '[') depthBracket += 1;
    else if (ch === ']') depthBracket = Math.max(0, depthBracket - 1);
    else if (ch === '{') depthBrace += 1;
    else if (ch === '}') depthBrace = Math.max(0, depthBrace - 1);
    if (depthParen === 0 && depthBracket === 0 && depthBrace === 0 && ch === '=') {
      const prev = i > 0 ? s[i - 1]! : '';
      const next = i + 1 < s.length ? s[i + 1]! : '';
      if (!'=!<>+-*/%&|^'.includes(prev) && next !== '=' && next !== '>') {
        return s.slice(i + 1).trim();
      }
    }
  }
  return s;
}

function collectLogicalCursorExpr(lines: string[], cursorLineIdx: number): string {
  const curRaw = stripLineComment(lines[cursorLineIdx] ?? '');
  const parts: string[] = [curRaw];
  let idx = cursorLineIdx;
  while (idx > 0) {
    const curTrim = stripLineComment(lines[idx] ?? '').trim();
    let prevIdx = idx - 1;
    let prevTrim = '';
    while (prevIdx >= 0) {
      const t = stripLineComment(lines[prevIdx] ?? '').trim();
      if (t.length > 0) {
        prevTrim = t;
        break;
      }
      prevIdx -= 1;
    }
    if (prevIdx < 0) break;
    if (startsWithPipeCont(curTrim) || endsWithPipeCont(prevTrim)) {
      parts.push(prevTrim);
      idx = prevIdx;
    } else {
      break;
    }
  }
  parts.reverse();
  return parts.join(' ');
}

function bindPipeTopicIt(
  logicalCursorLine: string,
  env: Map<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
): void {
  const expr = stripLeadingStmtPrefix(logicalCursorLine);
  const pipeOp = findTopLevelBinaryOp(expr, PIPE_OPS);
  if (!pipeOp) return;
  const lhsRaw = expr.slice(0, pipeOp.idx).trim();
  if (!lhsRaw) return;
  const lhsTy = inferExprTypeInternal(lhsRaw, env, fnEnv, 0);
  const op = pipeOp.op as PipeOpStr;
  const stepIn =
    op === '|>'
      ? lhsTy
      : op === '|?>'
        ? unwrapOpt(lhsTy).type
        : listItemOf(lhsTy);
  if (stepIn.kind !== 'Unknown') {
    env.set('it', stepIn);
  }
}

export function extractPipeContext(
  docText: string,
  pos: number,
  wasmSymbols: readonly WasmSymbolInfo[],
  scope: CursorScope,
  profile: CompileProfile = 'aoc',
): PipeContext | null {
  if (isInsideCommentOrString(docText, pos)) return null;
  const prefix = docText.slice(0, pos);
  const lines = prefix.split('\n');
  const cursorLineIdx = lines.length - 1;
  const logical = collectLogicalCursorExpr(lines, cursorLineIdx);
  const match = logical.match(/(\|\?>>|\|\?>|\|>>|\|>)\s*([A-Za-z_][A-Za-z0-9_]*!?)?$/);
  if (!match) return null;
  const op = match[1] as PipeOpStr;
  const partial = match[2] ?? '';
  const from = pos - partial.length;
  const beforeOp = stripLeadingStmtPrefix(logical.slice(0, logical.length - match[0].length));
  if (!beforeOp) return null;

  const { env, fnEnv } = buildTypeEnvironment(docText, pos, wasmSymbols, scope, profile);
  const lhsTy = inferExprTypeInternal(beforeOp, env, fnEnv, 0);
  const stepInputType =
    op === '|>'
      ? lhsTy
      : op === '|?>'
        ? unwrapOpt(lhsTy).type
        : listItemOf(lhsTy);

  return {
    op,
    from,
    partial,
    lhsExpr: beforeOp,
    stepInputType,
  };
}

function stripMatchGuard(rawPat: string): string {
  const ifSplit = findTopLevelBinaryOp(rawPat, ['if']);
  return ifSplit ? rawPat.slice(0, ifSplit.idx).trim() : rawPat.trim();
}

function bindMatchPattern(env: Map<string, AocType>, rawPat: string, subjectType: AocType): void {
  const pat = stripMatchGuard(rawPat);
  if (!pat || pat === '_') return;

  // OR-pattern `p1 | p2`: bind names from the first branch
  const orParts = splitTopLevel(pat, '|');
  if (orParts.length > 1) {
    bindMatchPattern(env, orParts[0]!, subjectType);
    return;
  }

  // `Ok(inner)` / `Err(inner)` pattern
  const resultPatMatch = pat.match(/^(Ok|Err)\s*\(([\s\S]+)\)$/);
  if (resultPatMatch) {
    const innerPat = resultPatMatch[2]!.trim();
    const unwrapped = unwrapOpt(subjectType).type;
    const payloadTy =
      unwrapped.kind === 'Result'
        ? resultPatMatch[1] === 'Ok'
          ? unwrapped.ok
          : unwrapped.err
        : T_UNKNOWN;
    bindMatchPattern(env, innerPat, payloadTy);
    return;
  }

  // `parse("tpl", innerPat)` or `parse('tpl', innerPat)`
  const parseMatch = pat.match(/^parse\s*\(([\s\S]+)\)$/);
  if (parseMatch) {
    const args = splitTopLevel(parseMatch[1]!, ',');
    if (args.length >= 2) {
      const tplTy = unwrapOpt(inferParseTemplateType(args[0], false)).type;
      const innerPat = args.slice(1).join(',').trim();
      bindMatchPattern(env, innerPat, tplTy);
    }
    return;
  }

  // Literal / range patterns bind no variables
  if (
    pat === 'null' ||
    pat === 'true' ||
    pat === 'false' ||
    /^-?\d/.test(pat) ||
    pat.startsWith('"') ||
    pat.startsWith("'") ||
    findTopLevelBinaryOp(pat, ['..=', '..']) !== null
  ) {
    return;
  }

  // List destructuring pattern `[p1, p2, ..rest]`
  if (pat.startsWith('[') && pat.endsWith(']') && findMatchingClose(pat, 0) === pat.length - 1) {
    const inner = pat.slice(1, -1).trim();
    if (!inner) return;
    const unwrapped = unwrapOpt(subjectType).type;
    const elemTy =
      unwrapped.kind === 'List'
        ? unwrapped.item
        : unwrapped.kind === 'Str'
          ? T_CHAR
          : T_UNKNOWN;
    const restTy = unwrapped.kind === 'Str' ? T_STR : unwrapped.kind === 'List' ? unwrapped : tList(T_UNKNOWN);
    for (const rawElem of splitTopLevel(inner, ',')) {
      const elem = rawElem.trim();
      if (!elem || elem === '..' || elem === '_') continue;
      if (elem.startsWith('..')) {
        const restName = elem.slice(2).trim();
        if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(restName) && restName !== '_') {
          env.set(restName, restTy);
        }
      } else {
        bindMatchPattern(env, elem, elemTy);
      }
    }
    return;
  }

  // Parenthesized pattern `(p1, p2)` or `(inner)`
  if (pat.startsWith('(') && pat.endsWith(')') && findMatchingClose(pat, 0) === pat.length - 1) {
    bindMatchPattern(env, pat.slice(1, -1), subjectType);
    return;
  }

  // Bare tuple pattern `a, b`
  const tupleParts = splitTopLevel(pat, ',').map((p) => p.trim());
  if (tupleParts.length > 1) {
    const unwrapped = unwrapOpt(subjectType).type;
    if (unwrapped.kind === 'Tuple' && unwrapped.items.length === tupleParts.length) {
      tupleParts.forEach((p, i) => bindMatchPattern(env, p, unwrapped.items[i]!));
    } else if (unwrapped.kind === 'List') {
      tupleParts.forEach((p) => bindMatchPattern(env, p, unwrapped.item));
    } else {
      tupleParts.forEach((p) => bindMatchPattern(env, p, T_UNKNOWN));
    }
    return;
  }

  // Plain identifier pattern
  if (
    /^[A-Za-z_][A-Za-z0-9_]*$/.test(pat) &&
    !NON_RECEIVER_KEYWORDS.has(pat) &&
    !(pat in BUILTIN_CONST_TYPES)
  ) {
    const boundTy = subjectType.kind === 'Opt' ? subjectType.inner : subjectType;
    env.set(pat, boundTy);
  }
}

function parseMatchHeader(
  trimmed: string,
  env: ReadonlyMap<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
): { subjectType: AocType; hasSubject: boolean; isBrace: boolean } | null {
  // Piped match: `expr |> match:` / `expr |?> match:` / `expr |>> match:` / `expr |?>> match:`
  const pipeMatch = trimmed.match(/^([\s\S]+?)\s*(\|\?>>|\|\?>|\|>>|\|>)\s*match\s*:\s*$/);
  if (pipeMatch) {
    const lhsRaw = stripLeadingStmtPrefix(pipeMatch[1]!);
    const op = pipeMatch[2] as PipeOpStr;
    const lhsTy = inferExprTypeInternal(lhsRaw, env, fnEnv, 0);
    const stepIn =
      op === '|>'
        ? lhsTy
        : op === '|?>'
          ? unwrapOpt(lhsTy).type
          : listItemOf(lhsTy);
    return { subjectType: stepIn, hasSubject: true, isBrace: false };
  }

  const rhsOnly = stripLeadingStmtPrefix(trimmed);
  // Subjectless `match:`
  if (/^match\s*:\s*$/.test(rhsOnly)) {
    return { subjectType: T_UNKNOWN, hasSubject: false, isBrace: false };
  }
  // Indented `match <subj>:`
  const colonMatch = rhsOnly.match(/^match\s+([\s\S]+?)\s*:\s*$/);
  if (colonMatch) {
    return {
      subjectType: inferExprTypeInternal(colonMatch[1]!, env, fnEnv, 0),
      hasSubject: true,
      isBrace: false,
    };
  }
  // Multi-line brace `match <subj> {`
  const braceMatch = rhsOnly.match(/^match\s+([\s\S]+?)\s*\{\s*$/);
  if (braceMatch) {
    return {
      subjectType: inferExprTypeInternal(braceMatch[1]!, env, fnEnv, 0),
      hasSubject: true,
      isBrace: true,
    };
  }
  return null;
}

function extractMatchArmHeaderPattern(trimmed: string): string | null {
  // `case <pat>:` (multi-line arm)
  if (/^case\s+/.test(trimmed) && trimmed.endsWith(':')) {
    return trimmed.slice(4, -1).trim();
  }
  // `case <pat> =>` or `<pat> =>` (multi-line arrow arm with empty RHS on this line)
  if (trimmed.endsWith('=>')) {
    const before = trimmed.slice(0, -2).trim();
    if (!before) return null;
    if (/^case\s+/.test(before)) return before.slice(4).trim();
    return before;
  }
  return null;
}

function bindInlineMatchArm(
  linePrefix: string,
  matchStack: ReadonlyArray<{ indent: number; subjectType: AocType; hasSubject: boolean }>,
  env: Map<string, AocType>,
  fnEnv: ReadonlyMap<string, AocType>,
): void {
  const code = stripLineComment(linePrefix).trimStart();
  if (!code) return;

  // 1. Single-line brace match: `match <subj> { pat1 => ..., pat2 => <cursor>`
  const rhsOnly = stripLeadingStmtPrefix(code);
  const braceHeader = rhsOnly.match(/^match\s+([\s\S]+?)\s*\{([\s\S]*)$/);
  if (braceHeader) {
    const subjTy = inferExprTypeInternal(braceHeader[1]!, env, fnEnv, 0);
    const body = braceHeader[2]!;
    // Find the last top-level arm segment (after `,` or `;` at depth 0 inside `{ ...`)
    const segs = splitTopLevel(body, ';');
    const lastSemi = segs[segs.length - 1] ?? '';
    const commaSegs = splitTopLevel(lastSemi, ',');
    // Rejoin comma segments that belong to a tuple pattern before `=>`
    let currentArm = '';
    for (let i = commaSegs.length - 1; i >= 0; i -= 1) {
      const piece = commaSegs[i]!;
      currentArm = currentArm ? `${piece},${currentArm}` : piece;
      if (findTopLevelBinaryOp(currentArm, ['=>']) !== null) {
        break;
      }
    }
    const arrow = findTopLevelBinaryOp(currentArm, ['=>']);
    if (arrow) {
      let patRaw = currentArm.slice(0, arrow.idx).trim();
      if (/^case\s+/.test(patRaw)) patRaw = patRaw.slice(4).trim();
      bindMatchPattern(env, patRaw, subjTy);
    }
    return;
  }

  // 2. Indented/multi-line match arm on cursor line: `[case] <pat> [if <guard>] => <rhs_before_cursor>`
  const topMatch = matchStack[matchStack.length - 1];
  if (!topMatch || !topMatch.hasSubject) return;

  // Look for a top-level `=>` on the current line (not inside `(...)` or `[...]`)
  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let inString: false | '"' | "'" = false;
  let firstTopArrow = -1;
  for (let i = 0; i < code.length - 1; i += 1) {
    const ch = code[i]!;
    if (inString) {
      if (ch === '\\') i += 1;
      else if (ch === inString) inString = false;
      continue;
    }
    if (ch === '"' || ch === "'") {
      inString = ch;
      continue;
    }
    if (ch === '(') depthParen += 1;
    else if (ch === ')') depthParen = Math.max(0, depthParen - 1);
    else if (ch === '[') depthBracket += 1;
    else if (ch === ']') depthBracket = Math.max(0, depthBracket - 1);
    else if (ch === '{') depthBrace += 1;
    else if (ch === '}') depthBrace = Math.max(0, depthBrace - 1);
    else if (
      depthParen === 0 &&
      depthBracket === 0 &&
      depthBrace === 0 &&
      ch === '=' &&
      code[i + 1] === '>'
    ) {
      firstTopArrow = i;
      break;
    }
  }
  if (firstTopArrow <= 0) return;

  let patRaw = code.slice(0, firstTopArrow).trim();
  if (/^case\s+/.test(patRaw)) {
    patRaw = patRaw.slice(4).trim();
  }
  bindMatchPattern(env, patRaw, topMatch.subjectType);
}

export function buildTypeEnvironment(
  docText: string,
  pos: number,
  wasmSymbols: readonly WasmSymbolInfo[],
  scope: CursorScope,
  profile: CompileProfile = 'aoc',
): { env: Map<string, AocType>; fnEnv: Map<string, AocType>; visImports: VisImportBinding } {
  const env = new Map<string, AocType>();
  const fnEnv = new Map<string, AocType>();
  const visImports = parseVisImports(docText, profile);
  const parseAnnotation = (raw: string) => {
    const normalized = raw
      .trim()
      .replace(
        /\b(?:std::vis|([A-Za-z_][A-Za-z0-9_]*))::VisScene\b/g,
        (full, alias?: string) => (!alias || visImports.moduleAliases.has(alias) ? 'VisScene' : full),
      )
      .replace(/\b[A-Za-z_]\w*\b/g, (name) => (visImports.sceneTypes.has(name) ? 'VisScene' : name));
    return parseAocType(normalized);
  };

  // 0. Seed imported `std::vis` module functions (`vis.scene`, `vis::scene`, aliased `v.scene`, selective/glob `scene`)
  const registerVisModulePrefix = (prefix: string) => {
    for (const fn of VIS_MODULE_FUNCTIONS) {
      fnEnv.set(`${prefix}::${fn.name}`, {
        kind: 'Func',
        params: [],
        ret: fn.returnType === 'VisScene' ? T_VIS_SCENE : T_UNIT,
      });
    }
  };
  for (const alias of visImports.moduleAliases) {
    registerVisModulePrefix(alias);
  }
  if (visImports.hasVisImport) {
    registerVisModulePrefix('std::vis');
  }
  for (const [localName, canonicalName] of visImports.directFns.entries()) {
    const fn = VIS_FUNCTION_BY_NAME.get(canonicalName);
    if (!fn) continue;
    fnEnv.set(localName, {
      kind: 'Func',
      params: [],
      ret: fn.returnType === 'VisScene' ? T_VIS_SCENE : T_UNIT,
    });
  }

  // 1. Seed from compiler-inferred WASM symbols (sorted lowest -> highest priority so local shadows outer)
  const visible = wasmSymbols
    .filter((sym) => isSymbolVisibleInScope(sym, scope))
    .sort((a, b) => symbolScopePriority(a, scope) - symbolScopePriority(b, scope));

  for (const sym of visible) {
    if (sym.kind === 'module') continue;
    const ty = parseAnnotation(sym.detail);
    if (sym.kind === 'fn') {
      fnEnv.set(sym.name, ty);
    } else {
      const prev = env.get(sym.name);
      env.set(sym.name, prev ? moreSpecificType(prev, ty) : ty);
    }
  }

  // 2. Overlay synchronous local inference up to the cursor (covers new lines before lint debounce
  //    and code with syntax errors elsewhere)
  const prefix = docText.slice(0, pos);
  const lines = prefix.split('\n');
  const cursorLineIdx = lines.length - 1;
  const cursorIndent = indentOf(lines[cursorLineIdx] ?? '');

  let curSection: SectionName | null = null;
  const fnStack: Array<{ name: string; indent: number }> = [];
  const loopStack: Array<{ indent: number; names: Array<[string, AocType | undefined]> }> = [];
  const matchStack: Array<{ indent: number; subjectType: AocType; hasSubject: boolean }> = [];
  const localAssigned = new Set<string>();

  const isSectionVisible = (sec: SectionName | null): boolean => {
    if (sec === 'const') return true;
    if (sec === 'common') return scope.section !== 'const';
    if (sec === null) return true;
    return scope.section === null || sec === scope.section;
  };

  for (let idx = 0; idx < cursorLineIdx; idx += 1) {
    const rawLine = lines[idx]!;
    const code = stripLineComment(rawLine);
    const trimmed = code.trim();
    if (!trimmed) continue;

    const lineIndent = indentOf(rawLine);

    const secMatch = code.match(/^\s*(const|common|part1|part2)\s*:/);
    if (secMatch) {
      curSection = secMatch[1] as SectionName;
      fnStack.length = 0;
      matchStack.length = 0;
      while (loopStack.length > 0) {
        const popped = loopStack.pop()!;
        for (const [n, old] of popped.names) {
          if (old) env.set(n, old);
          else env.delete(n);
        }
      }
      continue;
    }

    while (fnStack.length > 0 && lineIndent <= fnStack[fnStack.length - 1]!.indent) {
      fnStack.pop();
    }
    while (matchStack.length > 0 && lineIndent <= matchStack[matchStack.length - 1]!.indent) {
      matchStack.pop();
    }
    while (loopStack.length > 0 && lineIndent <= loopStack[loopStack.length - 1]!.indent) {
      const popped = loopStack.pop()!;
      for (const [n, old] of popped.names) {
        if (old) env.set(n, old);
        else env.delete(n);
      }
    }

    const fnHdr = parseFnHeader(code);
    if (fnHdr) {
      const { name: fnName, openParen, closeParen } = fnHdr;
      const paramTypes: AocType[] = [];
      const namedParamTypes: Array<[string, AocType]> = [];
      if (openParen >= 0 && closeParen > openParen) {
        const paramsStr = code.slice(openParen + 1, closeParen).trim();
        if (paramsStr.length > 0) {
          for (const rawParam of splitTopLevel(paramsStr, ',', true)) {
            const cleaned = rawParam.trim().replace(/^(?:mut|own|ref)\s+/, '');
            if (cleaned === 'self') continue;
            const colonPos = cleaned.indexOf(':');
            if (colonPos > 0) {
              const pName = cleaned.slice(0, colonPos).trim();
              const rawType = splitTopLevel(cleaned.slice(colonPos + 1), '=', true)[0]!.trim();
              const pTy = parseAnnotation(rawType);
              paramTypes.push(pTy);
              if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(pName) && pTy.kind !== 'Unknown') {
                namedParamTypes.push([pName, pTy]);
              }
            } else {
              paramTypes.push(T_UNKNOWN);
            }
          }
        }
      }
      const afterClose = closeParen >= 0 ? code.slice(closeParen + 1) : '';
      const retMatch = afterClose.match(/^\s*->\s*([\s\S]+?)\s*:/);
      const retTy = retMatch ? parseAnnotation(retMatch[1]!) : T_UNIT;
      fnEnv.set(fnName, { kind: 'Func', params: paramTypes, ret: retTy });

      const isSingleLine = hasInlineFunctionBody(code, closeParen);
      if (!isSingleLine) {
        fnStack.push({ name: fnName, indent: lineIndent });
        if (fnName === scope.fnName) {
          for (const [pName, pTy] of namedParamTypes) {
            const prev = env.get(pName);
            env.set(pName, prev ? moreSpecificType(prev, pTy) : pTy);
          }
        }
      }
      continue;
    }

    const activeFn = fnStack.length > 0 ? fnStack[fnStack.length - 1]!.name : null;
    if (!isSectionVisible(curSection)) continue;
    if (activeFn !== null && activeFn !== scope.fnName) continue;

    // `match <subj>:`, `lhs = match <subj>:`, `expr |> match:`, `match:`, `match <subj> {`
    const matchCandidate = startsWithPipeCont(trimmed)
      ? collectLogicalCursorExpr(lines, idx).trim()
      : trimmed;
    const matchHeader = parseMatchHeader(matchCandidate, env, fnEnv);
    if (matchHeader) {
      matchStack.push({
        indent: lineIndent,
        subjectType: matchHeader.subjectType,
        hasSubject: matchHeader.hasSubject,
      });
      continue;
    }

    // Multi-line `match` arm header (`case <pat>:` or `<pat> =>`)
    const topMatch = matchStack[matchStack.length - 1];
    if (topMatch && topMatch.hasSubject) {
      const armPat = extractMatchArmHeaderPattern(trimmed);
      if (armPat) {
        const temp = new Map<string, AocType>();
        bindMatchPattern(temp, armPat, topMatch.subjectType);
        const saved: Array<[string, AocType | undefined]> = [];
        for (const [name, ty] of temp.entries()) {
          const prev = env.get(name);
          saved.push([name, prev]);
          env.set(name, ty.kind !== 'Unknown' ? ty : !localAssigned.has(name) && prev ? prev : ty);
        }
        loopStack.push({ indent: lineIndent, names: saved });
        continue;
      }
    }

    // `if` / `elif` / `else if` / `while pat = opt_expr:`
    const unwrapCond = matchUnwrapCondHeader(trimmed);
    if (unwrapCond) {
      const rhsTy = inferExprTypeInternal(unwrapCond.rhs, env, fnEnv, 0);
      const unwrappedTy = rhsTy.kind === 'Opt' ? rhsTy.inner : T_UNKNOWN;
      const temp = new Map<string, AocType>();
      bindUnpackNames(temp, unwrapCond.pat, unwrappedTy);
      const saved: Array<[string, AocType | undefined]> = [];
      for (const [name, ty] of temp.entries()) {
        const prev = env.get(name);
        saved.push([name, prev]);
        env.set(name, ty.kind !== 'Unknown' ? ty : !localAssigned.has(name) && prev ? prev : ty);
      }
      loopStack.push({ indent: lineIndent, names: saved });
      continue;
    }

    // `for pat in iter:`
    const forMatch = trimmed.match(/^for\s+([\s\S]+?)\s+in\s+([\s\S]+?)\s*:\s*$/);
    if (forMatch) {
      const pat = forMatch[1]!;
      const iterExpr = forMatch[2]!;
      const iterTy = inferIterableType(iterExpr, env, fnEnv, 0);
      const temp = new Map<string, AocType>();
      bindLoopPattern(temp, pat, iterTy);
      const saved: Array<[string, AocType | undefined]> = [];
      for (const [name, ty] of temp.entries()) {
        const prev = env.get(name);
        saved.push([name, prev]);
        env.set(name, ty.kind !== 'Unknown' ? ty : !localAssigned.has(name) && prev ? prev : ty);
      }
      loopStack.push({ indent: lineIndent, names: saved });
      continue;
    }

    // Assignment `lhs = rhs`, `let [mut] x [: T] = rhs`, `const NAME [: T] = rhs`, or `x: T = rhs`
    const declAssignMatch = trimmed.match(
      /^(?:(?:pub\s+)?const\s+|let\s+(?:mut\s+)?)?([A-Za-z_][A-Za-z0-9_,\s()[\]]*)(?:\s*:\s*([^=]+?))?\s*=(?![=>])\s*([\s\S]+)$/,
    );
    if (declAssignMatch) {
      const lhs = declAssignMatch[1]!.trim();
      const annotatedRaw = declAssignMatch[2]?.trim();
      let rhs = declAssignMatch[3]!.trim();
      let look = idx + 1;
      while (look < cursorLineIdx) {
        const nextCode = stripLineComment(lines[look]!).trim();
        if (!nextCode) {
          look += 1;
          continue;
        }
        if (startsWithPipeCont(nextCode) || endsWithPipeCont(rhs)) {
          rhs = `${rhs} ${nextCode}`;
          idx = look;
          look += 1;
        } else {
          break;
        }
      }
      if (!RESERVED_CONST_KEYWORDS.has(lhs) && !NON_RECEIVER_KEYWORDS.has(lhs.split(/\s+/)[0] ?? '')) {
        const annotatedTy = annotatedRaw ? parseAnnotation(annotatedRaw) : T_UNKNOWN;
        const inferredTy = inferExprTypeInternal(rhs, env, fnEnv, 0);
        const rhsTy =
          annotatedTy.kind !== 'Unknown'
            ? inferredTy.kind !== 'Unknown'
              ? moreSpecificType(annotatedTy, inferredTy)
              : annotatedTy
            : inferredTy;
        if (rhsTy.kind !== 'Unknown') {
          const temp = new Map<string, AocType>();
          bindUnpackNames(temp, lhs, rhsTy);
          for (const [name, ty] of temp.entries()) {
            localAssigned.add(name);
            const prev = env.get(name);
            env.set(name, prev ? moreSpecificType(prev, ty) : ty);
          }
        }
      }
    }
  }

  // Pop any match/loop blocks that ended before the cursor line's indentation
  while (matchStack.length > 0 && cursorIndent <= matchStack[matchStack.length - 1]!.indent) {
    matchStack.pop();
  }
  while (loopStack.length > 0 && cursorIndent <= loopStack[loopStack.length - 1]!.indent) {
    const popped = loopStack.pop()!;
    for (const [n, old] of popped.names) {
      if (old) env.set(n, old);
      else env.delete(n);
    }
  }

  // Single-line `if pat = opt: ...`, inline `match` arm, pipeline topic `it`, and inline lambda params
  const cursorLinePrefix = lines[cursorLineIdx] ?? '';
  const logicalCursorLine = collectLogicalCursorExpr(lines, cursorLineIdx);
  bindSingleLineUnwrapCond(cursorLinePrefix, env, fnEnv);
  bindInlineMatchArm(cursorLinePrefix, matchStack, env, fnEnv);
  bindPipeTopicIt(logicalCursorLine, env, fnEnv);
  bindInlineLambdaParams(logicalCursorLine, env, fnEnv);

  return { env, fnEnv, visImports };
}

export function resolveReceiverType(
  docText: string,
  pos: number,
  receiverExpr: string,
  wasmSymbols: readonly WasmSymbolInfo[],
  scope: CursorScope,
  profile: CompileProfile = 'aoc',
): AocType {
  const { env, fnEnv } = buildTypeEnvironment(docText, pos, wasmSymbols, scope, profile);
  return inferExprTypeInternal(receiverExpr, env, fnEnv, 0);
}

function instantiateTemplate(template: string, receiverType: AocType): string {
  if (receiverType.kind === 'List') {
    const itemStr = formatAocType(receiverType.item);
    if (itemStr !== '?') {
      return template.replace(/\bT\b/g, itemStr);
    }
  } else if (receiverType.kind === 'Set') {
    const itemStr = formatAocType(receiverType.item);
    if (itemStr !== '?') {
      return template.replace(/\bT\b/g, itemStr);
    }
  } else if (receiverType.kind === 'Slice' || receiverType.kind === 'Array') {
    const elemStr = formatAocType(receiverType.elem);
    if (elemStr !== '?') {
      return template.replace(/\bT\b/g, elemStr);
    }
  } else if (receiverType.kind === 'Dict') {
    const kStr = formatAocType(receiverType.key);
    const vStr = formatAocType(receiverType.value);
    let out = template;
    if (kStr !== '?') out = out.replace(/\bK\b/g, kStr);
    if (vStr !== '?') out = out.replace(/\bV\b/g, vStr);
    return out;
  } else if (receiverType.kind === 'Result') {
    const okStr = formatAocType(receiverType.ok);
    const errStr = formatAocType(receiverType.err);
    let out = template;
    if (okStr !== '?') out = out.replace(/\bT\b/g, okStr);
    if (errStr !== '?') out = out.replace(/\bE\b/g, errStr);
    return out;
  }
  return template;
}

function formatResolvedMember(doc: MemberDoc, receiverType: AocType): ResolvedMember {
  const returnType = instantiateTemplate(doc.returnType, receiverType);
  const params = doc.params;
  const detail =
    doc.kind === 'property' ? returnType : `${params} -> ${returnType}`;
  const signature =
    doc.kind === 'property'
      ? `${formatAocType(receiverType)}.${doc.name} -> ${returnType}`
      : `${formatAocType(receiverType)}.${doc.name}${params} -> ${returnType}`;
  return { doc, signature, detail, returnType };
}

export function isReceiverKindWithMembers(ty: AocType): ty is Extract<
  AocType,
  { kind: ReceiverKind }
> {
  return (
    ty.kind === 'List' ||
    ty.kind === 'Slice' ||
    ty.kind === 'Array' ||
    ty.kind === 'Str' ||
    ty.kind === 'str' ||
    ty.kind === 'Bytes' ||
    ty.kind === 'Result' ||
    ty.kind === 'Dict' ||
    ty.kind === 'Set' ||
    ty.kind === 'Grid' ||
    ty.kind === 'RectIndex' ||
    ty.kind === 'Bits' ||
    ty.kind === 'Rectangle' ||
    ty.kind === 'Box3' ||
    ty.kind === 'Segment' ||
    ty.kind === 'Segment3' ||
    ty.kind === 'Ray' ||
    ty.kind === 'Ray3' ||
    ty.kind === 'Line' ||
    ty.kind === 'Line3' ||
    ty.kind === 'Circle' ||
    ty.kind === 'Sphere' ||
    ty.kind === 'VisScene' ||
    ty.kind === 'Char' ||
    ty.kind === 'Int' ||
    isSizedIntKind(ty.kind)
  );
}

function buildDeduplicatedUnknownMembers(): ResolvedMember[] {
  const byNameOrder: string[] = [];
  const seen = new Set<string>();
  for (const [recv, docs] of MEMBERS_BY_RECEIVER.entries()) {
    // Opt-in `std::vis` handle methods should not pollute unannotated parameters in non-vis files
    if (recv === 'VisScene') continue;
    for (const doc of docs) {
      if (!seen.has(doc.name)) {
        seen.add(doc.name);
        byNameOrder.push(doc.name);
      }
    }
  }

  const merged: ResolvedMember[] = [];
  for (const name of byNameOrder) {
    const docs = (MEMBERS_BY_NAME.get(name) ?? []).filter((d) => d.receiver !== 'VisScene');
    if (docs.length === 0) continue;

    // Sub-group receivers by `(params, returnType)` so identical signatures collapse cleanly
    const groups: Array<{
      receivers: ReceiverKind[];
      kind: 'method' | 'property';
      params: string;
      returnType: string;
      summaryRu: string;
    }> = [];
    const groupIdxBySig = new Map<string, number>();

    for (const d of docs) {
      const sigKey = `${d.kind}::${d.params}::${d.returnType}`;
      const existingIdx = groupIdxBySig.get(sigKey);
      if (existingIdx !== undefined) {
        const g = groups[existingIdx]!;
        if (!g.receivers.includes(d.receiver)) {
          g.receivers.push(d.receiver);
        }
      } else {
        groupIdxBySig.set(sigKey, groups.length);
        groups.push({
          receivers: [d.receiver],
          kind: d.kind,
          params: d.params,
          returnType: d.returnType,
          summaryRu: d.summaryRu,
        });
      }
    }

    const first = docs[0]!;
    const takesArgsValues = new Set(docs.map((d) => d.takesArgs).filter(Boolean));
    const unifiedTakesArgs: MemberDoc['takesArgs'] =
      first.kind === 'property'
        ? undefined
        : takesArgsValues.size === 1
          ? Array.from(takesArgsValues)[0]
          : 'optional';

    const maxBoost = docs.reduce((acc, d) => Math.max(acc, d.boost ?? 0), 0);
    const allMutate = docs.every((d) => Boolean(d.mutates));

    let detail: string;
    let signature: string;
    let summaryRu: string;
    let returnType: string;

    if (groups.length === 1) {
      const g = groups[0]!;
      const recvLabel = g.receivers.join(' | ');
      returnType = g.returnType;
      detail =
        g.kind === 'property'
          ? `${recvLabel} · ${g.returnType}`
          : `${recvLabel} · ${g.params} -> ${g.returnType}`;
      signature =
        g.kind === 'property'
          ? `${g.receivers.length > 1 ? `(${recvLabel})` : recvLabel}.${name} -> ${g.returnType}`
          : `${g.receivers.length > 1 ? `(${recvLabel})` : recvLabel}.${name}${g.params} -> ${g.returnType}`;
      summaryRu = g.summaryRu;
    } else {
      const distinctReturns = Array.from(new Set(groups.map((g) => g.returnType)));
      returnType = distinctReturns.join(' | ');
      detail = groups
        .map((g) =>
          g.kind === 'property'
            ? `${g.receivers.join('|')}: ${g.returnType}`
            : `${g.receivers.join('|')}${g.params} -> ${g.returnType}`,
        )
        .join(' · ');
      signature = groups
        .map((g) =>
          g.kind === 'property'
            ? `${g.receivers.join('|')}.${name} -> ${g.returnType}`
            : `${g.receivers.join('|')}.${name}${g.params} -> ${g.returnType}`,
        )
        .join(' | ');
      summaryRu = groups
        .map((g) =>
          g.kind === 'property'
            ? `${g.receivers.join(' | ')}: ${g.returnType} — ${g.summaryRu}`
            : `${g.receivers.join(' | ')}: ${g.params} -> ${g.returnType} — ${g.summaryRu}`,
        )
        .join('\n');
    }

    const mergedDoc: MemberDoc = {
      name,
      receiver: first.receiver,
      kind: first.kind,
      params: groups.length === 1 ? groups[0]!.params : '(...)',
      returnType,
      takesArgs: unifiedTakesArgs,
      mutates: allMutate,
      boost: maxBoost,
      summaryRu,
    };

    merged.push({
      doc: mergedDoc,
      returnType,
      detail,
      signature,
    });
  }
  return merged;
}

const UNKNOWN_RECEIVER_MEMBERS: readonly ResolvedMember[] = buildDeduplicatedUnknownMembers();
const UNKNOWN_RECEIVER_MEMBER_BY_NAME: ReadonlyMap<string, ResolvedMember> = new Map(
  UNKNOWN_RECEIVER_MEMBERS.map((m) => [m.doc.name, m]),
);

export function getMembersForType(
  receiverType: AocType,
  profile?: CompileProfile,
): {
  resolvedReceiver: AocType;
  wasOpt: boolean;
  members: ResolvedMember[];
} {
  const { type, wasOpt } = unwrapOpt(receiverType);

  if (isReceiverKindWithMembers(type)) {
    const rawMembers = MEMBERS_BY_RECEIVER.get(type.kind) ?? [];
    const filtered = rawMembers.filter((member) => {
      if (profile === 'aoc' && type.kind === 'Int' && member.profile === 'core') {
        return false;
      }
      if (!member.itemConstraint) return true;
      if ((type.kind === 'List' || type.kind === 'Set') && member.itemConstraint === 'Str') {
        return type.item.kind === 'Str' || type.item.kind === 'Unknown';
      }
      if (type.kind === 'Dict' && member.itemConstraint === 'Int') {
        return type.value.kind === 'Int' || type.value.kind === 'Unknown';
      }
      return true;
    });

    return {
      resolvedReceiver: type,
      wasOpt,
      members: filtered.map((doc) => formatResolvedMember(doc, type)),
    };
  }

  // Known concrete types that have NO dot-members in aoc-lang (Tuple, Bool, Float, Unit, Null, Never, Func)
  if (type.kind !== 'Unknown') {
    return { resolvedReceiver: type, wasOpt, members: [] };
  }

  // Unknown receiver type (e.g. uncalled `fn foo(x): x.`): return deduplicated 123 unique names with overload summary
  return { resolvedReceiver: type, wasOpt, members: [...UNKNOWN_RECEIVER_MEMBERS] };
}

export function findMemberDocForType(
  receiverType: AocType,
  memberName: string,
): ResolvedMember | null {
  const { type } = unwrapOpt(receiverType);
  if (type.kind === 'Unknown') {
    const unknownMatch = UNKNOWN_RECEIVER_MEMBER_BY_NAME.get(memberName);
    if (unknownMatch) return unknownMatch;
    const visDoc = (MEMBERS_BY_RECEIVER.get('VisScene') ?? []).find((d) => d.name === memberName);
    return visDoc ? formatResolvedMember(visDoc, T_VIS_SCENE) : null;
  }
  const { members } = getMembersForType(receiverType);
  return members.find((m) => m.doc.name === memberName) ?? null;
}

export function collectNominalMembers(
  docText: string,
  typeName: string,
): ResolvedMember[] {
  if (!typeName || typeName.startsWith('Type#')) return [];
  const members: ResolvedMember[] = [];
  const seen = new Set<string>();
  const lines = docText.split('\n');
  let mode: 'struct' | 'impl' | null = null;
  let blockIndent = -1;
  let usesBraces = false;

  const pushField = (rawField: string) => {
    const clean = rawField.trim().replace(/,$/, '');
    const fieldMatch = clean.match(/^(?:pub\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*:\s*([\s\S]+)$/);
    if (!fieldMatch) return;
    const fName = fieldMatch[1]!;
    const fType = fieldMatch[2]!.trim();
    if (seen.has(fName)) return;
    seen.add(fName);
    members.push({
      doc: {
        name: fName,
        receiver: 'Int', // placeholder ReceiverKind for nominal property display
        kind: 'property',
        params: '',
        returnType: fType,
        summaryRu: `Поле ${fName} структуры ${typeName}.`,
        boost: 20,
        profile: 'core',
      },
      signature: `${typeName}.${fName} -> ${fType}`,
      detail: fType,
      returnType: fType,
    });
  };

  for (const rawLine of lines) {
    const code = stripLineComment(rawLine);
    const trimmed = code.trim();
    if (!trimmed) continue;
    const indent = indentOf(rawLine);

    if (mode !== null && ((usesBraces && trimmed === '}') || (!usesBraces && indent <= blockIndent))) {
      mode = null;
      blockIndent = -1;
      usesBraces = false;
      if (trimmed === '}') continue;
    }

    if (mode === null) {
      const structHead = trimmed.match(/^(?:pub\s+)?struct\s+([A-Za-z_][A-Za-z0-9_]*)/);
      if (structHead) {
        const afterGenerics = skipBalancedAngles(trimmed, structHead[0].length);
        if (afterGenerics >= 0) {
          const rest = trimmed.slice(afterGenerics).trim();
          if (rest.startsWith('{') && rest.length > 1) {
            const closeBrace = findMatchingClose(rest, 0);
            if (closeBrace > 0 && structHead[1] === typeName) {
              for (const part of splitTopLevel(rest.slice(1, closeBrace), ',', true)) {
                pushField(part);
              }
            }
            continue;
          }
          if ((rest === ':' || rest === '{') && structHead[1] === typeName) {
            mode = 'struct';
            blockIndent = indent;
            usesBraces = rest === '{';
            continue;
          }
        }
      }

      const implHead = trimmed.match(/^impl\b/);
      if (implHead) {
        const afterImplGenerics = skipBalancedAngles(trimmed, implHead[0].length);
        if (afterImplGenerics >= 0) {
          const targetMatch = trimmed.slice(afterImplGenerics).match(/^\s+([A-Za-z_][A-Za-z0-9_]*)/);
          if (targetMatch) {
            const afterTargetGenerics = skipBalancedAngles(
              trimmed,
              afterImplGenerics + targetMatch[0].length,
            );
            if (afterTargetGenerics >= 0) {
              const rest = trimmed.slice(afterTargetGenerics).trim();
              if ((rest === ':' || rest === '{') && targetMatch[1] === typeName) {
                mode = 'impl';
                blockIndent = indent;
                usesBraces = rest === '{';
                continue;
              }
            }
          }
        }
      }
      continue;
    }

    if (mode === 'struct') {
      if (usesBraces && trimmed.endsWith('}')) {
        pushField(trimmed.slice(0, -1));
        mode = null;
        blockIndent = -1;
        usesBraces = false;
      } else {
        pushField(trimmed);
      }
    } else if (mode === 'impl') {
      const fnHdr = parseFnHeader(trimmed);
      if (fnHdr && fnHdr.closeParen > fnHdr.openParen) {
        const afterClose = trimmed.slice(fnHdr.closeParen + 1);
        const tailMatch = afterClose.match(/^\s*(?:->\s*([\s\S]+?))?\s*(?::|\{)/);
        if (tailMatch) {
          const mName = fnHdr.name;
          const rawParams = trimmed.slice(fnHdr.openParen + 1, fnHdr.closeParen).trim();
          const rawRet = tailMatch[1]?.trim() || 'Unit';
          const paramParts = rawParams
            ? splitTopLevel(rawParams, ',', true)
                .map((p) => p.trim())
                .filter((p) => p !== 'self' && p !== 'mut self' && p !== 'own self' && p !== '&self' && p !== '&mut self')
            : [];
          const paramsFmt = `(${paramParts.join(', ')})`;
          if (!seen.has(mName)) {
            seen.add(mName);
            members.push({
              doc: {
                name: mName,
                receiver: 'Int',
                kind: 'method',
                params: paramsFmt,
                returnType: rawRet,
                takesArgs: paramParts.length === 0 ? 'none' : 'required',
                summaryRu: `Метод ${mName} типа ${typeName}.`,
                boost: 19,
                profile: 'core',
              },
              signature: `${typeName}.${mName}${paramsFmt} -> ${rawRet}`,
              detail: `${paramsFmt} -> ${rawRet}`,
              returnType: rawRet,
            });
          }
        }
      }
    }
  }

  return members;
}

export function receiverSectionLabel(receiverType: AocType): string {
  switch (receiverType.kind) {
    case 'List':
      return `Список · ${formatAocType(receiverType)}`;
    case 'Slice':
      return `Срез · ${formatAocType(receiverType)}`;
    case 'Array':
      return `Массив · ${formatAocType(receiverType)}`;
    case 'Str':
      return 'Строка · Str';
    case 'str':
      return 'Срез строки · str';
    case 'Bytes':
      return 'Буфер байтов · Bytes';
    case 'Result':
      return `Результат · ${formatAocType(receiverType)}`;
    case 'Dict':
      return `Словарь · ${formatAocType(receiverType)}`;
    case 'Set':
      return `Множество · ${formatAocType(receiverType)}`;
    case 'Grid':
      return 'Сетка · Grid';
    case 'RectIndex':
      return 'Индекс точек · RectIndex';
    case 'Bits':
      return 'Битборд · Bits';
    case 'Rectangle':
      return 'Прямоугольник · Rectangle';
    case 'Box3':
      return 'Параллелепипед · Box3';
    case 'Segment':
      return 'Отрезок · Segment';
    case 'Segment3':
      return '3D-отрезок · Segment3';
    case 'Ray':
      return 'Луч · Ray';
    case 'Ray3':
      return '3D-луч · Ray3';
    case 'Line':
      return 'Прямая · Line';
    case 'Line3':
      return '3D-прямая · Line3';
    case 'Circle':
      return 'Окружность · Circle';
    case 'Sphere':
      return 'Сфера · Sphere';
    case 'VisScene':
      return 'Сцена визуализации (VisScene)';
    case 'Char':
      return 'Символ · Char';
    case 'Int':
    case 'i8':
    case 'i16':
    case 'i32':
    case 'i128':
    case 'isize':
    case 'u8':
    case 'u16':
    case 'u32':
    case 'u64':
    case 'u128':
    case 'usize':
      return `Число · ${receiverType.kind}`;
    case 'f32':
      return 'Дробное · f32';
    case 'Struct':
      return `Структура · ${formatAocType(receiverType)}`;
    case 'Enum':
      return `Перечисление · ${formatAocType(receiverType)}`;
    default:
      return 'Методы и поля';
  }
}
