# aoclang Studio — Antigravity Plugin

**aoclang Studio** brings first-class `aoclang` authoring, syntax highlighting, live type-checking, generated Rust inspection, and WebAssembly execution directly into Antigravity.

## Features

- **Native MCP App UI** (`ui://aoclang/viewer.html`) usable inline in chat, in the side pane (`+` menu → **aoclang Studio**), or full-page from the left sidebar.
- **Full `aoclang` syntax highlighting** in both light and dark themes, synchronized live editor with inline error/warning markers, and generated Rust tab.
- **Zero-setup WebAssembly runtime** powered by `aoclang_wasm` (no native Rust build step needed to run solutions).

## MCP Tools

| Tool | Visibility | Description |
| :--- | :--- | :--- |
| `render_aoclang` | Model + App + Entrypoints | Opens or updates **aoclang Studio** with highlighted code, diagnostics, generated Rust, and optional execution results. Calling with `{}` opens a runnable pathfinding showcase. |
| `run_aoclang` | Model + App | Compiles and runs `aoclang` against puzzle input (both parts or a specific part) with a configurable step limit. |
| `check_aoclang` | App only | Fast live type-checker, linter, and Rust generator used while editing in Studio. |

## Reinstalling / Updating

From the `aoc-lang` repository root:

```bash
npm --prefix editors/antigravity-plugin/ui run build
node editors/antigravity-plugin/install.mjs
```
