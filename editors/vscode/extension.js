"use strict";

const vscode = require("vscode");
const { spawn } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const LANGUAGE_ID = "aoclang";
const DEBOUNCE_MS = 180;
const REQUEST_TIMEOUT_MS = 5000;
const MACRO_BLOCK_RE = /(?:aoc|program|module|tests)!\s*[\{\(\[]/;

/** @type {Map<string, { timer: NodeJS.Timeout | null, child: import("child_process").ChildProcess | null, gen: number }>} */
const docStates = new Map();
/** @type {vscode.DiagnosticCollection | null} */
let diagnostics = null;
let warnedMissingCli = false;

/** @type {LspClient | null} */
let lspClient = null;
let lspInitGen = 0;
/** @type {Set<string>} */
const syncedLspUris = new Set();

function expandHome(p) {
  if (p === "~") return os.homedir();
  if (p.startsWith("~/") || p.startsWith("~\\")) {
    return path.join(os.homedir(), p.slice(2));
  }
  return p;
}

function findExecutableInDirs(exeName, extraDirs) {
  const pathDirs = (process.env.PATH || "").split(path.delimiter).filter(Boolean);
  const fallbacks = [
    path.join(os.homedir(), ".cargo", "bin"),
    "/opt/homebrew/bin",
    "/usr/local/bin",
  ];
  for (const dir of [...(extraDirs || []), ...pathDirs, ...fallbacks]) {
    const candidate = path.join(dir, exeName);
    try {
      if (fs.statSync(candidate).isFile()) {
        return candidate;
      }
    } catch {
      // ignore missing path
    }
  }
  return null;
}

function resolveCliPath() {
  const cfg = vscode.workspace.getConfiguration("aoclang");
  const configured = (cfg.get("cliPath") || "").trim();
  if (configured) {
    return expandHome(configured);
  }
  const exeName = process.platform === "win32" ? "aoc.exe" : "aoc";
  return findExecutableInDirs(exeName, []) || exeName;
}

function resolveLspPath() {
  const cfg = vscode.workspace.getConfiguration("aoclang");
  const configured = (cfg.get("lspPath") || "").trim();
  if (configured) {
    const expanded = expandHome(configured);
    try {
      if (fs.statSync(expanded).isFile()) {
        return expanded;
      }
    } catch {
      return expanded;
    }
    return expanded;
  }

  const extraDirs = [];
  const cliConfigured = (cfg.get("cliPath") || "").trim();
  if (cliConfigured) {
    extraDirs.push(path.dirname(expandHome(cliConfigured)));
  }

  const exeName = process.platform === "win32" ? "aoclang-lsp.exe" : "aoclang-lsp";
  return findExecutableInDirs(exeName, extraDirs);
}

function isLspEnabled() {
  return vscode.workspace.getConfiguration("aoclang").get("lsp.enabled", true);
}

function isDiagnosticsEnabled() {
  return vscode.workspace.getConfiguration("aoclang").get("diagnostics.enabled", true);
}

function isAocDocument(doc) {
  if (!doc) return false;
  if (doc.languageId === LANGUAGE_ID) return true;
  return typeof doc.fileName === "string" && doc.fileName.toLowerCase().endsWith(".aoc");
}

function isRustDocument(doc) {
  if (!doc) return false;
  if (doc.languageId === "rust") return true;
  return typeof doc.fileName === "string" && doc.fileName.toLowerCase().endsWith(".rs");
}

function shouldSyncToLsp(doc) {
  if (!doc || doc.uri.scheme !== "file") {
    if (doc && isAocDocument(doc)) return true;
    return false;
  }
  if (isAocDocument(doc)) return true;
  if (isRustDocument(doc)) {
    return MACRO_BLOCK_RE.test(doc.getText());
  }
  return false;
}

function charColToUtf16(lineText, col1Based) {
  const target = Math.max(0, (col1Based || 1) - 1);
  let utf16 = 0;
  let chars = 0;
  for (const ch of lineText) {
    if (chars >= target) break;
    utf16 += ch.length;
    chars += 1;
  }
  return utf16;
}

function toLspPosition(pos) {
  return { line: pos.line, character: pos.character };
}

function fromLspRange(range) {
  const s = range.start || { line: 0, character: 0 };
  const e = range.end || s;
  return new vscode.Range(
    Math.max(0, s.line || 0),
    Math.max(0, s.character || 0),
    Math.max(0, e.line || 0),
    Math.max(0, e.character || 0)
  );
}

function fromLspSeverity(sev) {
  switch (sev) {
    case 1:
      return vscode.DiagnosticSeverity.Error;
    case 2:
      return vscode.DiagnosticSeverity.Warning;
    case 3:
      return vscode.DiagnosticSeverity.Information;
    case 4:
      return vscode.DiagnosticSeverity.Hint;
    default:
      return vscode.DiagnosticSeverity.Error;
  }
}

function fromLspCompletionKind(kind) {
  switch (kind) {
    case 2:
      return vscode.CompletionItemKind.Method;
    case 3:
      return vscode.CompletionItemKind.Function;
    case 5:
      return vscode.CompletionItemKind.Field;
    case 6:
      return vscode.CompletionItemKind.Variable;
    case 7:
      return vscode.CompletionItemKind.Interface;
    case 9:
      return vscode.CompletionItemKind.Module;
    case 13:
      return vscode.CompletionItemKind.Enum;
    case 14:
      return vscode.CompletionItemKind.Keyword;
    case 20:
      return vscode.CompletionItemKind.EnumMember;
    case 21:
      return vscode.CompletionItemKind.Constant;
    case 22:
      return vscode.CompletionItemKind.Struct;
    default:
      return vscode.CompletionItemKind.Text;
  }
}

class LspClient {
  /**
   * @param {string} binPath
   * @param {() => void} onFallback
   */
  constructor(binPath, onFallback) {
    this.binPath = binPath;
    this.onFallback = onFallback;
    /** @type {import("child_process").ChildProcess | null} */
    this.proc = null;
    this.buffer = Buffer.alloc(0);
    this.nextId = 1;
    /** @type {Map<number, { resolve: (v: any) => void, reject: (e: any) => void, timer: NodeJS.Timeout }>} */
    this.pending = new Map();
    this.ready = false;
    this.disposed = false;
  }

  async start() {
    let proc;
    try {
      proc = spawn(this.binPath, [], { stdio: ["pipe", "pipe", "pipe"] });
    } catch (err) {
      this.failAndDispose(err);
      return false;
    }
    this.proc = proc;

    if (proc.stdin) {
      proc.stdin.on("error", (err) => {
        if (this.proc === proc) {
          this.failAndDispose(err);
        }
      });
    }

    proc.stdout.on("data", (chunk) => {
      this.onData(chunk);
    });

    proc.on("error", (err) => {
      this.failAndDispose(err);
    });

    proc.on("close", () => {
      const wasDisposed = this.disposed;
      this.rejectAll(new Error("aoclang-lsp exited"));
      this.proc = null;
      this.ready = false;
      if (!wasDisposed) {
        this.disposed = true;
        this.onFallback();
      }
    });

    const folder = vscode.workspace.workspaceFolders && vscode.workspace.workspaceFolders[0];
    const rootUri = folder ? folder.uri.toString() : null;

    try {
      await this.sendRequest("initialize", {
        processId: process.pid,
        rootUri,
        capabilities: {
          textDocument: {
            hover: { contentFormat: ["markdown", "plaintext"] },
            completion: { completionItem: { documentationFormat: ["markdown", "plaintext"] } },
          },
        },
      });
      this.sendNotification("initialized", {});
      this.ready = true;
      return true;
    } catch (err) {
      this.failAndDispose(err);
      return false;
    }
  }

  failAndDispose(err) {
    if (this.disposed) return;
    this.disposed = true;
    this.ready = false;
    this.rejectAll(err || new Error("LSP failed"));
    if (this.proc) {
      try {
        this.proc.kill();
      } catch {
        // ignore
      }
      this.proc = null;
    }
    this.onFallback();
  }

  rejectAll(err) {
    for (const entry of this.pending.values()) {
      clearTimeout(entry.timer);
      entry.reject(err);
    }
    this.pending.clear();
  }

  writeFrame(payloadObj) {
    if (!this.proc || !this.proc.stdin || this.proc.stdin.destroyed) {
      return false;
    }
    const json = JSON.stringify(payloadObj);
    const body = Buffer.from(json, "utf8");
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, "ascii");
    try {
      this.proc.stdin.write(Buffer.concat([header, body]));
      return true;
    } catch {
      return false;
    }
  }

  sendNotification(method, params) {
    this.writeFrame({ jsonrpc: "2.0", method, params });
  }

  sendRequest(method, params) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`LSP request timeout: ${method}`));
      }, REQUEST_TIMEOUT_MS);
      this.pending.set(id, { resolve, reject, timer });
      if (!this.writeFrame({ jsonrpc: "2.0", id, method, params })) {
        clearTimeout(timer);
        this.pending.delete(id);
        reject(new Error("LSP stdin unavailable"));
      }
    });
  }

  onData(chunk) {
    this.buffer = Buffer.concat([this.buffer, chunk]);
    while (true) {
      let sepIdx = this.buffer.indexOf("\r\n\r\n");
      let sepLen = 4;
      if (sepIdx === -1) {
        sepIdx = this.buffer.indexOf("\n\n");
        sepLen = 2;
      }
      if (sepIdx === -1) return;

      const headerStr = this.buffer.slice(0, sepIdx).toString("ascii");
      let contentLength = -1;
      for (const line of headerStr.split(/\r?\n/)) {
        const colon = line.indexOf(":");
        if (colon !== -1 && line.slice(0, colon).trim().toLowerCase() === "content-length") {
          contentLength = parseInt(line.slice(colon + 1).trim(), 10);
        }
      }
      if (!Number.isFinite(contentLength) || contentLength < 0) {
        this.buffer = this.buffer.slice(sepIdx + sepLen);
        continue;
      }

      const bodyStart = sepIdx + sepLen;
      if (this.buffer.length < bodyStart + contentLength) {
        return;
      }

      const bodyBuf = this.buffer.slice(bodyStart, bodyStart + contentLength);
      this.buffer = this.buffer.slice(bodyStart + contentLength);

      let msg;
      try {
        msg = JSON.parse(bodyBuf.toString("utf8"));
      } catch {
        continue;
      }
      this.handleMessage(msg);
    }
  }

  handleMessage(msg) {
    if (msg && Object.prototype.hasOwnProperty.call(msg, "id") && msg.id !== null) {
      const pending = this.pending.get(msg.id);
      if (pending) {
        this.pending.delete(msg.id);
        clearTimeout(pending.timer);
        if (msg.error) {
          pending.reject(new Error(msg.error.message || "LSP error"));
        } else {
          pending.resolve(msg.result);
        }
      }
      return;
    }

    if (msg && msg.method === "textDocument/publishDiagnostics" && msg.params && diagnostics) {
      const uriStr = msg.params.uri;
      if (!uriStr) return;
      const uri = vscode.Uri.parse(uriStr);
      if (!isDiagnosticsEnabled()) {
        diagnostics.delete(uri);
        return;
      }
      const items = Array.isArray(msg.params.diagnostics) ? msg.params.diagnostics : [];
      const mapped = items.map((d) => {
        const diag = new vscode.Diagnostic(
          fromLspRange(d.range || {}),
          String(d.message || "Ошибка компиляции aoclang"),
          fromLspSeverity(d.severity)
        );
        diag.source = d.source || "aoclang";
        return diag;
      });
      diagnostics.set(uri, mapped);
    }
  }

  async stop() {
    if (this.disposed) return;
    this.disposed = true;
    const wasReady = this.ready;
    this.ready = false;
    if (wasReady && this.proc) {
      try {
        await Promise.race([
          this.sendRequest("shutdown", null),
          new Promise((r) => setTimeout(r, 400)),
        ]);
        this.sendNotification("exit", null);
      } catch {
        // ignore shutdown failure
      }
    }
    this.rejectAll(new Error("LSP stopped"));
    if (this.proc) {
      try {
        this.proc.kill();
      } catch {
        // ignore
      }
      this.proc = null;
    }
  }
}

