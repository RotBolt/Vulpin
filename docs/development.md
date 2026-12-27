# Development log

Add the newest verified checkpoint first. Include the starting revision, changes, evidence, unresolved limits and next step. Use Git history for commit IDs.

## 2026-12-27 · Mac checkout and workspace I/O

- Started from a clean main at `99bc8aa` in the local Strand checkout. Established [engineering instructions](../AGENTS.md), [product scope](../SPEC.md), [roadmap](../ROADMAP.md), [architecture](architecture.md), [performance evidence](performance.md) and [research](research.md).
- Verified macOS 26.5.1 arm64, Xcode 26.5 and Rust/Cargo 1.92.0. All three original library tests passed via rustc. The macOS script stopped at Cargo dependency resolution because index.crates.io did not resolve. Offline Cargo lacked gpui-kit. The Metal compiler reported a missing Metal Toolchain.
- Reproduced a misleading UTF-8 error when the disk contents changed to binary. Changed save conflict detection to compare raw bytes in bounded chunks. Preallocated bounded reads from the open file's size. Added tests for file-size limits and conflicts across chunk boundaries. All five library tests, formatting and direct workspace Clippy checks passed. Ran the optimized benchmark against the baseline and updated library in three alternating pairs.
- Full Cargo lint, PTY and GPUI tests, release bundle, native launch, screenshots, desktop startup and process-tree measurements remain pending. The session could write checkout files but could not create the Git index lock. Changes remain unstaged.
- Resume with the [Mac verification steps](../ROADMAP.md#next-checks). Inspect local changes before editing or committing. No new dependencies were introduced.
