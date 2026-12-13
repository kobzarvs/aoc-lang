#!/usr/bin/env node
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const REPO_ROOT = path.resolve(__dirname, "../..");
const PLUGIN_SRC_DIR = path.join(__dirname, "plugin");
const SERVER_DIR = path.join(__dirname, "server");
const SERVER_ENTRY_SRC = path.join(SERVER_DIR, "src", "server.mjs");
const SERVER_WORKER_SRC = path.join(SERVER_DIR, "src", "wasm-worker.mjs");
const SERVER_NODE_MODULES_SRC = path.join(SERVER_DIR, "node_modules");
const WASM_SRC_DIR = path.join(REPO_ROOT, "docs", "public", "wasm");
const UI_HTML_SRC = path.join(__dirname, "ui", "dist", "index.html");
const DEFAULT_DEST = path.join(os.homedir(), ".gemini", "config", "plugins", "aoclang");

function printHelp() {
  console.log(`Install the aoclang Studio Antigravity plugin.

Usage:
  node editors/antigravity-plugin/install.mjs [options]

Options:
  --dest <path>   Destination plugin directory (default: ${DEFAULT_DEST})
  --skip-ui       Skip copying ui/dist/index.html (useful for server-only testing)
  -h, --help      Show this help message
`);
}

function parseArgs(argv) {
  let dest = DEFAULT_DEST;
  let skipUi = false;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "-h" || arg === "--help") {
      printHelp();
      process.exit(0);
    } else if (arg === "--skip-ui") {
      skipUi = true;
    } else if (arg === "--dest") {
      const next = argv[i + 1];
      if (!next || next.startsWith("-")) {
        throw new Error("Missing value for --dest");
      }
      dest = expandHome(next);
      i += 1;
    } else if (arg.startsWith("--dest=")) {
      const val = arg.slice("--dest=".length);
      if (!val) {
        throw new Error("Missing value for --dest=");
      }
      dest = expandHome(val);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }

  return { dest: path.resolve(dest), skipUi };
}

function expandHome(p) {
  if (p === "~") return os.homedir();
  if (p.startsWith("~/") || p.startsWith("~\\")) {
    return path.join(os.homedir(), p.slice(2));
  }
  return p;
}

