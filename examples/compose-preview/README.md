# Trail card Compose preview

This Gradle JVM project renders a Compose Multiplatform composable offscreen with Skia. It was tested on macOS arm64 with JDK 21, Gradle 9.9.2, Kotlin 2.3.20 and Compose 1.10.3.

Open this folder in Vulpin and choose **Build → Preview → Render preview**. Enable **Auto** in a trusted workspace to update after saving. Change **Mirror Lake** in `src/main/kotlin/trails/TrailCard.kt` to **Cedar Falls** and save. Preview retains the previous frame while it compiles. Compiler messages appear in **Problems** or **Output**.

To inspect the preview factory, place the caret in `previewContent` and press **Cmd+Option+K**. Choose **Sync & inspect** on first use. The Kotlin tab shows the type and diagnostics. Place the caret on the `TrailCard()` call and press **Cmd+B** to jump to its declaration. The sample targets JVM 17 in both Gradle and the preview worker.

`vulpin-preview.json` opts the project into the warm worker. Its `source` entry selects one self-contained Kotlin file and `bootstrapInputs` lists saved project files that require rebuilding the launcher when changed. The Gradle `:strandComposePreviewWorker` task resolves dependencies and writes the Java launcher into a private session directory. Subsequent refreshes compile the selected file in the worker. The sample worker calls `trails.TrailCardKt.previewContent()` and renders a 480 × 238 frame.

The regular `gradle :strandComposePreview` task remains available for CLI use. It writes `build/preview.png` by default. Projects without the worker manifest use the root preview task with `-Dstrand.preview.output=/absolute/path.png`. Use the [Layoutlib fixture](../layoutlib-preview/README.md) for Android resource rendering.
