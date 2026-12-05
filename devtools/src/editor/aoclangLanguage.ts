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
  'use',
]);
const ATOMS = new Set([
  'true',
  'false',
  'null',
  'None',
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

interface AocLangState {
  inBlockComment: boolean;
  inString: boolean;
}

export const aoclangLanguage = StreamLanguage.define<AocLangState>({
  name: 'aoclang',
  startState(): AocLangState {
    return { inBlockComment: false, inString: false };
  },
  token(stream: StringStream, state: AocLangState): string | null {
    if (state.inBlockComment) {
      while (!stream.eol()) {
        if (stream.match('*/')) {
          state.inBlockComment = false;
          break;
        }
        stream.next();
      }
      return 'comment';
    }

    if (state.inString) {
      if (stream.match(/\\./)) return 'escape';
      if (stream.match(/\{\{|\}\}/)) return 'escape';
      if (stream.match(/\{(?:int|uint|float|ident|word|char|rest|ws|_)\}/)) {
        return 'meta';
      }
      if (stream.eat('{')) return 'string';
      while (!stream.eol()) {
        const ch = stream.peek();
        if (ch === '"') {
          stream.next();
          state.inString = false;
          return 'string';
        }
        if (ch === '\\' || ch === '{') break;
        stream.next();
      }
      return 'string';
    }

    if (stream.eatSpace()) return null;

    if (stream.match('//')) {
      stream.skipToEnd();
      return 'comment';
    }
    if (stream.match('/*')) {
      state.inBlockComment = true;
      return 'comment';
    }

    if (stream.peek() === '"') {
      stream.next();
      state.inString = true;
      return 'string';
    }

    if (stream.match(/^\d+\.\d+(?:[eE][+-]?\d+)?/) || stream.match(/^\d+(?:_\d+)*/)) {
      return 'number';
    }

    if (stream.match(/^(?:\|\?>>|\|\?>|\|>>|\|>|=>|\.\.=|\.\.|\?\?|\+\+|--|\*\*|==|!=|<=|>=|\+=|-=|\*=|\/=|%=|<<|>>)/)) {
      return 'operator';
    }

    if (stream.match(/^[+\-*/%<>=&|^!:]/)) {
      return 'operator';
    }

    if (stream.match(/^[()[\]{},.;]/)) {
      return 'punctuation';
    }

    if (stream.match(/^[A-Za-z_][A-Za-z0-9_]*!?/)) {
      const word = stream.current();
      if (word === 'aoc!') return 'meta';
      if (SECTIONS.has(word) && /^\s*:/.test(stream.string.slice(stream.pos))) {
        return 'definitionKeyword';
      }
      if (KEYWORDS.has(word)) return 'keyword';
      if (ATOMS.has(word)) return 'atom';
      if (word === 'Grid' || /^[A-Z][A-Za-z0-9_]*$/.test(word)) return 'typeName';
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
    commentTokens: { line: '//', block: { open: '/*', close: '*/' } },
    indentOnInput: /^\s*(?:elif|else|case)\b/,
  },
});
