#!/usr/bin/env node
/**
 * End-to-end verification suite for the aoclang Antigravity MCP App plugin.
 *
 * Verifies:
 * 1. Single-file UI bundle (`ui/dist/index.html` and installed `ui/viewer.html`)
 *    is under 10 MiB and strictly compliant with CSP `default-src 'none'`
 *    (zero external http(s) / protocol-relative script, link, img, or CSS refs).
 * 2. Installed plugin layout under `~/.gemini/config/plugins/aoclang/`
 *    (`plugin.json`, `mcp_config.json`, executable `bin/run-server.sh`,
 *    `bin/server.mjs`, `bin/wasm/`, `ui/viewer.html`, `skills/aoclang-viewer/SKILL.md`,
 *    and `assets/logo.*`).
 * 3. Live stdio MCP protocol handshake and tool/resource execution against
 *    the installed `bin/run-server.sh` spawned with a stripped minimal
 *    `PATH=/usr/bin:/bin` (proving nvm/Electron PATH resilience).
 */

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const PLUGIN_SRC_ROOT = path.resolve(__dirname, "..");

const MAX_HTML_BYTES = 10 * 1024 * 1024; // 10 MiB MCP App resource cap
const MAX_TRAJECTORY_RESULT_BYTES = 1024 * 1024; // 1 MiB CallToolResult trajectory cap

const ALLOWED_PLUGIN_JSON_KEYS = new Set([
  "name",
  "displayName",
  "description",
  "version",
  "logo",
  "suggestedPrompts",
  "author",
  "homepage",
  "repository",
  "disabled",
]);

const ALLOWED_LOGO_EXTS = new Set([".svg", ".png", ".jpg", ".jpeg", ".webp"]);

// Real AoC Day 6 carpet-unrolling + triangle-solve program on a 3x3 grid -> part1 output = 6
const DAY6_CARPET_CODE = `common:
    g = Grid(input())

    // Unroll the carpet into diagonal layers
    fn unroll_carpet(grid):
        layers = []
        for s in range(grid.w + grid.h - 1):
            layer = []
            for y in range(grid.h):
                x = s - y
                if x >= 0 and x < grid.w:
                    layer.append(grid[x, y])
            layers.append(layer)
        return layers

    // Closed-form triangle count
    fn triangle_solve(n):
        return n * (n + 1) / 2

part1:
    layers = unroll_carpet(g)
    tri = sum(len(layer) for layer in layers[:g.w])
    print(tri)

part2:
    sol = solve([[1, 1], [1, -1]], [g.w + g.h, g.w - g.h])
    if sol != null:
        w = round(sol[0])
        print(triangle_solve(w))
`;

const DAY6_SAMPLE_INPUT = "#..\n.#.\n..#\n";

const BROKEN_AOCLANG_CODE = `common:
    xs = input().nums()

part1:
    x = 1 +
    print(unknown_symbol)
`;

