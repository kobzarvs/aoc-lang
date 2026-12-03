---
name: aoclang-dev
description: >-
  Develop, verify, and keep semantic parity across the aoclang compiler
  (aoclang-core), native runtime (aoclang), WebAssembly playground evaluator
  (aoclang-wasm), and Astro Starlight documentation portal (docs/). Use whenever
  modifying language semantics, fixing compiler or WASM interpreter bugs,
  adding stdlib/algorithm features, or building/verifying the docs site.
---

# aoclang Development & Parity Runbook

## 1. Compiler ↔ WASM Semantic Parity Checklist

`aoclang-wasm` reuses `aoclang-core` (`lexer`, `parser`, `infer`, `codegen`) for diagnostics and Rust generation, and executes `ast::Program` in browser WASM. Whenever editing `aoclang-wasm`, `aoclang-core`, or `aoclang`:

1. **Golden Test Suite Parity (`aoclang-core/tests/cases/`)**:
   - Do not rely solely on `examples/src/bin/y*.rs`. Validate `aoclang-wasm` against the golden specification cases in `aoclang-core/tests/cases/` (`review.rs`, `revision_flow.rs`, etc.) so output and runtime-stop messages match native Rust execution.
2. **Critical Semantic Invariants**:
   - **`common` initialization**: In `assign_var`, `scopes[1..]` catches loop/match pattern bindings (`bind_local`); any remaining `!is_function` assignment in `SectionKind::Common` must write directly to `common_vars` immediately (do **not** gate on `scopes.len() == 1`, since `common` variables initialized inside `if`/`for` blocks are also `AocCommon` fields) so functions called later inside `common` can read and mutate them.
   - **Stored lambdas (`x => ...` assigned to a variable)**: Keep `captured_locals` (visible only inside the lambda body, cleared to `None` in `call_user_fn`) separate from `captured_common` (a snapshot of `common_vars` propagated across `call_user_fn`), matching native `AocCommon` capture semantics in `aoclang-core/src/codegen/mod.rs`.
   - **Compound assignment (`+=`, `-=`, etc.)**: In both `ExprKind::Index` (`xs[i] += rhs`) and `ExprKind::IndexDefault` (`m[k, default=d] += rhs`), evaluate receiver/key and read the old value (evaluating `default` if absent) **before** evaluating `rhs`.
   - **`wasm32` 32-bit `usize` safety**: All `aoclang` integers are `i64`, while `wasm32-unknown-unknown` has 32-bit `usize`. Never cast `i64 as usize` after only checking `>= 0` (values like `4294967296` wrap to `0` on `wasm32`). Always convert via `usize::try_from(val)` in both `aoclang-wasm` and `aoclang` (`Grid`, `repeat`, string `*`, indexing).
   - **Container reads & allocations**: Avoid cloning whole `List`/`Dict`/`Set`/`Grid` values on read-only operations (`xs[i]`, `m[k, default=...]`, `in`, `len`, `.w`/`.h`, read-only methods); prefer `Rc<...>` with `Rc::make_mut` copy-on-write and apply a unified memory/element guard across bulk allocations (`repeat`, `s * n`, `product`, `++`, `extend`).

## 2. Verification Commands

### Native Workspace & WASM Crate
```bash
cargo test --offline --workspace
cargo test --offline --manifest-path aoclang-wasm/Cargo.toml
```

### Rebuild WebAssembly Bundle for Docs Playground
Note: Keep `docs/public/wasm-worker.js` outside `docs/public/wasm/` so `wasm-pack` never overwrites it.
```bash
cd aoclang-wasm
wasm-pack build --target web --release --out-dir ../docs/public/wasm --out-name aoclang_wasm
```

### Docs Portal (`https://kobzarvs.github.io/aoc-lang/`)
The site deploys under subpath `DOCS_BASE=/aoc-lang`:
- Every internal link in `.mdx` and `.astro` components must use relative paths (`./...`, `../...`) or `withBase(...)` from `docs/src/data/paths.ts` — never hardcoded root `/...`.
- Every unmarked ```` ```aoclang ```` / ```` ```aoc ```` code block in `docs/src/content/docs/` and every preset in `docs/src/data/presets.json` (`presets.ts`) must compile cleanly through `aoclang_core`. Mark intentional sectionless/partial fragments with ```` ```aoclang snippet ```` and intentional negative examples with ```` ```aoclang compile-error ```` (preserving Shiki TextMate highlighting via Expressive Code meta options).

```bash
npm --prefix docs run check
npm --prefix docs run build:pages
```

When verifying UI changes in headless Chrome, mount `docs/dist` at `/aoc-lang/` and check:
1. `0` console/page errors and `0` HTTP `>= 400` responses (including `/aoc-lang/wasm-worker.js` and `/aoc-lang/wasm/aoclang_wasm_bg.wasm`).
2. `getComputedStyle(el).fontSize >= 12px` across all visible non-KaTeX elements (`body == 16px`).
