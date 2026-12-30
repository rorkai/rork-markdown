import javax.xml.parsers.DocumentBuilderFactory
import org.w3c.dom.Element
import org.w3c.dom.NodeList

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.compose) apply false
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

subprojects {
    for (level in listOf(36, 34, 29)) {
        val logFailedTests =
            tasks.register<LogFailedTests>("logFailedTestsOnApi$level") {
                results =
                    layout.buildDirectory.dir(
                        "outputs/androidTest-results/managedDevice/debug/api$level",
                    )
            }
        tasks.named { it == "api${level}DebugAndroidTest" }
            .configureEach { finalizedBy(logFailedTests) }
    }
}
