// VFS paths in the editors refer to the same files as the WASM project loader.
export function normalizeDiagFilePath(raw?: string): string {
  const parts: string[] = [];
  for (const part of (raw ?? '').trim().replace(/\\/g, '/').split('/')) {
    if (part === '' || part === '.') continue;
    if (part === '..') {
      if (!parts.length) return '';
      parts.pop();
    } else {
      parts.push(part);
    }
  }
  return parts.join('/');
}

export function normalizeModuleFilename(raw: string, entry = 'main'): string | null {
  if (raw.includes('\\') || /[\u0000-\u001f]/.test(raw) || raw.split('/').includes('..')) return null;
  let path = normalizeDiagFilePath(raw);
  if (!path || path.split('/').at(-1) === '.aoc') return null;
  if (!path.endsWith('.aoc')) path += '.aoc';
  const main = normalizeDiagFilePath(entry).replace(/\.aoc$/, '') + '.aoc';
  return path === 'main.aoc' || path === main ? null : path;
}
