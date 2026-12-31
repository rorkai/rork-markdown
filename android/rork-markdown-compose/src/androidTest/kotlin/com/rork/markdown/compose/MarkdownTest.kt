package com.rork.markdown.compose

import android.graphics.Rect
import android.net.Uri
import android.view.ContextMenu
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.AndroidUriHandler
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.UriHandler
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.MarkdownCodeHighlighter
import com.rork.markdown.MarkdownContentTransition
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownMathDelimiter
import com.rork.markdown.MarkdownSelectionAction
import com.rork.markdown.MarkdownView
import com.rork.markdown.MarkdownStyle
import com.rork.markdown.R
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue

internal class MarkdownTest {
    /** Paragraphs that are higher than the screen together. */
    private val paragraphs = "\n\nSome other text".repeat(80) + "\n\n"

    @Test
    fun aDocumentFollowsItsTextWithoutAnotherComposition() {
        val document = documentOf("First")
        var compositions = 0
        TestScreen {
            compositions++
            Markdown(document)
        }.use { screen ->
            val view = screen.views.single()
            val height = screen.onScreen { view.height }
            screen.onScreen { document.append("\n\nSecond") }
            screen.waitUntil("The view does not grow.") { view.height > height }
            assertEquals(1, compositions)
        }
    }

    /**
     * Compose 1.7.0 does not hear a view that wants to be seen. The second key comes before the layout
     * scrolled to the link of the first one, which can end a paragraph longer than the screen.
     */
    @Test
    fun aLayoutScrollsToTheLinkWithTheFocusOfAKeyboard() {
        for (words in listOf(paragraphs, " Some other text".repeat(400) + " ")) {
            withKeyboard(words) { screen, view, opened ->
                screen.onScreen {
                    view.press(KeyEvent.KEYCODE_TAB)
                    view.press(KeyEvent.KEYCODE_DPAD_DOWN)
                }
                screen.waitUntil("The layout does not scroll to the link.") {
                    val link = Rect().also(view::getFocusedRect)
                    Rect().also(view::getLocalVisibleRect).contains(link)
                }
                screen.onScreen { view.press(KeyEvent.KEYCODE_ENTER) }
                assertEquals(listOf("/3"), opened)
            }
        }
    }

    /** Compose itself would give the focus to what comes after the text. */
    @Test
    fun anArrowKeyScrollsALayoutWhileNoLinkIsNear() = withKeyboard { screen, view, _ ->
        screen.onScreen { view.press(KeyEvent.KEYCODE_DPAD_DOWN) }
        screen.waitUntil("The layout does not scroll.") {
            Rect().also(view::getLocalVisibleRect).top > 0
        }
        assertTrue(screen.onScreen(view::isFocused))
    }

