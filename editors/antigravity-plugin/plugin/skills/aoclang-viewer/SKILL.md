---
name: aoclang-viewer
description: >-
  Present, inspect, type-check, and run aoclang programs in the interactive
  aoclang Studio MCP App. Use when showing non-trivial aoclang solutions,
  explaining aoclang code, or inspecting and running .aoc files in Antigravity
  so the user gets native syntax highlighting, diagnostics, Rust codegen, and
  one-click WebAssembly execution.
---

# aoclang Studio Viewer

Use the bundled `aoclang` MCP server tools whenever working with `aoclang` code in Antigravity:

## When to call `render_aoclang` (inline syntax-highlighted code block in chat)

Call `render_aoclang` whenever you show `aoclang` code in a chat response — it renders a **clean, minimal inline syntax-highlighted `aoclang` code block** (just syntax highlighting + Copy, no runner/editor clutter):
- Works for any partial snippet (e.g. a 3-line pipeline) OR a full `common:`/`part1:`/`part2:` solution.
- Arguments: `code` (or `file_path`) and optional `title`.

## When to call `open_aoclang_studio` (side pane / full-page workspace)

Call `open_aoclang_studio` when the user wants the full interactive **aoclang Studio** in the side pane (`aux_pane`) or sidebar (`global`) — live editor, WASM Run, puzzle input drawer, diagnostics, and generated Rust.

Arguments (all optional):
- `file_path`: Path to a `.aoc` or `.rs` file. Automatically looks for a sibling `<stem>.txt` or `input.txt` if `input` is omitted.
- `code`: `aoclang` source code.
- `input`: Puzzle input passed to `input()`.
- `title`: Header title (e.g., `"AoC 2026 Day 6"`).
- `run`: Set `false` to only type-check and compile to Rust without running.

## When to call `run_aoclang`

Call `run_aoclang` when you only need programmatic execution output (Part 1, Part 2, timings, diagnostics, or generated Rust) during iteration without updating the Studio UI. Supports optional `part` (`0` = both, `1`, `2`) and `max_steps`.

## Presentation tips

- Prefer `render_aoclang` over plain unhighlighted ```` ```aoclang ```` markdown blocks whenever showing `aoclang` code in chat so the user sees crisp syntax highlighting directly inline.
- Do not duplicate the full listing in a plain markdown block right next to `render_aoclang` unless the user explicitly asks for raw markdown.