async function initLspOrFallback() {
  const myGen = ++lspInitGen;
  const prev = lspClient;
  lspClient = null;
  syncedLspUris.clear();
  if (prev) {
    await prev.stop();
  }
  if (myGen !== lspInitGen) return;

  if (!isLspEnabled()) {
    runFallbackForOpenDocs();
    return;
  }

  const lspPath = resolveLspPath();
  if (!lspPath) {
    runFallbackForOpenDocs();
    return;
  }

  const client = new LspClient(lspPath, () => {
    if (lspClient === client) {
      lspClient = null;
      syncedLspUris.clear();
      runFallbackForOpenDocs();
    }
  });
  lspClient = client;

  const ok = await client.start();
  if (myGen !== lspInitGen) {
    if (lspClient === client) {
      lspClient = null;
    }
    await client.stop();
    return;
  }
  if (ok && lspClient === client) {
    for (const doc of vscode.workspace.textDocuments) {
      syncDoc(doc, 0);
    }
  } else if (lspClient === client) {
    lspClient = null;
  }
}

function runFallbackForOpenDocs() {
  for (const doc of vscode.workspace.textDocuments) {
    if (isAocDocument(doc)) {
      scheduleFallbackCheck(doc, 0);
    }
  }
}

function getState(uriKey) {
  let state = docStates.get(uriKey);
  if (!state) {
    state = { timer: null, child: null, gen: 0 };
    docStates.set(uriKey, state);
  }
  return state;
}

