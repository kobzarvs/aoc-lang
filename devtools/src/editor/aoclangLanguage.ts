import { StreamLanguage, type StringStream } from '@codemirror/language';

const SECTIONS = new Set(['const', 'common', 'part1', 'part2']);
const KEYWORDS = new Set([
  'if',
  'elif',
  'else',
  'match',
  'case',
  'while',
  'for',
  'fn',
  'return',
  'break',
  'continue',
  'pass',
  'assert',
  'in',
  'and',
  'or',
  'not',
  'it',
  'const',
]);
const CORE_KEYWORDS = new Set([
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
const ATOMS = new Set([
  'true',
  'false',
  'null',
  'Ok',
  'Err',
  'NORTH',
  'EAST',
  'SOUTH',
  'WEST',
  'DIRS4',
  'DIRS8',
  'LEFT',
  'RIGHT',
  'FORWARD',
  'BACK',
  'X',
  'Y',
  'Z',
]);
const PRIMITIVE_TYPES = new Set([
  'int',
  'float',
  'bool',
  'char',
  'str',
  'i8',
  'i16',
  'i32',
  'i64',
  'i128',
  'isize',
  'u8',
  'u16',
  'u32',
  'u64',
  'u128',
  'usize',
  'f32',
  'f64',
  'Bytes',
  'Result',
  'List',
  'Dict',
  'Set',
  'Opt',
  'Bits',
  'VisScene',
]);

interface AocLangState {
  inString: false | '"' | "'";
}

export const aoclangLanguage = StreamLanguage.define<AocLangState>({
  name: 'aoclang',
  startState(): AocLangState {
    return { inString: false };
  },
  token(stream: StringStream, state: AocLangState): string | null {
    // aoclang strings are single-line: never let an unclosed quote bleed onto subsequent lines
    if (stream.sol()) {
      state.inString = false;
    }

    if (state.inString) {
      const quote = state.inString;
      if (stream.match(/\\./)) {
        if (stream.eol()) state.inString = false;
        return 'escape';
      }
      if (quote === '"' && stream.match(/\{\{|\}\}/)) {
        if (stream.eol()) state.inString = false;
        return 'escape';
      }
      if (quote === '"' && stream.match(/\{[^{}"\n]+\}/)) {
        if (stream.eol()) state.inString = false;
        return 'meta';
      }
      if (stream.eat('{')) {
        if (stream.eol()) state.inString = false;
        return 'string';
      }
      while (!stream.eol()) {
        const ch = stream.peek();
        if (ch === quote) {
          stream.next();
          state.inString = false;
          return 'string';
        }
        if (ch === '\\' || ch === '{') break;
        stream.next();
      }
      if (stream.eol()) {
        state.inString = false;
      }
      return 'string';
    }

    if (stream.eatSpace()) return null;

    if (stream.match('//')) {
      stream.skipToEnd();
      return 'comment';
    }

    const peek = stream.peek();
    if (peek === '"' || peek === "'") {
      stream.next();
      state.inString = peek;
      if (stream.eol()) {
        state.inString = false;
      }
      return 'string';
    }

    if (stream.match(/^#\s*(?:define|if|ifdef|ifndef|else|endif|undef)\b/i)) return 'meta';
    if (stream.match(/^@[A-Za-z_][A-Za-z0-9_]*/)) {
      return 'meta';
    }

    if (stream.match(/^\d+(?:_\d+)*(?:\.\d+(?:_\d+)*)?(?:[eE][+-]?\d+(?:_\d+)*)?/)) {
      return 'number';
    }

    if (
      stream.match(
        /^(?:\|\?>>|\|\?>|\|>>|\|>|=>|->|\.\.=|\.\.|\?\?|\+\+|--|\*\*|==|!=|<=|>=|\+=|-=|\*=|\/=|%=|<<|>>|::)/,
      )
    ) {
      return 'operator';
    }

    if (stream.match(/^[+\-*/%<>=&|^!:?]/)) {
      return 'operator';
    }

    if (stream.match(/^[()[\]{},.;]/)) {
      return 'punctuation';
    }

    if (stream.match(/^[A-Za-z_][A-Za-z0-9_]*(?:!(?!=))?/)) {
      const word = stream.current();
      if (word === 'aoc!' || word === 'program!' || word === 'module!' || word === 'tests!') {
        return 'meta';
      }
      const beforeWord = stream.string.slice(0, stream.start);
      const afterWord = stream.string.slice(stream.pos);
      if (
        word === 'use' &&
        /^(?:\s*|\s*(?:aoc|program|module|tests)!\s*\{\s*(?:[A-Za-z_][A-Za-z0-9_]*\s*\{\s*)?(?:pub\s+)?|\s*pub\s+)$/.test(
          beforeWord,
        ) &&
        /^\s+(?:\.\.?\/|(?!if\b|elif\b|else\b|and\b|or\b|not\b|in\b)[A-Za-z_][A-Za-z0-9_]*)/.test(
          afterWord,
        )
      ) {
        return 'keyword';
      }
      if (
        SECTIONS.has(word) &&
        /^\s*$/.test(stream.string.slice(0, stream.start)) &&
        /^\s*:(?!:)/.test(stream.string.slice(stream.pos))
      ) {
        return 'definitionKeyword';
      }
      const afterDot = stream.start > 0 && stream.string[stream.start - 1] === '.';
      if (!afterDot && word === 'do' && /^\s*\{/.test(stream.string.slice(stream.pos))) {
        return 'keyword';
      }
      if (!afterDot && (KEYWORDS.has(word) || CORE_KEYWORDS.has(word))) return 'keyword';
      if (!afterDot && ATOMS.has(word)) return 'atom';
      if (
        !afterDot &&
        (PRIMITIVE_TYPES.has(word) || word === 'Grid' || /^[A-Z][A-Za-z0-9_]*$/.test(word))
      ) {
        return 'typeName';
      }
      if (
        /^\s*\(/.test(stream.string.slice(stream.pos)) ||
        word.endsWith('!') ||
        (/(?:\|\?>>|\|\?>|\|>>|\|>)\s*$/.test(stream.string.slice(0, stream.start)) &&
          !/^\s*=>/.test(stream.string.slice(stream.pos)))
      ) {
        return 'variableName.function';
      }
      return 'variableName';
    }

    stream.next();
    return null;
  },
  languageData: {
    commentTokens: { line: '//' },
    indentOnInput: /^\s*(?:elif|else|case)\b/,
  },
});
