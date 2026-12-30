import javax.xml.parsers.DocumentBuilderFactory
import org.gradle.process.ExecOperations
import org.w3c.dom.Element
import org.w3c.dom.NodeList

plugins {
    alias(libs.plugins.android.library)
}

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

    @get:InputFile
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val notice: RegularFileProperty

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

/** Names the tests that failed on an emulator, which Gradle writes only into its report. */
@DisableCachingByDefault(because = "It only writes to the log.")
abstract class LogFailedTests : DefaultTask() {
    @get:Internal
    abstract val results: DirectoryProperty

    @TaskAction
    fun log() {
        val parser = DocumentBuilderFactory.newInstance().newDocumentBuilder()
        for (file in results.asFileTree.matching { include("TEST-*.xml") }) {
            for (failure in parser.parse(file).getElementsByTagName("failure").elements()) {
                val test = failure.parentNode as Element
                logger.error(
                    "${results.get().asFile.name}: ${test.getAttribute("classname")}." +
                        "${test.getAttribute("name")} failed\n${failure.textContent.trimEnd()}\n",
                )
            }
        }
    }

    private fun NodeList.elements(): List<Element> = (0 until length).map { item(it) as Element }
}

val repository = layout.projectDirectory.dir("../..")
val coreFiles =
    files(
        fileTree(repository.dir("crates")) { include("**/*.rs", "**/Cargo.toml", "**/tables/*.txt") },
        repository.files("Cargo.toml", "Cargo.lock", "rust-toolchain.toml"),
    )
val testCoreBuild = layout.buildDirectory.dir("core/test")
val emulatorLevels = listOf(36, 34, 29)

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
        assets.directories.add(repository.dir("crates/rork-markdown-android/tables").asFile.path)
        assets.directories.add(repository.dir("fixtures").asFile.path)
    }

    testOptions {
        animationsDisabled = true
        managedDevices {
            for (level in emulatorLevels) {
                localDevices.create("api$level") {
                    device = "Pixel 4"
                    apiLevel = level
                    systemImageSource = "aosp"
                    require64Bit = true
                }
            }
            groups.create("emulators") {
                targetDevices.addAll(localDevices)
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

for (level in emulatorLevels) {
    val logFailedTests =
        tasks.register<LogFailedTests>("logFailedTestsOnApi$level") {
            results =
                layout.buildDirectory.dir("outputs/androidTest-results/managedDevice/debug/api$level")
        }
    tasks.named { it == "api${level}DebugAndroidTest" }
        .configureEach { finalizedBy(logFailedTests) }
}

androidComponents {
    val buildCore =
        tasks.register<BuildCore>("buildCore") {
            sources.from(coreFiles, repository.file("scripts/machine-paths.sh"))
            script = repository.file("android/scripts/build-core.sh")
            ndkVersion = libs.versions.ndk
            minimumApiLevel = android.defaultConfig.minSdk
            ndk = sdkComponents.ndkDirectory
            cargoBuild = layout.buildDirectory.dir("core/release")
        }
    val bundleAssets =
        tasks.register<BundleAssets>("bundleAssets") {
            makefile = repository.file("Makefile")
            notice = repository.file("NOTICE")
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
