import org.gradle.process.ExecOperations

plugins {
    alias(libs.plugins.android.library)
}

description = "Shows Markdown in an Android view, whether the text is finished or still being written."

@DisableCachingByDefault(because = "Cargo keeps its own cache.")
abstract class BuildCore @Inject constructor(
    private val operations: ExecOperations,
) : DefaultTask() {
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val sources: ConfigurableFileCollection

    @get:InputFile
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val script: RegularFileProperty

    @get:Input
    abstract val ndkVersion: Property<String>

    @get:Input
    abstract val minimumApiLevel: Property<Int>

    @get:Input
    abstract val abis: ListProperty<String>

    @get:Internal
    abstract val ndk: DirectoryProperty

    @get:Internal
    abstract val cargoBuild: DirectoryProperty

    @get:OutputDirectory
    abstract val libraries: DirectoryProperty

    @TaskAction
    fun build() {
        operations.exec {
            commandLine(
                script.get(),
                ndk.get(),
                minimumApiLevel.get(),
                cargoBuild.get(),
                libraries.get(),
            )
            args(abis.get())
        }
    }
}

@DisableCachingByDefault(because = "Make keeps the downloaded font.")
abstract class BundleAssets @Inject constructor(
    private val operations: ExecOperations,
) : DefaultTask() {
    @get:InputFile
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val makefile: RegularFileProperty

    @get:InputFiles
    @get:PathSensitive(PathSensitivity.NAME_ONLY)
    abstract val licenses: ConfigurableFileCollection

    @get:OutputDirectory
    abstract val assets: DirectoryProperty

    @TaskAction
    fun bundle() {
        operations.exec {
            workingDir(makefile.get().asFile.parentFile)
            commandLine("make", "android-assets", "OUTPUT=${assets.get().asFile}/com.rork.markdown")
        }
    }
}

abstract class TestArguments : CommandLineArgumentProvider {
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val fixtures: DirectoryProperty

    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val coreSources: ConfigurableFileCollection

    @get:Internal
    abstract val coreLibrary: DirectoryProperty

    override fun asArguments(): Iterable<String> =
        listOf(
            "-Drork.markdown.fixtures=${fixtures.get().asFile.absolutePath}",
            "-Djava.library.path=${coreLibrary.get().asFile.absolutePath}",
            "-Xcheck:jni",
        )
}

val repository = layout.projectDirectory.dir("../..")
val coreFiles =
    files(
        fileTree(repository.dir("crates")) { include("**/*.rs", "**/Cargo.toml", "**/tables/*.txt") },
        repository.files("Cargo.toml", "Cargo.lock", "rust-toolchain.toml"),
    )
val testCoreBuild = layout.buildDirectory.dir("core/test")
val emulatorVersions = mapOf(36 to 16, 34 to 14, 29 to 10)
val nightlyVersions = mapOf(33 to 13, 31 to 12, 30 to 11)
val emulatorLevels = (emulatorVersions + nightlyVersions).keys.toList()

val buildTestCore = tasks.register<Exec>("buildTestCore") {
    inputs.files(coreFiles).withPathSensitivity(PathSensitivity.RELATIVE)
    outputs.dir(testCoreBuild)
    workingDir(repository)
    commandLine(
        "cargo", "build", "--locked", "--package", "rork-markdown-android", "--target-dir",
        testCoreBuild.get().asFile,
    )
}

android {
    namespace = "com.rork.markdown"
    compileSdk = 37
    buildToolsVersion = libs.versions.build.tools.get()
    ndkVersion = libs.versions.ndk.get()

    defaultConfig {
        minSdk = 29
        consumerProguardFiles("consumer-rules.pro")
        testInstrumentationRunner = "com.rork.markdown.TestRunner"
    }

    sourceSets.named("androidTest") {
        kotlin.directories.add("src/sharedTest/kotlin")
        assets.directories.add(repository.dir("crates/rork-markdown-android/tables").asFile.path)
        assets.directories.add(repository.dir("fixtures").asFile.path)
    }

    testOptions {
        animationsDisabled = true
        managedDevices {
            val emulators = groups.create("emulators")
            for ((level, version) in emulatorVersions + nightlyVersions) {
                val emulator =
                    localDevices.create("api$level") {
                        device = "Pixel 4"
                        apiLevel = level
                        systemImageSource = "aosp"
                        require64Bit = true
                    }
                groups.create("android$version") { targetDevices.add(emulator) }
                if (level in emulatorVersions) emulators.targetDevices.add(emulator)
            }
        }
        unitTests.all {
            it.useJUnitPlatform()
            it.dependsOn(buildTestCore)
            it.jvmArgumentProviders.add(
                objects.newInstance<TestArguments>().apply {
                    fixtures = repository.dir("fixtures")
                    coreSources.from(coreFiles)
                    coreLibrary = testCoreBuild.map { build -> build.dir("debug") }
                },
            )
        }
    }
}

for ((index, level) in emulatorLevels.withIndex()) {
    val earlierTasks =
        emulatorLevels.take(index).flatMap { listOf("api${it}Setup", "api${it}DebugAndroidTest") }
    tasks.named { it == "api${level}Setup" }.configureEach { mustRunAfter(earlierTasks) }
}

androidComponents {
    val buildCore =
        tasks.register<BuildCore>("buildCore") {
            sources.from(coreFiles, repository.file("scripts/machine-paths.sh"))
            script = repository.file("android/scripts/build-core.sh")
            ndkVersion = libs.versions.ndk
            minimumApiLevel = android.defaultConfig.minSdk
            abis =
                providers.gradleProperty("coreAbi").map(::listOf)
                    .orElse(listOf("arm64-v8a", "armeabi-v7a", "x86_64"))
            ndk = sdkComponents.ndkDirectory
            cargoBuild = layout.buildDirectory.dir("core/release")
        }
    val bundleAssets =
        tasks.register<BundleAssets>("bundleAssets") {
            makefile = repository.file("Makefile")
            licenses.from(repository.files("LICENSE", "NOTICE"))
        }
    onVariants { variant ->
        variant.sources.assets?.addGeneratedSourceDirectory(bundleAssets, BundleAssets::assets)
        variant.sources.jniLibs?.addGeneratedSourceDirectory(buildCore, BuildCore::libraries)
    }
}

kotlin {
    explicitApi()
    compilerOptions {
        allWarningsAsErrors = true
    }
}

dependencies {
    androidTestImplementation(libs.androidx.recyclerview)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.kotlin.test.junit4)
    testImplementation(platform(libs.junit.bom))
    testImplementation(libs.kotlin.test.junit5)
    testRuntimeOnly(libs.junit.platform.launcher)
}