function cancelPending(uriKey) {
  const state = docStates.get(uriKey);
  if (!state) return;
  if (state.timer) {
    clearTimeout(state.timer);
    state.timer = null;
  }
  if (state.child) {
    try {
      state.child.kill();
    } catch {
      // ignore already exited child
    }
    state.child = null;
  }
}

function syncDoc(doc, delayMs) {
  if (!doc) return;
  const uriKey = doc.uri.toString();

  if (lspClient && lspClient.ready) {
    if (!shouldSyncToLsp(doc)) {
      if (syncedLspUris.has(uriKey)) {
        syncedLspUris.delete(uriKey);
        lspClient.sendNotification("textDocument/didClose", {
          textDocument: { uri: uriKey },
        });
        if (diagnostics) diagnostics.delete(doc.uri);
      }
      return;
    }

    const state = getState(uriKey);
    if (state.timer) {
      clearTimeout(state.timer);
      state.timer = null;
    }

    const sendSync = () => {
      if (!lspClient || !lspClient.ready) {
        if (isAocDocument(doc)) scheduleFallbackCheck(doc, 0);
        return;
      }
      const text = doc.getText();
      if (!syncedLspUris.has(uriKey)) {
        syncedLspUris.add(uriKey);
        lspClient.sendNotification("textDocument/didOpen", {
          textDocument: {
            uri: uriKey,
            languageId: isRustDocument(doc) ? "rust" : LANGUAGE_ID,
            version: doc.version,
            text,
          },
        });
      } else {
        lspClient.sendNotification("textDocument/didChange", {
          textDocument: { uri: uriKey, version: doc.version },
          contentChanges: [{ text }],
        });
      }
    };

    if (delayMs <= 0) {
      sendSync();
    } else {
      state.timer = setTimeout(() => {
        state.timer = null;
        sendSync();
      }, delayMs);
    }
    return;
  }

  if (isAocDocument(doc)) {
    scheduleFallbackCheck(doc, delayMs);
  }
}

