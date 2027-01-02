package com.rork.markdown

import android.app.Activity
import android.app.Instrumentation.ActivityMonitor
import android.app.Instrumentation.ActivityResult
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.net.Uri
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.PointerIcon
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Taps on the links and the boxes of tasks, which the tests find by their colors. */
internal class TextTapsTest {
    private val uris = mutableListOf<String>()
    private val tasks = mutableListOf<MarkdownTask>()
    private var clicks = 0

    @Test
    fun aTapOnALinkGoesToItsListenerAndOneElsewhereToTheView() {
        val texts =
            listOf("An [address](notes/today.md) here", "كلمة [رابط](notes/today.md) هنا")
        for (text in texts) {
            val view = viewInWindow(text)
            TestScreen(view).use { screen ->
                val link = screen.onScreen { view.areaOf(Color.GREEN) }
                screen.onScreen {
                    for (x in listOf(link.centerX(), link.left + 1, link.right - 1)) {
                        view.tap(x, link.centerY())
                    }
                }
                assertEquals(List(3) { "notes/today.md" }, screen.onScreen { uris.toList() })
                assertEquals(0, clicks)

                screen.onScreen { view.tap(link.left - 12, link.centerY()) }
                screen.onScreen { view.tap(link.right + 12, link.centerY()) }
                assertEquals(3 to 2, screen.onScreen { uris.size to clicks })
            }
            uris.clear()
            clicks = 0
        }
    }

    /** An app can change the text between two frames, and a finger can come before the next one. */
    @Test
    fun aTapBeforeTheLayoutOfANewTextOpensNothing() = onMainThread {
        val view = viewOf("[Address](/first)")
        val link = view.areaOf(Color.GREEN)
        view.document = MarkdownDocument("[Address](/second)")
        view.tap(link.centerX(), link.centerY())
        assertEquals(emptyList(), uris)
    }

    /**
     * The link that the finger landed on moves down, and another one takes its place.
     *
     * The highlight goes once it no longer fits.
     */
    @Test
    fun theLinkThatWasPressedOpensOnlyWhileTheTextHasIt() = onMainThread {
        for ((later, isTap) in
            listOf(
                "[Other](/second)\n\n[Address](/first)" to true,
                "[Address](/second)" to false,
                "Address /first" to false,
            )) {
            val view = viewOf("[Address](/first)")
            val link = view.areaOf(Color.GREEN)
            val (x, y) = link.centerX() to link.centerY()
            view.touch(MotionEvent.ACTION_DOWN, x, y)
            assertTrue(Color.YELLOW in view.picture().colors())
            view.document!!.text = later
            view.layoutAt()
            assertFalse(Color.YELLOW in view.picture().colors())
            view.touch(MotionEvent.ACTION_UP, x, y)
            assertEquals(if (isTap) listOf("/first") else emptyList(), uris, later)
            uris.clear()
        }
    }

    /** A scrolling view that moves the text back to its place moves the view under the finger. */
    @Test
    fun aFingerThatStaysTapsAlsoWhenTheViewMoves() = onMainThread {
        val view = viewOf("[Address](/address)")
        val link = view.areaOf(Color.GREEN)
        view.touch(MotionEvent.ACTION_DOWN, link.left + 1, link.centerY())
        view.touch(MotionEvent.ACTION_UP, link.left + 1, link.centerY(), movedBy = 200)
        assertEquals(listOf("/address"), uris)
    }

    @Test
    fun aTouchThatLeavesALinkOrABoxIsNoClickOnTheView() {
        val view = viewInWindow("[Address](/address)\n\n- [ ] Milk")
        TestScreen(view).use { screen ->
            for (color in listOf(Color.GREEN, Color.RED)) {
                val area = screen.onScreen { view.areaOf(color) }
                val (x, y) = area.centerX() to area.centerY()
                screen.onScreen {
                    view.touch(MotionEvent.ACTION_DOWN, x, y)
                    view.touch(MotionEvent.ACTION_MOVE, x + 100, y)
                    view.touch(MotionEvent.ACTION_UP, x + 100, y)
                    view.touch(MotionEvent.ACTION_DOWN, x, y)
                    view.touch(MotionEvent.ACTION_UP, x + 100, y)
                }
                assertEquals(0, screen.onScreen { clicks })
            }
            screen.onScreen { view.tap(view.width - 1, view.height - 1) }
            assertEquals(1, screen.onScreen { clicks })
            val link = screen.onScreen { view.areaOf(Color.GREEN) }
            screen.onScreen {
                view.touch(MotionEvent.ACTION_DOWN, link.centerX(), link.centerY())
                view.document = MarkdownDocument("Text")
                view.touch(MotionEvent.ACTION_UP, link.centerX(), link.centerY())
            }
            assertEquals(1, screen.onScreen { clicks })
        }
        assertEquals(emptyList(), uris)
        assertEquals(emptyList(), tasks)
    }

