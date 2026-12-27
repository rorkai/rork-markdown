package com.rork.markdown.core

import kotlin.test.Test
import kotlin.test.assertNotNull

internal class CoreParserDeviceTest {
    @Test
    fun theLibraryOfThePackageLoadsAndParses() {
        CoreParser().use { parser ->
            assertNotNull(parser.append("# Title".encodeToByteArray()))
        }
    }
}
