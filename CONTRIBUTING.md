# Contributing to Vulpin

Help build a native development tool for Kotlin and Android. Contributions to editing, accessibility, compiler integration, Gradle, Git, agent workflows, testing and documentation are welcome.

## Where to start

Read the [roadmap](ROADMAP.md), [product scope](SPEC.md) and [engineering instructions](AGENTS.md). The [development log](docs/development.md) records what has actually been tested. The [architecture](docs/architecture.md) explains the current boundaries.

Useful first contributions include reproducing a keyboard or accessibility problem, improving a diagnostic, documenting setup on another Mac, or adding a small regression test for a reported bug. Larger compiler, Compose or extension changes benefit from a short design discussion first.

## Local development

Install rustup and full Xcode on macOS. The checkout pins its Rust toolchain. Build and run against the small included sample.

```sh
cargo run --locked -- examples/learning src/Partition.kt
```

Before submitting code, run the repository checks.

```sh
cargo fmt --check
cargo clippy --locked --all-targets --features ui-test -- -D warnings
cargo test --locked --features ui-test
bash scripts/mac-check.sh --build-only
```

Use disposable projects for saves, staging, merges, worktree cleanup and agent edits. For native UI changes, exercise the signed app on macOS and attach a screenshot or a short recording. Headless checks cannot establish drawing or keyboard behavior on a real Mac.

## Changes and reports

Keep a contribution focused on one behavior. Explain the problem, the resulting behavior and the checks you ran. Update user instructions when a command or workflow changes. Include macOS, Rust and relevant JDK, Kotlin, Gradle or SDK versions when reporting a failure.

Never include credentials, private source code, personal paths from another person's machine or sensitive screenshots in a report. Sanitize logs before sharing them.

A project license has not yet been selected. Contribution licensing terms will be documented with that decision.