    @Test
    fun aTouchThatBecomesSomethingElseIsNoTap() = onMainThread {
        val view = viewOf("[Address](/address)\n\n- [ ] Milk")
        for (color in listOf(Color.GREEN, Color.RED)) {
            val area = view.areaOf(color)
            val (x, y) = area.centerX() to area.centerY()
            val endings =
                listOf<() -> Unit>(
                    { view.touch(MotionEvent.ACTION_MOVE, x + 100, y) },
                    { view.touch(MotionEvent.ACTION_POINTER_DOWN, x, y) },
                    { view.touch(MotionEvent.ACTION_CANCEL, x, y) },
                    { assertTrue(view.performLongClick()) },
                    { assertTrue(view.performContextClick()) },
                    { view.isEnabled = false },
                    {
                        view.isEnabled = false
                        view.isEnabled = true
                    },
                    { view.document = view.document!!.also { view.document = null } },
                )
            view.setOnLongClickListener { true }
            view.setOnContextClickListener { true }
            for (end in endings) {
                view.touch(MotionEvent.ACTION_DOWN, x, y)
                end()
                assertFalse(Color.YELLOW in view.layoutAt().picture().colors())
                view.touch(MotionEvent.ACTION_UP, x, y)
                view.isEnabled = true
            }
            view.touch(MotionEvent.ACTION_DOWN, x, y)
            view.touch(MotionEvent.ACTION_UP, x + 100, y)
            view.isEnabled = false
            view.tap(x, y)
            view.isEnabled = true
            view.layoutAt(view.paddingLeft + view.paddingRight).tap(x, y)
            view.layoutAt()
        }
        assertEquals(emptyList(), uris)
        assertEquals(emptyList(), tasks)
    }

    @Test
    fun aTapOnABoxOrBesideItGivesItsTask() {
        val texts = listOf("Text\n\n- [ ] Milk\n- [x] Tea", "نص\n\n- [ ] حليب\n- [x] شاي")
        for ((text, side) in texts zip listOf(-1, 1)) {
            val view = viewInWindow(text)
            TestScreen(view).use { screen ->
                val box = screen.onScreen { view.areaOf(Color.RED) }
                screen.onScreen { view.tap(box.centerX(), box.centerY()) }
                screen.onScreen { view.tap(box.centerX() + side * box.width(), box.centerY()) }
                val task = MarkdownTask(text.indexOf("[ ]").let { it..it + 2 }, text)
                assertEquals(listOf(task, task), screen.onScreen { tasks.toList() })
                assertEquals(0, clicks)

                screen.onScreen { view.tap(box.centerX() - side * 3 * box.width(), box.centerY()) }
                assertEquals(2 to 1, screen.onScreen { tasks.size to clicks })
                screen.onScreen {
                    view.setOnTaskClickListener(null)
                    view.tap(box.centerX(), box.centerY())
                }
                assertEquals(2 to 2, screen.onScreen { tasks.size to clicks })
            }
            tasks.clear()
            clicks = 0
        }
    }

    @Test
    fun aTaskCountsOnlyWhileTheTextUpToItStaysTheSame() = onMainThread {
        val text = "- [x] Eggs\n- [ ] Milk\n- [x] Tea"
        for ((later, isTap) in
            listOf(
                "$text and bread" to true,
                text.replace("[x] Tea", "[ ] Tea") to true,
                text.replace("[x] Eggs", "[ ] Eggs") to false,
                text.replace("[ ] Milk", "[x] Milk") to false,
                text.replace("Eggs", "Nuts") to false,
                "- [x] Eggs" to false,
            )) {
            val view = viewOf(text)
            val box = view.areaOf(Color.RED)
            view.touch(MotionEvent.ACTION_DOWN, box.centerX(), box.centerY())
            view.document!!.text = later
            view.touch(MotionEvent.ACTION_UP, box.centerX(), box.centerY())
            assertEquals(if (isTap) 1 else 0, tasks.size, later)
            for (task in tasks) assertEquals(later.indexOf("[ ] Milk"), task.markerRange.first)
            tasks.clear()
        }
    }

