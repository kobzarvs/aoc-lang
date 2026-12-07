// Dedicated ES Module Web Worker for aoclang-wasm execution & clean trap recovery.
// Placed outside docs/public/wasm/ so `wasm-pack build` never overwrites or deletes it.

let initPromise = null;
let poisoned = false;

function ensureInitialized(wasmJsUrl, wasmBgUrl, wasmModule) {
  if (!initPromise) {
    initPromise = (async () => {
      const mod = await import(/* @vite-ignore */ wasmJsUrl);
      if (wasmModule) {
        mod.initSync({ module: wasmModule });
      } else {
        await mod.default({ module_or_path: wasmBgUrl });
      }
      poisoned = false;
      return mod;
    })().catch((err) => {
      initPromise = null;
      throw err;
    });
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
    const {
      id,
      kind,
      name,
      source,
      input,
      maxSteps,
      profile,
      filesJson,
      wasmJsUrl,
      wasmBgUrl,
    } = data;
    if (poisoned) {
      self.postMessage({
        id,
        ok: false,
        stage: 'trap',
        errorName: 'RuntimeError',
        errorMessage: 'WASM worker poisoned after previous trap',
      });
      return;
    }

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
      const effectiveProfile = profile || 'aoc';
      const effectiveFilesJson = filesJson || '{}';
      let json;
      if (kind === 'check') {
        if (typeof mod.check_project_json === 'function') {
          json =
            mod.check_project_json.length >= 4
              ? mod.check_project_json(name, source, effectiveFilesJson, effectiveProfile)
              : mod.check_project_json(name, source, effectiveFilesJson);
        } else {
          json = mod.check_program(name, source);
        }
      } else if (kind === 'lint') {
        if (typeof mod.lint_project_json === 'function') {
          json =
            mod.lint_project_json.length >= 4
              ? mod.lint_project_json(name, source, effectiveFilesJson, effectiveProfile)
              : mod.lint_project_json(name, source, effectiveFilesJson);
        } else {
          json = mod.lint_program(name, source);
        }
      } else if (typeof mod.run_project_json === 'function') {
        json =
          mod.run_project_json.length >= 6
            ? mod.run_project_json(
                name,
                source,
                effectiveFilesJson,
                input ?? '',
                maxSteps ?? 5000000,
                effectiveProfile
              )
            : mod.run_project_json(
                name,
                source,
                effectiveFilesJson,
                input ?? '',
                maxSteps ?? 5000000
              );
      } else {
        json = mod.run_program(name, source, input ?? '', maxSteps ?? 5000000);
      }
      self.postMessage({ id, ok: true, json });
    } catch (err) {
      poisoned = true;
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
