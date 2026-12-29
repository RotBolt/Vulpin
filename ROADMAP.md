# Strand delivery plan

[Product requirements](SPEC.md) govern scope. Phases may overlap when an experiment can retire a risk early. Consult the [development log](docs/development.md) before picking up work.

| Phase | State | Exit evidence |
| --- | --- | --- |
| 0 · Verify the Mac preview | Partial | Locked build, tests, signed local bundle, real launch and screenshots, startup and process-tree baseline |
| 1 · Engineering foundation | In progress | Living docs, macOS checks, reproducible benchmarks and reusable workspace services |
| 2 · Daily editing | In progress | Command palette, two resizable editor panes, search and live PTY sizing landed. Improve tabs, breadcrumbs and Kotlin analysis |
| 3 · Git and worktrees | In progress | Staging, commits, branches, worktrees, dedicated diffs and file history landed. Add repository history, blame and conflict resolution |
| 4 · External agents | Planned | An external adapter reads live state, proposes changes, rejects stale edits and runs a cancellable worktree task |
| 5 · Android and KMP | Planned | Discover, build, test and run a real project, manage detached devices and benchmark a working Compose preview |

## Next checks

1. Measure first paint, input latency and native open/create dialogs. Compare longer large-file runs with and without an accessibility client to characterize the [retained node table](docs/performance.md#repeated-editor-closes--2026-12-29).
2. Improve tab navigation and breadcrumbs for deep Kotlin source paths. Test repeated split and close cycles with large files and narrow windows.
3. Add repository history and blame with a path back to each patch. Exercise simultaneous tasks and measure worktree resource use under load.
4. Connect versioned workspace snapshots to an external client and test review against concurrent edits and reopened files.

## Early feasibility work

Evaluate Kotlin analysis on Android variants and shared KMP source sets. Record licensing, correctness, startup time and retained memory. Separately render a real Compose edit twice, then repeatedly, and check for retained workers or classloaders. See [research](docs/research.md). Neither technology choice is settled.
