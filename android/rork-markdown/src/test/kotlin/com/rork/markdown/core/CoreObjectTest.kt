package com.rork.markdown.core

import java.lang.ref.Reference
import kotlin.test.Test
import kotlin.test.assertEquals

internal class CoreObjectTest {
    @Test
    fun `an object whose owner is gone is freed once when the next one is created`() {
        val owner = Any()
        val freed = mutableListOf<Long>()
        val gone = CoreObject(owner, 1) { freed += it }
        gone.enqueue()
        CoreObject(owner, 2) {}.close()
        assertEquals(listOf(1L), freed)
        gone.close()
        assertEquals(listOf(1L), freed)
        Reference.reachabilityFence(owner)
    }
}
