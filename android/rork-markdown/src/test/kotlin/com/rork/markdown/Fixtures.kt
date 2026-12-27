package com.rork.markdown

import java.io.File
import kotlin.test.fail

/** The files under `fixtures/` that the tests of every language share. */
internal object Fixtures {
    private const val PROPERTY = "rork.markdown.fixtures"

    /** Returns what a folder in `fixtures/` holds, by name, and fails when it holds nothing. */
    fun files(folder: String): List<File> {
        val path =
            System.getProperty(PROPERTY)
                ?: fail("The system property $PROPERTY does not name the fixture folder.")
        val files = File(path, folder).listFiles().orEmpty().sortedBy { it.name }
        if (files.isEmpty()) {
            fail("$path/$folder holds no file.")
        }
        return files
    }
}
