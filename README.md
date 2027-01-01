# Vulpin 🦊

![Vulpin — a native workspace for mobile development](docs/brand/vulpin/banner.png)

**Mobile development, with a small footprint and a fast start.**

Built in Rust with GPUI. Starting with **Kotlin, Android and Kotlin Multiplatform**. Flutter is a future direction. macOS first, developer preview.

[Get started](#get-started) · [Performance](#small-footprint-fast-start) · [Roadmap](#roadmap) · [Contribute](CONTRIBUTING.md)

![Vulpin Side Split with Trails Kotlin source, an ANSI terminal, and the floating action bar](docs/screenshots/trails-side-split-terminal.jpg)

<table>
  <tr><th>Gradle tasks</th><th>Iris color scheme</th></tr>
  <tr>
    <td><a href="docs/screenshots/trails-side-split-build.jpg"><img src="docs/screenshots/trails-side-split-build.jpg" alt="Build pane with a selected Trails Gradle task"></a></td>
    <td><a href="docs/screenshots/trails-side-split-iris.jpg"><img src="docs/screenshots/trails-side-split-iris.jpg" alt="Iris scheme in Preferences with the terminal open"></a></td>
  </tr>
</table>

## Small footprint. Fast start.

**113 MiB idle process-tree RSS. 0.57 s to an onscreen window.** Measured on an M1 Max Mac with 32 GB RAM.

| Same Trails project, MainActivity.kt open | Vulpin | Android Studio |
| --- | ---: | ---: |
| App RSS, median of 15 samples | **113.0 MiB** | 3,205.5 MiB |
| App + descendant processes, same samples | **113.0 MiB** | 3,896.7 MiB |
| Activity Monitor Memory, captured separately | **82.9 MB** | 2.65 GB |

Android Studio had completed Gradle sync and indexing. Vulpin was editing with no K2 or preview worker running. These are idle-state measurements, with different analysis capabilities active. Builds, previews and emulators add memory.

Warm launch median was **0.57 s onscreen** and **0.43 s registered** across five launches after the first. A separate Trails run measured **471 ms** median to the first captured frame showing Kotlin text and **23 ms** median from key-down to the rendered glyph. Cold-cache startup remains unmeasured. [Trails compositor measurements](docs/performance.md#trails-compositor-first-paint-and-typing--2027-01-01)

[Method and limitations](docs/performance.md#vulpin-and-android-studio--2026-12-31) · [Memory samples](docs/measurements/vulpin-vs-studio.csv) · [Startup samples](docs/measurements/vulpin-startup.csv) · [Side Split measurements](docs/performance.md#native-side-split-in-trails--2027-01-01)

## What works

- **Shared workbench** — a floating action bar, a resizable side area for tools, and agent review beside the source. Includes splits, breadcrumbs, project search, and a command palette.
- **Kotlin tooling** — compiler-backed definitions and callable usages, reviewed local and file-private function rename, live diagnostics and receiver completion.
- **Git** — staging, reviewed commits, worktrees, diffs, history, blame and text conflict resolution.
- **Build and run** — Gradle tasks, Android variants, compiler messages and detached emulators.
- **Compose preview** — a real Compose Multiplatform JVM render. Faster refresh is still being developed.
- **Agent access** — live unsaved snapshots and reviewed edits with stale-revision checks.
- **Terminal** — one resizable shell per window with ANSI colors, started on demand.

[User guide](docs/guide.md) · [Agent protocol](docs/adapter.md) · [Compose demo](examples/compose-preview/README.md) · [Verified milestones](docs/development.md)

## Get started

Install rustup and full Xcode, including the Metal Toolchain. The checkout pins its Rust version.

```sh
bash scripts/mac-check.sh
```

This tests, builds and ad-hoc signs `target/Vulpin.app`, then opens the Kotlin sample. To open your project from source, run the following.

```sh
cargo run --locked -- /absolute/path/to/project
```

JDK, Kotlin, Gradle and Android SDK tools are installed separately. Follow the [Trails walkthrough](examples/trails/README.md) for Android and KMP. Only run builds in trusted projects. There is no notarized installer yet.

Use **Preferences** or **Cmd+,** to choose System, Light, or Dark appearance and the Graphite, Blueprint, or Iris color scheme. See the [Preferences guide](docs/guide.md#preferences).

## Roadmap

- [x] Native editor, navigation, split panes and terminal.
- [x] Git workflows, worktrees and text conflict review.
- [x] Local agent adapter and reviewed edits.
- [x] Kotlin diagnostics, semantic completion and sync for Android variants and KMP Android/JVM main compilations.
- [x] Sample Android build, emulator deployment and Compose JVM preview.
- [x] Warm Compose preview refresh, a Layoutlib prototype and appearance preferences.
- [ ] Broader KMP, generated-code and refactoring support.
- [ ] More conflict types, multi-file agent review and client permissions.
- [ ] Accessibility memory reclamation and large-project latency checks.
- [ ] Device debugging, distribution and later Flutter support.

[Detailed roadmap](ROADMAP.md) · [Product scope](SPEC.md)

## Contribute

Help build Vulpin. Rust, GPUI, Kotlin, KMP, Android, accessibility, performance testing and documentation contributions are welcome. Bug reports and real project test cases help too.

Start with [CONTRIBUTING.md](CONTRIBUTING.md). The [architecture](docs/architecture.md) and [development log](docs/development.md) explain the current implementation.

## Preview limits

Kotlin and KMP coverage is incomplete. Compose Preview supports configured desktop JVM and Layoutlib prototypes. Accessibility-related memory retention remains open. No autosave or crash recovery yet. See the [guide](docs/guide.md#current-boundaries) for limits.

## License

A project license has not yet been selected. Dependency licenses remain with their authors.
