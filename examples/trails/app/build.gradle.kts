plugins { id("com.android.application") version "9.5.1" }

android {
    namespace = "org.example.trails"
    compileSdk = 36
    defaultConfig { minSdk = 26 }
    buildTypes {
        getByName("debug")
        getByName("release")
    }
}