    /** The page cannot move, so the second key has to leave the text. */
    @Test
    fun anArrowKeyLeavesATextThatALayoutCutsOff() {
        val document = documentOf("[One](/1)$paragraphs")
        withoutTouch {
            TestScreen {
                Markdown(document, Modifier.wrapContentHeight(Alignment.Top, unbounded = true))
            }.use { screen ->
                val view = screen.views.single()
                screen.onScreen {
                    assertTrue(view.requestFocus(View.FOCUS_FORWARD))
                    val down = KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DPAD_DOWN)
                    assertTrue(view.dispatchKeyEvent(down))
                    assertFalse(view.dispatchKeyEvent(down))
                }
            }
        }
    }

    /** The list starts at its end, and its reader sees new text there until a key takes them away. */
    @Test
    fun anArrowKeyTakesTheReaderAwayFromTheEndAndBack() {
        val document = documentOf("Start$paragraphs[Link](/link)")
        val state = LazyListState()
        withoutTouch {
            TestScreen {
                LazyColumn(Modifier.fillMaxSize(), state, reverseLayout = true) {
                    item { Markdown(document, scrollState = state) }
                }
            }.use { screen ->
                val view = screen.views.single()
                fun follows() = !state.canScrollBackward
                fun stream() = repeat(10) {
                    screen.onScreen { document.append("\n\nMore text") }
                    screen.waitUntil("No frame comes.") { true }
                }
                fun height(): Int = screen.onScreen {
                    val link = Rect().also(view::getFocusedRect)
                    IntArray(2).also(view::getLocationInWindow)[1] + link.top
                }

                assertTrue(screen.onScreen { view.requestFocus(View.FOCUS_BACKWARD) })
                stream()
                screen.waitUntil("The reader does not follow the text.") { follows() }

                screen.onScreen { view.press(KeyEvent.KEYCODE_DPAD_UP) }
                stream()
                screen.waitUntil("The list does not rest.") { !state.isScrollInProgress }
                assertFalse(screen.onScreen(::follows))
                val seen = height()
                stream()
                assertEquals(seen, height())

                var repeats = 0
                screen.waitUntil("No key reaches the end.") {
                    if (!follows() && !state.isScrollInProgress) {
                        view.press(KeyEvent.KEYCODE_DPAD_DOWN, repeats++)
                    }
                    follows()
                }
                stream()
                screen.waitUntil("The reader does not follow the text again.") { follows() }
            }
        }
    }

    /** Shows a text whose first link has the focus, and whose other two come after some words. */
    private fun withKeyboard(
        words: String = paragraphs,
        test: (TestScreen, MarkdownView, List<String>) -> Unit,
    ) {
        val document = documentOf("[One](/1)$words[Two](/2)\n\n[Three](/3)")
        val opened = mutableListOf<String>()
        withoutTouch {
            TestScreen {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    Markdown(document, onLinkClick = { opened.add(it.toString()) })
                }
            }.use { screen ->
                val view = screen.views.single()
                assertTrue(screen.onScreen { view.requestFocus(View.FOCUS_FORWARD) })
                test(screen, view, opened)
            }
        }
    }

    /** Runs a test on a device whose reader uses a keyboard. */
    private fun withoutTouch(test: () -> Unit) {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.setInTouchMode(false)
        try {
            test()
        } finally {
            instrumentation.setInTouchMode(true)
        }
    }

    @Test
    fun theViewGetsWhatTheComposableGets() {
        val documents = List(2) { documentOf("Text $it") }
        var index by mutableStateOf(0)
        val style = MarkdownStyle { text.size = 40f }
        val highlighter = MarkdownCodeHighlighter { emptyList() }
        val actions = listOf(MarkdownSelectionAction("Quote") {})
        TestScreen {
            Markdown(
                documents[index],
                style = if (index == 0) MarkdownStyle.DEFAULT else style,
                isTextSelectable = index == 0,
                selectionActions = if (index == 0) emptyList() else actions,
                codeHighlighter = highlighter.takeIf { index == 1 },
                contentTransition = MarkdownContentTransition.entries[index],
            )
        }.use { screen ->
            val view = screen.views.single()
            screen.onScreen {
                assertSame(documents[0], view.document)
                assertSame(MarkdownStyle.DEFAULT, view.style)
                assertTrue(view.isTextSelectable)
                assertNull(view.codeHighlighter)
                assertEquals(MarkdownContentTransition.NONE, view.contentTransition)
                index = 1
            }
            screen.waitUntil("The view keeps its document.") { view.document === documents[1] }
            screen.onScreen {
                assertSame(style, view.style)
                assertFalse(view.isTextSelectable)
                assertEquals(actions, view.selectionActions)
                assertSame(highlighter, view.codeHighlighter)
                assertEquals(MarkdownContentTransition.FADE_IN, view.contentTransition)
            }
        }
    }

    @Test
    fun aGrowingTextGoesIntoTheSameDocument() {
        var text by mutableStateOf("First")
        var isComplete by mutableStateOf(false)
        var isShown by mutableStateOf(true)
        TestScreen { if (isShown) Markdown(text, isComplete = isComplete) }.use { screen ->
            val document = screen.onScreen { assertNotNull(screen.views.single().document) }
            for (end in listOf(false, true)) {
                screen.onScreen {
                    text += "\n\nMore"
                    isComplete = end
                }
                screen.waitUntil("The document stays as it was.") {
                    document.text == text && document.isFinished == end
                }
            }
            screen.onScreen { text = "Another text" }
            screen.waitUntil("The document keeps its text.") {
                document.text == text && document.isFinished
            }

            screen.onScreen { isShown = false }
            screen.waitUntil("The document stays open.") {
                runCatching(document::finish).exceptionOrNull() is IllegalStateException
            }
        }
    }

    /** The set is a new one in each composition, and only one with other delimiters counts. */
    @Test
    fun onlyOtherMathDelimitersReadTheTextAgain() {
        var other by mutableStateOf(MarkdownMathDelimiter.FENCE)
        var style by mutableStateOf(MarkdownStyle.DEFAULT)
        TestScreen {
            Markdown("\$x\$", mathDelimiters = MarkdownMathDelimiter.ALL - other, style = style)
        }.use { screen ->
            val view = screen.views.single()
            val document = screen.onScreen { view.document!! }
            val larger = MarkdownStyle { text.size = 40f }
            screen.onScreen { style = larger }
            screen.waitUntil("The view keeps its style.") { view.style === larger }
            assertSame(document, screen.onScreen { view.document })
            screen.onScreen { other = MarkdownMathDelimiter.DOLLAR }
            screen.waitUntil("The view keeps its document.") {
                view.document !== document && view.document?.text == "\$x\$"
            }
            screen.waitUntil("The document stays open.") {
                runCatching(document::finish).exceptionOrNull() is IllegalStateException
            }
        }
    }

    @Test
    fun aListUsesAViewAgainWithoutItsEarlierDocument() {
        val documents = List(40) { documentOf("Row $it\n\n" + "A few words. ".repeat(60)) }
        val state = LazyListState()
        TestScreen {
            LazyColumn(Modifier.fillMaxSize(), state) {
                items(documents) { Markdown(it) }
            }
        }.use { screen ->
            val shownBy = mutableMapOf<MarkdownView, MutableSet<MarkdownDocument>>()
            for (row in 0..30) {
                screen.onScreen { state.requestScrollToItem(row) }
                screen.waitUntil("Row $row does not come.") {
                    screen.shows(documents[row])
                }
                screen.onScreen {
                    for (view in screen.views) {
                        shownBy.getOrPut(view, ::mutableSetOf) += view.document ?: continue
                    }
                }
            }
            assertTrue(shownBy.values.any { it.size > 1 }, "Each row has a view of its own.")
            val shown = screen.onScreen { screen.views.map { it.document } }
            assertEquals(shown.size, shown.filterNotNull().toSet().size)
            screen.onScreen { state.requestScrollToItem(0) }
            screen.waitUntil("The first row does not come back.") { screen.shows(documents[0]) }
        }
    }

    @Test
    fun aLinkGoesToTheAppAndThenToItsHandler() {
        val taps = mutableListOf<String>()
        val handler =
            object : UriHandler {
                override fun openUri(uri: String) {
                    taps += "opens $uri"
                    throw IllegalArgumentException("No app takes the address.")
                }
            }
        val links = listOf("https://example.com/own", "file:///a", "a.md", "https://example.com/b")
        val documents = links.map { documentOf("[A link with many words]($it)") }
        val onClick = { uri: Uri -> taps.add("taps $uri") && uri.path == "/own" }
        TestScreen {
            CompositionLocalProvider(LocalUriHandler provides handler) {
                Column {
                    for (document in documents) Markdown(document, onLinkClick = onClick)
                }
            }
        }.use { screen ->
            val expected = links.map { "taps $it" } + "opens ${links.last()}"
            screen.waitUntil("Not all texts show.") {
                screen.views.size == 4 && screen.views.all { it.height > 0 }
            }
            screen.views.forEach(screen::tapStartOf)
            screen.waitUntil("The taps do not arrive.") { taps.size >= expected.size }
            assertEquals(expected, taps)

            var menu: ContextMenu? = null
            val last = screen.views.last()
            taps.clear()
            screen.onScreen { last.setOnCreateContextMenuListener { opened, _, _ -> menu = opened } }
            screen.touchStartOf(last, MotionEvent.ACTION_DOWN)
            screen.waitUntil("No menu opens.") { menu != null }
            screen.touchStartOf(last, MotionEvent.ACTION_UP)
            screen.onScreen { menu!!.performIdentifierAction(R.id.markdown_open_link, 0) }
            screen.onScreen { menu!!.close() }
            assertEquals(expected.takeLast(2), taps)
        }
    }

    /** The composable knows by the type of the handler that the app did not replace it. */
    @OptIn(InternalMarkdownApi::class)
    @Test
    fun theViewOpensLinksUnlessTheAppHasAHandler() {
        val document = documentOf("Text")
        lateinit var handler: UriHandler
        TestScreen {
            handler = LocalUriHandler.current
            Markdown(document)
        }.use { screen ->
            assertTrue(handler is AndroidUriHandler, "The handler is $handler.")
            screen.onScreen { assertNull(screen.views.single().linkOpener) }
        }
    }

    /** Android Studio composes a preview on the computer, where the library cannot load. */
    @Test
    fun aPreviewShowsATextWithoutTheLibrary() {
        TestScreen {
            CompositionLocalProvider(LocalInspectionMode provides true) { Markdown("# Text") }
        }.use { screen -> assertEquals(emptyList(), screen.views) }
    }

    /** Presses a key, or repeats it while it is held down. */
    private fun MarkdownView.press(key: Int, repeats: Int = 0) {
        assertTrue(dispatchKeyEvent(KeyEvent(0, 0, KeyEvent.ACTION_DOWN, key, repeats)))
        dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_UP, key))
    }

    private fun TestScreen.shows(document: MarkdownDocument): Boolean =
        views.any { it.document === document && it.isShown }

    private fun documentOf(text: String): MarkdownDocument {
        lateinit var document: MarkdownDocument
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            document = MarkdownDocument(text)
        }
        return document
    }
}
