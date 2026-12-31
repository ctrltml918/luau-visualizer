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

- **Flat Terminal-Style UI (`src/ui.rs`, `src/app/`):** One embedded monospace font (JetBrains Mono, regular and bold) across the whole interface, square corners, 1px rules instead of nested cards, and an 8px spacing grid. The palette lives in `src/ui.rs`: background `#0E100F`, raised/selected `#191D1B`, borders `#2E3431`, text `#D6DAD7`, dim `#7C857F`, accent `#CBF21B`, warning `#E8B662`, error `#F36666`. No gradients, shadows, glows, or decorative icons. Muted Luau syntax highlighting with line numbers remains.
- **Wide and Narrow Layouts:** Widescreen mode shows a 28px toolbar (`paste`, `open`, `folder`, `analyze`, `auto`, `settings`), side-by-side source and workspace panes under one-line titles, a resizable diagnostics drawer, and a one-line status bar (parse state, error/warning counts, Roblox context, node count, zoom). Below 860px the app switches to a single workspace with `code` / `flow` / `map` tabs for sitting beside Roblox Studio.
- **Flow / Map Workspace:** The `[flow] map` tabs switch between a per-function control-flow graph and a structural map. Flow nodes are flat single-line rectangles with kind via prefix and border color, connected by thin orthogonal lines with small arrowheads and branch labels. The map places section headers and children around a `file Script` hub with straight arrow connectors colored by `contains` / `calls` / `requires` / `events`. Labels truncate with `…` and reveal the full text on hover; clicking a node selects it and opens the inline inspector/source jump. Pan, scroll zoom, `fit`, and function selection work in both views.
- **Settings Menu:** A flat scrollable popup under `settings` holds Save / Save session / Clear saved, Beautify now, Auto format, Run typecheck, Open folder and the Explorer toggle, Always on top, Auto, code font size, update status/actions, and the shortcut summary.
- **Merged Diagnostics Drawer:** Resizable bottom panel with `all` / `errors` / `warnings` / `info` filters, one line per diagnostic with inline `fix`, and explanations/quick fixes only for the selected row; filtered-empty and clean states are shown inline. Walkthrough controls live in the drawer header.
- **Structured Luau AST Bridge (`src/luau_bridge.{rs,h,cc}`):** Exports the official Luau 0.709 AST with exact `AstLocal` symbol IDs, O(1) line-to-byte offset indexing, statement/expression spans, and partial AST preservation on syntax errors.
- **Background Analysis Pipeline (`src/analysis/`):** Runs parsing and analysis on a background worker with coalesced revision IDs so stale results are always discarded.
- **Control-Flow Graphs (`src/model.rs`, `src/analysis/`, `src/graph.rs`):** Per-function CFGs covering `if`/`elseif`/`else`, `while`, `repeat..until`, numeric `for`, `for..in`, `break`, `continue`, early `return`, and calls, with layered top-down layout, branch labels, loop back-edges, and unreachable-node highlighting.
- **Structural Map (`src/analysis/`, `src/graph.rs`):** A `file Script` hub linked to numbered section headers (Types, Functions, Locals, Roblox Context, Requires, Events) with children stacked beneath each header and edges grouped as structure, calls, `require`, and Roblox events.
- **Static Step-Through Walkthrough (`src/walkthrough.rs`):** Navigate `back`, `next`, `restart`, and `exit` over the CFG, with branch choices, entering/skipping known calls with a call stack, configurable loop limits, conservative static value tracking (marking unknowns explicitly), and automatic reset when source changes. Never executes pasted code.
- **Conservative Logic Checks (`src/analysis/`):** Separates confirmed parser errors from heuristic warnings (`UNREACHABLE_CODE`, `CONSTANT_CONDITION`, `SHADOWED_LOCAL`, `UNUSED_LOCAL`, `UNBOUNDED_LOOP`, `POSSIBLE_NIL_ACCESS`, `RETAINED_CONNECTION`), each with plain-language explanations, confidence, evidence, technical details, and suggested investigations.
- **Auto Beautifier & `--// SECTION` Headers (`src/format.rs`):** Normalizes indentation (tabs), spacing, and blank lines while preserving strings, long strings/comments, and existing user `--// NAME` headings. Inserts top-level section indicators (`--// CONFIG`, `--// SERVICES`, `--// FOLDERS`, `--// MODULES`, `--// INSTANCES`, `--// CACHE`, `--// HELPERS`, `--// INITIALIZATION`, `--// BACKGROUND TASKS`, `--// EVENTS`, …) only at block depth 0. Apply with **Beautify now** in the settings menu, `Ctrl+Shift+F`, or enable **Auto format** to beautify on open/paste.
- **Quick Fixes (`src/quickfix.rs`, `src/app/`):** Diagnostics for unused/shadowed locals, constant conditions, unreachable code, possible nil access, unbounded loops, retained connections, and missing `end` tokens offer one-click source edits from the diagnostic row or detail area, plus a **fix all (n)** action that applies the first fix for every fixable diagnostic and re-analyzes.
- **Auto-Update (`src/updater.rs`, `src/app/`):** Checks GitHub Releases for `ctrltml918/luau-visualizer` on startup (toggleable) or from the settings menu, shows update status there, downloads the Windows installer to a temp folder, verifies its SHA-256 hash from the release asset digest or published checksum file (refusing unverified or mismatched downloads), and launches it silently (`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS`) before closing the app. Uses `curl.exe` with a PowerShell fallback so no extra crates are required.
- **Optional Local Session Persistence (`src/persistence.rs`):** Manual save/clear under `%LOCALAPPDATA%\LuauVisualAnalyzer\session.json` with no automatic uploads.
- **Optional `luau-analyze` Type/Lint Adapter (`src/luau_analyze.rs`):** `luau0-src` bundles Luau's AST, Compiler, and VM (not `Analysis/`), so the **Run typecheck** action in the settings menu runs an external `luau-analyze` CLI if installed on `PATH` and merges its plain-text diagnostics cleanly.
- **Collapsible CFG Blocks & Keyboard Navigation (`src/graph.rs`, `src/app/`):** Collapse or expand a branch/loop region from the node inspector (`collapse block` / `expand block` or the `C` key), or use `collapse all` / `expand all` in the Flow controls; `Ctrl+S` saves, `Ctrl+Enter` analyzes, `F` fits the active canvas, `ArrowUp`/`ArrowDown` or `J`/`K` cycle nodes, `Space`/`Enter` step the walkthrough, `Backspace` steps back, and `Escape` exits the walkthrough or clears selection.
- **Project Folder Mode & `require` Resolution (`src/project.rs`):** Open a folder (`folder` in the toolbar or settings) to browse `.luau`/`.lua` files in a toggleable sidebar, resolve Roblox-style (`script.Parent.Foo`) and string-style (`"./Foo"`, `"../Shared/Bar"`) `require` calls, and click resolved `require` nodes in the Map view to jump straight to that file.

## Keyboard Shortcuts

- `Ctrl+Enter` — Analyze immediately (works even while editing)
- `Ctrl+S` — Save changes back to the current file
- `Ctrl+Shift+F` — Beautify source immediately
- `F` — Fit active Flow/Map canvas
- `C` — Collapse or expand the selected branch/loop region
- `↑` / `↓` or `K` / `J` — Cycle visible CFG nodes
- `Space` / `Enter` — Step forward in walkthrough
- `Backspace` — Step back in walkthrough
- `Escape` — Exit walkthrough, clear selection, or close the settings menu
