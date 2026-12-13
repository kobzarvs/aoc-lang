const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const vm = require("node:vm");
const fs = require("node:fs");
const path = require("node:path");

function createExtensionHarness(options = {}) {
  const executedTasks = [];
  const spawned = [];
  const diagCalls = [];
  let diagnosticsEnabled = options.diagnosticsEnabled ?? true;
  let lspEnabled = options.lspEnabled ?? true;
  let cliPath = options.cliPath ?? "/usr/local/bin/aoc";
  let lspPath = options.lspPath ?? "/usr/local/bin/aoclang-lsp";
  const textDocuments = options.textDocuments ?? [];

  class Uri {
    constructor(str) {
      this.str = str;
    }
    toString() {
      return this.str;
    }
    static parse(str) {
      return new Uri(str);
    }
  }

  class Range {
    constructor(sl, sc, el, ec) {
      this.start = { line: sl, character: sc };
      this.end = { line: el, character: ec };
    }
  }

  class Diagnostic {
    constructor(range, message, severity) {
      this.range = range;
      this.message = message;
      this.severity = severity;
    }
  }

  class ProcessExecution {
    constructor(process, args, opts) {
      this.process = process;
      this.args = args;
      this.options = opts;
    }
  }

  class Task {
    constructor(definition, scope, name, source, execution) {
      this.definition = definition;
      this.scope = scope;
      this.name = name;
      this.source = source;
      this.execution = execution;
    }
  }

  const vscode = {
    Uri,
    Range,
    Diagnostic,
    DiagnosticSeverity: { Error: 0, Warning: 1, Information: 2, Hint: 3 },
    CompletionItemKind: { Text: 1 },
    TaskScope: { Workspace: 2 },
    ProcessExecution,
    Task,
    tasks: {
      executeTask: async (task) => {
        executedTasks.push(task);
        return { task };
      },
    },
    languages: {
      createDiagnosticCollection: () => ({
        set: (uri, items) => diagCalls.push({ op: "set", uri: uri.toString(), items }),
        delete: (uri) => diagCalls.push({ op: "delete", uri: uri.toString() }),
        dispose: () => {},
      }),
      registerHoverProvider: () => ({ dispose: () => {} }),
      registerCompletionItemProvider: () => ({ dispose: () => {} }),
      registerDefinitionProvider: () => ({ dispose: () => {} }),
    },
    workspace: {
      workspaceFolders: [],
      textDocuments,
      getConfiguration: () => ({
        get: (key, def) => {
          if (key === "diagnostics.enabled") return diagnosticsEnabled;
          if (key === "lsp.enabled") return lspEnabled;
          if (key === "cliPath") return cliPath;
          if (key === "lspPath") return lspPath;
          return def;
        },
      }),
      onDidOpenTextDocument: () => ({ dispose: () => {} }),
      onDidSaveTextDocument: () => ({ dispose: () => {} }),
      onDidChangeTextDocument: () => ({ dispose: () => {} }),
      onDidCloseTextDocument: () => ({ dispose: () => {} }),
      onDidChangeConfiguration: () => ({ dispose: () => {} }),
    },
    window: {
      activeTextEditor: options.activeTextEditor ?? null,
      showWarningMessage: () => {},
      showErrorMessage: () => {},
      createTerminal: () => {
        throw new Error("createTerminal must not be called by runAocFile");
      },
    },
    commands: {
      registerCommand: () => ({ dispose: () => {} }),
    },
  };

  function makeMockProc(cmd, args, opts) {
    const proc = new EventEmitter();
    proc.stdin = new EventEmitter();
    proc.stdin.destroyed = false;
    proc.stdin.write = (buf) => {
      if (options.onLspWrite) options.onLspWrite(proc, buf);
      return true;
    };
    proc.stdin.end = () => {};
    proc.stdout = new EventEmitter();
    proc.stdout.setEncoding = () => {};
    proc.stderr = new EventEmitter();
    proc.killed = false;
    proc.kill = () => {
      proc.killed = true;
    };
    spawned.push({ cmd, args, opts, proc });
    return proc;
  }

  const childProcessMock = {
    spawn: (cmd, args, opts) => {
      if (options.spawnImpl) return options.spawnImpl(cmd, args, opts, makeMockProc);
      return makeMockProc(cmd, args, opts);
    },
  };

  const context = {
    module: { exports: {} },
    require: (name) => {
      if (name === "vscode") return vscode;
      if (name === "child_process") return childProcessMock;
      return require(name);
    },
    Buffer,
    setTimeout,
    clearTimeout,
    process,
    console,
  };

  const vmCtx = vm.createContext(context);
  vm.runInContext(
    fs.readFileSync(path.join(__dirname, "extension.js"), "utf8"),
    vmCtx
  );

  return {
    context: vmCtx,
    evalInCtx: (expr) => vm.runInContext(expr, vmCtx),
    vscode,
    executedTasks,
    spawned,
    diagCalls,
    setDiagnosticsEnabled: (v) => {
      diagnosticsEnabled = v;
    },
  };
}

