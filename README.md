# Strand · 0.1.0 developer preview

A native GPUI Kit editor in Rust for opening a local project, editing Kotlin and running a shell. This source snapshot uses a single process and an independent project model per window.

See the [product specification](SPEC.md), [engineering instructions](AGENTS.md), [roadmap](ROADMAP.md) and [development log](docs/development.md) for current scope and verification status.

## macOS

With stable Rust (tested with 1.101.0 on Linux) and full Xcode installed, open Terminal at the extracted project root and run:

    bash scripts/mac-check.sh

This runs the test suite, builds an optimized executable and assembles a local ad-hoc signed target/Strand.app. It opens a sample Kotlin practice folder. The first build downloads the pinned dependencies and may take several minutes. If Xcode reports missing Metal tools, install its Metal Toolchain component. For a development build against your own folder:

    cargo run --locked -- /absolute/path/to/project

Use a disposable project for initial verification. There is no installer, signing identity or notarization. The included GitHub Actions workflow runs only when installed in a GitHub repository. No repository is required for local builds.

## First run

1. Expand src and open Partition.kt. The sample uses three-way partitioning. Check the line numbers and distinct Kotlin token colors.
2. Edit and switch tabs. A dot marks a modified tab. Cmd+S saves it. Cmd+W asks before discarding edits. Cmd+N creates a new file inside the project. Cmd+O opens another folder in a separate window. Refresh rescans expanded folders. On Linux use Ctrl instead of Cmd.
3. Open Terminal with Option+F12 or the bottom control. Type pwd and git status in a Git project. The shell starts in the project directory. Hide and reopen the terminal to keep the session. Use Shift+Page Up/Down for history. Closing a window ends its shell.
4. Edit the same file outside Strand, then try to save a different change inside Strand. The status bar should report the conflict. Copy out any wanted edits before discarding and reopening.

## Verification

    cargo fmt --check
    cargo build --locked
    cargo test --locked --features ui-test

For a standalone workspace I/O benchmark, run `bash scripts/workspace-bench.sh` with Rust and Python 3. See [measurements and limitations](docs/performance.md).

The original Linux development build linked and its test suite passed. Tests cover path restrictions, lazy file listing, duplicate creation, binary rejection, Unicode round trips, external edits, a real PTY round trip and a headless GPUI window. The window test clicks project rows and tabs, enters Kotlin text, verifies the dirty-close guard, saves via button and shortcut, then checks the disk bytes. It does not validate macOS-specific dialogs, Metal presentation, actual pixel colors, accessibility, keyboard layout or display latency. Linux builds need GPUI native dependencies including X11, xkbcommon and fontconfig.

## Current boundaries

- Text files only, UTF-8 up to 8 MiB. Symlinks and common generated directories are omitted. External changes are checked on save, with a remaining race between the final check and rename. Save replaces the file with a sibling temporary file and preserves Unix permissions. Extended metadata and hard-link identity are not retained. No autosave or crash recovery. Do not use this as your only copy.
- One fixed-size 96×11 PTY per window, plain text screen with 1,000 history lines. No full color, terminal selection, IME or dynamic PTY resize yet. Only open trusted projects.
- Kotlin and Kotlin script syntax with Tree-sitter. No semantic language server, builds UI, agents, TUI or persistent workspace daemon yet. The sample is source-only. No Kotlin SDK is bundled.
- Model construction time printed on launch excludes first paint. No macOS performance targets are claimed.
