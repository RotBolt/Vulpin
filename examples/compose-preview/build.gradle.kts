plugins {
    kotlin("jvm") version "2.3.20"
    id("org.jetbrains.kotlin.plugin.compose") version "2.3.20"
    id("org.jetbrains.compose") version "1.10.3"
}

java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

dependencies {
    implementation(compose.desktop.currentOs)
}

tasks.register<JavaExec>("vulpinComposePreview") {
    group = "verification"
    description = "Render the trail card into the requested PNG file"
    classpath = sourceSets.main.get().runtimeClasspath
    mainClass.set("trails.RenderKt")
    maxHeapSize = "512m"
    systemProperty("java.awt.headless", "true")
    val png = providers.systemProperty("vulpin.preview.output")
        .orElse(layout.buildDirectory.file("preview.png").map { it.asFile.absolutePath })
    doFirst { args(png.get()) }
}

// The editor starts this isolated worker after Gradle resolves its dependencies.
val previewWorker = sourceSets.create("previewWorker")
val rendererPlugin = configurations.create("rendererPlugin") {
    isCanBeConsumed = false
    isTransitive = false
}
configurations[previewWorker.implementationConfigurationName]
    .extendsFrom(configurations.implementation.get())
dependencies {
    add(previewWorker.implementationConfigurationName, "org.jetbrains.kotlin:kotlin-compiler-embeddable:2.3.20")
    add(rendererPlugin.name, "org.jetbrains.kotlin:kotlin-compose-compiler-plugin-embeddable:2.3.20")
}

tasks.register("vulpinComposePreviewWorker") {
    dependsOn(previewWorker.classesTaskName)
    val session = providers.systemProperty("vulpin.preview.session")
    doLast {
        val dir = file(session.get())
        val java = file(System.getProperty("java.home")).resolve("bin/java")
        val args = listOf(
            "-Xmx512m",
            "-Djava.awt.headless=true",
            "-XX:TieredStopAtLevel=1",
            "-cp", previewWorker.runtimeClasspath.asPath,
            "trails.PreviewWorkerKt",
            configurations.runtimeClasspath.get().asPath,
            rendererPlugin.singleFile.absolutePath,
        )
        fun quoted(arg: String): String {
            require(!arg.contains('\n') && !arg.contains('\r'))
            return "\"" + arg.replace("\\", "\\\\").replace("\"", "\\\"") + "\""
        }
        dir.resolve("worker.java").writeText(java.absolutePath)
        dir.resolve("worker.args").writeText(args.joinToString("\n", transform = ::quoted))
    }
}