async function runTests() {
  // 1. Original dirty-save rejection safety check
  {
    const h = createExtensionHarness({
      activeTextEditor: {
        document: {
          languageId: "aoclang",
          fileName: "main.aoc",
          isDirty: true,
          save: async () => false,
        },
      },
    });
    for (const release of [false, true]) {
      await assert.doesNotReject(h.context.runAocFile(undefined, release));
    }
    assert.equal(h.executedTasks.length, 0);
  }

  // 2. #73: ProcessExecution avoids shell quoting & Windows PowerShell injection
  {
    const trickyPath = "C:\\Users\\Alice Bob\\$(calc) %OS% 'day1'.aoc";
    const cliWithSpaces = "C:\\Program Files\\aoclang\\aoc.exe";
    const h = createExtensionHarness({
      cliPath: cliWithSpaces,
      activeTextEditor: {
        document: {
          languageId: "aoclang",
          fileName: trickyPath,
          isDirty: false,
          isUntitled: false,
        },
      },
    });
    await h.context.runAocFile(undefined, false);
    await h.context.runAocFile(undefined, true);

    assert.equal(h.executedTasks.length, 2);
    const exec1 = h.executedTasks[0].execution;
    assert.ok(exec1 instanceof h.vscode.ProcessExecution);
    assert.equal(exec1.process, cliWithSpaces);
    assert.deepEqual(Array.from(exec1.args), ["run", trickyPath]);
    assert.equal(exec1.options.cwd, path.dirname(trickyPath));

    const exec2 = h.executedTasks[1].execution;
    assert.deepEqual(Array.from(exec2.args), ["run", "--release", trickyPath]);
  }

  // 3. #175: LspClient registers stdin 'error' handler (EPIPE does not crash)
  {
    const h = createExtensionHarness({ lspPath: "/mock/aoclang-lsp" });
    let fallbackCount = 0;
    const LspClient = h.evalInCtx("LspClient");
    const client = new LspClient("/mock/aoclang-lsp", () => {
      fallbackCount += 1;
    });
    const startPromise = client.start();
    assert.equal(h.spawned.length, 1);
    const proc = h.spawned[0].proc;
    assert.ok(proc.stdin.listenerCount("error") >= 1, "proc.stdin must have an error listener");

    // Emit EPIPE before initialize completes; must reject cleanly without uncaught exception
    proc.stdin.emit("error", Object.assign(new Error("write EPIPE"), { code: "EPIPE" }));
    const started = await startPromise;
    assert.equal(started, false);
    assert.equal(fallbackCount, 1);
    assert.equal(proc.killed, true);
  }

  // 4. #174: Concurrent initLspOrFallback() calls never leave orphaned LSP processes
  {
    let procSeq = 0;
    const h = createExtensionHarness({
      lspPath: "/mock/aoclang-lsp",
      onLspWrite: (proc, buf) => {
        const text = buf.toString("utf8");
        const m = text.match(/"id":(\d+),"method":"([^"]+)"/);
        if (!m) return;
        const id = Number(m[1]);
        const method = m[2];
        const delay = method === "initialize" ? (proc.id === 1 ? 30 : 5) : 1;
        setTimeout(() => {
          const payload = JSON.stringify({ jsonrpc: "2.0", id, result: {} });
          const frame = `Content-Length: ${Buffer.byteLength(payload)}\r\n\r\n${payload}`;
          proc.stdout.emit("data", Buffer.from(frame, "utf8"));
        }, delay);
      },
      spawnImpl: (cmd, args, opts, makeMockProc) => {
        const p = makeMockProc(cmd, args, opts);
        p.id = ++procSeq;
        return p;
      },
    });

    await Promise.all([
      h.context.initLspOrFallback(),
      h.context.initLspOrFallback(),
    ]);

    const liveProcs = h.spawned.filter((s) => !s.proc.killed);
    assert.equal(
      liveProcs.length,
      1,
      `Expected exactly 1 live LSP proc after concurrent init, found ${liveProcs.length}`
    );
    await h.context.deactivate();
    assert.equal(h.spawned.filter((s) => !s.proc.killed).length, 0);
  }

  // 5. #227: Debounced syncDoc fallback respects aoclang.diagnostics.enabled = false
  {
    const h = createExtensionHarness({
      lspEnabled: false,
      diagnosticsEnabled: false,
    });
    h.context.activate({ subscriptions: [] });

    // Simulate active LSP client becoming unready before debounced sendSync fires
    const fakeDoc = {
      uri: new h.vscode.Uri("file:///tmp/test.aoc"),
      languageId: "aoclang",
      fileName: "/tmp/test.aoc",
      isUntitled: false,
      version: 1,
      lineCount: 1,
      lineAt: () => ({ text: "part1:" }),
      getText: () => "part1:\n",
    };

    const LspClient = h.evalInCtx("LspClient");
    const fakeClient = new LspClient("/mock/lsp", () => {});
    fakeClient.ready = true;
    // Inject active lspClient via eval inside vm context
    h.context.fakeClient = fakeClient;
    h.evalInCtx("lspClient = fakeClient;");

    h.context.syncDoc(fakeDoc, 15);
    fakeClient.ready = false;

    await new Promise((r) => setTimeout(r, 40));

    // Must not spawn CLI fallback or emit diagnostics when diagnostics.enabled === false
    assert.equal(h.spawned.length, 0);
    assert.equal(
      h.diagCalls.filter((c) => c.op === "set").length,
      0
    );

    // Direct runFallbackCheck must also respect isDiagnosticsEnabled()
    h.context.runFallbackCheck(fakeDoc);
    assert.equal(h.spawned.length, 0);
  }

  console.log("editors/vscode/test-run.cjs: all 5 checks passed");
}

runTests().catch((err) => {
  console.error(err);
  process.exitCode = 1;
});
