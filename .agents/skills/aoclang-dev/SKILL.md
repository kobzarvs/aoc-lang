---
name: aoclang-dev
description: >-
  Develop, verify, and keep semantic parity across the aoclang compiler
  (aoclang-core), native runtime (aoclang), WebAssembly playground evaluator
  (aoclang-wasm), Chrome MV3 DevTools Studio extension (devtools/), VS Code
  grammar (editors/vscode/), and Astro Starlight documentation portal (docs/).
  Use whenever modifying language semantics, fixing compiler or WASM interpreter
  bugs, adding stdlib/algorithm features, changing CLI flags or manifest defaults,
  updating language documentation or editor tooling, or building
  and verifying the docs site or Chrome extension.
---

# aoclang Development & Parity Runbook

## 1. Compiler ↔ WASM Semantic Parity Checklist

`aoclang-wasm` reuses `aoclang-core` (`lexer`, `parser`, `infer`, `codegen`) for diagnostics and Rust generation, and executes `ast::Program` in browser WASM. Whenever editing `aoclang-wasm`, `aoclang-core`, or `aoclang`:

1. **Golden Test Suite Parity (`aoclang-core/tests/cases/`)**:
   - Do not rely solely on `examples/aoc/src/bin/y*.rs`. Validate `aoclang-wasm` against the golden specification cases in `aoclang-core/tests/cases/` (`review.rs`, `revision_flow.rs`, etc.) so output and runtime-stop messages match native Rust execution.
2. **Critical Semantic Invariants**:
   - **`common` initialization**: In `assign_var`, `scopes[1..]` catches loop/match pattern bindings (`bind_local`); any remaining `!is_function` assignment in `SectionKind::Common` must write directly to `common_vars` immediately (do **not** gate on `scopes.len() == 1`, since `common` variables initialized inside `if`/`for` blocks are also `AocCommon` fields) so functions called later inside `common` can read and mutate them.
   - **Stored lambdas (`x => ...` assigned to a variable)**: Keep `captured_locals` (visible only inside the lambda body, cleared to `None` in `call_user_fn`) separate from `captured_common` (a snapshot of `common_vars` propagated across `call_user_fn`), matching native `AocCommon` capture semantics in `aoclang-core/src/codegen/mod.rs`.
   - **Compound assignment (`+=`, `-=`, etc.)**: In both `ExprKind::Index` (`xs[i] += rhs`) and `ExprKind::IndexDefault` (`m[k, default=d] += rhs`), evaluate receiver/key and read the old value (evaluating `default` if absent) **before** evaluating `rhs`.
   - **`wasm32` 32-bit `usize` safety**: All `aoclang` integers are `i64`, while `wasm32-unknown-unknown` has 32-bit `usize`. Never cast `i64 as usize` after only checking `>= 0` (values like `4294967296` wrap to `0` on `wasm32`). Always convert via `usize::try_from(val)` in both `aoclang-wasm` and `aoclang` (`Grid`, `repeat`, string `*`, indexing).
   - **Container reads & allocations**: Avoid cloning whole `List`/`Dict`/`Set`/`Grid` values on read-only operations (`xs[i]`, `m[k, default=...]`, `in`, `len`, `.w`/`.h`, read-only methods); prefer `Rc<...>` with `Rc::make_mut` copy-on-write and apply a unified memory/element guard across bulk allocations (`repeat`, `s * n`, `product`, `++`, `extend`).
3. **Editor, Catalog & Highlighting Parity**:
   - **DevTools Studio (`devtools/`)**: When adding types, methods, properties, builtins, or binding forms (`for`, `if pat = opt:`, etc.), update `devtools/src/core/domain/schemas.ts` (`ReceiverKind`), `devtools/src/core/advisor/builtinsCatalog.ts` (`AOCLANG_MEMBERS`, `AOCLANG_BUILTINS`), and `devtools/src/editor/typeResolver.ts` (matching exact `short_type` strings from `aoclang-wasm/src/lib.rs`), plus `aoclangCompletion.ts` / `aoclangHover.ts` if static members or special forms are added.
   - **Syntax Highlighters (4 places)**: When adding keywords, operators, constants, or builtin type constructors, keep all four highlighters in sync:
     1. `docs/src/grammars/aoclang.tmLanguage.json` (Starlight / Shiki)
     2. `docs/src/data/highlight.ts` (Playground, IDE Workbench & visualizers)
     3. `devtools/src/editor/aoclangLanguage.ts` (DevTools CodeMirror 6)
     4. `editors/vscode/syntaxes/aoclang.injection.json` (VS Code Rust `aoc!` macro injection; reinstall with `python3 editors/vscode/install.py` when requested)
