# Luau Visual Analyzer

A Windows-first native desktop application built in Rust (`eframe`/`egui`) and the official Luau C++ parser (`luau0-src` 0.18.3 / Luau 0.709 via `cxx`). Paste Luau snippets from Roblox Studio or open `.luau` / `.lua` files to inspect control flow, structure, diagnostics, and step through execution statically without ever running pasted code.

![Luau Visual Analyzer](assets/screenshot.png)

## Install (Windows)

Download the latest installer from [Releases](../../releases/latest) and run `LuauVisualAnalyzer-<version>-Setup.exe`. The installer is per-user (no admin required), adds Start Menu and optional desktop shortcuts, and includes an uninstaller. Builds are currently unsigned, so Windows SmartScreen may show a warning.

To build the installer locally you need [Inno Setup](https://jrsoftware.org/isdl.php), then run:

```powershell
powershell -ExecutionPolicy Bypass -File installer\build-installer.ps1
```

The installer is written to `dist\`.

## Build & Run

Requires the stable Rust MSVC toolchain and Visual Studio 2022 C++ Build Tools:

```powershell
cargo run --offline
```

Run the unit test suite:

```powershell
cargo test --offline
```

## Implemented Features

- **Structured Luau AST Bridge (`src/luau_bridge.{rs,h,cc}`):** Exports the official Luau 0.709 AST with exact `AstLocal` symbol IDs, $O(1)$ line-to-byte offset indexing, statement/expression spans, and partial AST preservation on syntax errors.
- **Background Analysis Pipeline (`src/analysis.rs`):** Runs parsing and analysis on a background worker with coalesced revision IDs so stale results are always discarded.
- **Control-Flow Graphs (`src/model.rs`, `src/analysis.rs`, `src/graph.rs`):** Per-function CFGs covering `if`/`elseif`/`else`, `while`, `repeat..until`, numeric `for`, `for..in`, `break`, `continue`, early `return`, and calls, with layered top-down layout, branch labels, and loop back-edges.
- **Structural Mind Map (`src/analysis.rs`, `src/graph.rs`):** Hierarchical file map separating solid structural containment edges from dashed call, `require`, Roblox context, and event-connection edges.
- **Static Step-Through Walkthrough (`src/walkthrough.rs`):** Navigate `Back`, `Next`, `Restart`, and `Exit` over the CFG. Supports branch choices, entering/skipping known calls with a call stack, configurable loop limits, conservative static value tracking (marking unknowns explicitly), and automatic reset when source changes. Never executes pasted code.
- **Conservative Logic Checks (`src/analysis.rs`):** Separates confirmed parser errors from heuristic warnings (`UNREACHABLE_CODE`, `CONSTANT_CONDITION`, `SHADOWED_LOCAL`, `UNUSED_LOCAL`, `UNBOUNDED_LOOP`, `POSSIBLE_NIL_ACCESS`, `RETAINED_CONNECTION`), each with plain-language explanations, confidence, evidence, technical details, and suggested investigations.
- **Responsive Dark IDE UI (`src/main.rs`):** Narrow tabbed mode (`Code` / `Flow` / `Map`) for sitting beside Roblox Studio and wide split-pane mode, always-on-top `Pin` toggle, Lua syntax highlighting with line numbers, bidirectional source-to-node selection, pan/zoom/`Fit` canvases, and a collapsible filterable diagnostics drawer.
- **Optional Local Session Persistence (`src/persistence.rs`):** Manual save/clear under `%LOCALAPPDATA%\LuauVisualAnalyzer\session.json` with no automatic uploads.
- **Optional `luau-analyze` Type/Lint Adapter (`src/luau_analyze.rs`):** `luau0-src` bundles Luau's AST, Compiler, and VM (not `Analysis/`), so the **Types** button runs an external `luau-analyze` CLI if installed on `PATH` and merges its plain-text diagnostics cleanly.
- **Collapsible CFG Blocks & Keyboard Navigation (`src/graph.rs`, `src/main.rs`):** Collapse/expand `if` and loop regions (`Collapse` / `Expand all` buttons or `C` key), plus `Ctrl+Enter` (analyze), `F` (fit canvas), `ArrowUp`/`ArrowDown` or `J`/`K` (cycle nodes), `Space`/`Backspace` (step walkthrough), and `Escape` (exit walkthrough/clear selection).
- **Project Folder Mode & `require` Resolution (`src/project.rs`):** Open a folder (`Folder` button) to browse `.luau`/`.lua` files in a toggleable sidebar, resolve Roblox-style (`script.Parent.Foo`) and string-style (`"./Foo"`, `"../Shared/Bar"`) `require` calls, and click resolved `require` nodes in the Map view to jump straight to that file.

## Keyboard Shortcuts

- `Ctrl+Enter` — Analyze immediately (works even while editing)
- `F` — Fit active Flow/Map canvas
- `C` — Collapse or expand the selected branch/loop region
- `↑` / `↓` or `K` / `J` — Cycle visible CFG nodes
- `Space` / `Enter` — Step forward in walkthrough
- `Backspace` — Step back in walkthrough
- `Escape` — Exit walkthrough or clear selection
