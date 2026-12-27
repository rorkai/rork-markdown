package com.rork.markdown.core

import com.rork.markdown.Fixtures
import com.rork.markdown.patches.PatchConsumer
import com.rork.markdown.patches.PatchOutcome
import com.rork.markdown.patches.PatchTranscript
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertNull

internal class CoreParserTest {
    @Test
    fun `the patches of a text in chunks build the model that a snapshot holds`() {
        for (text in Fixtures.files("short-documents")) {
            for (length in listOf(1, 7)) {
                assertStreams(text.name, text.readBytes(), length)
            }
        }
        for (document in Fixtures.files("documents")) {
            assertStreams(document.name, document.readBytes(), length = 997)
        }
    }

    @Test
    fun `a parser reads the part of the array that the call names`() {
        CoreParser().use { parser ->
            val whole = CoreParser().use { it.append("# Title".encodeToByteArray()) }
            val bytes = "before# Titleafter".encodeToByteArray()
            assertContentEquals(whole, parser.append(bytes, offset = 6, length = 7))
            for ((offset, length) in listOf(-1 to 1, 0 to -1, 0 to 19, 18 to 1, Int.MAX_VALUE to 1)) {
                assertFailsWith<IndexOutOfBoundsException> { parser.append(bytes, offset, length) }
            }
        }
    }

    @Test
    fun `a call that changes nothing returns no patch`() {
        CoreParser().use { parser ->
            assertNull(parser.append(ByteArray(0)))
            assertNotNull(parser.append("a".encodeToByteArray()))
            assertNotNull(parser.snapshot())
            assertNull(parser.snapshot())
            parser.finish()
            assertNull(parser.finish())
            assertNull(parser.append("b".encodeToByteArray()))
        }
    }

    @Test
    fun `a closed parser throws and closes again without effect`() {
        val parser = CoreParser()
        parser.close()
        parser.close()
        assertFailsWith<IllegalStateException> { parser.append(ByteArray(1)) }
        assertFailsWith<IllegalStateException> { parser.finish() }
        assertFailsWith<IllegalStateException> { parser.snapshot() }
    }

    /** Streams a text in chunks, and compares the patched model with that of a snapshot. */
    private fun assertStreams(name: String, bytes: ByteArray, length: Int) {
        CoreParser().use { parser ->
            val streamed = PatchConsumer()
            var read = 0
            for (offset in bytes.indices step length) {
                val end = minOf(offset + length, bytes.size)
                val complete = characterStart(bytes, end)
                streamed.append(bytes.decodeToString(read, complete))
                read = complete
                apply(name, streamed, parser.append(bytes, offset, end - offset))
            }
            apply(name, streamed, parser.finish())

            val replaced = PatchConsumer()
            replaced.append(bytes.decodeToString())
            apply(name, replaced, assertNotNull(parser.snapshot()))
            assertEquals(PatchTranscript.model(replaced), PatchTranscript.model(streamed), name)
        }
    }

    private fun apply(name: String, consumer: PatchConsumer, patch: ByteArray?) {
        if (patch != null) {
            assertEquals(PatchOutcome.Applied, consumer.receive(patch).outcome, name)
        }
    }

    /** Returns [end], or the start of the character that reaches past it. */
    private fun characterStart(bytes: ByteArray, end: Int): Int {
        var start = end
        while (start < bytes.size && bytes[start].toInt() and 0xC0 == 0x80) {
            start -= 1
        }
        return start
    }
}
