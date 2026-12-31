import javax.xml.parsers.DocumentBuilderFactory
import org.w3c.dom.Element
import org.w3c.dom.NodeList

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.compose) apply false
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
