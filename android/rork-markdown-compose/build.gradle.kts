plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.compose)
}

description = "Shows Markdown in Jetpack Compose, whether the text is finished or still being written."

android {
    namespace = "com.rork.markdown.compose"
    compileSdk = 37
    buildToolsVersion = libs.versions.build.tools.get()

    defaultConfig {
        minSdk = 29
        testInstrumentationRunner = "com.rork.markdown.TestRunner"
    }

    sourceSets.named("androidTest") {
        kotlin.directories.add("../rork-markdown/src/sharedTest/kotlin")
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
            for (name in listOf("emulators", "android16")) {
                groups.create(name) { targetDevices.addAll(localDevices) }
            }
        }
    }
}

tasks.named { it == "api36Setup" }.configureEach {
    mustRunAfter(listOf(36, 34, 29).map { ":rork-markdown:api${it}DebugAndroidTest" })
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
    if (providers.gradleProperty("newestCompose").isPresent) {
        androidTestImplementation(libs.androidx.compose.foundation.newest)
    }
}
