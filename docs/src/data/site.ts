export const SITE_URL = 'https://kobzarvs.github.io';
export const PAGES_BASE = '/aoc-lang';

export const REPO_URL = 'https://github.com/kobzarvs/aoc-lang';
export const REPO_GIT_URL = `${REPO_URL}.git`;
export const CODESPACES_URL = 'https://codespaces.new/kobzarvs/aoc-lang?quickstart=1';

export const ANTIGRAVITY_CLONE_URL = `antigravity://vscode.git/clone?url=${encodeURIComponent(REPO_GIT_URL)}`;
export const ANTIGRAVITY_IDE_CLONE_URL = `antigravity-ide://vscode.git/clone?url=${encodeURIComponent(REPO_GIT_URL)}`;
export const VSCODE_CLONE_URL = `vscode://vscode.git/clone?url=${encodeURIComponent(REPO_GIT_URL)}`;
export const DEVCONTAINER_CLONE_URL = `https://vscode.dev/redirect?url=${encodeURIComponent(
  `vscode://ms-vscode-remote.remote-containers/cloneInVolume?url=${REPO_GIT_URL}`
)}`;
