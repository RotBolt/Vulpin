plugins { id("com.android.application") version "9.5.1" }

android {
    namespace = "org.example.trails"
    compileSdk = 36
    defaultConfig { minSdk = 26 }
    flavorDimensions += "edition"
    productFlavors {
        create("demo") {
            dimension = "edition"
            applicationIdSuffix = ".demo"
        }
        create("full") {
            dimension = "edition"
            applicationIdSuffix = ".full"
        }
    }
}

dependencies {
    implementation(project(":shared"))
}