function scheduleFallbackCheck(doc, delayMs) {
  if (!diagnostics || !isAocDocument(doc)) return;
  const uriKey = doc.uri.toString();

  if (!isDiagnosticsEnabled()) {
    cancelPending(uriKey);
    diagnostics.delete(doc.uri);
    return;
  }

  const state = getState(uriKey);
  if (state.timer) {
    clearTimeout(state.timer);
    state.timer = null;
  }

  if (delayMs <= 0) {
    runFallbackCheck(doc);
  } else {
    state.timer = setTimeout(() => {
      state.timer = null;
      runFallbackCheck(doc);
    }, delayMs);
  }
}

function runFallbackCheck(doc) {
  if (!diagnostics || !isAocDocument(doc) || !isDiagnosticsEnabled()) return;
  const uriKey = doc.uri.toString();
  const state = getState(uriKey);

  if (state.child) {
    try {
      state.child.kill();
    } catch {
      // ignore
    }
    state.child = null;
  }

  const gen = ++state.gen;
  const cli = resolveCliPath();
  const targetArg = doc.isUntitled ? "untitled.aoc" : doc.fileName;
  const cwd = doc.isUntitled ? undefined : path.dirname(doc.fileName);

  let child;
  try {
    child = spawn(cli, ["check", "--json", "--stdin", targetArg], {
      cwd,
      stdio: ["pipe", "pipe", "pipe"],
    });
  } catch (err) {
    handleSpawnError(err, cli);
    return;
  }

  state.child = child;
  let stdout = "";

  child.stdout.setEncoding("utf8");
  child.stdout.on("data", (chunk) => {
    stdout += chunk;
  });

  child.stdin.on("error", () => {
    // ignore EPIPE if process exited early
  });

  child.on("error", (err) => {
    if (state.gen === gen) {
      state.child = null;
    }
    handleSpawnError(err, cli);
  });

  child.on("close", (code) => {
    if (state.gen !== gen) return;
    state.child = null;
    if (code !== 0 && code !== 1) return;

    const currentDoc = vscode.workspace.textDocuments.find(
      (d) => d.uri.toString() === uriKey
    );
    if (!currentDoc) {
      diagnostics.delete(doc.uri);
      return;
    }

    let items;
    try {
      items = JSON.parse(stdout.trim() || "[]");
    } catch {
      return;
    }
    if (!Array.isArray(items)) return;

    const result = items.map((item) => {
      const maxLine = Math.max(0, currentDoc.lineCount - 1);
      const lineIdx = Math.max(0, Math.min(maxLine, (item.line || 1) - 1));
      const lineText = currentDoc.lineAt(lineIdx).text;
      const startChar = charColToUtf16(lineText, item.col || 1);
      const rawEnd = charColToUtf16(lineText, item.end_col || (item.col || 1) + 1);
      const endChar = Math.max(startChar, Math.min(lineText.length, rawEnd));
      const range = new vscode.Range(lineIdx, startChar, lineIdx, endChar);
      const diag = new vscode.Diagnostic(
        range,
        String(item.message || "Ошибка компиляции aoclang"),
        vscode.DiagnosticSeverity.Error
      );
      diag.source = "aoclang";
      return diag;
    });

    diagnostics.set(currentDoc.uri, result);
  });

  try {
    child.stdin.end(doc.getText(), "utf8");
  } catch {
    // ignore closed stdin
  }
}

