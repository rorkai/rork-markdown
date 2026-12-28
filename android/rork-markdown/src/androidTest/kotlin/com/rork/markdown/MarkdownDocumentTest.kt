package com.rork.markdown

import android.os.Build
import android.util.DisplayMetrics
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

internal class MarkdownDocumentTest {
    /**
     * Shows a text whole and in pieces of a few lengths, and compares the pictures.
     *
     * The view lays out after every piece, as it does for the frames of an app. A piece of one
     * character ends inside each emoji.
     */
    @Test
    fun aTextInPiecesEndsUpAsTheWholeText() = onMainThread {
        val whole = brightView()
        whole.document = MarkdownDocument(TEXT).apply { finish() }
        val expected = whole.layoutAt().picture()

        for (length in listOf(1, 7, 100)) {
            val document = MarkdownDocument()
            val view = brightView()
            view.document = document
            for (piece in TEXT.chunked(length)) {
                document.append(piece)
                view.layoutAt()
            }
            document.finish()
            assertTrue(expected.sameAs(view.layoutAt().picture()), "Pieces of $length")
        }
    }

    @Test
    fun aFinishedTextTakesNoMorePieces() = onMainThread {
        val document = MarkdownDocument("Text")
        assertFalse(document.isFinished)
        document.finish()
        document.finish()
        assertTrue(document.isFinished)
        assertFailsWith<IllegalStateException> { document.append(" more") }
    }

    @Test
    fun aClosedDocumentTakesNoMoreCalls() = onMainThread {
        val document = MarkdownDocument("Text")
        document.close()
        document.close()
        assertFailsWith<IllegalStateException> { document.append(" more") }
        assertFailsWith<IllegalStateException> { document.finish() }

        val finished = MarkdownDocument("Text").apply { finish() }
        finished.close()
        assertFailsWith<IllegalStateException> { finished.finish() }
    }

    @Test
    fun anotherThreadCannotUseADocument() {
        assertFailsWith<IllegalStateException> { MarkdownDocument("Text") }
        lateinit var document: MarkdownDocument
        lateinit var view: MarkdownView
        onMainThread {
            document = MarkdownDocument("Text")
            view = brightView()
            view.document = document
        }
        assertFailsWith<IllegalStateException> { view.layoutAt() }
        assertFailsWith<IllegalStateException> { view.document }
        assertFailsWith<IllegalStateException> { document.isFinished }
        assertFailsWith<IllegalStateException> { document.append(" more") }
        assertFailsWith<IllegalStateException> { document.finish() }
        assertFailsWith<IllegalStateException> { document.close() }
    }

    @Test
    fun textThatCanBecomeAFormulaWaits() = onMainThread {
        val document = MarkdownDocument("It costs")
        val view = brightView()
        view.document = document
        val line = view.layoutAt().height
        document.append(" ${'$'}5 and" + " more".repeat(10))
        assertEquals(line, view.layoutAt().height)

        document.showWaitingText()
        assertTrue(view.isLayoutRequested)
        assertTrue(view.layoutAt().height > line)
    }

    /** Looks at the line below the header row, which is as wide as the table. */
    @Test
    fun aColumnGrowsInStepsOfTheSameSizeAtEveryDensity() = onMainThread {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val padding = 2 * 12 * 3
        val step = 8 * 3
        val widths = (1..16).map { length ->
            val name = "abcdefghijklmnop".take(length)
            val view = brightView(densityDpi = 3 * DisplayMetrics.DENSITY_DEFAULT)
            view.document = MarkdownDocument("| $name |\n| --- |\n| 1 |").apply { finish() }
            view.layoutAt().picture().ink().width()
        }
        assertTrue(widths.all { it > padding && (it - padding) % step == 0 }, "$widths")
        assertTrue(widths.zipWithNext().any { (width, next) -> next - width == step }, "$widths")
    }

    private companion object {
        val TEXT =
            """
            # Heading with 👩‍👩‍👧‍👦

            A **bold** word, an *italic* one, `code` and a [link](https://example.com).

            1. One
               - Two 🚆
               - [x] Three

               ```kotlin
               val four = 4
               ```
            2. Five

            > A quote that has enough words to need more than one line at this width.
            >
            > ```
            > code
            > ```

            | Name | Price |
            | --- | ---: |
            | Tea | 3 |
            | مرحبا | 4 |

            ---

            The formula ${'$'}x^2${'$'} and 5${'$'} at the end
            """.trimIndent()
    }
}
