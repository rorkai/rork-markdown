plugins {
    alias(libs.plugins.android.library)
}

android {
    namespace = "com.rork.markdown"
    compileSdk = 37

    defaultConfig {
        minSdk = 26
    }
}

kotlin {
    explicitApi()
    compilerOptions {
        allWarningsAsErrors = true
    }
}
