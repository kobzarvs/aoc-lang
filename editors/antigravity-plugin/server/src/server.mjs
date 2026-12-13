#!/usr/bin/env node
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Worker } from "node:worker_threads";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { z } from "zod";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const APP_URI = "ui://aoclang/viewer.html";
const APP_MIME_TYPE = "text/html;profile=mcp-app";
const DEFAULT_MAX_STEPS = 5_000_000;
const MAX_OUTPUT_CHARS = 250_000;
const MAX_FILE_BYTES = 2 * 1024 * 1024;
const ALLOWED_SOURCE_EXTS = new Set([".aoc", ".rs"]);
const DEFAULT_WASM_TIMEOUT_MS = (() => {
  const parsed = Number(process.env.AOCLANG_WASM_TIMEOUT_MS);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : 30_000;
})();

const DEFAULT_SHOWCASE = {
  title: "A* Terrain & BFS Pathfinding",
  code: `const:
    SWAMP_COST = 4

common:
    g = Grid(input())
    start = g.only("S")
    goal = g.only("E")

    fn neighbors_weighted(p):
        return [
            (q, SWAMP_COST if g[q] == "~" else 1)
            for q in g.neighbors(p)
            if g[q] != "#"
        ]

part1:
    // Unweighted BFS across the grid (ignores swamp '~' penalty)
    g.path(start, goal, passable=(_, b) => b != "#")
        |?> len(it) - 1
        ?? -1
        |> print("BFS steps:", it)

part2:
    // Weighted A* with admissible Manhattan heuristic
    res = astar(start, goal, neighbors_weighted, p => manhattan(p, goal))
    if res != null:
        cost, route = res
        print("A* cost:", cost)
        print("A* steps:", len(route) - 1)
`,
  input: `S..#.....
.##~.###.
...~.~...
.###~~~#.
.....#..E`,
};

let wasmDirCache = null;
let wasmWorker = null;
let nextWorkerReqId = 1;
let workerQueue = Promise.resolve();

function resolveExistingPath(candidates) {
  for (const candidate of candidates) {
    if (!candidate) continue;
    const resolved = path.resolve(candidate);
    if (fs.existsSync(resolved)) {
      return resolved;
    }
  }
  return null;
}

function resolveWasmDir() {
  if (wasmDirCache) return wasmDirCache;

  const wasmDirCandidates = [
    process.env.AOCLANG_WASM_DIR,
    path.join(__dirname, "wasm"),
    path.join(__dirname, "..", "wasm"),
    path.resolve(__dirname, "../../../../docs/public/wasm"),
  ];

  for (const dir of wasmDirCandidates) {
    if (!dir) continue;
    const resolved = path.resolve(dir);
    if (
      fs.existsSync(path.join(resolved, "aoclang_wasm.js")) &&
      fs.existsSync(path.join(resolved, "aoclang_wasm_bg.wasm"))
    ) {
      wasmDirCache = resolved;
      return wasmDirCache;
    }
  }

  throw new Error(
    `Could not locate aoclang_wasm.js and aoclang_wasm_bg.wasm. Checked: ${wasmDirCandidates
      .filter(Boolean)
      .join(", ")}`
  );
}

function terminateWasmWorker() {
  const worker = wasmWorker;
  wasmWorker = null;
  if (worker) {
    worker.terminate().catch(() => {});
  }
}

