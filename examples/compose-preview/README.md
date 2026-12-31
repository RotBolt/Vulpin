# Trail card Compose preview

This Gradle JVM project renders a real Compose Multiplatform composable offscreen with Skia. The task runs with JDK 21 and was tested with Gradle 9.9.2, Kotlin 2.3.20 and Compose 1.10.3 on macOS arm64.

Open this folder in Vulpin. Choose **Build → Preview → Render preview**. Open `src/main/kotlin/trails/TrailCard.kt`, change **Mirror Lake** to **Cedar Falls**, save and render again. Preview uses saved source and opens Build Problems when compilation fails.

For a CLI run from this folder use `gradle :strandComposePreview`. The task writes `build/preview.png` by default. It uses `-Dstrand.preview.output=/absolute/path.png` when Vulpin provides a private output path. A project's root `:strandComposePreview` task can render any composable available to its desktop JVM source set. Configure it only in a trusted project.

The prototype renders a still frame. Each explicit refresh uses Gradle to compile as needed and starts a rendering JVM. Android-only APIs, automatic discovery of annotated previews and interactive previews are outside the prototype.
