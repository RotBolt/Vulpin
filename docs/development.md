# Development log

Add the newest verified checkpoint first. Include the starting revision, changes, evidence, unresolved limits and next step. Use Git history for commit IDs.

## 2026-12-27 · Native Mac launch and keyboard editing

- Resumed from the uncommitted work on `99bc8aa`. Verified the I/O benchmark and committed the existing work as `8b03683` and `c0ff036`. The network recovered after retries. Installed Apple's Metal Toolchain using Xcode and verified `xcrun metal -v`. Rust 1.92 failed on GPUI's slice and string APIs. Pinned Rust 1.101.0 in `b8a1a10` without changing Cargo.lock.
- Added reusable buffer revision checks and save ownership in `41e2013`, desktop sampling in `b547a75`, navigation and Git in `ddacff3`, and UI integration in `2e1b9c6`. Regression tests caught a delayed editor event after save and a collision between GPUI Replace and Cmd+Shift+F. The editor now reconciles delayed events and handles project search at action capture.
- Passed formatting, locked all-target Clippy with warnings denied, locked debug and release builds, `bash scripts/mac-check.sh --build-only`, strict signature verification and `cargo test --locked --features ui-test -- --include-ignored` (18 library, 2 GPUI, 1 PTY). No remote changes.
- Used Computer Use on disposable copies. Verified [Kotlin highlighting](screenshots/strand-editor.jpg), keyboard navigation, unsaved search, [cross-file results](screenshots/strand-find.jpg), tab close, saves and [external conflict recovery](screenshots/conflict.jpg). Restored the expected fixture bytes and confirmed the retry saved the editor contents. The [Git panel and terminal](screenshots/strand-status.jpg) agreed on all three paths. Verified the shell cwd and that quitting ended it. Large Kotlin text opened and closing it restored the previous tab.
- [Performance](performance.md) records first editor timings, process trees, the retained RSS observation and inconsistent visibility when executing the bundle binary directly. Prefer Launch Services for interactive checks. Native dialogs, true cold start, display latency and repeated large-file retention remain open. [Kotlin and Compose research](research.md) records proposed backend experiments. Neither backend has run in Strand. Continue with the [roadmap](../ROADMAP.md#next-checks).

## 2026-12-27 · Mac checkout and workspace I/O

- Started from a clean main at `99bc8aa` in the local Strand checkout. Established [engineering instructions](../AGENTS.md), [product scope](../SPEC.md), [roadmap](../ROADMAP.md), [architecture](architecture.md), [performance evidence](performance.md) and [research](research.md).
- Verified macOS 26.5.1 arm64, Xcode 26.5 and Rust/Cargo 1.92.0. All three original library tests passed via rustc. The macOS script stopped at Cargo dependency resolution because index.crates.io did not resolve. Offline Cargo lacked gpui-kit. The Metal compiler reported a missing Metal Toolchain.
- Reproduced a misleading UTF-8 error when the disk contents changed to binary. Changed save conflict detection to compare raw bytes in bounded chunks. Preallocated bounded reads from the open file's size. Added tests for file-size limits and conflicts across chunk boundaries. All five library tests, formatting and direct workspace Clippy checks passed. Ran the optimized benchmark against the baseline and updated library in three alternating pairs.
- Full Cargo lint, PTY and GPUI tests, release bundle, native launch, screenshots, desktop startup and process-tree measurements remain pending. The session could write checkout files but could not create the Git index lock. Changes remain unstaged.
- Resume with the [Mac verification steps](../ROADMAP.md#next-checks). Inspect local changes before editing or committing. No new dependencies were introduced.
