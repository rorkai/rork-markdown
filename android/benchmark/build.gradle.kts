plugins {
    alias(libs.plugins.android.application)
}

android {
    namespace = "com.example.markdown.benchmark"
    compileSdk = 37
    buildToolsVersion = libs.versions.build.tools.get()

    defaultConfig {
        minSdk = 31
        targetSdk = 37
        versionCode = 1
        versionName = "1.0"
    }

    sourceSets.named("main") {
        assets.directories.add(layout.projectDirectory.dir("../../fixtures/documents").asFile.path)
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
