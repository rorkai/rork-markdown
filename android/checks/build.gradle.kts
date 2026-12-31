import com.android.build.api.dsl.ApplicationExtension

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.kotlin.compose) apply false
}

subprojects {
    pluginManager.withPlugin("com.android.application") {
        extensions.configure<ApplicationExtension> {
            namespace = "com.example.markdown.check"
            compileSdk = 34
            buildToolsVersion = rootProject.libs.versions.build.tools.get()
            defaultConfig {
                applicationId = "com.example.markdown.check.${project.name}"
                minSdk = 29
                targetSdk = 34
            }
            buildTypes.named("release") {
                isMinifyEnabled = true
                isShrinkResources = true
                proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
                signingConfig = signingConfigs.getByName("debug")
            }
        }
    }
}