4. **Live Path-Dependency Safety (`../src/<year>/Cargo.toml`)**:
   - Sibling AoC solution crates depend directly on `path = "../../aoc-lang/aoclang"`. Never leave `aoclang-core` in a half-updated, non-compiling state (e.g. new `ast::ExprKind` variants without `infer`/`params`/`codegen` arms), and use an isolated git worktree when running parallel or multi-phase experimental work.

## 2. Verification Commands

### Native Workspace & WASM Crate
```bash
cargo test --offline --workspace
cargo test --offline --manifest-path aoclang-wasm/Cargo.toml
```

### Rebuild WebAssembly Bundle & Chrome MV3 Extension (`devtools/`)
Note: Keep `docs/public/wasm-worker.js` outside `docs/public/wasm/` so `wasm-pack` never overwrites it.
Chrome loads the unpacked extension from `devtools/.output/chrome-mv3/` (NOT `devtools/public/`), so `sync:wasm` alone is NEVER enough — always run `npm --prefix devtools run build` (`wxt build`) after syncing WASM or editing `devtools/`!
```bash
make build-wasm
npm --prefix devtools run typecheck
npm --prefix devtools run test
npm --prefix devtools run build
```
(Remind the user to click **Reload** in `chrome://extensions` AND close/reopen the Chrome DevTools window so `WasmWorkerRunner` drops its cached in-memory `WebAssembly.Module`.)

### Docs Portal (`https://kobzarvs.github.io/aoc-lang/`)
For every language, runtime, CLI or editor change, identify the observable difference before editing. Ship the affected Russian docs and a regression in the same patch. For internal-only changes, record why public behavior is unchanged in the review summary.
- Check actual defaults and error paths in the implementation. Search `SPEC.md` and `docs/src/content/docs` for old names, aliases, counts and contradictory claims. Update the relevant guide, reference, examples and diagnostic advice. Check `docs/astro.config.mjs` navigation for new pages.
- Compare AoC, Core and no_std availability, native debug/release and browser support. Use a minimal runnable example in its actual profile and assert its output or diagnostic. Check both the inline runner and the IDE when changing profile selection. Never mark a broken complete example as `snippet`.
- For prelude, math or CLI changes regenerate the marked regions in `reference/builtins.mdx` and `reference/modules-and-ffi.mdx` with `UPDATE_AOC_DOCS=1 cargo test --locked -p aoclang-cli --test docs_reference`. Review the diff against CLI parsing and code generation. Update surrounding prose and sample manifests separately. Generated names and help cannot validate semantics.
- Run the applicable checks below with current WASM artifacts. The normal CI run must check generated content without the update flag. Inspect actual browser screenshots for changed UI and record paths and results.

The site deploys under subpath `DOCS_BASE=/aoc-lang`:
- Every internal link in `.mdx` and `.astro` components must use relative paths (`./...`, `../...`) or `withBase(...)` from `docs/src/data/paths.ts` — never hardcoded root `/...`.
- Every unmarked ```` ```aoclang ```` / ```` ```aoc ```` code block in `docs/src/content/docs/` and every preset in `docs/src/data/presets.json` (`presets.ts`) must compile cleanly through `aoclang_core`. Mark intentional sectionless/partial fragments with ```` ```aoclang snippet ```` and intentional negative examples with ```` ```aoclang compile-error ```` (preserving Shiki TextMate highlighting via Expressive Code meta options).

```bash
cargo test --locked -p aoclang-cli --test docs_reference
cargo test --locked --manifest-path aoclang-wasm/Cargo.toml --test integration docs_
npm --prefix docs run check
npm --prefix docs run build:pages
(cd devtools && npx playwright test -c playwright.docs.config.ts)
```

When verifying UI changes in headless Chrome, mount `docs/dist` at `/aoc-lang/` and check:
1. `0` console/page errors and `0` HTTP `>= 400` responses (including `/aoc-lang/wasm-worker.js` and `/aoc-lang/wasm/aoclang_wasm_bg.wasm`).
2. `getComputedStyle(el).fontSize >= 12px` across all visible non-KaTeX elements (`body == 16px`).