function runInWasmWorker(req) {
  const task = workerQueue.then(
    () =>
      new Promise((resolve, reject) => {
        let wasmDir;
        try {
          wasmDir = resolveWasmDir();
        } catch (err) {
          reject(err);
          return;
        }

        if (!wasmWorker) {
          wasmWorker = new Worker(new URL("./wasm-worker.mjs", import.meta.url), {
            workerData: { wasmDir },
          });
        }
        const worker = wasmWorker;
        const reqId = nextWorkerReqId++;
        let settled = false;

        const cleanup = () => {
          clearTimeout(timer);
          worker.off("message", onMessage);
          worker.off("error", onError);
          worker.off("exit", onExit);
          worker.unref();
        };

        const failAndRespawn = (err) => {
          if (settled) return;
          settled = true;
          cleanup();
          if (wasmWorker === worker) {
            terminateWasmWorker();
          }
          reject(err);
        };

        const onMessage = (msg) => {
          if (!msg || msg.id !== reqId || settled) return;
          if (msg.ok) {
            settled = true;
            cleanup();
            resolve({ lintRaw: msg.lintRaw, resRaw: msg.resRaw });
          } else {
            failAndRespawn(new Error(msg.errorMessage || msg.errorName || "WASM worker error"));
          }
        };

        const onError = (err) => {
          failAndRespawn(err instanceof Error ? err : new Error(String(err)));
        };

        const onExit = (code) => {
          failAndRespawn(new Error(`WASM worker exited unexpectedly (code ${code})`));
        };

        const timer = setTimeout(() => {
          failAndRespawn(new Error(`WASM execution timed out after ${DEFAULT_WASM_TIMEOUT_MS}ms`));
        }, DEFAULT_WASM_TIMEOUT_MS);

        worker.ref();
        worker.on("message", onMessage);
        worker.on("error", onError);
        worker.on("exit", onExit);
        worker.postMessage({ id: reqId, ...req });
      })
  );
  workerQueue = task.catch(() => {});
  return task;
}

