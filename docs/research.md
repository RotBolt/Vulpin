# Developer workflow research

## Working canvas review experiments

The [review experiments](design/review-experiments.md) apply public design-critique skills from Humbleteam, Paul Bakaus, and Matt D. Smith to the same Trails task. The study records what changed in each treatment, why inline review is the leading option for small edits, and how to repeat the comparison.

## Workspace tools and visual design · 2027-01-01

The [workspace design study](design/workspace-research.md) records JetBrains' Islands process, accessible short-form design lessons, the limitations of the Instagram research, and three proposals for making Vulpin's tools discoverable. The [interactive Trails comparison](design/workspace-concepts.html) covers editing, build and deploy, Git, language tools, preview, terminal, and agent review.

Initial review on 2026-12-27. These public reports suggest experiments. Counts describe the linked sample only. Severity is a Strand prioritization judgment. Version-specific and resolved issues remain useful regression cases.

| Workflow and evidence | Frequency signal | Impact | Strand experiment |
| --- | --- | --- | --- |
| Opening large KMP projects. [IDEA-395115](https://youtrack.jetbrains.com/issue/IDEA-395115) reports repeated graph traversal after sync. [KTIJ-41694](https://youtrack.jetbrains.com/issue/KTIJ-41694) describes repeated native declaration refreshes. | Two distinct reports of redundant project-wide work | High. Editing and analysis readiness can diverge. | Measure time to editable text separately from time to accurate symbols. Count graph visits as module count doubles. |
| Android variant import. [Kotlin LSP #291](https://github.com/Kotlin/kotlin-lsp/issues/291) reports compilation and code generation across inactive variants. | One report with Gradle task detail | High. Import can trigger work a developer never requested. | Trace tasks on a flavored app. Verify the selected variant, generated symbols and cancellation before choosing a backend. |
| Shared UI preview discovery. [Compose #5070](https://github.com/JetBrains/compose-multiplatform/issues/5070) and [#5078](https://github.com/JetBrains/compose-multiplatform/issues/5078) document annotation and source-set confusion. [Android #422373442](https://issuetracker.google.com/issues/422373442) documents a fixed KMP rendering failure. | One linked discussion pair and one separate Android report | High. Developers may move previews away from the code or lose previews entirely. | Exercise commonMain and androidMain in separate fixtures. Distinguish missing annotation support from classpath failures. |
| Repeated preview edits. [Android #278783531](https://issuetracker.google.com/issues/278783531) records a fixed slowdown. [Android #566451352](https://issuetracker.google.com/issues/566451352) describes retained classloaders and memory exhaustion. | Two reports across different versions and failure modes | High. Long sessions may degrade or require a restart. | Repeat edit, render, close cycles. Record warm p95, retained memory, workers and classloaders before and after close. |

For each follow-up, record the source and versions, affected workflow, independent reports, reproduction result and a measurable acceptance check. Do not infer current tool quality from historical reports alone.

## Kotlin JVM compiler inputs · 2026-12-31

Kotlin Gradle compiler options are layered from the extension through the target to the compilation task, where overrides can apply. The sync model reads `jvmTarget` from the selected task and passes it to K2. A Compose 1.10.3 regression test checks that a JVM 17 compilation resolves inline calls from JVM 11 dependencies. [Kotlin Gradle compiler options](https://kotlinlang.org/docs/gradle-compiler-options.html#how-to-define-options)

## Kotlin and Compose feasibility · 2026-12-27

These are proposed experiments. The local source queries below leave the language-server and renderer evaluations open.

**Kotlin.** Try a separately installed [JetBrains Kotlin LSP](https://github.com/Kotlin/kotlin-lsp#supported-features) on demand. The alpha server lists Gradle KMP support and labels Android Gradle Plugin support experimental. The [weekly builds](https://github.com/Kotlin/kotlin-lsp/blob/main/RELEASES.md) include a standalone macOS arm64 archive with a checksum (271.3588.0 at review). JetBrains describes [free direct use for Kotlin](https://blog.jetbrains.com/idea/2026/08/intellij-idea-goes-lsp/). The [public source license](https://github.com/Kotlin/kotlin-lsp/blob/main/LICENSE.txt) is Apache-2.0, but the [server includes proprietary components](https://github.com/Kotlin/kotlin-lsp#project-status). Review the exact binary's terms before bundling.

On a disposable flavored Android app with a KMP dependency, request completion and definitions for generated resources and an `expect` declaration. Switch variants and verify that inactive symbols disappear. Introduce and correct an error in an unsaved buffer, checking that diagnostics match its revision. Record cold time to the first correct answer, Gradle tasks, warm latency, cancellation and process-tree memory through shutdown.

**Compose.** Use [Google's Gradle-only screenshot workflow](https://developer.android.com/studio/preview/compose-screenshot-testing) as a reference on a disposable Android fixture. The documented `0.0.1-alpha16` setup uses a dedicated screenshot source set and `./gradlew updateDebugScreenshotTest`. It runs [Layoutlib on the host](https://developer.android.com/training/testing/ui-tests/screenshot) and excludes non-Android KMP targets. Test a shared composable through its Android target separately. The [Apache-2.0 AOSP renderer source](https://android.googlesource.com/platform/tools/base/+/9cb9624c6705d5dea3dce0a272dfd51d03c9fb0f/standalone-render/lib/src/com/android/tools/render/Renderer.kt) shows how preview metadata, module class loading and render errors fit together. Bundling the runtime and its dependencies needs a separate license review.

Compare the reference pixels with a reusable worker fed incrementally compiled classes and variant resources. Change a visible color, check the affected pixels, then introduce a compile error and recover. Reject obsolete frames. Separate cold startup from warm edit-to-frame p95 over 30 changes, counting full builds, retained classloaders and process-tree RSS after close.

**Local prerequisites.** On this Mac, `kotlinc -version` reported 2.3.20 and `gradle --version` reported 9.4.1 on JDK 21.0.9. Check `JAVA_HOME` during discovery because `/usr/libexec/java_home -V` found no runtime here. Android SDK platforms 33 through 37 were present. Neither `kotlin-lsp` nor `intellij-server` was on PATH. The current Kotlin sample has no Gradle wrapper, Android module or Compose source.

## Kotlin source navigation · 2026-12-30

The locked Tree-sitter 0.27.3 and tree-sitter-kotlin-sg 0.4.1 crates both declare MIT in their Cargo manifests. GPUI Kit already uses them. Making them direct optional dependencies enabled the [source query service](../src/kotlin.rs) without a JVM or a separate index. On the [Trails fixture](../examples/trails/README.md) it found the shared declaration and all three calls, recognized an incomplete property prefix in a live buffer and flagged a missing brace. Gradle supplied the actual String-to-Int error. See [measurements](performance.md#kotlin-and-gradle--2026-12-30).

This is a baseline for evaluating the separately installed language server. The parser can find same-named declarations in unrelated source sets, cannot see dependency classes and can underline an entire malformed declaration. The small fixture exercises KMP on JVM and an independent Android app. It leaves generated resources, platform-specific resolution and shared Android dependencies untested.

## K2 and Android variants · 2026-12-31

The installed Homebrew Kotlin distribution reports `2.3.20-release-208` in `libexec/build.txt` and ships Apache License 2.0 in `license/LICENSE.txt`. The build includes Strand's [frontend helper](../src/compiler/StrandK2.java) as source. It uses a separately installed compiler and JDK. Internal FIR APIs and a reflective lookup for a Kotlin-mangled getter make version compatibility a risk. No Kotlin distribution or Android SDK is redistributed.

The [Trails checks](../src/sync.rs) resolved a shared Kotlin function for both Android flavors. The [compiler tests](../src/compiler/tests.rs) resolved an overloaded call changed in memory. On a clean fullDebug sync Gradle ran only the model task. The two Editions resolved to different source files and produced different [device results](development.md#2026-12-31--compiler-inspection-variant-sync-and-android-deployment). The [observed response times](performance.md#k2-and-android--2026-12-31) suit explicit inspection. Test a persistent worker or language server separately before considering continuous diagnostics. Generated resources, compiler plugins and multiple dependent modules with different visibility rules remain open.

## Compose JVM preview and warm K2 · 2026-12-31

The [sample](../examples/compose-preview/README.md) uses Compose Multiplatform 1.10.3 and Skiko to run a project-configured composable in an offscreen scene. It applies the Kotlin Compose compiler plugin at the Kotlin version. The signed Mac app displayed two different frames from a source edit and surfaced a real compiler error through Problems. The JVM prototype supports shared Compose UI. Android resource, theme and activity compatibility need a separate Layoutlib trial.

K2 now queries the FIR scope of an inferred receiver for public members. It also reuses the frontend and classpath for repeated queries, while changed sources conservatively invalidate the resolved compilation. The [measurements](performance.md#warm-k2-and-compose-preview--2026-12-31) separate model reuse, changed-source analysis, rendering and Gradle time. Per-file FIR updates and a persistent Compose renderer remain open.


## Warm Compose worker and Android Layoutlib · 2026-12-31

The desktop experiment compiles a declared Kotlin file with the matching Compose compiler plugin and renders through an already loaded Compose Multiplatform runtime. Dependency resolution and worker compilation run in Gradle at startup. The worker drops each frame's scene and classloader and expires after a bounded request count or idle interval. The [Compose compiler guide](https://kotlinlang.org/docs/compose-compiler-migration-guide.html) documents matching the compiler plugin to the Kotlin version.

The Android experiment uses AGP 9.5.1's host-side screenshot test suite and Layoutlib 16.1.0. It verifies Android resource lookup from compiled resources and redirects engine recording to the private output directory. The adapter relies on pinned experimental engine arguments. [Android's test suites guide](https://developer.android.com/studio/preview/compose-screenshot-testing-with-testsuites) describes the underlying host-side test lifecycle and variant setup. No Layoutlib runtime or JVM is bundled with Vulpin.

## Android KMP publications and common source roots · 2026-12-31

The Android KMP Gradle plugin provides a single Android library target. In Trails, the application selected its `androidApiElements` publication, while the JVM compilation used Kotlin/JVM. Vulpin now uses the selected compile dependency edge to choose the library's sources. The configured `src/contracts` directory participates in common code even though its name contains no Kotlin source-set convention. The actual implementations resolved to distinct files with zero compiler diagnostics. See the [Android KMP plugin guide](https://developer.android.com/kotlin/multiplatform/plugin).
