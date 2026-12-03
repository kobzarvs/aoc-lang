export {
  SITE_URL,
  PAGES_BASE,
  REPO_URL,
  REPO_GIT_URL,
  CODESPACES_URL,
  ANTIGRAVITY_CLONE_URL,
  ANTIGRAVITY_IDE_CLONE_URL,
  VSCODE_CLONE_URL,
  DEVCONTAINER_CLONE_URL,
} from './site';

export const REPO_HTTP_URL = 'https://github.com/kobzarvs/aoc-lang.git';
export const REPO_WEB_URL = 'https://github.com/kobzarvs/aoc-lang';

export function withBase(path: string): string {
  const base = import.meta.env.BASE_URL || '/';
  const cleanBase = base.endsWith('/') ? base.slice(0, -1) : base;
  const cleanPath = path.startsWith('/') ? path : `/${path}`;
  return `${cleanBase}${cleanPath}`;
}
