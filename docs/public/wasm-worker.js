// Dedicated ES Module Web Worker for aoclang-wasm execution & clean trap recovery.
// Placed outside docs/public/wasm/ so `wasm-pack build` never overwrites or deletes it.

let initPromise = null;

function ensureInitialized(wasmJsUrl, wasmBgUrl, wasmModule) {
  if (!initPromise) {
    initPromise = (async () => {
      const mod = await import(/* @vite-ignore */ wasmJsUrl);
      if (wasmModule) {
        mod.initSync({ module: wasmModule });
      } else {
        await mod.default({ module_or_path: wasmBgUrl });
      }
      return mod;
    })();
    // Prevent unhandledrejection before a request awaits initPromise.
    initPromise.catch(() => {});
  }
  return initPromise;
}

self.addEventListener('message', async (event) => {
  const data = event.data;
  if (!data || typeof data !== 'object') return;

  if (data.type === 'init') {
    ensureInitialized(data.wasmJsUrl, data.wasmBgUrl, data.wasmModule || null);
    return;
  }

  if (data.type === 'request') {
    const { id, kind, name, source, input, maxSteps, wasmJsUrl, wasmBgUrl } = data;
    let mod;
    try {
      const promise = initPromise || (wasmJsUrl ? ensureInitialized(wasmJsUrl, wasmBgUrl, null) : null);
      if (!promise) {
        throw new Error('WASM worker was not initialized');
      }
      mod = await promise;
    } catch (err) {
      self.postMessage({
        id,
        ok: false,
        stage: 'init',
        errorName: err instanceof Error ? err.name : 'Error',
        errorMessage: err instanceof Error ? err.message : String(err),
      });
      return;
    }

    try {
      const json =
        kind === 'check'
          ? mod.check_program(name, source)
          : mod.run_program(name, source, input ?? '', maxSteps ?? 5000000);
      self.postMessage({ id, ok: true, json });
    } catch (err) {
      self.postMessage({
        id,
        ok: false,
        stage: 'trap',
        errorName: err instanceof Error ? err.name : 'Error',
        errorMessage: err instanceof Error ? err.message : String(err),
      });
    }
  }
});