function parseArgs(argv) {
  const opts = {
    pluginDir: path.join(os.homedir(), ".gemini", "config", "plugins", "aoclang"),
    uiDistPath: path.join(PLUGIN_SRC_ROOT, "ui", "dist", "index.html"),
    skipUiDist: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--plugin-dir" && argv[i + 1]) {
      opts.pluginDir = path.resolve(argv[++i]);
    } else if (arg === "--ui-dist" && argv[i + 1]) {
      opts.uiDistPath = path.resolve(argv[++i]);
    } else if (arg === "--skip-ui-dist") {
      opts.skipUiDist = true;
    } else if (arg === "--help" || arg === "-h") {
      console.log(
        "Usage: node e2e.mjs [--plugin-dir <dir>] [--ui-dist <path>] [--skip-ui-dist]"
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown CLI argument: ${arg}`);
    }
  }
  return opts;
}

const results = [];

async function check(name, fn) {
  const t0 = performance.now();
  try {
    const detail = await fn();
    const ms = (performance.now() - t0).toFixed(1);
    results.push({ name, ok: true, ms, detail });
    console.log(`  [PASS] ${name}${detail ? ` — ${detail}` : ""} (${ms}ms)`);
  } catch (err) {
    const ms = (performance.now() - t0).toFixed(1);
    const msg = err instanceof Error ? err.message : String(err);
    results.push({ name, ok: false, ms, error: msg });
    console.error(`  [FAIL] ${name} (${ms}ms)\n         ${msg}`);
  }
}

/**
 * Inspects an HTML string for MCP App single-file CSP `default-src 'none'` compliance.
 * Ignores string literals inside inline <script> blocks by checking HTML tags and <style> blocks.
 */
function assertStrictSingleFileHtml(html, label) {
  const bytes = Buffer.byteLength(html, "utf8");
  assert.ok(bytes > 0, `${label}: HTML is empty`);
  assert.ok(
    bytes < MAX_HTML_BYTES,
    `${label}: HTML size ${bytes} bytes exceeds 10 MiB limit`
  );
  assert.match(
    html.trimStart(),
    /^(?:<!doctype\s+html|<html)/i,
    `${label}: HTML does not begin with <!doctype html> or <html>`
  );
  assert.match(html, /<script[\s>]/i, `${label}: missing inline <script> tag`);
  assert.match(html, /<style[\s>]/i, `${label}: missing inline <style> tag`);

  // Strip script bodies so JS code strings (e.g. regexes/URLs in bundled SDKs) don't false-positive,
  // while keeping the opening <script ...> attributes intact!
  const htmlWithoutScriptBodies = html.replace(
    /(<script\b[^>]*>)[\s\S]*?(<\/script>)/gi,
    "$1$2"
  );

  // 1. Disallow ANY external <script src=...> (http(s), protocol-relative, or relative path)
  const scriptSrcMatches = [
    ...htmlWithoutScriptBodies.matchAll(
      /<script\b[^>]*\bsrc\s*=\s*(?:"([^"]+)"|'([^']+)'|([^\s>]+))[^>]*>/gi
    ),
  ].map((m) => m[1] ?? m[2] ?? m[3]);
  assert.equal(
    scriptSrcMatches.length,
    0,
    `${label}: found external <script src>: ${scriptSrcMatches.join(", ")}`
  );

  // 2. Disallow external <link href=...> (http(s), protocol-relative, or stylesheet href)
  const linkHrefMatches = [
    ...htmlWithoutScriptBodies.matchAll(
      /<link\b[^>]*\bhref\s*=\s*(?:"([^"]+)"|'([^']+)'|([^\s>]+))[^>]*>/gi
    ),
  ]
    .map((m) => (m[1] ?? m[2] ?? m[3]).trim())
    .filter((href) => !href.startsWith("data:"));
  assert.equal(
    linkHrefMatches.length,
    0,
    `${label}: found external <link href>: ${linkHrefMatches.join(", ")}`
  );

  // 3. Disallow remote <img src="http..."> / protocol-relative
  const remoteImgMatches = [
    ...htmlWithoutScriptBodies.matchAll(
      /<img\b[^>]*\bsrc\s*=\s*(?:"\s*(?:https?:|\/\/)[^"]*"|'\s*(?:https?:|\/\/)[^']*'|(?:https?:|\/\/)[^\s>]+)/gi
    ),
  ];
  assert.equal(
    remoteImgMatches.length,
    0,
    `${label}: found remote <img> reference: ${remoteImgMatches.map((m) => m[0]).join(", ")}`
  );

  // 4. Disallow <base> tags (blocked under default-src 'none')
  assert.equal(
    /<base\b/i.test(htmlWithoutScriptBodies),
    false,
    `${label}: found <base> tag (blocked by strict CSP)`
  );

  // 4. Check <style> blocks for external @import or url(http...)
  const styleBlocks = [
    ...htmlWithoutScriptBodies.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style>/gi),
  ];
  for (const [, css] of styleBlocks) {
    const cssImport = css.match(/@import\s+(?:url\(\s*)?["']?\s*(?:https?:|\/\/)/i);
    assert.equal(
      cssImport,
      null,
      `${label}: found external CSS @import: ${cssImport?.[0]}`
    );
    const cssRemoteUrl = css.match(/url\(\s*["']?\s*(?:https?:|\/\/)[^)]+\)/i);
    assert.equal(
      cssRemoteUrl,
      null,
      `${label}: found external CSS url(): ${cssRemoteUrl?.[0]}`
    );
  }

  return `${(bytes / 1024).toFixed(1)} KiB, zero external refs`;
}

function assertValidDiagnostic(item, label) {
  assert.equal(typeof item, "object", `${label}: diagnostic must be object`);
  assert.ok(item !== null, `${label}: diagnostic must not be null`);
  assert.equal(typeof item.line, "number", `${label}: diagnostic.line must be number`);
  assert.ok(item.line >= 1, `${label}: diagnostic.line must be >= 1, got ${item.line}`);
  assert.ok(
    item.col === null || typeof item.col === "number",
    `${label}: diagnostic.col must be number | null`
  );
  assert.ok("end_line" in item, `${label}: diagnostic missing normalized key end_line`);
  assert.ok("end_col" in item, `${label}: diagnostic missing normalized key end_col`);
  assert.equal(typeof item.message, "string", `${label}: diagnostic.message must be string`);
  assert.ok(item.message.length > 0, `${label}: diagnostic.message must be non-empty`);
  assert.ok(
    item.severity === "error" || item.severity === "warning",
    `${label}: diagnostic.severity must be "error" | "warning", got ${item.severity}`
  );
  assert.ok("code" in item, `${label}: diagnostic missing normalized key code`);
  assert.ok("suggestion" in item, `${label}: diagnostic missing normalized key suggestion`);
}

function assertValidPayload(payload, label) {
  assert.equal(typeof payload, "object", `${label}: structuredContent must be object`);
  assert.ok(payload !== null, `${label}: structuredContent must not be null`);

  const requiredKeys = [
    "title",
    "code",
    "input",
    "filePath",
    "ok",
    "diagnostics",
    "lints",
    "generatedRust",
    "setupMs",
    "setupOutput",
    "part1",
    "part2",
    "runtimeError",
    "runtimeErrorLine",
    "ran",
  ];
  for (const key of requiredKeys) {
    assert.ok(
      key in payload,
      `${label}: structuredContent missing required key "${key}" (keys: ${Object.keys(payload).join(", ")})`
    );
  }

  assert.equal(typeof payload.title, "string", `${label}: title must be string`);
  assert.equal(typeof payload.code, "string", `${label}: code must be string`);
  assert.equal(typeof payload.input, "string", `${label}: input must be string`);
  assert.ok(
    payload.filePath === null || typeof payload.filePath === "string",
    `${label}: filePath must be string | null`
  );
  assert.equal(typeof payload.ok, "boolean", `${label}: ok must be boolean`);
  assert.ok(Array.isArray(payload.diagnostics), `${label}: diagnostics must be array`);
  assert.ok(Array.isArray(payload.lints), `${label}: lints must be array`);
  assert.equal(typeof payload.generatedRust, "string", `${label}: generatedRust must be string`);
  assert.equal(typeof payload.setupMs, "number", `${label}: setupMs must be number`);
  assert.ok(
    payload.setupOutput === null || typeof payload.setupOutput === "string",
    `${label}: setupOutput must be string | null`
  );
  assert.ok(
    payload.runtimeError === null || typeof payload.runtimeError === "string",
    `${label}: runtimeError must be string | null`
  );
  assert.ok(
    payload.runtimeErrorLine === null || typeof payload.runtimeErrorLine === "number",
    `${label}: runtimeErrorLine must be number | null`
  );
  assert.equal(typeof payload.ran, "boolean", `${label}: ran must be boolean`);

  for (const d of payload.diagnostics) {
    assertValidDiagnostic(d, `${label}.diagnostics`);
  }
  for (const w of payload.lints) {
    assertValidDiagnostic(w, `${label}.lints`);
  }

  for (const partKey of ["part1", "part2"]) {
    const part = payload[partKey];
    if (part !== null) {
      assert.equal(typeof part, "object", `${label}.${partKey} must be object | null`);
      assert.equal(typeof part.output, "string", `${label}.${partKey}.output must be string`);
      assert.equal(typeof part.ms, "number", `${label}.${partKey}.ms must be number`);
      assert.equal(
        typeof part.interrupted,
        "boolean",
        `${label}.${partKey}.interrupted must be boolean`
      );
    }
  }
}

/**
 * Minimal newline-delimited JSON-RPC 2.0 client for MCP stdio servers.
 */
class StdioMcpClient {
  constructor(command, args, env) {
    this.nextId = 1;
    this.pending = new Map();
    this.stderrChunks = [];
    this.stdoutBuffer = "";
    this.exited = false;
    this.exitCode = null;
    this.exitSignal = null;

    this.proc = spawn(command, args, {
      env,
      stdio: ["pipe", "pipe", "pipe"],
    });

    this.proc.stderr.on("data", (chunk) => {
      this.stderrChunks.push(chunk.toString("utf8"));
    });

    this.proc.stdout.on("data", (chunk) => {
      this.stdoutBuffer += chunk.toString("utf8");
      while (true) {
        const nl = this.stdoutBuffer.indexOf("\n");
        if (nl === -1) break;
        const line = this.stdoutBuffer.slice(0, nl).replace(/\r$/, "");
        this.stdoutBuffer = this.stdoutBuffer.slice(nl + 1);
        if (!line.trim()) continue;
        let msg;
        try {
          msg = JSON.parse(line);
        } catch (err) {
          this.failAll(
            new Error(
              `Non-JSON line written to stdout: ${JSON.stringify(line)}\nstderr:\n${this.stderr}`
            )
          );
          return;
        }
        if (msg.id !== undefined && this.pending.has(msg.id)) {
          const { resolve, reject, timer } = this.pending.get(msg.id);
          this.pending.delete(msg.id);
          clearTimeout(timer);
          if (msg.error) {
            reject(
              new Error(
                `JSON-RPC error ${msg.error.code}: ${msg.error.message}` +
                  (msg.error.data ? ` (${JSON.stringify(msg.error.data)})` : "")
              )
            );
          } else {
            resolve(msg.result);
          }
        }
      }
    });

    this.proc.on("error", (err) => {
      this.failAll(new Error(`Failed to spawn server: ${err.message}\nstderr:\n${this.stderr}`));
    });

    this.proc.on("exit", (code, signal) => {
      this.exited = true;
      this.exitCode = code;
      this.exitSignal = signal;
      this.failAll(
        new Error(
          `MCP server exited unexpectedly (code=${code}, signal=${signal})\nstderr:\n${this.stderr}`
        )
      );
    });
  }

  get stderr() {
    return this.stderrChunks.join("");
  }

  failAll(err) {
    for (const { reject, timer } of this.pending.values()) {
      clearTimeout(timer);
      reject(err);
    }
    this.pending.clear();
  }

  request(method, params, timeoutMs = 15000) {
    if (this.exited) {
      return Promise.reject(
        new Error(`Server already exited (code=${this.exitCode})\nstderr:\n${this.stderr}`)
      );
    }
    const id = this.nextId++;
    const payload = { jsonrpc: "2.0", id, method };
    if (params !== undefined) payload.params = params;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(
          new Error(
            `Timed out waiting ${timeoutMs}ms for ${method} (id=${id})\nstderr:\n${this.stderr}`
          )
        );
      }, timeoutMs);
      this.pending.set(id, { resolve, reject, timer });
      this.proc.stdin.write(JSON.stringify(payload) + "\n");
    });
  }

  notify(method, params) {
    const payload = { jsonrpc: "2.0", method };
    if (params !== undefined) payload.params = params;
    this.proc.stdin.write(JSON.stringify(payload) + "\n");
  }

  async close() {
    if (this.exited) return { code: this.exitCode, signal: this.exitSignal };
    return new Promise((resolve) => {
      const killTimer = setTimeout(() => {
        if (!this.exited) this.proc.kill("SIGTERM");
      }, 2000);
      this.proc.once("exit", (code, signal) => {
        clearTimeout(killTimer);
        resolve({ code, signal });
      });
      this.proc.stdin.end();
    });
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  console.log("=== aoclang Antigravity Plugin E2E Verification ===");
  console.log(`Plugin dir: ${opts.pluginDir}`);

  // ---------------------------------------------------------------------------
  // 1. UI single-file build & strict CSP check
  // ---------------------------------------------------------------------------
  console.log("\n[1] UI bundle & strict CSP compliance");
  let uiDistHtml = null;
  if (!opts.skipUiDist) {
    await check("ui/dist/index.html exists, < 10 MiB, strict CSP", () => {
      assert.ok(fs.existsSync(opts.uiDistPath), `Missing ${opts.uiDistPath}`);
      uiDistHtml = fs.readFileSync(opts.uiDistPath, "utf8");
      return assertStrictSingleFileHtml(uiDistHtml, "ui/dist/index.html");
    });
  }

  // ---------------------------------------------------------------------------
  // 2. Installed plugin bundle structure & manifests
  // ---------------------------------------------------------------------------
  console.log("\n[2] Installed plugin bundle layout");

  let pluginManifest = null;
  await check("plugin.json valid with only allowed Antigravity fields", () => {
    const p = path.join(opts.pluginDir, "plugin.json");
    assert.ok(fs.existsSync(p), `Missing ${p}`);
    pluginManifest = JSON.parse(fs.readFileSync(p, "utf8"));
    const unknownKeys = Object.keys(pluginManifest).filter(
      (k) => !ALLOWED_PLUGIN_JSON_KEYS.has(k)
    );
    assert.deepEqual(
      unknownKeys,
      [],
      `Disallowed top-level plugin.json keys: ${unknownKeys.join(", ")}`
    );
    assert.equal(pluginManifest.name, "aoclang", "plugin.json name must be 'aoclang'");
    assert.ok(
      typeof pluginManifest.displayName === "string" && pluginManifest.displayName.length > 0,
      "plugin.json displayName must be non-empty string"
    );
    assert.ok(
      typeof pluginManifest.description === "string" && pluginManifest.description.length > 0,
      "plugin.json description must be non-empty string"
    );
    assert.ok(
      typeof pluginManifest.version === "string" && /^\d+\.\d+\.\d+/.test(pluginManifest.version),
      `plugin.json version must be semver, got ${pluginManifest.version}`
    );
    assert.ok(
      Array.isArray(pluginManifest.suggestedPrompts) &&
        pluginManifest.suggestedPrompts.length === 3 &&
        pluginManifest.suggestedPrompts.every((s) => typeof s === "string" && s.trim().length > 0),
      "plugin.json suggestedPrompts must contain exactly 3 non-empty strings"
    );
    assert.ok(
      typeof pluginManifest.logo === "string" &&
        !pluginManifest.logo.startsWith("/") &&
        !/^https?:/i.test(pluginManifest.logo),
      `plugin.json logo must be a relative path, got ${pluginManifest.logo}`
    );
    const logoExt = path.extname(pluginManifest.logo).toLowerCase();
    assert.ok(
      ALLOWED_LOGO_EXTS.has(logoExt),
      `plugin.json logo has unsupported extension: ${logoExt}`
    );
    return `name=${pluginManifest.name}, displayName="${pluginManifest.displayName}", version=${pluginManifest.version}, logo=${pluginManifest.logo}`;
  });

  await check("assets/logo.* exists and matches plugin.json", () => {
    assert.ok(pluginManifest, "plugin.json failed to load");
    const logoAbs = path.join(opts.pluginDir, pluginManifest.logo);
    assert.ok(fs.existsSync(logoAbs), `Referenced logo does not exist: ${logoAbs}`);
    const stat = fs.statSync(logoAbs);
    assert.ok(stat.size > 0, `Logo file is empty: ${logoAbs}`);
    const assetsDir = path.join(opts.pluginDir, "assets");
    const logos = fs
      .readdirSync(assetsDir)
      .filter((f) => /^logo\.(svg|png|jpe?g|webp)$/i.test(f));
    assert.ok(logos.length > 0, `No logo.* file found in ${assetsDir}`);
    return `${pluginManifest.logo} (${stat.size} bytes)`;
  });

  await check("mcp_config.json defines aoclang server using ${PLUGIN_ROOT}", () => {
    const p = path.join(opts.pluginDir, "mcp_config.json");
    assert.ok(fs.existsSync(p), `Missing ${p}`);
    const cfg = JSON.parse(fs.readFileSync(p, "utf8"));
    assert.ok(cfg.mcpServers && typeof cfg.mcpServers === "object", "Missing mcpServers");
    const srv = cfg.mcpServers.aoclang;
    assert.ok(srv && typeof srv === "object", "Missing mcpServers.aoclang");
    assert.equal(typeof srv.command, "string", "mcpServers.aoclang.command must be string");
    const cmdAndArgs = [srv.command, ...(Array.isArray(srv.args) ? srv.args : [])].join(" ");
    assert.ok(
      cmdAndArgs.includes("${PLUGIN_ROOT}") && cmdAndArgs.includes("run-server.sh"),
      `mcp_config.json should invoke \${PLUGIN_ROOT}/bin/run-server.sh, got: ${cmdAndArgs}`
    );
    return `${srv.command} ${(srv.args || []).join(" ")}`.trim();
  });

  const runServerPath = path.join(opts.pluginDir, "bin", "run-server.sh");
  await check("bin/run-server.sh exists and is executable", () => {
    assert.ok(fs.existsSync(runServerPath), `Missing ${runServerPath}`);
    const stat = fs.statSync(runServerPath);
    assert.ok(
      (stat.mode & 0o111) !== 0,
      `bin/run-server.sh is not executable (mode=${(stat.mode & 0o777).toString(8)})`
    );
    return `mode 0${(stat.mode & 0o777).toString(8)}`;
  });

  await check("bin/server.mjs and bin/wasm/ artifacts exist", () => {
    const serverPath = path.join(opts.pluginDir, "bin", "server.mjs");
    const wasmJs = path.join(opts.pluginDir, "bin", "wasm", "aoclang_wasm.js");
    const wasmBin = path.join(opts.pluginDir, "bin", "wasm", "aoclang_wasm_bg.wasm");
    for (const f of [serverPath, wasmJs, wasmBin]) {
      assert.ok(fs.existsSync(f), `Missing ${f}`);
      assert.ok(fs.statSync(f).size > 0, `Empty file ${f}`);
    }
    return `server.mjs + aoclang_wasm_bg.wasm (${(fs.statSync(wasmBin).size / 1024).toFixed(0)} KiB)`;
  });

  await check("ui/viewer.html exists, passes strict CSP, matches ui/dist/index.html", () => {
    const viewerPath = path.join(opts.pluginDir, "ui", "viewer.html");
    assert.ok(fs.existsSync(viewerPath), `Missing ${viewerPath}`);
    const viewerHtml = fs.readFileSync(viewerPath, "utf8");
    const info = assertStrictSingleFileHtml(viewerHtml, "installed ui/viewer.html");
    if (uiDistHtml !== null) {
      assert.equal(
        viewerHtml,
        uiDistHtml,
        "installed ui/viewer.html differs from ui/dist/index.html — re-run install.mjs"
      );
    }
    return info;
  });

  await check("skills/aoclang-viewer/SKILL.md exists with valid frontmatter", () => {
    const skillPath = path.join(opts.pluginDir, "skills", "aoclang-viewer", "SKILL.md");
    assert.ok(fs.existsSync(skillPath), `Missing ${skillPath}`);
    const text = fs.readFileSync(skillPath, "utf8");
    assert.match(text, /^---\r?\n[\s\S]*?\r?\n---/, "SKILL.md missing YAML frontmatter");
    assert.match(text, /^name:\s*.+/m, "SKILL.md frontmatter missing name");
    assert.match(text, /^description:\s*.+/m, "SKILL.md frontmatter missing description");
    assert.match(text, /render_aoclang/, "SKILL.md should instruct agents to use render_aoclang");
    return `${text.length} chars`;
  });

  // ---------------------------------------------------------------------------
  // 3. End-to-end stdio MCP protocol test under minimal stripped PATH
  // ---------------------------------------------------------------------------
  console.log("\n[3] Live stdio MCP protocol E2E (stripped PATH=/usr/bin:/bin)");

  const minimalEnv = {
    PATH: "/usr/bin:/bin",
    HOME: os.homedir(),
  };

  const client = new StdioMcpClient(runServerPath, [], minimalEnv);

  try {
    await check("JSON-RPC initialize declares tools & resources capabilities", async () => {
      const res = await client.request("initialize", {
        protocolVersion: "2025-03-26",
        capabilities: {},
        clientInfo: { name: "aoclang-e2e-verifier", version: "0.1.0" },
      });
      assert.ok(res.protocolVersion, "initialize missing protocolVersion");
      assert.ok(res.serverInfo?.name, "initialize missing serverInfo.name");
      assert.ok(res.capabilities?.tools, "server did not declare tools capability");
      assert.ok(res.capabilities?.resources, "server did not declare resources capability");
      client.notify("notifications/initialized");
      return `server=${res.serverInfo.name}@${res.serverInfo.version ?? "?"}, protocol=${res.protocolVersion}`;
    });

    await check("resources/list exposes ui://aoclang/viewer.html with MCP App MIME", async () => {
      const res = await client.request("resources/list", {});
      assert.ok(Array.isArray(res.resources), "resources/list did not return resources array");
      const viewer = res.resources.find((r) => r.uri === "ui://aoclang/viewer.html");
      assert.ok(
        viewer,
        `ui://aoclang/viewer.html not in resources/list (got: ${res.resources.map((r) => r.uri).join(", ")})`
      );
      assert.equal(
        viewer.mimeType,
        "text/html;profile=mcp-app",
        `Expected mimeType "text/html;profile=mcp-app", got ${viewer.mimeType}`
      );
      return `${viewer.uri} (${viewer.mimeType})`;
    });

    await check("resources/read ui://aoclang/viewer.html returns CSP-clean HTML", async () => {
      const res = await client.request("resources/read", {
        uri: "ui://aoclang/viewer.html",
      });
      assert.ok(Array.isArray(res.contents) && res.contents.length > 0, "empty contents");
      const entry = res.contents[0];
      assert.equal(entry.uri, "ui://aoclang/viewer.html");
      assert.equal(
        entry.mimeType,
        "text/html;profile=mcp-app",
        `Expected mimeType "text/html;profile=mcp-app", got ${entry.mimeType}`
      );
      assert.equal(typeof entry.text, "string", "resource text must be string");
      return assertStrictSingleFileHtml(entry.text, "resources/read ui://aoclang/viewer.html");
    });

    await check("tools/list exposes render_aoclang (inline), open_aoclang_studio (pane), run_aoclang, check_aoclang", async () => {
      const res = await client.request("tools/list", {});
      assert.ok(Array.isArray(res.tools), "tools/list missing tools array");
      const byName = new Map(res.tools.map((t) => [t.name, t]));

      // render_aoclang (inline chat widget — MUST NOT declare aux_pane entrypoint!)
      const render = byName.get("render_aoclang");
      assert.ok(render, "Missing tool render_aoclang");
      assert.equal(
        render._meta?.ui?.resourceUri,
        "ui://aoclang/viewer.html",
        `render_aoclang _meta.ui.resourceUri mismatch: ${JSON.stringify(render._meta)}`
      );
      assert.equal(
        render._meta?.["com.google.antigravity/ui"]?.entrypoints,
        undefined,
        `render_aoclang must NOT declare entrypoints so it renders inline in chat: ${JSON.stringify(render._meta)}`
      );
      const renderRequired = render.inputSchema?.required ?? [];
      assert.deepEqual(
        renderRequired,
        [],
        `render_aoclang must have all args optional, got required=${JSON.stringify(renderRequired)}`
      );

      // open_aoclang_studio (side pane & global sidebar entrypoints)
      const studio = byName.get("open_aoclang_studio");
      assert.ok(studio, "Missing tool open_aoclang_studio");
      assert.equal(
        studio._meta?.ui?.resourceUri,
        "ui://aoclang/viewer.html",
        `open_aoclang_studio _meta.ui.resourceUri mismatch: ${JSON.stringify(studio._meta)}`
      );
      const entrypoints = studio._meta?.["com.google.antigravity/ui"]?.entrypoints;
      assert.ok(
        Array.isArray(entrypoints),
        `open_aoclang_studio missing _meta["com.google.antigravity/ui"].entrypoints: ${JSON.stringify(studio._meta)}`
      );
      const types = new Set(entrypoints.map((e) => e.type));
      assert.ok(types.has("aux_pane"), "entrypoints missing aux_pane");
      assert.ok(types.has("global"), "entrypoints missing global");
      for (const ep of entrypoints) {
        assert.ok(
          typeof ep.title === "string" && ep.title.trim().length > 0,
          `entrypoint ${ep.type} missing title`
        );
      }
      const studioRequired = studio.inputSchema?.required ?? [];
      assert.deepEqual(
        studioRequired,
        [],
        `open_aoclang_studio must have all args optional for {} entrypoint launch, got required=${JSON.stringify(studioRequired)}`
      );

      // run_aoclang
      const run = byName.get("run_aoclang");
      assert.ok(run, "Missing tool run_aoclang");
      assert.equal(
        run._meta?.ui?.resourceUri,
        undefined,
        "run_aoclang must NOT declare resourceUri"
      );
      const runVis = run._meta?.ui?.visibility;
      assert.ok(
        Array.isArray(runVis) &&
          runVis.length === 2 &&
          runVis.includes("app") &&
          runVis.includes("model"),
        `run_aoclang _meta.ui.visibility must be ["app", "model"], got ${JSON.stringify(runVis)}`
      );

      // check_aoclang
      const chk = byName.get("check_aoclang");
      assert.ok(chk, "Missing tool check_aoclang");
      assert.equal(
        chk._meta?.ui?.resourceUri,
        undefined,
        "check_aoclang must NOT declare resourceUri"
      );
      assert.deepEqual(
        chk._meta?.ui?.visibility,
        ["app"],
        `check_aoclang _meta.ui.visibility must be ["app"], got ${JSON.stringify(chk._meta?.ui?.visibility)}`
      );

      return `${res.tools.length} tools verified (${[...byName.keys()].join(", ")})`;
    });

    await check("tools/call open_aoclang_studio({}) entrypoint launch returns showcase + output", async () => {
      const res = await client.request("tools/call", {
        name: "open_aoclang_studio",
        arguments: {},
      });
      assert.ok(!res.isError, `render_aoclang({}) returned isError=true: ${JSON.stringify(res)}`);
      assert.ok(Array.isArray(res.content) && res.content.length > 0, "missing content array");
      const sizeBytes = Buffer.byteLength(JSON.stringify(res), "utf8");
      assert.ok(
        sizeBytes < MAX_TRAJECTORY_RESULT_BYTES,
        `CallToolResult exceeds 1 MiB trajectory cap (${sizeBytes} bytes)`
      );
      const p = res.structuredContent;
      assertValidPayload(p, "render_aoclang({})");
      assert.equal(p.ok, true, `default showcase failed: ${JSON.stringify(p.diagnostics)}`);
      assert.equal(p.ran, true, "default showcase should execute (ran === true)");
      assert.equal(p.runtimeError, null, `unexpected runtimeError: ${p.runtimeError}`);
      assert.ok(p.code.trim().length > 0, "default showcase code is empty");
      assert.ok(p.generatedRust.trim().length > 0, "default showcase generatedRust is empty");
      const hasOutput =
        (p.part1 && p.part1.output.trim().length > 0) ||
        (p.part2 && p.part2.output.trim().length > 0);
      assert.ok(hasOutput, "default showcase produced no part1/part2 output");
      return `title="${p.title}", part1=${JSON.stringify(p.part1?.output?.trim())}, part2=${JSON.stringify(p.part2?.output?.trim())}`;
    });

    await check("tools/call render_aoclang renders minimal inline code-only block (even partial snippet)", async () => {
      const snippet = `adj = input().lines()\n    |?>> parse("{int}-{rest}")\n    |>> product([it[0]], it[1].nums())\n    |> flatten\n    |> graph`;
      const res = await client.request("tools/call", {
        name: "render_aoclang",
        arguments: {
          title: "Graph pipeline",
          code: snippet,
        },
      });
      assert.ok(!res.isError, `render_aoclang(snippet) returned isError=true`);
      const p = res.structuredContent;
      assertValidPayload(p, "render_aoclang(snippet)");
      assert.equal(p.mode, "code", `render_aoclang must set mode="code", got ${p.mode}`);
      assert.equal(p.ok, true);
      assert.equal(p.ran, false, "render_aoclang must NOT execute WASM (ran === false)");
      assert.equal(p.code, snippet);
      assert.equal(p.diagnostics.length, 0);
      return `mode=${p.mode}, ran=${p.ran}, lines=${p.code.split("\n").length}`;
    });

    await check("tools/call open_aoclang_studio (AoC Day 6 carpet-unrolling + triangle-solve, 3x3 -> 6)", async () => {
      const res = await client.request("tools/call", {
        name: "open_aoclang_studio",
        arguments: {
          title: "AoC Day 6: Carpet Unrolling + Triangle Solve",
          code: DAY6_CARPET_CODE,
          input: DAY6_SAMPLE_INPUT,
          run: true,
        },
      });
      assert.ok(!res.isError, `open_aoclang_studio(day6) returned isError=true`);
      const p = res.structuredContent;
      assertValidPayload(p, "open_aoclang_studio(day6)");
      assert.equal(p.mode, "studio", `open_aoclang_studio must set mode="studio", got ${p.mode}`);
      assert.equal(p.ok, true, `day6 check/run failed: ${JSON.stringify(p.diagnostics)}`);
      assert.equal(p.ran, true, "day6 ran should be true");
      assert.equal(p.runtimeError, null, `day6 runtimeError: ${p.runtimeError}`);
      assert.ok(p.part1, "day6 part1 is null");
      assert.ok(
        p.part1.output.includes("6"),
        `day6 part1.output expected to contain "6", got ${JSON.stringify(p.part1.output)}`
      );
      assert.ok(p.part2, "day6 part2 is null");
      assert.ok(
        p.part2.output.includes("6"),
        `day6 part2.output expected to contain "6", got ${JSON.stringify(p.part2.output)}`
      );
      assert.ok(
        p.generatedRust.length > 0 && p.generatedRust.includes("fn aoc_part1"),
        "day6 generatedRust is empty or missing fn aoc_part1"
      );
      return `mode=${p.mode}, part1=${JSON.stringify(p.part1.output.trim())}, part2=${JSON.stringify(p.part2.output.trim())}, rust=${p.generatedRust.length} chars`;
    });

    await check("tools/call run_aoclang with part=1 runs only part1", async () => {
      const res = await client.request("tools/call", {
        name: "run_aoclang",
        arguments: {
          title: "Day 6 Part 1 Only",
          code: DAY6_CARPET_CODE,
          input: DAY6_SAMPLE_INPUT,
          part: 1,
        },
      });
      assert.ok(!res.isError, "run_aoclang returned isError=true");
      const p = res.structuredContent;
      assertValidPayload(p, "run_aoclang(part=1)");
      assert.equal(p.ok, true);
      assert.equal(p.ran, true);
      assert.ok(p.part1?.output.includes("6"), `part1 output mismatch: ${p.part1?.output}`);
      assert.equal(p.part2, null, "part=1 should leave part2 === null");
      return `part1=${JSON.stringify(p.part1.output.trim())}, part2=null`;
    });

    await check("tools/call open_aoclang_studio with file_path loads sibling .txt input", async () => {
      const tmpDir = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "aoclang-e2e-"));
      try {
        const aocPath = path.join(tmpDir, "day06.aoc");
        const txtPath = path.join(tmpDir, "day06.txt");
        fs.writeFileSync(aocPath, DAY6_CARPET_CODE, "utf8");
        fs.writeFileSync(txtPath, DAY6_SAMPLE_INPUT, "utf8");

        const res = await client.request("tools/call", {
          name: "open_aoclang_studio",
          arguments: { file_path: aocPath },
        });
        assert.ok(!res.isError, "open_aoclang_studio(file_path) returned isError=true");
        const p = res.structuredContent;
        assertValidPayload(p, "open_aoclang_studio(file_path)");
        assert.equal(p.mode, "studio");
        assert.equal(p.ok, true);
        assert.equal(p.ran, true);
        assert.equal(p.filePath, aocPath);
        assert.ok(p.part1?.output.includes("6"), `file_path part1 output mismatch: ${p.part1?.output}`);
        return `loaded ${path.basename(aocPath)} + ${path.basename(txtPath)} -> part1=${JSON.stringify(p.part1.output.trim())}`;
      } finally {
        fs.rmSync(tmpDir, { recursive: true, force: true });
      }
    });

    await check("tools/call check_aoclang on broken code returns ok=false + line-numbered diagnostics", async () => {
      const res = await client.request("tools/call", {
        name: "check_aoclang",
        arguments: { code: BROKEN_AOCLANG_CODE },
      });
      assert.ok(!res.isError, "check_aoclang should return structured diagnostics (not protocol isError)");
      const p = res.structuredContent;
      assertValidPayload(p, "check_aoclang(broken)");
      assert.equal(p.ok, false, "broken code must produce ok === false");
      assert.equal(p.ran, false, "check_aoclang must produce ran === false");
      assert.ok(
        p.diagnostics.length > 0,
        "broken code must produce non-empty diagnostics array"
      );
      const first = p.diagnostics[0];
      assert.equal(first.severity, "error");
      assert.ok(Number.isInteger(first.line) && first.line >= 1, `bad line: ${first.line}`);
      return `${p.diagnostics.length} diagnostic(s), first at line ${first.line}: ${first.message}`;
    });

    await check("tools/call check_aoclang on valid code returns ok=true + generatedRust (ran=false)", async () => {
      const res = await client.request("tools/call", {
        name: "check_aoclang",
        arguments: { code: DAY6_CARPET_CODE },
      });
      assert.ok(!res.isError);
      const p = res.structuredContent;
      assertValidPayload(p, "check_aoclang(valid)");
      assert.equal(p.ok, true);
      assert.equal(p.ran, false);
      assert.equal(p.diagnostics.length, 0);
      assert.ok(p.generatedRust.includes("fn aoc_part1"), "missing generatedRust");
      return `ok=true, ran=false, rust=${p.generatedRust.length} chars`;
    });

    await check("#71 file_path restricts to .aoc/.rs, enforces 2 MiB limit, prevents sibling leak, handles EACCES", async () => {
      const tmpDir = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "aoclang-p71-"));
      const secretEnv = path.join(tmpDir, "secret.env");
      const siblingInput = path.join(tmpDir, "input.txt");
      const bigAoc = path.join(tmpDir, "big.aoc");
      const smallAoc = path.join(tmpDir, "small.aoc");
      const smallTxt = path.join(tmpDir, "small.txt");
      const unreadableAoc = path.join(tmpDir, "unreadable.aoc");

      try {
        fs.writeFileSync(secretEnv, "API_KEY=super_secret_value\n", "utf8");
        fs.writeFileSync(siblingInput, "SECRET_SIBLING_INPUT", "utf8");
        fs.writeFileSync(bigAoc, "a".repeat(2 * 1024 * 1024 + 64), "utf8");
        fs.writeFileSync(smallAoc, "part1:\n    print(input())\n", "utf8");
        fs.writeFileSync(smallTxt, "b".repeat(2 * 1024 * 1024 + 64), "utf8");
        fs.writeFileSync(unreadableAoc, "part1:\n    print(1)\n", "utf8");
        fs.chmodSync(unreadableAoc, 0o000);

        const r1 = await client.request("tools/call", {
          name: "render_aoclang",
          arguments: { file_path: secretEnv },
        });
        assert.ok(!r1.isError);
        assert.equal(r1.structuredContent.ok, false);
        assert.ok(!r1.structuredContent.code.includes("super_secret_value"));
        assert.equal(r1.structuredContent.diagnostics[0]?.code, "io");

        const r2 = await client.request("tools/call", {
          name: "open_aoclang_studio",
          arguments: { file_path: secretEnv },
        });
        assert.ok(!r2.isError);
        assert.equal(r2.structuredContent.ok, false);
        assert.equal(r2.structuredContent.code, "");
        assert.equal(r2.structuredContent.diagnostics[0]?.code, "io");

        const r3 = await client.request("tools/call", {
          name: "open_aoclang_studio",
          arguments: {
            code: "part1:\n    print(input())\n",
            file_path: path.join(tmpDir, "does_not_exist.aoc"),
          },
        });
        assert.ok(!r3.isError);
        assert.equal(r3.structuredContent.input, "");
        assert.ok(!String(r3.structuredContent.part1?.output ?? "").includes("SECRET_SIBLING_INPUT"));

        const r4 = await client.request("tools/call", {
          name: "open_aoclang_studio",
          arguments: { file_path: bigAoc },
        });
        assert.ok(!r4.isError);
        assert.equal(r4.structuredContent.ok, false);
        assert.equal(r4.structuredContent.diagnostics[0]?.code, "io");

        fs.rmSync(siblingInput, { force: true });
        const r5 = await client.request("tools/call", {
          name: "open_aoclang_studio",
          arguments: { file_path: smallAoc },
        });
        assert.ok(!r5.isError);
        assert.equal(r5.structuredContent.input, "");

        if (typeof process.getuid === "function" && process.getuid() !== 0) {
          const r6 = await client.request("tools/call", {
            name: "open_aoclang_studio",
            arguments: { file_path: unreadableAoc },
          });
          assert.ok(!r6.isError);
          assert.equal(r6.structuredContent.ok, false);
          assert.equal(r6.structuredContent.diagnostics[0]?.code, "io");
        }
        return "all 6 file_path safety checks passed";
      } finally {
        try {
          fs.chmodSync(unreadableAoc, 0o644);
        } catch {}
        fs.rmSync(tmpDir, { recursive: true, force: true });
      }
    });

    await check("#72 worker_threads WASM isolation recovers cleanly after 60 consecutive WASM traps", async () => {
      const wasmTmp = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "aoclang-p72-"));
      try {
        // Tiny WebAssembly module with mutable shadow stack pointer ($sp = 55) that leaks on `unreachable`.
        // Without worker respawn across ESM singleton cache, 55+ traps permanently exhaust $sp <= 0.
        const wasmBytes = new Uint8Array([
          0x00, 0x61, 0x73, 0x6d,
          0x01, 0x00, 0x00, 0x00,
          0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7f,
          0x03, 0x03, 0x02, 0x00, 0x00,
          0x06, 0x06, 0x01, 0x7f, 0x01, 0x41, 55, 0x0b,
          0x07, 0x0d, 0x02,
            0x04, 0x74, 0x72, 0x61, 0x70, 0x00, 0x00,
            0x02, 0x73, 0x70, 0x00, 0x01,
          0x0a, 0x11, 0x02,
            0x0a, 0x00, 0x23, 0x00, 0x41, 0x01, 0x6b, 0x24, 0x00, 0x00, 0x0b,
            0x04, 0x00, 0x23, 0x00, 0x0b,
        ]);
        fs.writeFileSync(path.join(wasmTmp, "aoclang_wasm_bg.wasm"), wasmBytes);
        fs.writeFileSync(
          path.join(wasmTmp, "aoclang_wasm.js"),
          `let wasm;
export function initSync({ module }) {
  if (wasm !== undefined) return wasm;
  const compiled = module instanceof WebAssembly.Module ? module : new WebAssembly.Module(module);
  wasm = new WebAssembly.Instance(compiled).exports;
  return wasm;
}
export function lint_program() {
  return JSON.stringify({ ok: true, diagnostics: [], warnings: [] });
}
export function check_program(_name, code) {
  if (wasm.sp() <= 0) throw new WebAssembly.RuntimeError("memory access out of bounds");
  if (code.includes("__TRAP__")) wasm.trap();
  return JSON.stringify({ ok: true, diagnostics: [], warnings: [], generated_rust: "fn main() {}" });
}
export function run_program(_name, code) {
  if (wasm.sp() <= 0) throw new WebAssembly.RuntimeError("memory access out of bounds");
  if (code.includes("__TRAP__")) wasm.trap();
  return JSON.stringify({
    ok: true, diagnostics: [], warnings: [], generated_rust: "fn main() {}",
    setup_ms: 0, setup_output: null,
    part1: { output: "42\\n", ms: 1, interrupted: false },
    part2: null, runtime_error: null, runtime_error_line: null
  });
}
export function run_program_part(name, code) {
  return run_program(name, code);
}
`,
          "utf8"
        );

        const trapClient = new StdioMcpClient(runServerPath, [], {
          PATH: "/usr/bin:/bin",
          HOME: os.homedir(),
          AOCLANG_WASM_DIR: wasmTmp,
        });
        try {
          await trapClient.request("initialize", {
            protocolVersion: "2025-03-26",
            capabilities: {},
            clientInfo: { name: "trap-test", version: "0.1.0" },
          });
          trapClient.notify("notifications/initialized", {});

          for (let i = 0; i < 60; i += 1) {
            const res = await trapClient.request("tools/call", {
              name: "run_aoclang",
              arguments: { code: "__TRAP__" },
            });
            assert.ok(!res.isError, `trap iteration ${i + 1} returned protocol isError`);
            const p = res.structuredContent;
            assert.equal(p.ok, false, `trap iteration ${i + 1} unexpectedly succeeded`);
            assert.equal(p.diagnostics[0]?.code, "wasm", `trap iteration ${i + 1} expected wasm diagnostic`);
          }

          const recovery = await trapClient.request("tools/call", {
            name: "run_aoclang",
            arguments: { code: "part1:\n    print(42)\n" },
          });
          assert.ok(!recovery.isError, "recovery run_aoclang returned protocol isError");
          const rp = recovery.structuredContent;
          assertValidPayload(rp, "recovery run_aoclang");
          assert.equal(rp.ok, true, `recovery failed: ${JSON.stringify(rp.diagnostics)}`);
          assert.equal(rp.ran, true);
          assert.equal(rp.part1?.output?.trim(), "42");
          return "recovered cleanly after 60 WebAssembly unreachable traps -> part1=42";
        } finally {
          await trapClient.close();
        }
      } finally {
        fs.rmSync(wasmTmp, { recursive: true, force: true });
      }
    });
  } finally {
    const exitInfo = await client.close();
    console.log(
      `  [INFO] Server shutdown: code=${exitInfo.code}, signal=${exitInfo.signal}`
    );
    if (client.stderr.trim()) {
      console.log(`  [INFO] Server stderr:\n${client.stderr.trim()}`);
    }
  }

  // Summary
  const passed = results.filter((r) => r.ok).length;
  const failed = results.filter((r) => !r.ok).length;
  console.log(`\n=== Summary: ${passed} passed, ${failed} failed ===`);
  if (failed > 0) {
    process.exitCode = 1;
  }
}

main().catch((err) => {
  console.error("Fatal error in e2e.mjs:", err);
  process.exit(1);
});
