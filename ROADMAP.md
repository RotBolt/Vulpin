# Strand delivery plan

[Product requirements](SPEC.md) govern scope. Phases may overlap when an experiment can retire a risk early. Consult the [development log](docs/development.md) before picking up work.

| Phase | State | Exit evidence |
| --- | --- | --- |
| 0 · Verify the Mac preview | Partial | Locked build, tests, signed local bundle, real launch and screenshots, startup and process-tree baseline |
| 1 · Engineering foundation | In progress | Living docs, macOS checks, reproducible benchmarks and reusable workspace services |
| 2 · Daily editing | Planned | Keyboard-driven file navigation, find/replace and project search, improved explorer, tabs and PTY, tested Kotlin analysis |
| 3 · Git and worktrees | Planned | Stage, commit, branch, inspect diffs and safely manage isolated worktrees against real Git fixtures |
| 4 · External agents | Planned | An external adapter reads live state, proposes changes, rejects stale edits and runs a cancellable worktree task |
| 5 · Android and KMP | Planned | Discover, build, test and run a real project, manage detached devices and benchmark a working Compose preview |

## Next checks

1. Restore crates.io access or use a populated Cargo cache and verify the Xcode Metal compiler. Run the [macOS checks](AGENTS.md#verification). Resolve actual compiler and native issues before marking the desktop validated.
2. Launch on a disposable copy of the sample. Check keyboard focus, Kotlin colors, dialogs, edit/save/conflict handling, terminal cwd and shell lifetime. Capture the app window and record [performance](docs/performance.md).
3. Move buffer revision and save completion decisions out of the window incrementally. Test an edit arriving during save, an unsuccessful write and a stale proposal. Preserve the editor's text storage.
4. Add fast file navigation, then cancellable project search that includes unsaved buffers. Exercise a large tree and stale results when the query changes.

## Early feasibility work

Evaluate Kotlin analysis on Android variants and shared KMP source sets. Record licensing, correctness, startup time and retained memory. Separately render a real Compose edit twice, then repeatedly, and check for retained workers or classloaders. See [research](docs/research.md). Neither technology choice is settled.
