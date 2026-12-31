# Working on Vulpin

Work directly in the user's checkout at `~/labs/strand` on macOS. Keep Vulpin independent of Starling and other personal or company projects. Preserve local changes.

## Start here

1. Read [SPEC.md](SPEC.md) for product decisions, [ROADMAP.md](ROADMAP.md) for priorities and the latest entry in the [development log](docs/development.md) for evidence and blockers.
2. Check `pwd`, `git status --short --branch` and `git log -5 --oneline`. Inspect the relevant source, tests and scripts before running or changing them. The original developer preview is `99bc8aa`. Work from the current checkout.
3. Pick the next verifiable change in scope. Resolve routine engineering choices independently. If one check is blocked, continue with independent work and record the gap.

## Decision ownership

- The user's current instructions take precedence. Keep approved product requirements and exclusions in [SPEC.md](SPEC.md). Label unconfirmed interpretations as proposals. Update the spec when a decision changes.
- This file owns engineering practice. [Architecture](docs/architecture.md) explains implementation boundaries and trade-offs. Code and tests establish what exists. A roadmap entry alone establishes no shipped behavior.
- Keep user-facing instructions in [README.md](README.md) accurate. Update the roadmap and log as work lands. Record reproducible measurements in [performance](docs/performance.md) and sourced observations in [research](docs/research.md). Keep transient machine state out of the spec.
- When these disagree, identify the discrepancy. Preserve the agreed goal, verify current behavior and correct the stale description. Never turn an accidental implementation detail into a permanent requirement.

## Engineering rules

- Rust first, macOS first. Use GPUI and GPUI Kit where practical. Prefer a maintained component after checking its license, startup cost, memory and platform support. Keep Cargo.lock reproducible.
- Keep project operations reusable by UI, CLI and agents. Keep GPUI types out of workspace logic. Introduce abstractions when a second use or a test needs one. Avoid a mandatory background daemon.
- Keep blocking work off the UI thread. Bound queues, caches and retained output. Cancel obsolete work and reject stale results. Measure before optimizing. Track the whole process tree for app memory.
- Protect user data. Resolve paths relative to the project, guard unsaved changes and conflicts, and preserve edits made during a save. Use disposable fixtures for destructive test cases. Never silently apply an agent edit to a newer buffer.
- Ship working behavior with meaningful tests and regression coverage. No simulated integrations, hardcoded demo results, invented benchmarks or mockups presented as runtime evidence.

## Verification

Run from the repository root. Review [the macOS script](scripts/mac-check.sh) before execution.

```sh
cargo fmt --check
cargo clippy --locked --all-targets --features ui-test -- -D warnings
cargo test --locked --features ui-test
bash scripts/mac-check.sh --build-only
```

The script repeats the tests, builds release and verifies an ad-hoc signed app. Omit `--build-only` to launch the Kotlin sample. For native changes inspect the running app, exercise the affected workflow and capture real screenshots where possible. Headless tests cannot establish macOS drawing, dialogs or latency.

If dependencies are unavailable, run the standard-library workspace suite separately. This skips the desktop, PTY and integration checks.

```sh
mkdir -p target
rustc --edition 2024 --test src/lib.rs -o target/workspace-tests
target/workspace-tests
```

Before a local commit, run formatting, lint and relevant tests, inspect the diff, and stage only related changes. Keep commits small. Report what ran, failures, actual measurements and commit IDs. When a check cannot run, state exactly what remains unverified.

## Autonomy and boundaries

Routine development in this checkout, development dependencies, tests, local builds, profiling, screenshots, local commits and parallel work on independent tasks are authorized. Keep going through implementation and verification within the requested scope. Ask only for missing permissions, genuinely manual checks, unresolved fundamental decisions or irreversible actions.

Do not push, publish, expose secrets, modify other projects, delete unrelated files or make destructive system changes without explicit approval. Avoid collecting sensitive data in screenshots, logs and fixtures.
