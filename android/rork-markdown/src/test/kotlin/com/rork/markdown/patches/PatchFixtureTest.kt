package com.rork.markdown.patches

import java.io.File
import kotlin.test.Test
import kotlin.test.fail

internal class PatchFixtureTest {
    @Test
    fun `every patch fixture case replays into its expected transcript byte for byte`() {
        val cases = caseFolders()
        val mismatches = cases.mapNotNull { case -> mismatch(case) }
        if (mismatches.isNotEmpty()) {
            fail(
                "${mismatches.size} of ${cases.size} patch fixture cases differ from their " +
                    "expected.txt.\n" + mismatches.joinToString("\n"),
            )
        }
    }

    /**
     * Returns every case folder, which is every folder in `fixtures/patches` that holds an
     * `input.txt`, and fails when there is none, so that the test cannot pass by running no case.
     */
    private fun caseFolders(): List<File> {
        val path =
            System.getProperty(FIXTURES_PROPERTY)
                ?: fail("The system property $FIXTURES_PROPERTY does not name the fixture folder.")
        val cases =
            File(path).listFiles().orEmpty()
                .filter { File(it, "input.txt").isFile }
                .sortedBy { it.name }
        if (cases.isEmpty()) {
            fail("$path holds no folder with an input.txt, so there is no fixture case to run.")
        }
        return cases
    }

    private fun mismatch(case: File): String? {
        val transcript =
            try {
                PatchTranscript.replay(File(case, "input.txt").readText()) { name ->
                    File(case, name).takeIf { it.isFile }?.readBytes()
                }
            } catch (error: IllegalArgumentException) {
                return "${case.name}: ${error.message}"
            }
        val actual = transcript.encodeToByteArray()
        val expected = File(case, "expected.txt").readBytes()
        if (actual.contentEquals(expected)) {
            return null
        }
        val actualLines = actual.decodeToString().split('\n')
        val expectedLines = expected.decodeToString().split('\n')
        val index =
            actualLines.indices.firstOrNull { actualLines[it] != expectedLines.getOrNull(it) }
                ?: actualLines.size
        val actualLine = actualLines.getOrNull(index) ?: "nothing"
        val expectedLine = expectedLines.getOrNull(index) ?: "nothing"
        return "${case.name}: line ${index + 1} of the transcript reads `$actualLine` where " +
            "expected.txt reads `$expectedLine`."
    }

    private companion object {
        const val FIXTURES_PROPERTY = "rork.markdown.patchFixtures"
    }
}