function readViewerHtml() {
  const candidates = [
    process.env.AOCLANG_APP_HTML,
    path.join(__dirname, "..", "ui", "viewer.html"),
    path.join(__dirname, "..", "..", "ui", "dist", "index.html"),
  ];

  const htmlPath = resolveExistingPath(candidates);
  if (htmlPath) {
    return fs.readFileSync(htmlPath, "utf8");
  }

  console.error(
    `[aoclang-mcp] Warning: viewer HTML not found. Checked: ${candidates
      .filter(Boolean)
      .join(", ")}`
  );
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <title>aoclang Studio</title>
  <style>
    body {
      margin: 0;
      padding: 20px;
      font-family: var(--font-sans, system-ui, -apple-system, sans-serif);
      font-size: 16px;
      background: var(--color-background-primary, #111418);
      color: var(--color-text-primary, #e6edf3);
    }
    .card {
      border: 1px solid var(--color-border-primary, #30363d);
      border-radius: 10px;
      padding: 16px;
      background: var(--color-background-secondary, #161b22);
    }
    code { font-size: max(0.75rem, 0.875em); }
  </style>
</head>
<body>
  <div class="card">
    <strong>aoclang Studio UI bundle missing</strong>
    <p>Build <code>editors/antigravity-plugin/ui</code> and re-run <code>install.mjs</code>.</p>
  </div>
</body>
</html>`;
}

function sanitizeBlockName(raw) {
  if (!raw || typeof raw !== "string") return "solution";
  const cleaned = raw
    .replace(/\.[^.]+$/, "")
    .replace(/[^A-Za-z0-9_]+/g, "_")
    .replace(/^_+|_+$/g, "");
  if (!cleaned) return "solution";
  const prefixed = /^[A-Za-z_]/.test(cleaned) ? cleaned : `s_${cleaned}`;
  return prefixed.slice(0, 64);
}

function normalizeDiagnostic(item, defaultSeverity = "error") {
  if (!item || typeof item !== "object") {
    return {
      line: 0,
      col: null,
      end_line: null,
      end_col: null,
      message: String(item ?? ""),
      severity: defaultSeverity,
      code: null,
      suggestion: null,
    };
  }
  const severity =
    item.severity ?? (item.stage === "warning" ? "warning" : defaultSeverity);
  return {
    line: typeof item.line === "number" ? item.line : 0,
    col: typeof item.col === "number" ? item.col : null,
    end_line: typeof item.end_line === "number" ? item.end_line : null,
    end_col: typeof item.end_col === "number" ? item.end_col : null,
    message: String(item.message ?? ""),
    severity,
    code: item.code ?? item.stage ?? null,
    suggestion: item.suggestion ?? null,
  };
}

function dedupeDiagnostics(items) {
  const seen = new Set();
  const out = [];
  for (const item of items) {
    const key = `${item.severity}:${item.line}:${item.col ?? ""}:${item.code ?? ""}:${item.message}`;
    if (!seen.has(key)) {
      seen.add(key);
      out.push(item);
    }
  }
  return out;
}

function truncateText(text, maxChars = MAX_OUTPUT_CHARS) {
  if (typeof text !== "string" || text.length <= maxChars) return text;
  return `${text.slice(0, maxChars)}\n... [truncated ${text.length - maxChars} chars]`;
}

function normalizePart(part) {
  if (!part || typeof part !== "object") return null;
  return {
    output: truncateText(String(part.output ?? "")),
    ms: typeof part.ms === "number" ? part.ms : 0,
    interrupted: Boolean(part.interrupted),
  };
}

function parseJsonSafe(raw, fallback) {
  try {
    return JSON.parse(raw);
  } catch {
    return fallback;
  }
}

async function evaluateAoclang({
  code,
  input = "",
  title = "aoclang Studio",
  filePath = null,
  shouldRun = false,
  part = 0,
  maxSteps = DEFAULT_MAX_STEPS,
}) {
  try {
    const blockName = sanitizeBlockName(
      filePath ? path.basename(filePath) : title
    );
    const partFilter = part === 1 || part === 2 ? part : 0;

    const { lintRaw, resRaw } = await runInWasmWorker({
      blockName,
      code,
      input,
      shouldRun,
      partFilter,
      maxSteps,
    });

    const lintJson = parseJsonSafe(lintRaw, {
      ok: false,
      diagnostics: [],
      warnings: [],
    });

    if (shouldRun) {
      const res = parseJsonSafe(resRaw, {
        ok: false,
        diagnostics: [
          { line: 0, stage: "internal", message: "Failed to parse WASM run result" },
        ],
        warnings: [],
        generated_rust: "",
        setup_ms: 0,
        setup_output: null,
        part1: null,
        part2: null,
        runtime_error: null,
        runtime_error_line: null,
      });

      const diagnostics = dedupeDiagnostics(
        (res.diagnostics ?? []).map((d) => normalizeDiagnostic(d, "error"))
      );
      const lints = dedupeDiagnostics([
        ...(res.warnings ?? []).map((w) => normalizeDiagnostic(w, "warning")),
        ...(lintJson.warnings ?? []).map((w) => normalizeDiagnostic(w, "warning")),
      ]);

      return {
        mode: "studio",
        title,
        code,
        input,
        filePath,
        ok: Boolean(res.ok),
        diagnostics,
        lints,
        generatedRust: String(res.generated_rust ?? ""),
        setupMs: typeof res.setup_ms === "number" ? res.setup_ms : 0,
        setupOutput:
          res.setup_output != null ? truncateText(String(res.setup_output)) : null,
        part1: normalizePart(res.part1),
        part2: normalizePart(res.part2),
        runtimeError:
          res.runtime_error != null ? String(res.runtime_error) : null,
        runtimeErrorLine:
          typeof res.runtime_error_line === "number"
            ? res.runtime_error_line
            : null,
        ran: true,
      };
    }

    const res = parseJsonSafe(resRaw, {
      ok: false,
      diagnostics: [
        { line: 0, stage: "internal", message: "Failed to parse WASM check result" },
      ],
      warnings: [],
      generated_rust: "",
    });

    const diagnostics = dedupeDiagnostics(
      (res.diagnostics ?? []).map((d) => normalizeDiagnostic(d, "error"))
    );
    const lints = dedupeDiagnostics([
      ...(res.warnings ?? []).map((w) => normalizeDiagnostic(w, "warning")),
      ...(lintJson.warnings ?? []).map((w) => normalizeDiagnostic(w, "warning")),
    ]);

    return {
      mode: "studio",
      title,
      code,
      input,
      filePath,
      ok: Boolean(res.ok),
      diagnostics,
      lints,
      generatedRust: String(res.generated_rust ?? ""),
      setupMs: 0,
      setupOutput: null,
      part1: null,
      part2: null,
      runtimeError: null,
      runtimeErrorLine: null,
      ran: false,
    };
  } catch (err) {
    terminateWasmWorker();
    const message = err instanceof Error ? err.message : String(err);
    return {
      mode: "studio",
      title,
      code,
      input,
      filePath,
      ok: false,
      diagnostics: [
        {
          line: 0,
          col: null,
          end_line: null,
          end_col: null,
          message: `WASM execution failed: ${message}`,
          severity: "error",
          code: "wasm",
          suggestion: null,
        },
      ],
      lints: [],
      generatedRust: "",
      setupMs: 0,
      setupOutput: null,
      part1: null,
      part2: null,
      runtimeError: shouldRun ? message : null,
      runtimeErrorLine: null,
      ran: Boolean(shouldRun),
    };
  }
}

function formatSummaryText(payload) {
  const lines = [];
  const status = payload.ok
    ? payload.ran
      ? "OK (ran)"
      : "OK (checked)"
    : payload.runtimeError
      ? "Runtime Error"
      : "Compile Error";
  lines.push(`${payload.title} — ${status}`);
  if (payload.filePath) {
    lines.push(`File: ${payload.filePath}`);
  }
  if (payload.ran) {
    if (payload.setupOutput) {
      lines.push(`Setup (${payload.setupMs.toFixed(2)} ms): ${payload.setupOutput.trim()}`);
    }
    if (payload.part1) {
      const out1 = payload.part1.output.trim();
      const suffix = payload.part1.interrupted ? " [interrupted]" : "";
      lines.push(`Part 1 (${payload.part1.ms.toFixed(2)} ms)${suffix}: ${out1 || "(no output)"}`);
    }
    if (payload.part2) {
      const out2 = payload.part2.output.trim();
      const suffix = payload.part2.interrupted ? " [interrupted]" : "";
      lines.push(`Part 2 (${payload.part2.ms.toFixed(2)} ms)${suffix}: ${out2 || "(no output)"}`);
    }
    if (payload.runtimeError) {
      const loc =
        payload.runtimeErrorLine != null
          ? ` (line ${payload.runtimeErrorLine})`
          : "";
      lines.push(`Runtime error${loc}: ${payload.runtimeError}`);
    }
  }
  if (payload.diagnostics.length > 0) {
    lines.push(`Diagnostics (${payload.diagnostics.length}):`);
    for (const d of payload.diagnostics.slice(0, 10)) {
      const loc = d.line > 0 ? `L${d.line}${d.col != null ? `:${d.col}` : ""}` : "global";
      const code = d.code ? ` [${d.code}]` : "";
      lines.push(`  - ${loc}${code}: ${d.message}`);
    }
  }
  if (payload.lints.length > 0) {
    lines.push(`Warnings (${payload.lints.length}):`);
    for (const w of payload.lints.slice(0, 10)) {
      const loc = w.line > 0 ? `L${w.line}${w.col != null ? `:${w.col}` : ""}` : "global";
      lines.push(`  - ${loc}: ${w.message}`);
    }
  }
  if (payload.generatedRust) {
    const rustLines = payload.generatedRust.split("\n").length;
    lines.push(`Generated Rust: ${rustLines} lines`);
  }
  return truncateText(lines.join("\n"), 8000);
}

function resolveUserFilePath(rawFilePath) {
  const trimmed = rawFilePath.trim();
  if (trimmed.startsWith("file://")) {
    try {
      return fileURLToPath(trimmed);
    } catch {
      // Fall back to path.resolve below
    }
  }
  if (trimmed === "~") {
    return os.homedir();
  }
  if (trimmed.startsWith("~/") || trimmed.startsWith("~\\")) {
    return path.join(os.homedir(), trimmed.slice(2));
  }
  return path.resolve(trimmed);
}

function makeIoDiagnostic(message) {
  return {
    line: 0,
    col: null,
    end_line: null,
    end_col: null,
    message,
    severity: "error",
    code: "io",
    suggestion: null,
  };
}

function readUserSourceFile(resolved) {
  const ext = path.extname(resolved).toLowerCase();
  if (!ALLOWED_SOURCE_EXTS.has(ext)) {
    return {
      ok: false,
      error: `Only .aoc and .rs files can be read via file_path: ${resolved}`,
    };
  }
  try {
    const stat = fs.statSync(resolved);
    if (!stat.isFile()) {
      return { ok: false, error: `File not found: ${resolved}` };
    }
    if (stat.size > MAX_FILE_BYTES) {
      return {
        ok: false,
        error: `File exceeds ${MAX_FILE_BYTES} byte limit: ${resolved} (${stat.size} bytes)`,
      };
    }
    return { ok: true, content: fs.readFileSync(resolved, "utf8") };
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    return { ok: false, error: msg };
  }
}

function isVerifiedExistingSourceFile(resolved) {
  const ext = path.extname(resolved).toLowerCase();
  if (!ALLOWED_SOURCE_EXTS.has(ext)) return false;
  try {
    const stat = fs.statSync(resolved);
    return stat.isFile() && stat.size <= MAX_FILE_BYTES;
  } catch {
    return false;
  }
}

function tryReadSiblingInput(filePath) {
  const dir = path.dirname(filePath);
  const ext = path.extname(filePath);
  const stem = path.basename(filePath, ext);
  const candidates = [
    path.join(dir, `${stem}.txt`),
    path.join(dir, "input.txt"),
  ];
  for (const candidate of candidates) {
    if (candidate !== filePath) {
      try {
        const stat = fs.statSync(candidate);
        if (stat.isFile() && stat.size <= MAX_FILE_BYTES) {
          return fs.readFileSync(candidate, "utf8");
        }
      } catch {
        // Ignore missing or unreadable sibling file
      }
    }
  }
  return null;
}

const server = new McpServer(
  {
    name: "aoclang",
    version: "0.1.0",
  },
  {
    capabilities: {
      tools: {},
      resources: {},
    },
  }
);

server.registerResource(
  "aoclang-studio",
  APP_URI,
  {
    title: "aoclang Studio",
    description:
      "Interactive aoclang viewer, editor, diagnostics, and Rust codegen Studio UI.",
    mimeType: APP_MIME_TYPE,
    _meta: {
      ui: {
        prefersBorder: true,
      },
    },
  },
  async (uri) => ({
    contents: [
      {
        uri: uri.href,
        mimeType: APP_MIME_TYPE,
        text: readViewerHtml(),
        _meta: {
          ui: {
            prefersBorder: true,
          },
        },
      },
    ],
  })
);

const codeBlockInputSchema = {
  code: z
    .string()
    .optional()
    .describe(
      "aoclang source code or partial snippet to syntax-highlight inline in chat."
    ),
  title: z
    .string()
    .optional()
    .describe("Optional short label shown next to `aoclang` in the code block header."),
  file_path: z
    .string()
    .optional()
    .describe("Optional path to a local .aoc or .rs file to display with syntax highlighting."),
};

const studioInputSchema = {
  code: z
    .string()
    .optional()
    .describe(
      "aoclang source code (raw sections or aoc! { ... } Rust wrapper). Omit to load from file_path or launch the default showcase."
    ),
  title: z
    .string()
    .optional()
    .describe("Display title shown in the aoclang Studio header."),
  input: z
    .string()
    .optional()
    .describe(
      "Puzzle input string passed to input(). If omitted with file_path, tries sibling <stem>.txt or input.txt."
    ),
  run: z
    .boolean()
    .optional()
    .describe(
      "Whether to execute the program. Defaults to true when input is available or launching the default showcase."
    ),
  file_path: z
    .string()
    .optional()
    .describe("Path to a local .aoc or .rs file to load into Studio."),
};

async function handleRenderCodeOnly(args = {}) {
  let { code, title, file_path: rawFilePath } = args;
  let filePath = null;

  if (rawFilePath && rawFilePath.trim()) {
    const resolved = resolveUserFilePath(rawFilePath);
    filePath = resolved;
    if (code === undefined) {
      const readRes = readUserSourceFile(resolved);
      if (!readRes.ok) {
        const payload = {
          mode: "code",
          title: title || path.basename(resolved),
          code: `// ${readRes.error}`,
          input: "",
          filePath: resolved,
          ok: false,
          diagnostics: [makeIoDiagnostic(readRes.error)],
          lints: [],
          generatedRust: "",
          setupMs: 0,
          setupOutput: null,
          part1: null,
          part2: null,
          runtimeError: null,
          runtimeErrorLine: null,
          ran: false,
        };
        return {
          content: [{ type: "text", text: readRes.error }],
          structuredContent: payload,
        };
      }
      code = readRes.content;
    }
    if (!title) {
      title = path.basename(resolved);
    }
  } else if (code === undefined) {
    code = DEFAULT_SHOWCASE.code;
    if (!title) title = DEFAULT_SHOWCASE.title;
  }

  const lineCount = code ? code.split("\n").length : 0;
  const effectiveTitle = title || "aoclang";
  const payload = {
    mode: "code",
    title: effectiveTitle,
    code,
    input: "",
    filePath,
    ok: true,
    diagnostics: [],
    lints: [],
    generatedRust: "",
    setupMs: 0,
    setupOutput: null,
    part1: null,
    part2: null,
    runtimeError: null,
    runtimeErrorLine: null,
    ran: false,
  };

  return {
    content: [
      {
        type: "text",
        text: `Rendered aoclang block (${effectiveTitle}, ${lineCount} lines)`,
      },
    ],
    structuredContent: payload,
  };
}

