"use strict";

const vscode = require("vscode");
const { spawn } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const LANGUAGE_ID = "aoclang";
const DEBOUNCE_MS = 200;

/** @type {Map<string, { timer: NodeJS.Timeout | null, child: import("child_process").ChildProcess | null, gen: number }>} */
const docStates = new Map();
/** @type {vscode.DiagnosticCollection | null} */
let diagnostics = null;
/** @type {vscode.Terminal | null} */
let runTerminal = null;
let warnedMissingCli = false;

function expandHome(p) {
  if (p === "~") return os.homedir();
  if (p.startsWith("~/") || p.startsWith("~\\")) {
    return path.join(os.homedir(), p.slice(2));
  }
  return p;
}

function resolveCliPath() {
  const cfg = vscode.workspace.getConfiguration("aoclang");
  const configured = (cfg.get("cliPath") || "").trim();
  if (configured) {
    return expandHome(configured);
  }

  const exeName = process.platform === "win32" ? "aoc.exe" : "aoc";
  const pathDirs = (process.env.PATH || "").split(path.delimiter).filter(Boolean);
  const fallbacks = [
    path.join(os.homedir(), ".cargo", "bin"),
    "/opt/homebrew/bin",
    "/usr/local/bin",
  ];

  for (const dir of [...pathDirs, ...fallbacks]) {
    const candidate = path.join(dir, exeName);
    try {
      if (fs.statSync(candidate).isFile()) {
        return candidate;
      }
    } catch {
      // ignore missing path
    }
  }
  return exeName;
}

function isDiagnosticsEnabled() {
  return vscode.workspace.getConfiguration("aoclang").get("diagnostics.enabled", true);
}

function isAocDocument(doc) {
  if (!doc) return false;
  if (doc.languageId === LANGUAGE_ID) return true;
  return typeof doc.fileName === "string" && doc.fileName.toLowerCase().endsWith(".aoc");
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

function scheduleCheck(doc, delayMs) {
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
    runCheck(doc);
  } else {
    state.timer = setTimeout(() => {
      state.timer = null;
      runCheck(doc);
    }, delayMs);
  }
}

function runCheck(doc) {
  if (!diagnostics || !isAocDocument(doc)) return;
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
      `aoclang: не найден бинарник «${cli}». Установите его через \`cargo install --path aoclang-cli\` или укажите путь в настройке \`aoclang.cliPath\`.`
    );
  }
}

function shellQuote(arg) {
  if (process.platform === "win32") {
    return `"${String(arg).replace(/"/g, '\\"')}"`;
  }
  return `'${String(arg).replace(/'/g, "'\\''")}'`;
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

  if (doc.isUntitled) {
    const saved = await doc.save();
    if (!saved) return;
  } else if (doc.isDirty) {
    await doc.save();
  }

  const cli = resolveCliPath();
  const args = ["run"];
  if (release) args.push("--release");
  args.push(doc.fileName);

  const cmd = [cli, ...args].map(shellQuote).join(" ");
  if (!runTerminal || runTerminal.exitStatus !== undefined) {
    runTerminal = vscode.window.createTerminal({ name: "aoclang" });
  }
  runTerminal.show(true);
  runTerminal.sendText(cmd, true);
}

function activate(context) {
  diagnostics = vscode.languages.createDiagnosticCollection(LANGUAGE_ID);
  context.subscriptions.push(diagnostics);

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((doc) => scheduleCheck(doc, 0)),
    vscode.workspace.onDidSaveTextDocument((doc) => scheduleCheck(doc, 0)),
    vscode.workspace.onDidChangeTextDocument((event) =>
      scheduleCheck(event.document, DEBOUNCE_MS)
    ),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      const uriKey = doc.uri.toString();
      cancelPending(uriKey);
      docStates.delete(uriKey);
      diagnostics.delete(doc.uri);
    }),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("aoclang")) {
        warnedMissingCli = false;
        for (const doc of vscode.workspace.textDocuments) {
          if (isAocDocument(doc)) {
            scheduleCheck(doc, 0);
          }
        }
      }
    }),
    vscode.window.onDidCloseTerminal((term) => {
      if (term === runTerminal) {
        runTerminal = null;
      }
    }),
    vscode.commands.registerCommand("aoclang.runFile", (uri) =>
      runAocFile(uri, false)
    ),
    vscode.commands.registerCommand("aoclang.runFileRelease", (uri) =>
      runAocFile(uri, true)
    )
  );

  for (const doc of vscode.workspace.textDocuments) {
    if (isAocDocument(doc)) {
      scheduleCheck(doc, 0);
    }
  }
}

function deactivate() {
  for (const uriKey of docStates.keys()) {
    cancelPending(uriKey);
  }
  docStates.clear();
  if (diagnostics) {
    diagnostics.dispose();
    diagnostics = null;
  }
}

module.exports = { activate, deactivate };