function handleSpawnError(err, cli) {
  if (err && err.code === "ENOENT" && !warnedMissingCli) {
    warnedMissingCli = true;
    vscode.window.showWarningMessage(
      `aoclang: не найдены бинарники \`aoclang-lsp\` и «${cli}». Установите их через \`cargo install --path aoclang-lsp\` / \`cargo install --path aoclang-cli\` или укажите путь в настройках.`
    );
  }
}

async function runAocFile(resourceUri, release) {
  let doc = null;
  if (resourceUri instanceof vscode.Uri) {
    doc = await vscode.workspace.openTextDocument(resourceUri);
  } else if (vscode.window.activeTextEditor) {
    doc = vscode.window.activeTextEditor.document;
  }

  if (!doc || !isAocDocument(doc)) {
    vscode.window.showWarningMessage("Откройте .aoc-файл, чтобы запустить его.");
    return;
  }

  if (doc.isUntitled || doc.isDirty) {
    try {
      if (!(await doc.save()) || doc.isDirty || doc.isUntitled) return;
    } catch (error) {
      vscode.window.showErrorMessage(`Не удалось сохранить файл: ${error.message}`);
      return;
    }
  }

  const cli = resolveCliPath();
  const args = ["run"];
  if (release) args.push("--release");
  args.push(doc.fileName);

  const cwd = path.dirname(doc.fileName);
  const execution = new vscode.ProcessExecution(cli, args, { cwd });
  const task = new vscode.Task(
    { type: "aoclang" },
    vscode.TaskScope.Workspace,
    "Run aoclang",
    "aoclang",
    execution
  );
  await vscode.tasks.executeTask(task);
}