async function handleRenderStudio(args = {}) {
  let { code, title, input, run, file_path: rawFilePath } = args;
  let filePath = null;
  let loadedSiblingInput = false;
  let isDefaultExample = false;

  if (rawFilePath && rawFilePath.trim()) {
    const resolved = resolveUserFilePath(rawFilePath);
    filePath = resolved;
    let verifiedSourceFile = false;
    if (code === undefined) {
      const readRes = readUserSourceFile(resolved);
      if (!readRes.ok) {
        const payload = {
          mode: "studio",
          title: title || path.basename(resolved),
          code: "",
          input: input ?? "",
          filePath: resolved,
          ok: false,
          diagnostics: [makeIoDiagnostic(readRes.error)],
          lints: [],
          generatedRust: "",
          setupMs: 0,
          setupOutput: null,
          part1: null,
          part2: null,
          runtimeError: null,
          runtimeErrorLine: null,
          ran: false,
        };
        return {
          content: [{ type: "text", text: formatSummaryText(payload) }],
          structuredContent: payload,
        };
      }
      code = readRes.content;
      verifiedSourceFile = true;
    } else {
      verifiedSourceFile = isVerifiedExistingSourceFile(resolved);
    }
    if (!title) {
      title = path.basename(resolved);
    }
    if (input === undefined && verifiedSourceFile) {
      const sibling = tryReadSiblingInput(resolved);
      if (sibling !== null) {
        input = sibling;
        loadedSiblingInput = true;
      }
    }
  } else if (code === undefined) {
    isDefaultExample = true;
    code = DEFAULT_SHOWCASE.code;
    if (!title) title = DEFAULT_SHOWCASE.title;
    if (input === undefined) input = DEFAULT_SHOWCASE.input;
  }

  const effectiveTitle = title || "aoclang Studio";
  const hasInput =
    input !== undefined || loadedSiblingInput || isDefaultExample;
  const shouldRun = run === true || (run !== false && hasInput);

  const payload = await evaluateAoclang({
    code,
    input: input ?? "",
    title: effectiveTitle,
    filePath,
    shouldRun,
    part: 0,
    maxSteps: DEFAULT_MAX_STEPS,
  });

  return {
    content: [{ type: "text", text: formatSummaryText(payload) }],
    structuredContent: payload,
  };
}

