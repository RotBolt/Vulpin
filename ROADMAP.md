# Vulpin delivery plan

[Product requirements](SPEC.md) govern scope. Phases may overlap when an experiment can retire a risk early. Consult the [development log](docs/development.md) before picking up work.

| Phase | State | Exit evidence |
| --- | --- | --- |
| 0 · Verify the Mac preview | Partial | Signed Vulpin bundle, native screenshots, same-project memory comparison, and Trails compositor timings for first editor paint and typing. Cold startup and physical display timing remain open |
| 1 · Engineering foundation | In progress | Living docs, macOS checks, reproducible benchmarks and reusable workspace services |
| 2 · Daily editing | In progress | Shared workbench, command palette, splits, search, breadcrumbs, recent tabs, PTY sizing, K2 definitions and callable usages, reviewed rename for local and file-private functions, public member completion, opt-in live diagnostics and persistent appearance preferences landed |
| 3 · Git and worktrees | In progress | Staging, commits, branches, worktrees, diffs, history, blame and text conflict resolution landed. Extend conflict coverage and measure concurrent worktrees |
| 4 · External agents | In progress | Local v1 client reads live state, proposes reviewed edits, rejects stale changes and runs cancellable worktree searches. Expand capability controls and task support |
| 5 · Android and KMP | In progress | Synced and built two Android flavors, verified Android and JVM expect/actual resolution, and ran shared tests across both targets. Warm Compose JVM refresh and Layoutlib resource rendering verified |

## Next checks

1. Extend the [Trails compositor measurements](docs/performance.md#trails-compositor-first-paint-and-typing--2027-01-01) to cold startup and typing during active builds or analysis. Verify native Open Project and New File panels on macOS after the [dialog workflow and safety tests](docs/development.md#2027-01-01--open-project-and-new-file-dialogs). Repeat the [matched retention experiment](docs/performance.md#matched-accessibility-runs--2026-12-30) with increasing line counts and test an accessibility-preserving way to reclaim unused table capacity.
2. The [narrow split regression](docs/development.md#2027-01-01--vulpin-naming-and-narrow-editor-splits) covers repeated split, switch, close and reopen cycles with large files and deep paths. Extend retention measurement to longer sessions and evaluate cross-compilation references and atomic multi-file rename.
3. Test modify/delete and rename conflicts on disposable worktrees before extending the text resolver. Measure simultaneous worktree tasks under load.
4. Evaluate per-client permissions, multiple outstanding snapshots and atomic multi-file review. Expose source queries and diagnostic snapshots before authorizing any build execution through the adapter.
5. Exercise multiple flavor dimensions, generated resources and custom Gradle publications. Expand preview discovery and test additional KMP targets. Test Android compilation cancellation, emulator disconnects during install, worker teardown and horizontal output scrolling on a trackpad.

## Early feasibility work

The [Shared workbench direction](docs/design/direction.md) is now the native shell. Extend review to multiple edits and check the layout across larger worktrees.

The [Working canvas review experiments](docs/design/review-experiments.md) propose source-anchored review for small patches and an evidence sequence for longer tasks. Compare a reversible native slice against the current review with a real Trails diagnostic before selecting a default.

The selected [Side Split design](docs/design/working-canvas-study.html) is implemented in the native GPUI shell, with a narrow-window fallback and the existing shared PTY. Continue measuring physical display latency and whole-tree memory on larger projects.

The [Trails performance follow-up](docs/performance.md#shared-workbench-startup-and-typing-follow-up--2027-01-01) measured the initial file prefetch, idle memory with the window onscreen, and typing through the editor frame callback. The typing sample covers a small file with live analysis off.

Compare the K2 worker with language-server results for large Android and KMP projects. Measure latency and retained memory across many edited files. Exercise previews across multiple files, Android themes and resource qualifiers. Measure warm Layoutlib rendering separately from Gradle. See [research](docs/research.md).

## Future mobile stacks

Explore Flutter and Dart integration after strengthening the Kotlin, Android and KMP foundation. This is a future direction, with no Flutter tooling implemented or delivery date committed.
