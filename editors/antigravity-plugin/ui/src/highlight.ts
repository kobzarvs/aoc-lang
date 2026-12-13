// Shared lightweight syntax highlighters for aoclang and generated Rust code
// used across interactive visualizers, Playground, and IdeWorkbench.

export function escapeHtml(str: string): string {
  return str
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

const AOC_KW_FLOW = new Set([
  'if',
  'elif',
  'else',
  'match',
  'case',
  'while',
  'for',
  'return',
  'break',
  'continue',
  'pass',
  'assert',
  'fn',
  'const',
  'in',
  'and',
  'or',
  'not',
  'it',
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

const AOC_KW_SECTIONS = new Set(['const', 'common', 'part1', 'part2']);

const AOC_KW_CONST = new Set([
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

const AOC_MUT_FNS = new Set(['sorted', 'rotate', 'roll', 'rotate_to', 'roll_to']);

const AOC_TYPES = new Set([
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

const RUST_KEYWORDS = new Set([
  'as',
  'async',
  'await',
  'break',
  'const',
  'continue',
  'crate',
  'dyn',
  'else',
  'enum',
  'extern',
  'fn',
  'for',
  'if',
  'impl',
  'in',
  'let',
  'loop',
  'match',
  'mod',
  'move',
  'mut',
  'pub',
  'ref',
  'return',
  'self',
  'Self',
  'static',
  'struct',
  'super',
  'trait',
  'type',
  'unsafe',
  'use',
  'where',
  'while',
]);

const RUST_CONSTANTS = new Set(['true', 'false', 'None', 'Some', 'Ok', 'Err']);

const RUST_PRIMITIVES = new Set([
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
]);

export function highlightAocLineRaw(line: string): string {
  let out = '';
  let i = 0;
  const n = line.length;

  while (i < n) {
    // Line comment //
    if (line[i] === '/' && line[i + 1] === '/') {
      out += `<span class="tok-cm">${escapeHtml(line.slice(i))}</span>`;
      break;
    }

    // Raw string r#"..."# (outer Rust wrapper)
    if (line[i] === 'r' && (line[i + 1] === '#' || line[i + 1] === '"')) {
      let hashes = 0;
      let k = i + 1;
      while (k < n && line[k] === '#') {
        hashes += 1;
        k += 1;
      }
      if (k < n && line[k] === '"') {
        const closing = '"' + '#'.repeat(hashes);
        const end = line.indexOf(closing, k + 1);
        const j = end >= 0 ? end + closing.length : n;
        out += `<span class="tok-str">${escapeHtml(line.slice(i, j))}</span>`;
        i = j;
        continue;
      }
    }

    // Regular double-quoted "..." or single-quoted '...' string
    if (line[i] === '"' || line[i] === '\'') {
      const quote = line[i];
      let j = i + 1;
      while (j < n && line[j] !== quote) {
        if (line[j] === '\\' && j + 1 < n) j += 2;
        else j += 1;
      }
      if (j < n) j += 1;
      const escaped = escapeHtml(line.slice(i,j));
      const rawStr = quote === '"' ? escaped.replace(
        /\{\{|\}\}|\{[^{}]+\}/g,
        token => token === '{{' || token === '}}' ? token : `<span class="tok-ph">${token}</span>`
      ) : escaped;
      out += `<span class="tok-str">${rawStr}</span>`;
      i = j;
      continue;
    }

    // Directives like #define, # ifdef, and attributes like @repr(C), @derive(Clone)
    if (line[i] === '#') {
      const dirMatch = /^#\s*(?:define|if|ifdef|ifndef|else|endif|undef)\b/i.exec(line.slice(i));
      let j = i + 1;
      if (dirMatch) {
        j = i + dirMatch[0].length;
      } else {
        while (j < n && /[A-Za-z0-9_]/.test(line[j]!)) j += 1;
      }
      out += `<span class="tok-sec">${escapeHtml(line.slice(i, j))}</span>`;
      i = j;
      continue;
    }
    if (line[i] === '@') {
      let j = i + 1;
      while (j < n && /[A-Za-z0-9_]/.test(line[j]!)) j += 1;
      out += `<span class="tok-sec">${escapeHtml(line.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Numeric literals (stop before `..` range operator or method call like `10.chr()`)
    if (/[0-9]/.test(line[i]!)) {
      let j = i;
      while (j < n && /[0-9._eE]/.test(line[j]!)) {
        if (line[j] === '.' && (line[j + 1] === '.' || !/[0-9]/.test(line[j + 1] || ''))) break;
        if ((line[j] === 'e' || line[j] === 'E') && (line[j + 1] === '+' || line[j + 1] === '-')) {
          j += 2;
          continue;
        }
        j += 1;
      }
      out += `<span class="tok-num">${escapeHtml(line.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Identifiers, keywords, constants, functions, types
    if (/[A-Za-z_]/.test(line[i]!)) {
      let j = i;
      while (j < n && /[A-Za-z0-9_]/.test(line[j]!)) j += 1;
      const baseWord = line.slice(i, j);
      if (
        j < n &&
        line[j] === '!' &&
        (baseWord === 'aoc' ||
          baseWord === 'program' ||
          baseWord === 'module' ||
          baseWord === 'tests' ||
          line[j + 1] === '(' ||
          (AOC_MUT_FNS.has(baseWord) && !/[A-Za-z0-9_=]/.test(line[j + 1] || '')))
      ) {
        j += 1;
      }
      const word = line.slice(i, j);
      const restAfter = line.slice(j);
      const beforeTrim = line.slice(0, i).trim();
      const afterDot = i > 0 && line[i - 1] === '.';
      const afterPipe = /(?:\|\?>>|\|\?>|\|>>|\|>)\s*$/.test(line.slice(0, i));
      const isMutatorStep = word.endsWith('!') && AOC_MUT_FNS.has(baseWord);
      const isContextualUse =
        word === 'use' &&
        /^(?:(?:aoc|program|module|tests)!\s*\{\s*(?:[A-Za-z_][A-Za-z0-9_]*\s*\{\s*)?)?(?:pub\s*)?$/.test(
          beforeTrim
        ) &&
        /^\s+(?:\.\.?\/|(?!if\b|elif\b|else\b|and\b|or\b|not\b|in\b)[A-Za-z_][A-Za-z0-9_]*)/.test(
          restAfter
        );

      if (word === 'aoc!' || word === 'program!' || word === 'module!' || word === 'tests!') {
        out += `<span class="tok-sec">${escapeHtml(word)}</span>`;
      } else if (!afterDot && AOC_KW_SECTIONS.has(word) && beforeTrim === '' && /^\s*:(?!:)/.test(restAfter)) {
        out += `<span class="tok-sec">${escapeHtml(word)}</span>`;
      } else if (
        !afterDot &&
        (AOC_KW_FLOW.has(word) || isContextualUse || (word === 'do' && /^\s*\{/.test(restAfter)))
      ) {
        out += `<span class="tok-kw">${escapeHtml(word)}</span>`;
      } else if (!afterDot && AOC_KW_CONST.has(word)) {
        out += `<span class="tok-const">${escapeHtml(word)}</span>`;
      } else if (!afterDot && AOC_TYPES.has(word)) {
        out += `<span class="tok-type">${escapeHtml(word)}</span>`;
      } else if (
        /^[a-z_]/.test(word) &&
        (/^\s*\(/.test(restAfter) || isMutatorStep || (afterPipe && !/^\s*=>/.test(restAfter)))
      ) {
        out += `<span class="tok-fn">${escapeHtml(word)}</span>`;
      } else if (/^[A-Z]/.test(word)) {
        out += `<span class="tok-type">${escapeHtml(word)}</span>`;
      } else {
        out += escapeHtml(word);
      }
      i = j;
      continue;
    }

    // Multi-char operators
    const four = line.slice(i, i + 4);
    if (four === '|?>>') {
      out += `<span class="tok-op">${escapeHtml(four)}</span>`;
      i += 4;
      continue;
    }
    const three = line.slice(i, i + 3);
    if (three === '..=' || three === '|?>' || three === '|>>') {
      out += `<span class="tok-op">${escapeHtml(three)}</span>`;
      i += 3;
      continue;
    }
    const two = line.slice(i, i + 2);
    if (
      two === '|>' ||
      two === '=>' ||
      two === '..' ||
      two === '??' ||
      two === '++' ||
      two === '--' ||
      two === '**' ||
      two === '==' ||
      two === '!=' ||
      two === '<=' ||
      two === '>=' ||
      two === '+=' ||
      two === '-=' ||
      two === '*=' ||
      two === '/=' ||
      two === '%=' ||
      two === '<<' ||
      two === '>>' ||
      two === '::' ||
      two === '->'
    ) {
      out += `<span class="tok-op">${escapeHtml(two)}</span>`;
      i += 2;
      continue;
    }

    if (/[+\-*/%<>=&|^!?:]/.test(line[i]!)) {
      out += `<span class="tok-op">${escapeHtml(line[i]!)}</span>`;
      i += 1;
      continue;
    }

    out += escapeHtml(line[i]!);
    i += 1;
  }

  return out;
}

/**
 * Highlight a single line of aoclang code.
 * Defaults to returning `&nbsp;` for empty lines so overlaid editor line divs keep height.
 */
export function highlightAocLine(line: string, emptyFallback = '&nbsp;'): string {
  return highlightAocLineRaw(line) || emptyFallback;
}

/**
 * Highlight a multi-line aoclang snippet for `<pre><code>` blocks.
 * Preserves exact `textContent` (no synthetic `&nbsp;`).
 */
export function highlightAocCode(code: string): string {
  return code
    .split('\n')
    .map((line) => highlightAocLineRaw(line))
    .join('\n');
}

/**
 * Highlight generated Rust code for `<pre>` viewers.
 * Preserves exact `textContent` byte-for-byte so clipboard copy remains clean.
 */
export function highlightRustCode(code: string): string {
  let out = '';
  let i = 0;
  const n = code.length;

  while (i < n) {
    // Line comment //
    if (code[i] === '/' && code[i + 1] === '/') {
      const nl = code.indexOf('\n', i + 2);
      const j = nl >= 0 ? nl : n;
      out += `<span class="tok-cm">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Block comment /* ... */
    if (code[i] === '/' && code[i + 1] === '*') {
      const end = code.indexOf('*/', i + 2);
      const j = end >= 0 ? end + 2 : n;
      out += `<span class="tok-cm">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Attributes #[...] or #![...]
    if (code[i] === '#' && (code[i + 1] === '[' || (code[i + 1] === '!' && code[i + 2] === '['))) {
      let depth = 0;
      let j = i;
      while (j < n) {
        if (code[j] === '[') depth += 1;
        else if (code[j] === ']') {
          depth -= 1;
          if (depth === 0) {
            j += 1;
            break;
          }
        }
        j += 1;
      }
      out += `<span class="tok-sec">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Raw string r#"..."#
    if (code[i] === 'r' && (code[i + 1] === '#' || code[i + 1] === '"')) {
      let hashes = 0;
      let k = i + 1;
      while (k < n && code[k] === '#') {
        hashes += 1;
        k += 1;
      }
      if (k < n && code[k] === '"') {
        const closing = '"' + '#'.repeat(hashes);
        const end = code.indexOf(closing, k + 1);
        const j = end >= 0 ? end + closing.length : n;
        out += `<span class="tok-str">${escapeHtml(code.slice(i, j))}</span>`;
        i = j;
        continue;
      }
    }

    // String literal "..."
    if (code[i] === '"') {
      let j = i + 1;
      while (j < n && code[j] !== '"') {
        if (code[j] === '\\' && j + 1 < n) j += 2;
        else j += 1;
      }
      if (j < n) j += 1;
      out += `<span class="tok-str">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Char literal 'a' / '\n' / '\'' / '\u{10FFFF}' vs lifetime 'a
    if (code[i] === '\'') {
      if (code[i + 1] === '\\' && i + 2 < n) {
        const end = code.indexOf('\'', i + 3);
        if (end >= 0 && end - i <= 11 && !code.slice(i, end).includes('\n')) {
          out += `<span class="tok-str">${escapeHtml(code.slice(i, end + 1))}</span>`;
          i = end + 1;
          continue;
        }
      } else if (i + 2 < n && code[i + 2] === '\'' && code[i + 1] !== '\n') {
        out += `<span class="tok-str">${escapeHtml(code.slice(i, i + 3))}</span>`;
        i += 3;
        continue;
      } else if (i + 1 < n && /[A-Za-z_]/.test(code[i + 1]!)) {
        let j = i + 1;
        while (j < n && /[A-Za-z0-9_]/.test(code[j]!)) j += 1;
        out += `<span class="tok-const">${escapeHtml(code.slice(i, j))}</span>`;
        i = j;
        continue;
      }
    }

    // Numbers (including 1_000i64, 0xff, 3.14f64)
    if (/[0-9]/.test(code[i]!)) {
      let j = i;
      while (j < n && /[0-9A-Za-z_.]/.test(code[j]!)) {
        if (code[j] === '.' && (code[j + 1] === '.' || !/[0-9]/.test(code[j + 1] || ''))) break;
        j += 1;
      }
      out += `<span class="tok-num">${escapeHtml(code.slice(i, j))}</span>`;
      i = j;
      continue;
    }

    // Identifiers, keywords, macros, types, functions
    if (/[A-Za-z_]/.test(code[i]!)) {
      let j = i;
      while (j < n && /[A-Za-z0-9_]/.test(code[j]!)) j += 1;
      const isMacro = j < n && code[j] === '!';
      if (isMacro) j += 1;
      const word = code.slice(i, j);
      const restAfter = code.slice(j);
      const afterDot = i > 0 && code[i - 1] === '.';

      if (isMacro) {
        out += `<span class="tok-sec">${escapeHtml(word)}</span>`;
      } else if (!afterDot && RUST_KEYWORDS.has(word)) {
        out += `<span class="tok-kw">${escapeHtml(word)}</span>`;
      } else if (!afterDot && RUST_CONSTANTS.has(word)) {
        out += `<span class="tok-const">${escapeHtml(word)}</span>`;
      } else if (!afterDot && RUST_PRIMITIVES.has(word)) {
        out += `<span class="tok-type">${escapeHtml(word)}</span>`;
      } else if (/^[a-z_]/.test(word) && /^\s*(::\s*<|\()/.test(restAfter)) {
        out += `<span class="tok-fn">${escapeHtml(word)}</span>`;
      } else if (/^[A-Z]/.test(word)) {
        out += `<span class="tok-type">${escapeHtml(word)}</span>`;
      } else {
        out += escapeHtml(word);
      }
      i = j;
      continue;
    }

    // Operators
    const three = code.slice(i, i + 3);
    if (three === '..=') {
      out += `<span class="tok-op">..=</span>`;
      i += 3;
      continue;
    }
    const two = code.slice(i, i + 2);
    if (
      two === '->' ||
      two === '=>' ||
      two === '::' ||
      two === '..' ||
      two === '==' ||
      two === '!=' ||
      two === '<=' ||
      two === '>=' ||
      two === '&&' ||
      two === '||' ||
      two === '+=' ||
      two === '-=' ||
      two === '*=' ||
      two === '/=' ||
      two === '%=' ||
      two === '<<' ||
      two === '>>'
    ) {
      out += `<span class="tok-op">${escapeHtml(two)}</span>`;
      i += 2;
      continue;
    }

    if (/[+\-*/%<>=&|^!?:]/.test(code[i]!)) {
      out += `<span class="tok-op">${escapeHtml(code[i]!)}</span>`;
      i += 1;
      continue;
    }

    out += escapeHtml(code[i]!);
    i += 1;
  }

  return out;
}

/**
 * Split highlighted Rust HTML safely into per-line HTML strings, preserving open span tags across
 * multi-line tokens (block comments, raw strings).
 */
export function highlightRustLines(code: string): string[] {
  const fullHtml = highlightRustCode(code);
  const rawLines = fullHtml.split('\n');
  const openTagStack: string[] = [];

  return rawLines.map((line) => {
    const prefix = openTagStack.join('');
    // Scan tags in this line to update stack
    const tagRe = /<\/?span(?:\s+class="[^"]*")?>/g;
    let match: RegExpExecArray | null;
    while ((match = tagRe.exec(line)) !== null) {
      if (match[0] === '</span>') {
        openTagStack.pop();
      } else {
        openTagStack.push(match[0]);
      }
    }
    const suffix = '</span>'.repeat(openTagStack.length);
    return prefix + line + suffix;
  });
}
