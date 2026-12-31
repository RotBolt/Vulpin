plugins {
    kotlin("jvm") version "2.3.20"
    id("org.jetbrains.kotlin.plugin.compose") version "2.3.20"
    id("org.jetbrains.compose") version "1.10.3"
}

dependencies {
    implementation(compose.desktop.currentOs)
}

tasks.register<JavaExec>("strandComposePreview") {
    group = "verification"
    description = "Render the trail card into the requested PNG file"
    classpath = sourceSets.main.get().runtimeClasspath
    mainClass.set("trails.RenderKt")
    maxHeapSize = "512m"
    systemProperty("java.awt.headless", "true")
    val png = providers.systemProperty("strand.preview.output")
        .orElse(layout.buildDirectory.file("preview.png").map { it.asFile.absolutePath })
    doFirst { args(png.get()) }
}
