plugins {
    kotlin("multiplatform") version "2.3.20"
    id("com.android.kotlin.multiplatform.library") version "9.5.1"
}

kotlin {
    jvm()
    android {
        namespace = "org.example.trails.shared"
        compileSdk = 36
        minSdk = 26
        withHostTest {}
    }
    sourceSets {
        commonMain { kotlin.srcDir("src/contracts") }
        commonTest.dependencies {
            implementation(kotlin("test"))
        }
    }
}