function shellSingleQuote(value) {
  return `'${String(value).replace(/'/g, `'\\''`)}'`;
}

function buildRunServerScript(recordedNodePath) {
  const quotedNode = shellSingleQuote(recordedNodePath);
  return `#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "\${BASH_SOURCE[0]}")" && pwd)"
RECORDED_NODE=${quotedNode}

is_supported_node() {
  local bin="$1"
  [ -n "$bin" ] && [ -x "$bin" ] || return 1
  local major
  major="$("$bin" -p 'Number(process.versions.node.split(".")[0])' 2>/dev/null || echo 0)"
  [ "$major" -ge 18 ] 2>/dev/null
}

find_node() {
  if [ -n "\${AOCLANG_NODE_BIN:-}" ] && is_supported_node "$AOCLANG_NODE_BIN"; then
    printf '%s\\n' "$AOCLANG_NODE_BIN"
    return 0
  fi

  if is_supported_node "$RECORDED_NODE"; then
    printf '%s\\n' "$RECORDED_NODE"
    return 0
  fi

  local path_node=""
  path_node="$(command -v node 2>/dev/null || true)"
  if [ -n "$path_node" ] && is_supported_node "$path_node"; then
    printf '%s\\n' "$path_node"
    return 0
  fi

  local nvm_dir="\${NVM_DIR:-\${HOME:-}/.nvm}"
  if [ -d "$nvm_dir/versions/node" ]; then
    local best_bin=""
    local best_major=0
    local cand=""
    shopt -s nullglob
    for cand in "$nvm_dir"/versions/node/*/bin/node; do
      if [ -x "$cand" ]; then
        local m
        m="$("$cand" -p 'Number(process.versions.node.split(".")[0])' 2>/dev/null || echo 0)"
        if [ "$m" -ge 18 ] 2>/dev/null && [ "$m" -ge "$best_major" ]; then
          best_major="$m"
          best_bin="$cand"
        fi
      fi
    done
    shopt -u nullglob
    if [ -n "$best_bin" ]; then
      printf '%s\\n' "$best_bin"
      return 0
    fi
  fi

  local candidate=""
  for candidate in \\
    "/opt/homebrew/bin/node" \\
    "/usr/local/bin/node" \\
    "\${HOME:-}/.volta/bin/node" \\
    "\${HOME:-}/.fnm/current/bin/node" \\
    "\${HOME:-}/.asdf/shims/node" \\
    "\${HOME:-}/.nodenv/shims/node"; do
    if is_supported_node "$candidate"; then
      printf '%s\\n' "$candidate"
      return 0
    fi
  done

  return 1
}

NODE_BIN="$(find_node || true)"
if [ -z "$NODE_BIN" ]; then
  echo "[aoclang-mcp] Error: could not locate Node.js >= 18 (checked recorded path, PATH, ~/.nvm, /opt/homebrew/bin, /usr/local/bin)." >&2
  exit 1
fi

exec "$NODE_BIN" "$SCRIPT_DIR/server.mjs" "$@"
`;
}

function assertExists(targetPath, hint) {
  if (!fs.existsSync(targetPath)) {
    throw new Error(`Required path missing: ${targetPath}\n${hint}`);
  }
}

function replaceDir(targetDir) {
  fs.rmSync(targetDir, { recursive: true, force: true });
  fs.mkdirSync(targetDir, { recursive: true });
}

function main() {
  const { dest, skipUi } = parseArgs(process.argv.slice(2));

  // Guard against accidental destructive target paths
  const forbidden = new Set([path.resolve("/"), path.resolve(os.homedir())]);
  if (forbidden.has(dest)) {
    throw new Error(`Refusing to install directly into protected directory: ${dest}`);
  }

  assertExists(
    PLUGIN_SRC_DIR,
    "Expected plugin manifest directory at editors/antigravity-plugin/plugin/"
  );
  assertExists(
    SERVER_ENTRY_SRC,
    "Expected MCP server source at editors/antigravity-plugin/server/src/server.mjs"
  );
  assertExists(
    SERVER_WORKER_SRC,
    "Expected MCP server WASM worker at editors/antigravity-plugin/server/src/wasm-worker.mjs"
  );
  assertExists(
    SERVER_NODE_MODULES_SRC,
    "Run `npm --prefix editors/antigravity-plugin/server install` first."
  );
  assertExists(
    path.join(WASM_SRC_DIR, "aoclang_wasm.js"),
    "Build the WASM bundle into docs/public/wasm/ first."
  );
  assertExists(
    path.join(WASM_SRC_DIR, "aoclang_wasm_bg.wasm"),
    "Build the WASM bundle into docs/public/wasm/ first."
  );
  if (!skipUi) {
    assertExists(
      UI_HTML_SRC,
      "Run `npm --prefix editors/antigravity-plugin/ui run build` first (or pass --skip-ui)."
    );
  }

  fs.mkdirSync(dest, { recursive: true });

  // 1. Copy plugin manifest, MCP config, README, assets, and skills
  for (const file of ["plugin.json", "mcp_config.json", "README.md"]) {
    const src = path.join(PLUGIN_SRC_DIR, file);
    if (fs.existsSync(src)) {
      fs.copyFileSync(src, path.join(dest, file));
    }
  }

  for (const subdir of ["assets", "skills"]) {
    const src = path.join(PLUGIN_SRC_DIR, subdir);
    if (fs.existsSync(src)) {
      const dst = path.join(dest, subdir);
      replaceDir(dst);
      fs.cpSync(src, dst, { recursive: true, force: true });
    }
  }

  // 2. Populate bin/ with server.mjs, package.json, node_modules, wasm/, and run-server.sh
  const binDir = path.join(dest, "bin");
  replaceDir(binDir);

  const serverDest = path.join(binDir, "server.mjs");
  fs.copyFileSync(SERVER_ENTRY_SRC, serverDest);
  fs.chmodSync(serverDest, 0o755);

  const workerDest = path.join(binDir, "wasm-worker.mjs");
  fs.copyFileSync(SERVER_WORKER_SRC, workerDest);
  fs.chmodSync(workerDest, 0o644);

  fs.writeFileSync(
    path.join(binDir, "package.json"),
    `${JSON.stringify(
      {
        name: "aoclang-mcp-server",
        version: "0.1.0",
        private: true,
        type: "module",
      },
      null,
      2
    )}\n`,
    "utf8"
  );

  fs.cpSync(SERVER_NODE_MODULES_SRC, path.join(binDir, "node_modules"), {
    recursive: true,
    force: true,
  });

  // 3. Copy WASM bundle (all aoclang_wasm* files + package.json for ESM)
  const wasmDestDir = path.join(binDir, "wasm");
  fs.mkdirSync(wasmDestDir, { recursive: true });
  for (const entry of fs.readdirSync(WASM_SRC_DIR)) {
    if (entry.startsWith("aoclang_wasm") || entry === "package.json") {
      const src = path.join(WASM_SRC_DIR, entry);
      if (fs.statSync(src).isFile()) {
        fs.copyFileSync(src, path.join(wasmDestDir, entry));
      }
    }
  }

  // 4. Write executable run-server.sh with verified Node path fallback
  const runServerPath = path.join(binDir, "run-server.sh");
  fs.writeFileSync(runServerPath, buildRunServerScript(process.execPath), "utf8");
  fs.chmodSync(runServerPath, 0o755);

  // 5. Copy single-file MCP App UI bundle
  const uiDestDir = path.join(dest, "ui");
  if (!skipUi) {
    fs.mkdirSync(uiDestDir, { recursive: true });
    fs.copyFileSync(UI_HTML_SRC, path.join(uiDestDir, "viewer.html"));
  }

  // 6. Validate installed manifests
  const pluginJson = JSON.parse(
    fs.readFileSync(path.join(dest, "plugin.json"), "utf8")
  );
  const mcpConfig = JSON.parse(
    fs.readFileSync(path.join(dest, "mcp_config.json"), "utf8")
  );
  if (!pluginJson.name || !mcpConfig?.mcpServers?.aoclang) {
    throw new Error("Installed plugin.json or mcp_config.json failed validation.");
  }
  if (pluginJson.logo && !fs.existsSync(path.join(dest, pluginJson.logo))) {
    throw new Error(`Logo declared in plugin.json missing after install: ${pluginJson.logo}`);
  }

  console.log(`Installed aoclang Studio plugin to ${dest}`);
  console.log(`  - plugin: ${pluginJson.displayName || pluginJson.name} v${pluginJson.version || "0.1.0"}`);
  console.log(`  - node:   ${process.execPath}`);
  console.log(`  - server: ${runServerPath}`);
  console.log(`  - wasm:   ${wasmDestDir}`);
  console.log(`  - ui:     ${skipUi ? "(skipped via --skip-ui)" : path.join(uiDestDir, "viewer.html")}`);
}

try {
  main();
} catch (err) {
  console.error(`[install] Error: ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
}
