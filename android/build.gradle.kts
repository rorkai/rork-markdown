import com.android.build.api.dsl.LibraryExtension
import com.android.build.gradle.tasks.BundleAar
import javax.xml.parsers.DocumentBuilderFactory
import org.jetbrains.dokka.gradle.DokkaExtension
import org.jetbrains.dokka.gradle.engine.plugins.DokkaHtmlPluginParameters
import org.w3c.dom.Element
import org.w3c.dom.NodeList

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.dokka)
    alias(libs.plugins.kotlin.compose) apply false
}

val documentationFooter = "rork-markdown is available under the Apache License 2.0."

dokka {
    moduleName = "rork-markdown for Android"
    dokkaPublications.configureEach { failOnWarning = true }
    pluginsConfiguration.html {
        customStyleSheets.from("documentation.css")
        footerMessage = documentationFooter
    }
}

dependencies {
    dokka(project(":rork-markdown"))
    dokka(project(":rork-markdown-compose"))
}

/**
 * Names the tests on an emulator that failed, and those that took the most time.
 *
 * Gradle writes both only into its report. The times show what to change when CI gets slow.
 */
@DisableCachingByDefault(because = "It only writes to the log.")
abstract class LogTests : DefaultTask() {
    @get:Internal
    abstract val results: DirectoryProperty

    @TaskAction
    fun log() {
        val parser = DocumentBuilderFactory.newInstance().newDocumentBuilder()
        val device = results.get().asFile.name
        val times = ArrayList<Pair<String, Double>>()
        for (file in results.asFileTree.matching { include("TEST-*.xml") }) {
            val document = parser.parse(file)
            for (test in document.getElementsByTagName("testcase").elements()) {
                times += test.testName to (test.getAttribute("time").toDoubleOrNull() ?: 0.0)
            }
            for (failure in document.getElementsByTagName("failure").elements()) {
                val test = failure.parentNode as Element
                logger.error("$device: ${test.testName} failed\n${failure.textContent.trimEnd()}\n")
            }
        }
        logger.lifecycle("$device: ${times.size} tests took ${times.sumOf { it.second }.toInt()} s.")
        for ((name, time) in times.sortedByDescending { it.second }.take(10)) {
            logger.lifecycle("$time s for $name")
        }
    }

    private val Element.testName: String
        get() = "${getAttribute("classname")}.${getAttribute("name")}"

    private fun NodeList.elements(): List<Element> = (0 until length).map { item(it) as Element }
}

subprojects {
    for (level in listOf(36, 34, 33, 31, 30, 29)) {
        val logTests =
            tasks.register<LogTests>("logTestsOnApi$level") {
                results =
                    layout.buildDirectory.dir(
                        "outputs/androidTest-results/managedDevice/debug/api$level",
                    )
            }
        tasks.named { it == "api${level}DebugAndroidTest" }
            .configureEach { finalizedBy(logTests) }
    }
}

subprojects {
    pluginManager.withPlugin("com.android.library") {
        apply(plugin = "maven-publish")
        apply(plugin = "org.jetbrains.dokka")
        val license = rootDir.resolve("../LICENSE")
        tasks.withType<BundleAar>().configureEach { from(license) }
        tasks.named { it == "sourceReleaseJar" }.configureEach {
            (this as Zip).from(license) { into("META-INF") }
        }
        extensions.configure<LibraryExtension> {
            defaultConfig.aarMetadata.minCompileSdk = 34
            publishing.singleVariant("release") { withSourcesJar() }
        }
        extensions.configure<DokkaExtension> {
            dokkaPublications.configureEach {
                failOnWarning = true
                suppressInheritedMembers = true
            }
            dokkaSourceSets.configureEach {
                displayName = "Android"
                includes.from("Module.md")
                reportUndocumented = true
                suppressAnnotatedWith.add("com.rork.markdown.InternalMarkdownApi")
            }
            pluginsConfiguration.named<DokkaHtmlPluginParameters>("html") {
                customStyleSheets.from(rootDir.resolve("documentation.css"))
                footerMessage = documentationFooter
            }
        }
        val documentation =
            tasks.register<Jar>("documentationJar") {
                archiveClassifier = "javadoc"
                from(tasks.named("dokkaGeneratePublicationHtml"))
                from(license) { into("META-INF") }
            }
        extensions.configure<PublishingExtension> {
            repositories.maven {
                name = "local"
                url = uri(rootDir.resolve("../.build/release/maven"))
            }
            publications.register<MavenPublication>("release") {
                groupId = "com.rork"
                artifact(documentation)
                afterEvaluate { from(components["release"]) }
                pom {
                    val home = "github.com/rorkai/rork-markdown"
                    name = project.name
                    description = provider { project.description }
                    url = "https://$home"
                    licenses {
                        license {
                            name = "Apache License 2.0"
                            url = "https://www.apache.org/licenses/LICENSE-2.0.txt"
                        }
                    }
                    developers {
                        developer {
                            name = "The rork-markdown contributors"
                            url = "https://$home/graphs/contributors"
                        }
                    }
                    scm {
                        connection = "scm:git:https://$home.git"
                        developerConnection = "scm:git:ssh://git@$home.git"
                        tag = provider { project.version.toString() }
                        url = "https://$home"
                    }
                }
            }
        }
    }
}
