# Vulpin product specification

Vulpin, previously developed as Strand, is an independent native workspace for mobile development, starting with Kotlin, Android and Kotlin Multiplatform (KMP). A developer should be able to open a large project, start editing promptly and stay responsive while builds, analysis and agent tasks run. Humans and external agents share workspace operations, including access to unsaved state.

Flutter and other mobile stacks are future expansion directions. Current implementation and verification focus on Kotlin, Android and KMP workflows.

This document records product commitments. The [roadmap](ROADMAP.md) tracks delivery, the [development log](docs/development.md) records verification and [AGENTS.md](AGENTS.md) governs repository work.

## Starting point

The v0.1.0 snapshot at `99bc8aa` implements local project windows, lazy folder enumeration, file creation, tabs, Kotlin and Kotlin script syntax highlighting, line numbers, folding, explicit saves, dirty-close protection and a basic PTY terminal. It is a developer preview. See [README.md](README.md) for limits. The requirements below describe the intended product. A Kotlin grammar alone provides no semantic analysis or build support.

## Product constraints

- **Native desktop.** Start on macOS with Rust, GPUI and GPUI Kit. Reuse mature components and call platform tooling where useful. No Electron or browser shell. Keep UI, workspace logic and platform services separable. Keep Vulpin independent of Starling.
- **Responsiveness.** Minimize cold and warm startup, idle memory and typing latency. Defer expensive services until needed. Prefer incremental work, virtualized views, bounded caches, cancellation and backpressure. Avoid redundant processes, allocations and buffer copies. Set numerical budgets from repeatable measurements of the entire application and its helpers.
- **Interaction.** Use familiar JetBrains-style shortcuts, compact toolbars, readable typography, consistent icons, visible focus, light and dark themes, resizable panels and collapsible tool windows. Keep code central. Use subtle motion. Avoid dashboard cards, decorative widgets, excessive rounding and gradients.
- **Safety.** Preserve human edits across tab changes, failures and concurrent operations. Show conflicts and allow recovery. Never overwrite unsaved human work silently. Make long-running operations observable and cancellable.

## Editing and navigation

Open Android and KMP projects without waiting for indexing or Gradle. Support Kotlin and Kotlin scripts, syntax highlighting, line numbers, gutter, folding, tabs, split views, breadcrumbs and Git change indicators. Provide undo/redo, find/replace, project search, multiple cursors and a command palette. Keep the terminal scoped to its workspace.

Keep the folder tree in an optional left sidebar. Git, Build, Kotlin, Devices, Preview and Terminal open in a shared side pane from the floating action bar independently of the tree. Narrow windows stack tools below the editor. Agent proposals open beside the editor when space permits and use a stacked view in narrower windows.

Tool areas use the available workspace and resize without interrupting a tool session. Keep the floating action bar for access. Terminal uses a normal PTY shell with its prompt in the terminal surface. Preferences offer color schemes independently of the system, light, and dark appearance setting.

Provide definition and usage lookup, symbol navigation, diagnostics, completion, refactoring and contextual actions. Load language intelligence on demand. Evaluate existing Kotlin language servers and analysis tooling against real Android and KMP projects, licensing, accuracy, resource use and limitations before choosing an implementation. Editing must remain useful if analysis fails.

## Shared workspace and agents

Expose structured, versioned operations to native UI, CLI and programmatic clients. An agent must be able to inspect the same live state without simulating input or reading pixels.

| Area | Required capabilities |
| --- | --- |
| Workspace | Metadata, project tree, open files, unsaved contents, revisions, cursor positions and selections |
| Code | Diagnostics, definitions, references, search results and proposed changes |
| Execution | Builds, tests, Compose previews, devices, progress, cancellation and history |
| Version control | Git status, diffs and worktree management |

Start with external agents and native adapters. Show small edits as inline proposals with explicit review, accept and reject actions. Check the buffer revision again when applying. Reject stale edits and use atomic transactions where practical. Isolate larger tasks in Git worktrees. Surface progress, history and cancellation in a collapsible agent window and contextual actions. Chat is secondary.

## Git and worktrees

Support Git only for the MVP. Use the Git index for staging and unstaging. Show branch, changed files, branch creation and switching, commits, history, file history, blame and conflict resolution. Offer unified and side-by-side textual diffs with intraline highlights and hunk navigation. Kotlin semantic differences may supplement text when supported. Expose the same operations to agents.

Create managed worktrees in centralized storage outside project directories. Discover and switch worktrees, including opening one in its own window. Scope buffers, terminals, builds and agent tasks independently. Display tasks and resource usage. Share expensive services only where isolation is preserved. Protect uncommitted changes during cleanup. Exclude worktree-to-worktree comparison.

## Android, KMP and devices

Discover Gradle projects, modules, build variants, KMP source sets and Android/iOS targets. Discover the Android SDK, configure JDKs and support run configurations, build, run, tests, streaming output, navigable compiler errors and cancellation. Keep Gradle separate from the IDE where practical. Avoid unnecessary sync and background builds.

Use ADB and native platform tools. Launch and manage Android Emulator, experimental ApkSim and iPhone Simulator in detached windows for the MVP. Explore lightweight linked controls and later embedding for Android Emulator and ApkSim. No Maestro or Appium runtime dependencies.

## Compose previews

Render real Compose code independently of Android Studio. The target is sub-second warm incremental refresh with low memory use and shared programmatic access. Measure cold initialization separately. Avoid a full build per edit. Prototype Layoutlib, incremental compilation and worker reuse before choosing a renderer. Require a working spike that changes rendered output after an edit, reports errors and measures time and retained memory. Static images cannot satisfy this requirement.

## Extensions

Support declarative manifests, capability-based permissions, lazy activation, commands, contextual actions, agent skills, native adapters, workspace integrations and custom workflows. Avoid a heavy always-on runtime. Prioritize external harnesses. Manifest format, transport, permission granularity and runtime isolation remain open decisions.

## Acceptance scenarios

1. Edit a Kotlin file, switch tabs and return. Save while typing. Only the saved revision can become clean. A conflicting external write leaves both the disk change and the user's buffer recoverable.
2. Read an unsaved selection through the workspace interface. Change it before accepting a proposal. The stale proposal must fail without modifying the buffer.
3. Stage a hunk and check the result with Git. Run a larger task in a worktree. Its shell and build target that worktree and cleanup detects uncommitted changes.
4. Cancel an Android build while editing. Retain output and navigable errors. A subsequent build can start without restarting the IDE.
5. Change a composable in a supported source set. A real preview reflects the edit. Report warm refresh separately from startup, with the rendering worker included in memory measurements.
