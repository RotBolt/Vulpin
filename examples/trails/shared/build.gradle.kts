plugins { kotlin("multiplatform") version "2.3.20" }

kotlin {
    jvm()
    sourceSets {
        commonTest.dependencies {
            implementation(kotlin("test"))
        }
    }
}
