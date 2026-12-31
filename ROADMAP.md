# Strand delivery plan

[Product requirements](SPEC.md) govern scope. Phases may overlap when an experiment can retire a risk early. Consult the [development log](docs/development.md) before picking up work.

| Phase | State | Exit evidence |
| --- | --- | --- |
| 0 · Verify the Mac preview | Partial | Locked build, tests, signed local bundle, real launch and screenshots, startup and process-tree baseline |
| 1 · Engineering foundation | In progress | Living docs, macOS checks, reproducible benchmarks and reusable workspace services |
| 2 · Daily editing | In progress | Command palette, splits, search, breadcrumbs, recent tabs, PTY sizing, Kotlin source navigation and K2 inspection landed. Evaluate semantic completion and refactoring |
| 3 · Git and worktrees | In progress | Staging, commits, branches, worktrees, diffs, history, blame and text conflict resolution landed. Extend conflict coverage and measure concurrent worktrees |
| 4 · External agents | In progress | Local v1 client reads live state, proposes reviewed edits, rejects stale changes and runs cancellable worktree searches. Expand capability controls and task support |
| 5 · Android and KMP | In progress | Synced two Android flavors, inspected a shared Kotlin dependency, built and launched both apps on an API 36 emulator. Benchmark a working Compose preview |

## Next checks

1. Measure first paint, input latency and native open/create dialogs. Repeat the [matched retention experiment](docs/performance.md#matched-accessibility-runs--2026-12-30) with increasing line counts and test an accessibility-preserving way to reclaim unused table capacity.
2. Test repeated split, switch and close cycles with large files, deep paths and narrow windows. Check visibility of the active file and keyboard focus.
3. Test modify/delete and rename conflicts on disposable worktrees before extending the text resolver. Measure simultaneous worktree tasks under load.
4. Evaluate per-client permissions, multiple outstanding snapshots and atomic multi-file review. Expose source queries and diagnostic snapshots before authorizing any build execution through the adapter.
5. Exercise multiple flavor dimensions, generated resources, expect/actual resolution and custom project dependency mappings. Test Android compilation cancellation, emulator disconnects during install, worker teardown and horizontal output scrolling on a trackpad.

## Early feasibility work

Compare the one-shot K2 frontend with language-server results for large Android and KMP projects. Record licensing, correctness, startup time and retained memory. Separately render a real Compose edit twice, then repeatedly, and check for retained workers or classloaders. See [research](docs/research.md).
