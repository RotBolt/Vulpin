# Performance evidence

## Workspace I/O · 2026-12-27

macOS 26.5.1, arm64, Rust 1.92.0, optimized with `rustc -O`. Run `bash scripts/workspace-bench.sh` from the root with Rust and Python 3. It compiles only the workspace library and a [standalone harness](../scripts/workspace-bench.rs). Fixtures live in a temporary directory under target and are removed on exit.

Each process writes an 8 MiB synthetic Kotlin text file. For each operation it warms up once, then times 31 iterations. The read includes UTF-8 validation and dropping the returned text. Save includes a snapshot copy, changing one trailing byte, writing, syncing, checking for a conflict and renaming. The harness verifies final bytes. It reports median and nearest-rank p95. On macOS Python collects peak RSS for the benchmark child only.

Three alternating pairs used the same harness, first with the library from `99bc8aa`, then with preallocated reads and streamed save checks. Each cell lists runs 1, 2 and 3.

| Metric | Original | Updated |
| --- | --- | --- |
| Warm read median, ms | 2.345 / 2.017 / 2.421 | 1.561 / 1.331 / 1.543 |
| Warm read p95, ms | 3.290 / 2.277 / 3.224 | 1.745 / 1.552 / 1.818 |
| Save median, ms | 11.359 / 11.338 / 11.829 | 9.838 / 10.000 / 9.960 |
| Save p95, ms | 13.245 / 12.296 / 12.349 | 10.715 / 10.416 / 10.377 |
| Process peak RSS, MiB | 532.84 / 534.84 / 534.86 | 25.72 / 25.72 / 25.73 |

This workload stresses repeated maximum-size files. Peak RSS is a high-water mark across the whole run, including setup and allocator effects. It cannot establish a leak, per-file cost, desktop memory, typing latency or startup time. The two changes were measured together.

## Desktop baseline pending

No desktop budgets have been established. Record commit, build profile, hardware, OS, toolchain, project revision and size, cache state, sample count, median and p95. Keep raw samples. Separate IDE cost from helpers and report process-tree totals, including shells, JVMs and workers. Note shared pages when summing RSS.

| Workload | Measure |
| --- | --- |
| Cold and warm launch | Process start through first presented usable window, with cache conditions specified. The existing window-model log stops before paint. |
| Idle | CPU and RSS after settling, then after opening and closing tools |
| Editing | Open-to-visible Kotlin text, key-to-frame latency, many tabs, retained memory after close |
| Indexing and Kotlin | Time to first correct result, completion and diagnostic latency, cancellation and peak memory |
| Git and worktrees | Status, diff and switch latency, concurrent tasks and incremental cost per worktree |
| Compose | Cold first render, warm edit-to-frame time, errors, worker memory after repeated refresh and close |
