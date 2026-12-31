# Trails

This Android app uses a Kotlin Multiplatform library with Android and JVM targets. Both targets run the same two shared tests. The demo and full flavors each define `edition` and `routes` in their own Edition.kt. Both call the same shared trail formatter and resolve the Android implementation of `platformLabel`. The shared `expect` declaration lives in a custom directory, `shared/src/contracts`. The two debug apps have distinct application IDs and can be installed together.

Tested on macOS arm64 with JDK 21, Gradle 9.9.2, Android SDK platform 36, Android Gradle Plugin 9.5.1 and Kotlin 2.3.20. Put the compatible Gradle executable on PATH and set JAVA_HOME and ANDROID_HOME. This sample does not ship a wrapper. The first build can download plugins, dependencies and SDK tools.

From the Vulpin root, open a disposable copy after building Vulpin.

```sh
sample=$(mktemp -d "$PWD/target/trails.XXXXXXXX")
cp -R examples/trails/. "$sample/"
target/release/vulpin "$sample" app/src/main/kotlin/org/example/trails/MainActivity.kt
```

1. Open Build with Cmd+0. In **Variants**, choose **Sync Gradle**. This executes the saved build scripts. Check that demoDebug lists the app, demo and androidMain roots under **Sources** and both commonMain and contracts under **Common**.
2. With Kotlin 2.3.20 installed, inspect `platformLabel()` in MainActivity.kt with Cmd+Option+K, then follow **Go to declaration** into androidMain. Select the shared JVM compilation, open `shared/src/jvmMain/kotlin/trails/Main.kt`, and inspect the same call. It resolves to the JVM implementation.
3. Select an app variant again. Open **Tools → Devices** and start a configured AVD or choose an online emulator. **Build & run** installs or updates `org.example.trails.demo`. Expect two walks. Under **Variants**, choose **Select & sync** for fullDebug. Repeat inspection and deployment. Expect `org.example.trails.full` and four walks. Stop a Vulpin-launched device from its original window.
4. In **Tasks**, run `:shared:jvmTest` and `:shared:testAndroidHostTest`. Inspect their reports under `shared/build/test-results/`. To exercise cancellation, run the root task `trailReport` and cancel after the first message. It normally waits 60 seconds.

To try semantic refactoring on the synced Android sample, place the caret on the local `line` function in MainActivity.kt. **Option+F7** lists its six calls. Press **Shift+F6**, enter `addTrailLine`, and review the seven edits before applying. Use **Cmd+Z** to undo the rename in one step.

To repeat the compiler and sync integration checks with a trusted disposable copy, run the following in the same shell. This does not start a device.

```sh
STRAND_K2_TEST=1 STRAND_TRAILS_TEST="$sample" cargo test --locked --features ui-test
```
