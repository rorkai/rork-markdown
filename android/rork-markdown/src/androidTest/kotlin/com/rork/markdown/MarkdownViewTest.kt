package com.rork.markdown

import android.graphics.Color
import android.os.Build
import android.os.LocaleList
import android.view.View
import android.view.ViewGroup
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

internal class MarkdownViewTest {
    @Test
    fun theViewIsAsHighAsItsText() = onMainThread {
        val view = brightView()
        assertEquals(0, view.layoutAt().height)

        view.document = MarkdownDocument("One line.")
        val line = view.layoutAt().height
        assertTrue(line > 0)
        view.setPadding(0, 5, 0, 7)
        assertEquals(line + 12, view.layoutAt().height)
        view.setPadding(0, 0, 0, 0)

        view.document?.append(" And enough words that the text needs more than the one line of before.")
        val wide = view.layoutAt().height
        assertTrue(wide > line)
        assertTrue(view.layoutAt(VIEW_WIDTH / 2).height > wide)
    }

    @Test
    fun theViewTakesNoOtherViews() = onMainThread {
        val view = brightView()
        val other = View(view.context)
        val size = ViewGroup.LayoutParams.MATCH_PARENT
        assertFailsWith<UnsupportedOperationException> { view.addView(other) }
        assertFailsWith<UnsupportedOperationException> { view.addView(other, 0) }
        assertFailsWith<UnsupportedOperationException> { view.addView(other, size, size) }
        assertFailsWith<UnsupportedOperationException> { view.removeView(other) }
        assertFailsWith<UnsupportedOperationException> { view.removeViewAt(0) }
        assertEquals(0, view.childCount)
    }

    /**
     * Android fades the views of a window in and out that hold no others, and only those groups as a
     * whole that say so.
     */
    @Test
    fun aTransitionBetweenActivitiesTakesTheTextAlong() = onMainThread {
        assertTrue(brightView().isTransitionGroup)
    }

    @Test
    fun aViewThatIsNotEnabledTakesNoFocus() = onMainThread {
        val view = brightView()
        view.document = MarkdownDocument("[Link](https://example.com)")
        view.isClickable = true
        view.layoutAt()
        assertTrue(view.hasFocusable() && view.hasExplicitFocusable())

        view.isEnabled = false
        assertFalse(view.hasFocusable() || view.hasExplicitFocusable())
    }

    @Test
    fun theColorsComeFromTheTheme() = onMainThread {
        val view = brightView()
        val colorsOf = { text: String ->
            view.document = MarkdownDocument(text).apply { finish() }
            view.layoutAt().picture().colors()
        }
        val named = setOf(Color.BLUE, Color.RED, Color.GREEN)

        assertEquals(setOf(Color.BLUE), colorsOf("Text") intersect named)
        assertEquals(setOf(Color.BLUE, Color.RED), colorsOf("```\ncode\n```") intersect named)
        assertEquals(setOf(Color.RED), colorsOf("> Quote") intersect named)
        assertEquals(setOf(Color.GREEN), colorsOf("[Link](https://example.com)") intersect named)
        assertEquals(setOf(Color.BLUE, Color.RED), colorsOf("- Item") intersect named)
        assertEquals(setOf(Color.BLUE), colorsOf("- [x] Done") intersect named)
    }

    /** Uses words without descenders, because an underline leaves a gap around the ink of one. */
    @Test
    fun aLinkIsUnderlined() = onMainThread {
        val view = brightView()
        val linesIn = { text: String ->
            view.document = MarkdownDocument(text).apply { finish() }
            view.layoutAt().picture().linesIn(Color.GREEN)
        }

        assertEquals(1, linesIn("A [moon](https://example.com) rises"))
        assertEquals(1, linesIn("# A [moon](https://example.com) rises"))
        assertEquals(1, linesIn("| A |\n| --- |\n| [moon](https://example.com) |"))
        assertEquals(1, linesIn("اسأل [لماذا](https://example.com) الآن"))
        assertEquals(2, linesIn("A ~~[moon](https://example.com)~~ rises"))
    }

    @Test
    fun aViewKeepsItsFontsWhenAnotherOneHasOtherLanguages() = onMainThread {
        val texts = "Text **bold** `code`"
        val first = brightView(LocaleList.forLanguageTags("en-US"))
        first.document = MarkdownDocument(texts)
        first.layoutAt()
        val expected = first.picture()

        first.document = MarkdownDocument(texts)
        first.layoutAt()
        val second = brightView(LocaleList.forLanguageTags("ja-JP,ar"))
        second.document = MarkdownDocument("Text")
        second.layoutAt()
        assertTrue(expected.sameAs(first.picture()))
    }

    /** Moves the document as a listener does that runs between the layout and the drawing. */
    @Test
    fun aDocumentThatMovesBeforeAFrameDrawsInTheFontsOfItsNewView() = onMainThread {
        val text = "Text **bold** `code`"
        val first = brightView(LocaleList.forLanguageTags("en-US"))
        first.document = MarkdownDocument(text)
        val expected = first.layoutAt().picture()

        val second = brightView(LocaleList.forLanguageTags("ja-JP,ar"))
        second.document = MarkdownDocument(text)
        second.layoutAt()
        second.document = first.document
        assertTrue(expected.sameAs(second.picture()))
    }

    @Test
    fun aTableInAQuoteHasTheColorOfTheQuote() = onMainThread {
        val view = brightView()
        view.document = MarkdownDocument("> | One |\n> | --- |\n> | Two |").apply { finish() }
        val colors = view.layoutAt().picture().colors()
        assertTrue(Color.RED in colors)
        assertTrue(Color.BLUE !in colors)
    }

    /** Compares the edges of the text only, because the hardware blends the edges of glyphs anew. */
    @Test
    fun theGraphicsHardwareDrawsTheSameText() = onMainThread {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU)
        val view = brightView()
        view.document = MarkdownDocument("# Heading\n\n- Item\n\n> Quote")
        val expected = view.layoutAt().picture()
        val actual = view.hardwarePicture()
        assertEquals(expected.ink(), actual.ink())

        view.document?.append(" that goes on.")
        val longer = view.layoutAt().hardwarePicture()
        assertEquals(view.picture().ink(), longer.ink())
        assertTrue(longer.ink().right > actual.ink().right)
        assertTrue(setOf(Color.BLUE, Color.RED).all(longer.colors()::contains))
    }

    @Test
    fun aViewWithoutAWindowDrawsTextThatCameAfterItsLayout() = onMainThread {
        val view = brightView()
        view.document = MarkdownDocument("Text")
        val earlier = view.layoutAt().picture().ink()
        view.document?.append(" goes on")
        assertTrue(view.picture().ink().right > earlier.right)
    }

    @Test
    fun aDocumentMovesToTheViewThatGetsItLast() = onMainThread {
        val document = MarkdownDocument("Text")
        val first = brightView()
        val second = brightView()
        first.document = document
        second.document = document

        assertNull(first.document)
        assertEquals(0, first.layoutAt().height)
        assertSame(document, second.document)

        first.document = MarkdownDocument("Another text")
        document.append(" goes on")
        assertTrue(second.isLayoutRequested)
        assertTrue(second.layoutAt().height > 0)
    }

    @Test
    fun aClosedDocumentLeavesItsView() = onMainThread {
        val view = brightView()
        val document = MarkdownDocument("Text")
        view.document = document
        document.close()

        assertNull(view.document)
        assertEquals(0, view.layoutAt().height)
        assertFailsWith<IllegalStateException> { view.document = document }
        assertNull(view.document)
    }
}
