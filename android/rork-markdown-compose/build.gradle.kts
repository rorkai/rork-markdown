plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "com.rork.markdown.compose"
    compileSdk = 37
    buildToolsVersion = libs.versions.build.tools.get()

    defaultConfig {
        minSdk = 29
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
}

kotlin {
    explicitApi()
    compilerOptions {
        allWarningsAsErrors = true
    }
}

dependencies {
    api(project(":rork-markdown"))
    api(libs.androidx.compose.foundation)
    androidTestImplementation(libs.androidx.activity.compose)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.kotlin.test.junit4)
}