server.registerTool(
  "render_aoclang",
  {
    title: "aoclang Code Block",
    description:
      "Render a clean, minimal syntax-highlighted aoclang code block INLINE inside the chat conversation (syntax highlighting + Copy only, no runner/editor UI). Works for any partial snippet or complete solution.",
    inputSchema: codeBlockInputSchema,
    _meta: {
      ui: {
        resourceUri: APP_URI,
      },
    },
  },
  handleRenderCodeOnly
);

server.registerTool(
  "open_aoclang_studio",
  {
    title: "aoclang Studio",
    description:
      "Open or update the persistent full-height aoclang Studio workspace in the Antigravity side pane (aux_pane) or left sidebar (global) with live editor, WASM execution, diagnostics, and generated Rust. Calling with {} opens a runnable AoC pathfinding showcase.",
    inputSchema: studioInputSchema,
    _meta: {
      ui: {
        resourceUri: APP_URI,
      },
      "com.google.antigravity/ui": {
        entrypoints: [
          { type: "aux_pane", title: "aoclang Studio" },
          { type: "global", title: "aoclang Studio" },
        ],
      },
    },
  },
  handleRenderStudio
);

server.registerTool(
  "run_aoclang",
  {
    title: "Run aoclang",
    description:
      "Compile and execute an aoclang program against puzzle input, returning outputs, timings, diagnostics, warnings, and generated Rust.",
    inputSchema: {
      code: z.string().describe("aoclang source code to compile and execute."),
      input: z
        .string()
        .optional()
        .describe("Puzzle input text (default: empty string)."),
      title: z
        .string()
        .optional()
        .describe("Optional display title for the run."),
      part: z
        .number()
        .int()
        .min(0)
        .max(2)
        .optional()
        .describe("Part to execute: 0 = both (default), 1 = part1, 2 = part2."),
      max_steps: z
        .number()
        .int()
        .min(1)
        .max(100_000_000)
        .optional()
        .describe("Maximum evaluator step limit (default: 5,000,000)."),
    },
    _meta: {
      ui: {
        visibility: ["app", "model"],
      },
    },
  },
  async ({ code, input = "", title = "aoclang Run", part = 0, max_steps = DEFAULT_MAX_STEPS }) => {
    const payload = await evaluateAoclang({
      code,
      input,
      title,
      filePath: null,
      shouldRun: true,
      part,
      maxSteps: max_steps,
    });

    return {
      content: [{ type: "text", text: formatSummaryText(payload) }],
      structuredContent: payload,
    };
  }
);

server.registerTool(
  "check_aoclang",
  {
    title: "Check aoclang",
    description:
      "Live type-check, lint, and compile an aoclang program to Rust without executing it (app-only).",
    inputSchema: {
      code: z.string().describe("aoclang source code to check."),
      title: z.string().optional().describe("Optional display title."),
    },
    _meta: {
      ui: {
        visibility: ["app"],
      },
    },
  },
  async ({ code, title = "aoclang Check" }) => {
    const payload = await evaluateAoclang({
      code,
      input: "",
      title,
      filePath: null,
      shouldRun: false,
    });

    return {
      content: [{ type: "text", text: formatSummaryText(payload) }],
      structuredContent: payload,
    };
  }
);

process.stdin.on("end", terminateWasmWorker);
process.stdin.on("close", terminateWasmWorker);

const transport = new StdioServerTransport();
await server.connect(transport);