    /** The box still shows the open task, which the app already checked. */
    @Test
    fun aBoxIsNoTaskWhileAnotherThreadReadsItsChange() = onMainThread {
        val text = "[a]: /${"a".repeat(41_000)}\n\n- [ ] Milk"
        val view = viewOf(text)
        val box = view.areaOf(Color.RED)
        view.document!!.text = text.replace("[ ]", "[x]")
        assertTrue(view.document!!.core.isReading)
        view.tap(box.centerX(), box.centerY())
        assertEquals(0, tasks.size)
    }

    @Test
    fun aBoxChangesWithTheText() = onMainThread {
        val view = viewOf("- [ ] Milk")
        val document = view.document!!
        view.setOnTaskClickListener { _, task ->
            document.text = task.toggleIn(document.text)
            document.finish()
        }
        val box = view.areaOf(Color.RED)
        for (text in listOf("- [x] Milk", "- [ ] Milk")) {
            view.tap(box.centerX(), box.centerY())
            assertEquals(text, document.text)
            view.layoutAt()
        }
        assertEquals(box, view.areaOf(Color.RED))
    }

    @Test
    fun aLinkInATableOpensWhereTheTableIsScrolledTo() = onMainThread {
        val cells = "Some long words | ".repeat(6)
        val view = viewOf("| $cells End |\n|${"---|".repeat(7)}\n| $cells [End](/end) |")
        val card = view.cards.single()
        view.scroll(card, card.offsets.last)
        val link = view.areaOf(Color.GREEN)
        view.tap(link.centerX(), link.centerY())
        assertEquals(listOf("/end"), uris)
        view.scroll(card, 0)
        view.tap(link.centerX(), link.centerY())
        assertEquals(1, uris.size)
    }

    @Test
    fun aLinkOnAWideFormulaOpensOnlyWhereTheFormulaShows() = onMainThread {
        val view = viewOf("Text [then \$\\sqrt{$SUM}\$](/sum)")
        val card = view.cards.single()
        val y = view.paddingTop + card.frame.centerY().toInt()
        for (offset in listOf(card.offsets.first, card.offsets.last)) {
            view.scroll(card, offset)
            view.tap(view.width - view.paddingRight - 20, y)
            view.tap(view.width - 20, y)
        }
        assertEquals(listOf("/sum", "/sum"), uris)
    }

    /** The hidden end of the link lies right of its card, under the box. */
    @Test
    fun aBoxReactsBesideALinkOnAWideFormula() = onMainThread {
        val view = viewOf("- [ ] حليب [\$\\sqrt{$SUM}\$](/sum)")
        val box = view.areaOf(Color.RED)
        val card = view.cards.single().frame
        val y = view.paddingTop + card.top.toInt() + 4
        view.tap(box.centerX(), y)
        assertEquals(1 to 0, tasks.size to uris.size)
        view.tap(view.paddingLeft + card.right.toInt() - 4, y)
        assertEquals(1 to 1, tasks.size to uris.size)
    }

    @Test
    fun aMouseShowsAHandOnlyWhereAClickDoesSomething() = onMainThread {
        val view = viewOf("Text [address](/address)\n\n- [ ] Milk")
        val hand = PointerIcon.getSystemIcon(view.context, PointerIcon.TYPE_HAND)
        val bar = PointerIcon.getSystemIcon(view.context, PointerIcon.TYPE_TEXT)
        fun iconAt(x: Int, y: Int): PointerIcon? {
            val event = event(MotionEvent.ACTION_HOVER_MOVE, x, y)
            event.source = InputDevice.SOURCE_MOUSE
            return view.onResolvePointerIcon(event, 0)
        }
        val (link, box) = view.areaOf(Color.GREEN) to view.areaOf(Color.RED)
        assertEquals(hand, iconAt(link.centerX(), link.centerY()))
        assertEquals(hand, iconAt(box.centerX(), box.centerY()))
        assertEquals(bar, iconAt(2, link.centerY()))
        view.setOnTaskClickListener(null)
        assertEquals(bar, iconAt(box.centerX(), box.centerY()))
        view.isTextSelectable = false
        assertNull(iconAt(box.centerX(), box.centerY()))
    }

