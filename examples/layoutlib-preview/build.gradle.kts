plugins {
    id("com.android.application") version "9.5.1"
    id("org.jetbrains.kotlin.plugin.compose") version "2.3.20"
}

android {
    namespace = "trails"
    compileSdk = 36
    defaultConfig { applicationId = "org.example.trailpreview"; minSdk = 26 }
    buildFeatures { compose = true }
    testOptions {
        unitTests.isIncludeAndroidResources = true
        screenshotTests.create("screenshotTest") {
            engineVersion = "0.0.1-alpha16"
            targetVariants.add("debug")
            dependencies {
                implementation("androidx.compose.ui:ui-tooling:1.7.2")
                implementation("com.android.tools.screenshot:screenshot-validation-api:0.0.1-alpha16")
            }
        }
    }
}

dependencies { implementation("androidx.compose.material:material:1.7.2") }

// AGP's standalone screenshot engine can render to a temporary reference
// directory. Use the validation task's read-only source inputs and redirect
// recording so the project's checked-in baseline images are untouched.
val previewOutput = providers.systemProperty("strand.preview.output")
val referenceSandbox = previewOutput.map { file(it).parentFile.resolve("layoutlib-reference") }
tasks.withType<Test>().configureEach {
    if (name == "testDebugScreenshotTestDefaultTestSuite" && previewOutput.isPresent) {
        outputs.upToDateWhen { false }
        doFirst {
            val refs = referenceSandbox.get()
            val removed = jvmArgumentProviders.removeAll {
                it.javaClass.name == "com.android.build.gradle.internal.testsuites.ScreenshotArgumentProvider"
            }
            check(removed) { "Unexpected AGP screenshot engine arguments" }
            val relative = projectDir.toPath().relativize(refs.toPath())
            systemProperty("PreviewScreenshotTestEngineInput.referenceImageDir", relative.toString())
            systemProperty("PreviewScreenshotTestEngineInput.projectRoot", projectDir.absolutePath)
            systemProperty("PreviewScreenshotTestEngineInput.TestOption.recordingModeEnabled", "true")
        }
    }
}
tasks.register("strandComposePreview") {
    dependsOn("testDebugScreenshotTestDefaultTestSuite")
    doFirst {
        check(previewOutput.isPresent) { "Set -Dstrand.preview.output to a PNG path" }
    }
    doLast {
        val frames = referenceSandbox.get().walkTopDown()
            .filter { it.isFile && it.extension == "png" }.toList()
        check(frames.size == 1) { "Expected one Android Layoutlib frame" }
        frames.single().copyTo(file(previewOutput.get()), overwrite = true)
        println("Rendered Android Compose with Layoutlib")
    }
}
