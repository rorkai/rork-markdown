plugins {
    alias(libs.plugins.android.library)
}

abstract class PatchFixtures : CommandLineArgumentProvider {
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val directory: DirectoryProperty

    override fun asArguments(): Iterable<String> =
        listOf("-Drork.markdown.patchFixtures=${directory.get().asFile.absolutePath}")
}

android {
    namespace = "com.rork.markdown"
    compileSdk = 37

    defaultConfig {
        minSdk = 26
    }

    testOptions {
        unitTests.all {
            it.useJUnitPlatform()
            it.jvmArgumentProviders.add(
                objects.newInstance<PatchFixtures>().apply {
                    directory = layout.projectDirectory.dir("../../fixtures/patches")
                },
            )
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
    testImplementation(platform(libs.junit.bom))
    testImplementation(libs.kotlin.test.junit5)
    testRuntimeOnly(libs.junit.platform.launcher)
}