function activate(context) {
  diagnostics = vscode.languages.createDiagnosticCollection(LANGUAGE_ID);
  context.subscriptions.push(diagnostics);

  const selector = [{ language: LANGUAGE_ID }, { language: "rust" }];

  context.subscriptions.push(
    vscode.languages.registerHoverProvider(selector, {
      async provideHover(doc, position) {
        if (!lspClient || !lspClient.ready || !shouldSyncToLsp(doc)) return null;
        try {
          const res = await lspClient.sendRequest("textDocument/hover", {
            textDocument: { uri: doc.uri.toString() },
            position: toLspPosition(position),
          });
          if (!res || !res.contents) return null;
          const val =
            typeof res.contents === "string"
              ? res.contents
              : res.contents.value || "";
          if (!val) return null;
          const md = new vscode.MarkdownString(val);
          const range = res.range ? fromLspRange(res.range) : undefined;
          return new vscode.Hover(md, range);
        } catch {
          return null;
        }
      },
    }),

    vscode.languages.registerCompletionItemProvider(
      selector,
      {
        async provideCompletionItems(doc, position) {
          if (!lspClient || !lspClient.ready || !shouldSyncToLsp(doc)) return null;
          try {
            const res = await lspClient.sendRequest("textDocument/completion", {
              textDocument: { uri: doc.uri.toString() },
              position: toLspPosition(position),
            });
            const rawItems = Array.isArray(res)
              ? res
              : res && Array.isArray(res.items)
              ? res.items
              : [];
            return rawItems.map((it) => {
              const ci = new vscode.CompletionItem(
                String(it.label || ""),
                fromLspCompletionKind(it.kind)
              );
              if (it.detail) ci.detail = String(it.detail);
              if (it.documentation) {
                const docText =
                  typeof it.documentation === "string"
                    ? it.documentation
                    : it.documentation.value || "";
                if (docText) {
                  ci.documentation = new vscode.MarkdownString(docText);
                }
              }
              return ci;
            });
          } catch {
            return null;
          }
        },
      },
      ".",
      ":",
      "@"
    ),

    vscode.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, position) {
        if (!lspClient || !lspClient.ready || !shouldSyncToLsp(doc)) return null;
        try {
          const res = await lspClient.sendRequest("textDocument/definition", {
            textDocument: { uri: doc.uri.toString() },
            position: toLspPosition(position),
          });
          if (!res) return null;
          const locs = Array.isArray(res) ? res : [res];
          return locs
            .filter((l) => l && l.uri && l.range)
            .map((l) => new vscode.Location(vscode.Uri.parse(l.uri), fromLspRange(l.range)));
        } catch {
          return null;
        }
      },
    }),

    vscode.workspace.onDidOpenTextDocument((doc) => syncDoc(doc, 0)),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      const uriKey = doc.uri.toString();
      cancelPending(uriKey);
      if (lspClient && lspClient.ready && shouldSyncToLsp(doc)) {
        if (!syncedLspUris.has(uriKey)) {
          syncDoc(doc, 0);
        } else {
          lspClient.sendNotification("textDocument/didSave", {
            textDocument: { uri: uriKey },
            text: doc.getText(),
          });
        }
      } else if (isAocDocument(doc)) {
        scheduleFallbackCheck(doc, 0);
      }
    }),
    vscode.workspace.onDidChangeTextDocument((event) =>
      syncDoc(event.document, DEBOUNCE_MS)
    ),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      const uriKey = doc.uri.toString();
      cancelPending(uriKey);
      docStates.delete(uriKey);
      if (lspClient && lspClient.ready && syncedLspUris.has(uriKey)) {
        syncedLspUris.delete(uriKey);
        lspClient.sendNotification("textDocument/didClose", {
          textDocument: { uri: uriKey },
        });
      }
      diagnostics.delete(doc.uri);
    }),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("aoclang")) {
        warnedMissingCli = false;
        if (
          event.affectsConfiguration("aoclang.lspPath") ||
          event.affectsConfiguration("aoclang.lsp.enabled")
        ) {
          initLspOrFallback();
        } else {
          for (const doc of vscode.workspace.textDocuments) {
            syncDoc(doc, 0);
          }
        }
      }
    }),
    vscode.commands.registerCommand("aoclang.runFile", (uri) =>
      runAocFile(uri, false)
    ),
    vscode.commands.registerCommand("aoclang.runFileRelease", (uri) =>
      runAocFile(uri, true)
    )
  );

  initLspOrFallback();
}

async function deactivate() {
  ++lspInitGen;
  for (const uriKey of docStates.keys()) {
    cancelPending(uriKey);
  }
  docStates.clear();
  syncedLspUris.clear();
  if (lspClient) {
    await lspClient.stop();
    lspClient = null;
  }
  if (diagnostics) {
    diagnostics.dispose();
    diagnostics = null;
  }
}

module.exports = { activate, deactivate };
