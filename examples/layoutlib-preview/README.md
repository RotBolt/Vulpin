# Android Layoutlib Compose preview

This fixture renders an Android composable on the host with Android Gradle Plugin 9.5.1, Compose Screenshot Testing 0.0.1-alpha16 and Layoutlib. The card reads its title and details from Android resources. Use JDK 21, Gradle 9.9.2 and an installed Android SDK with platform 36.

Open the folder in Vulpin. Choose **Tools → Preview → Render preview**. Change `trail_title` in `src/main/res/values/strings.xml`, save and render again. Each refresh runs a Gradle screenshot task with incremental Android build outputs.

For a CLI run, pass an absolute destination in a new temporary directory.

```sh
output=$(mktemp -d)
gradle -Dstrand.preview.output="$output/frame.png" :strandComposePreview
```

The adapter redirects the screenshot engine's recording arguments into temporary storage. It checks for exactly one frame and uses the project's compiled Android resources. It depends on the pinned AGP task and engine arguments, which are experimental. For supported versions and setup, see [Android screenshot testing with test suites](https://developer.android.com/studio/preview/compose-screenshot-testing-with-testsuites).
