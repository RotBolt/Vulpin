# Trails

Use this small two-module project to exercise Strand. The KMP module compiles common code for JVM and has two shared tests. The separate Android application packages a manifest-only debug APK. It has no launcher activity or dependency on the KMP module.

Tested on macOS arm64 with JDK 21, Gradle 9.9.2, Android SDK platform 36, Android Gradle Plugin 9.5.1 and Kotlin 2.3.20. Put the compatible Gradle executable on PATH and set JAVA_HOME and ANDROID_HOME. This sample does not ship a wrapper. The first build can download plugins, dependencies and SDK tools.

From the Strand root, open a disposable copy after building Strand.

```sh
sample=$(mktemp -d "$PWD/target/trails.XXXXXXXX")
cp -R examples/trails/. "$sample/"
target/release/strand "$sample" shared/src/jvmMain/kotlin/trails/Main.kt
```

1. Put the caret on `trailLabel` and press Cmd+B. The declaration lives in commonMain. Option+F7 lists three uses across jvmMain and commonTest.
2. Open Build with Cmd+0. Select `:shared:jvmTest` and choose **Run task**. Inspect the two results in `shared/build/test-results/jvmTest/`. Run `:app:assembleDebug` to create `app/build/outputs/apk/debug/app-debug.apk`.
3. In Main.kt change `lake.distanceKm` to `lake.name`, save and run `:shared:compileKotlinJvm`. Click the type mismatch in Problems. Replace `name` with `dis`, press Cmd+J, choose `distanceKm` and save. Rebuild.
4. Run the root task `trailReport`. It deliberately waits 60 seconds to exercise cancellation. Cancel after its first message, then start another task.
