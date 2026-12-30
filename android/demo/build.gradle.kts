plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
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
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildFeatures {
        compose = true
    }

    testOptions {
        animationsDisabled = true
        managedDevices {
            localDevices.create("api36") {
                device = "Pixel 4"
                apiLevel = 36
                systemImageSource = "aosp"
                require64Bit = true
            }
            groups.create("emulators") {
                targetDevices.addAll(localDevices)
            }
        }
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
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.kotlin.test.junit4)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.compose.foundation.demo)
    implementation(project(":rork-markdown"))
    implementation(project(":rork-markdown-compose"))
}
