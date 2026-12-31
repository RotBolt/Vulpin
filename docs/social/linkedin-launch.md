# Vulpin launch post

Draft only. Nothing has been published.

## Post copy

I've been building Vulpin, a native workspace for mobile development in Rust.

I want opening a project and editing code to feel immediate. Compiler analysis, builds and devices should start when I need them, with clear resource costs.

I'm starting with Kotlin, Android and Kotlin Multiplatform. Flutter is a future direction.

Vulpin already runs on my Mac with split editors, Git worktrees, Kotlin diagnostics and completion, Gradle tasks, Android emulator deployment and a real Compose Multiplatform preview prototype.

It also gives external agents access to live, unsaved buffers. Edits require review, and a proposal is rejected if its source buffer changes.

A few measurements from my 32 GB M1 Max Mac:

• 113 MiB idle process-tree RSS for Vulpin.
• 0.57 seconds median warm launch to an onscreen window.
• Android Studio used 3,897 MiB process-tree RSS in the same-project idle comparison, after sync and indexing. Vulpin's compiler and preview workers were off.

The README includes Activity Monitor screenshots, raw samples and the method. Builds and emulators add memory, and startup timing doesn't include full project analysis.

It's still a developer preview. Faster Compose refresh, broader KMP support and accessibility memory retention are active work.

I'd love to build this with other people. Contributions in Rust, native UI, Kotlin, Android, KMP, testing and documentation are welcome. Real projects that expose rough edges would help a lot.

What would you most want to improve in your mobile development workflow?

#Rust #KotlinMultiplatform #AndroidDev #DeveloperTools #BuildInPublic

## Suggested media

1. [Native workspace](../screenshots/vulpin-editor.jpg).
2. [Vulpin memory](../screenshots/vulpin-memory.jpg).
3. [Android Studio memory](../screenshots/android-studio-memory.jpg).
4. [Vulpin banner](../brand/vulpin/banner.png), optional closing slide.

For a short recording, show opening a project, source navigation and a reviewed agent edit. Keep build and preview cuts labeled. The timing claim is warm window appearance, not cold startup or completed analysis.

Add the repository URL once it is public. A project license remains unselected. Older screenshots in the development log retain their original names.
