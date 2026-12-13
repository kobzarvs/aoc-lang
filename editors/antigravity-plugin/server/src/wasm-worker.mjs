import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parentPort, workerData } from "node:worker_threads";

let wasm = null;

async function initWasm(wasmDir) {
  if (wasm) return wasm;
  const jsPath = path.join(wasmDir, "aoclang_wasm.js");
  const bgPath = path.join(wasmDir, "aoclang_wasm_bg.wasm");
  const mod = await import(pathToFileURL(jsPath).href);
  const wasmBytes = fs.readFileSync(bgPath);
  mod.initSync({ module: wasmBytes });
  wasm = mod;
  return wasm;
}

if (!parentPort) {
  throw new Error("wasm-worker.mjs must be run inside a Worker thread");
}

parentPort.on("message", async (msg) => {
  if (!msg || typeof msg.id !== "number") return;
  try {
    const mod = await initWasm(workerData.wasmDir);
    const lintRaw = mod.lint_program(msg.blockName, msg.code);
    let resRaw;
    if (msg.shouldRun) {
      resRaw =
        msg.partFilter === 0
          ? mod.run_program(msg.blockName, msg.code, msg.input, msg.maxSteps)
          : mod.run_program_part(
              msg.blockName,
              msg.code,
              msg.input,
              msg.partFilter,
              msg.maxSteps
            );
    } else {
      resRaw = mod.check_program(msg.blockName, msg.code);
    }
    parentPort.postMessage({ id: msg.id, ok: true, lintRaw, resRaw });
  } catch (err) {
    parentPort.postMessage({
      id: msg.id,
      ok: false,
      errorName: err instanceof Error ? err.name : "Error",
      errorMessage: err instanceof Error ? err.message : String(err),
    });
  }
});
