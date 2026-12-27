plugins {
    alias(libs.plugins.android.application)
}

android {
    namespace = "com.example.markdown.demo"
    compileSdk = 37
    buildToolsVersion = libs.versions.build.tools.get()

    defaultConfig {
        minSdk = 29
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
            signingConfig = signingConfigs.getByName("debug")
        }
    }
}

kotlin {
    compilerOptions {
        allWarningsAsErrors = true
    }
}

dependencies {
    implementation(project(":rork-markdown"))
}