    /** A monitor takes the place of the browser, so that no other app starts. */
    @Test
    fun aLinkThatTheAppLeavesToTheViewOpensInAnotherApp() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val opened = mutableListOf<Intent>()
        val monitor =
            object : ActivityMonitor() {
                override fun onStartActivity(intent: Intent): ActivityResult {
                    opened += intent
                    return ActivityResult(Activity.RESULT_OK, null)
                }
            }
        instrumentation.addMonitor(monitor)
        try {
            onMainThread {
                val addresses =
                    listOf(
                        "HTTPS://example.com/a?b=c#d",
                        "mailto:a@example.com",
                        "today.md",
                        "#a",
                        "file:/a",
                        "content://com.example.app/a",
                    )
                for (address in addresses) {
                    val view = viewOf("[Address]($address)")
                    view.setOnLinkClickListener(null)
                    val link = view.areaOf(Color.GREEN)
                    view.tap(link.centerX(), link.centerY())
                }
            }
        } finally {
            instrumentation.removeMonitor(monitor)
        }
        val links = listOf("https://example.com/a?b=c#d", "mailto:a@example.com").map(Uri::parse)
        assertEquals(links, opened.map(Intent::getData))
        assertTrue(opened.all { it.hasCategory(Intent.CATEGORY_BROWSABLE) })
    }

    /**
     * Android throws an exception for each of these addresses, which the view has to catch.
     *
     * An intent holds less than 1 MB. A letter of the address takes one byte of it on Android 14 and two
     * bytes on Android 10. The address is not longer than that needs, because the heap of a test can
     * end at 16 MB.
     */
    @Test
    fun anAddressThatAndroidRefusesDoesNothing() = onMainThread {
        val long = "https://example.com/" + "a".repeat(1_100_000)
        for (address in listOf("no-such-app:address", long)) {
            val view = viewOf("[Address]($address)")
            view.setOnLinkClickListener { _, uri -> uris.add(uri.toString()) && false }
            val link = view.areaOf(Color.GREEN)
            view.tap(link.centerX(), link.centerY())
            assertEquals(address, uris.last())
        }
    }

    /** Creates a view for a window, which runs its click listener. */
    private fun viewInWindow(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread { view = viewOf(text) }
        return view
    }

    /** Creates a view whose listeners note what they get. */
    private fun viewOf(text: String): MarkdownView {
        val view = brightView()
        view.setPadding(60, 40, 60, 40)
        view.document = MarkdownDocument(text)
        view.setOnClickListener { clicks++ }
        view.setOnLinkClickListener { _, uri -> uris.add(uri.toString()) }
        view.setOnTaskClickListener { _, task -> tasks += task }
        return view.layoutAt()
    }

    private fun MarkdownView.areaOf(color: Int): Rect =
        assertNotNull(picture().areaOf(color), "No pixel has the color.")

    private fun Bitmap.areaOf(color: Int): Rect? {
        val area = Rect()
        for (y in 0 until height) {
            for (x in 0 until width) {
                if (getPixel(x, y) == color) area.union(Rect(x, y, x + 1, y + 1))
            }
        }
        return area.takeUnless(Rect::isEmpty)
    }

    private fun MarkdownView.tap(x: Int, y: Int) {
        touch(MotionEvent.ACTION_DOWN, x, y)
        touch(MotionEvent.ACTION_UP, x, y)
    }

    /** Sends a touch at a point of the view, which moved up by [movedBy] since the first touch. */
    private fun MarkdownView.touch(action: Int, x: Int, y: Int, movedBy: Int = 0) {
        val event = event(action, x, y)
        event.offsetLocation(0f, movedBy.toFloat())
        dispatchTouchEvent(event)
        event.recycle()
    }

    private fun event(action: Int, x: Int, y: Int): MotionEvent {
        val time = SystemClock.uptimeMillis()
        return MotionEvent.obtain(time, time, action, x.toFloat(), y.toFloat(), 0)
    }

    private companion object {
        val SUM = (1..30).joinToString(" + ") { "x_{$it}" }
    }
}
