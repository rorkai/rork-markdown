package com.rork.markdown.compose

import android.app.Activity
import android.app.Instrumentation
import android.content.Context
import android.view.KeyEvent
import android.view.View
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.compositionContext
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownCode
import com.rork.markdown.MarkdownCodeBlockRenderer
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownView
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

/** How a composable of an app shows blocks of code. */
internal class ComposableCodeBlockTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val localName = compositionLocalOf { "none" }

    /** The composable gets the values around the text, and the text makes room when it grows. */
    @Test
    fun aComposableTakesThePlaceOfItsCode() {
        val shown = ArrayList<Pair<String, MarkdownCode>>()
        var height by mutableStateOf(100)
        val charts = composableCodeBlock("chart") { code ->
            shown += localName.current to code
            Block(height)
        }
        val document = documentOf("Above\n\n```chart\n1\n2\n```\n\nBelow")
        TestScreen {
            CompositionLocalProvider(localName provides "outer") {
                Markdown(document, codeBlockRenderers = listOf(charts))
            }
        }.use { screen ->
            val view = screen.views.single()
            screen.waitUntil("The composable does not show.") { view.childCount == 1 }
            assertEquals(listOf("outer" to MarkdownCode("1\n2", "chart")), shown)
            val before = screen.onScreen {
                assertEquals(100, view.getChildAt(0).height)
                view.height
            }
            screen.onScreen { height = 300 }
            screen.waitUntil("The text makes no room.") { view.height == before + 200 }
            assertEquals(300, screen.onScreen { view.getChildAt(0).height })
        }
    }

    /**
     * The composable stays while the code grows, with all that it remembers. The accent belongs to the
     * letter before it, so the view gets all code again there.
     */
    @Test
    fun aStreamingComposableGetsAllCodeSoFar() {
        val shown = ArrayList<Pair<String, String>>()
        val logs = composableCodeBlock("log", isStreaming = true) { code ->
            val first = remember { code.text }
            shown += first to code.text
            Block(50 * code.text.lines().size)
        }
        val document = documentOf("```log\none")
        TestScreen { Markdown(document, codeBlockRenderers = listOf(logs)) }.use { screen ->
            val view = screen.views.single()
            screen.waitUntil("The composable does not show.") { view.childCount == 1 }
            for (piece in listOf("\ncafe", "\u0301", "\nthree")) {
                val count = shown.size
                screen.onScreen { document.append(piece) }
                screen.waitUntil("The code does not arrive.") { shown.size > count }
            }
            screen.waitUntil("The view does not grow.") { view.getChildAt(0).height == 150 }
            val codes = listOf("one", "one\ncafe", "one\ncafe\u0301", "one\ncafe\u0301\nthree")
            assertEquals(codes, shown.map { it.second })
            assertEquals(setOf("one"), shown.map { it.first }.toSet())
        }
    }

    /** Compose would take the focus from a composable to the next one, past the links between them. */
    @Test
    fun aKeyboardGoesThroughComposablesInTheOrderOfTheText() {
        var focused = ""
        val renderers =
            listOf(
                composableCodeBlock("plain") { Block(60) },
                composableCodeBlock("button") { code ->
                    Column {
                        for (name in code.text.lines()) {
                            val note =
                                Modifier.onFocusChanged {
                                    if (it.isFocused) focused = name
                                    else if (focused == name) focused = ""
                                }
                            Block(60, note.clickable {})
                        }
                    }
                },
            )
        val document =
            documentOf(
                "[one](/1)\n\n```plain\n```\n\n```button\na\nb\n```\n\n[two](/2)\n\n" +
                    "```button\nc\n```\n\n[three](/3)",
            )
        instrumentation.setInTouchMode(false)
        try {
            TestScreen {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    Markdown(document, codeBlockRenderers = renderers)
                }
            }.use { screen ->
                val view = screen.views.single()
                screen.waitUntil("The composables do not show.") { view.childCount == 3 }
                screen.waitForFocus()
                assertTrue(screen.onScreen { view.requestFocus(View.FOCUS_FORWARD) })
                fun name(): String = screen.onScreen { focused.ifEmpty { view.focusedLink() } }
                val stops = listOf("one", "a", "b", "two", "c", "three")
                assertEquals("one", name())
                for (stop in stops.drop(1)) {
                    screen.press(KeyEvent.KEYCODE_TAB)
                    assertEquals(stop, name())
                }
                for (stop in stops.reversed().drop(1)) {
                    screen.press(KeyEvent.KEYCODE_TAB, KeyEvent.META_SHIFT_ON)
                    assertEquals(stop, name())
                }
            }
        } finally {
            instrumentation.setInTouchMode(true)
        }
    }

    /** Compose cannot compose without a window, and shows the block once there is one. */
    @Test
    fun aTextWithoutAWindowShowsTheBuiltInBlock() {
        for (isStreaming in listOf(false, true)) {
            val charts = composableCodeBlock("chart", isStreaming) { Block(1000) }
            val renderers = listOf(charts, EmptyViews)
            val views = instrumentation.createViews(listOf(emptyList(), renderers))
            val (plain, view) = views
            assertEquals(plain.measuredHeight, view.measuredHeight)
            TestScreen { AndroidView({ view }) }.use { screen ->
                screen.waitUntil("The composable does not show.") { view.childCount == 1 }
                screen.waitUntil("The text makes no room.") { view.height > 1000 }
            }
        }
    }

    /** Nothing can compose the block again once its window is gone. */
    @Test
    fun aTextThatLostItsWindowShowsTheBuiltInBlock() {
        val charts = composableCodeBlock("chart") { Block(1000) }
        val (plain, view) = instrumentation.createViews(listOf(emptyList(), listOf(charts)))
        lateinit var activity: Activity
        TestScreen { activity = LocalContext.current as Activity }.use { screen ->
            screen.onScreen { activity.setContentView(view) }
            screen.waitUntil("The composable does not show.") { view.childCount == 1 }
            screen.onScreen { activity.setContentView(View(activity)) }
            screen.waitUntil("Compose still works.") { view.compositionContext == null }
            screen.onScreen {
                view.getChildAt(0).requestLayout()
                view.measureWithoutLimit()
                assertEquals(plain.measuredHeight, view.measuredHeight)
            }
        }
    }

    /** Creates views of the same text with some renderers, and measures them without a window. */
    private fun Instrumentation.createViews(
        renderers: List<List<MarkdownCodeBlockRenderer<*>>>,
    ): List<MarkdownView> {
        lateinit var views: List<MarkdownView>
        runOnMainSync {
            views = renderers.map { list ->
                val view = MarkdownView(targetContext)
                view.codeBlockRenderers = list
                view.document = MarkdownDocument("```chart\n1\n```\n\nBelow").apply { finish() }
                view.measureWithoutLimit()
                view
            }
        }
        return views
    }

    private fun View.measureWithoutLimit() {
        val width = View.MeasureSpec.makeMeasureSpec(600, View.MeasureSpec.EXACTLY)
        measure(width, View.MeasureSpec.UNSPECIFIED)
    }

    @Test
    fun equalRenderersKeepTheirComposables() {
        val content: @androidx.compose.runtime.Composable (MarkdownCode) -> Unit = {}
        val charts = composableCodeBlock("chart", content = content)
        assertEquals(charts, composableCodeBlock("chart", content = content))
        assertNotEquals(charts, composableCodeBlock("log", content = content))
        assertNotEquals(charts, composableCodeBlock("chart", isStreaming = true, content))
    }

    /** Returns the words of the link with the focus, or nothing without one. */
    private fun MarkdownView.focusedLink(): String {
        val focused = accessibilityNodeProvider?.findFocus(FOCUS_INPUT) ?: return ""
        return (focused.text ?: focused.contentDescription ?: "").toString()
    }

    private fun TestScreen.press(key: Int, meta: Int = 0) {
        for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
            instrumentation.sendKeySync(KeyEvent(0, 0, action, key, 0, meta))
        }
        onScreen {}
    }

    private fun documentOf(text: String): MarkdownDocument {
        lateinit var document: MarkdownDocument
        instrumentation.runOnMainSync {
            document = MarkdownDocument(text)
            if (!text.startsWith("```log")) document.finish()
        }
        return document
    }

    private companion object {
        const val FOCUS_INPUT = android.view.accessibility.AccessibilityNodeInfo.FOCUS_INPUT
    }
}

/** A box with a height in pixels. */
@androidx.compose.runtime.Composable
private fun Block(height: Int, modifier: Modifier = Modifier) {
    CompositionLocalProvider(LocalDensity provides Density(1f)) {
        Box(modifier.fillMaxWidth().height(height.dp))
    }
}

/** Shows all code in views without a height. */
private object EmptyViews : MarkdownCodeBlockRenderer<View> {
    override fun onCreateView(context: Context): View = View(context)

    override fun onBindView(view: View, code: MarkdownCode) = Unit
}
