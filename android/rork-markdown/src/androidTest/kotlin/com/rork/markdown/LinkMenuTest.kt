package com.rork.markdown

import android.app.Activity
import android.app.Instrumentation.ActivityMonitor
import android.app.Instrumentation.ActivityResult
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Color
import android.graphics.Rect
import android.os.SystemClock
import android.view.ContextMenu
import android.view.InputDevice
import android.view.MotionEvent
import android.view.MotionEvent.ACTION_DOWN
import android.view.MotionEvent.ACTION_MOVE
import android.view.MotionEvent.ACTION_UP
import android.view.View
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.core.CoreLibrary
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The menu that a long press or a right click on a link opens. */
internal class LinkMenuTest {
    private val taps = mutableListOf<String>()

    /** The latest menu, and the address that the listener of the app got with it. */
    private var menu: ContextMenu? = null
    private var address: String? = null

    /** The time of the latest touch. */
    private var time = SystemClock.uptimeMillis()

    /**
     * Android opens the menu of a view that takes long clicks, as one with a listener for the menu
     * does, and the library that of any other. A composable sets again with each update whether the
     * reader can select text, also during a touch.
     */
    @Test
    fun aLongPressOpensTheMenuAndIsNoTap() {
        val cases = listOf(true, false).flatMap { listOf(it to true, it to false) }
        for ((canSelect, isLongClickable) in cases) {
            val view = viewInWindow("One [two](https://example.com/a) three")
            onMainThread {
                view.isTextSelectable = canSelect
                view.isLongClickable = isLongClickable
            }
            TestScreen(view).use { screen ->
                val link = screen.onScreen(view::link)
                screen.onScreen { view.touch(ACTION_DOWN, link) }
                screen.onScreen { view.isTextSelectable = canSelect }
                screen.waitFor("No menu opens.") { menu != null }
                screen.onScreen { view.touch(ACTION_UP, link) }
                assertEquals("https://example.com/a", address)
                val selects = if (canSelect) listOf(R.id.markdown_select_link) else emptyList()
                assertEquals(LINK_ENTRIES + selects, screen.onScreen(::entries))
                assertNull(screen.onScreen { view.selectedText })
                assertEquals(emptyList(), taps)
                screen.onScreen { menu!!.close() }
            }
            menu = null
        }
    }

    @Test
    fun aMouseDragsThePageByALinkInTextThatCannotBeSelected() {
        val view = viewInWindow("[Two](/a)" + "\n\nText".repeat(60))
        onMainThread { view.isTextSelectable = false }
        TestScreen(view).use { screen ->
            val place = screen.onScreen(view::link)
            screen.onScreen {
                screen.scrollView.touch(ACTION_DOWN, place, MotionEvent.BUTTON_PRIMARY)
                repeat(4) {
                    place.offset(0, -40)
                    screen.scrollView.touch(ACTION_MOVE, place, MotionEvent.BUTTON_PRIMARY)
                }
                screen.scrollView.touch(ACTION_UP, place)
                assertTrue(screen.scrollView.scrollY > 0, "The page did not move.")
            }
        }
    }

    /** A link in the selected text has the menu of the text, as in a `TextView`. */
    @Test
    fun aRightClickOpensTheMenuOfALinkUnlessItIsSelected() {
        val view = viewInWindow("[Two *three*](https://example.com/a) four")
        TestScreen(view).use { screen ->
            val link = screen.onScreen(view::link)
            screen.rightClick(view, link)
            assertEquals("https://example.com/a", address)
            screen.onScreen { menu!!.performIdentifierAction(R.id.markdown_select_link, 0) }
            screen.onScreen { menu!!.close() }
            assertEquals("Two three", screen.onScreen { view.selectedText })
            screen.rest()
            screen.rightClick(view, link)
            assertNull(address)
            assertEquals(android.R.id.copy, screen.onScreen(::entries).first())
            screen.onScreen { menu!!.close() }
        }
    }

    /** The app gets the address first, as it does for a tap. */
    @Test
    fun theEntriesOpenCopyAndShareTheAddress() {
        val view = viewInWindow("[Two](notes/today.md)")
        val shared = mutableListOf<Intent>()
        val monitor =
            object : ActivityMonitor() {
                override fun onStartActivity(intent: Intent): ActivityResult? {
                    if (intent.action != Intent.ACTION_CHOOSER) return null
                    shared += intent
                    return ActivityResult(Activity.RESULT_OK, null)
                }
            }
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.addMonitor(monitor)
        try {
            TestScreen(view).use { screen ->
                val link = screen.onScreen(view::link)
                for (entry in LINK_ENTRIES) {
                    screen.rightClick(view, link)
                    screen.onScreen { menu!!.performIdentifierAction(entry, 0) }
                    screen.onScreen { menu!!.close() }
                }
                assertEquals(listOf("notes/today.md"), taps)
                screen.waitForFocus()
                val clipboard = view.context.getSystemService(ClipboardManager::class.java)
                assertEquals("notes/today.md", clipboard.primaryClip?.getItemAt(0)?.text)
            }
        } finally {
            instrumentation.removeMonitor(monitor)
        }
        @Suppress("DEPRECATION")
        val sent = shared.single().getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
        assertEquals("notes/today.md", sent?.getStringExtra(Intent.EXTRA_TEXT))
    }

    /** The tests of the core and of iOS read the same addresses. */
    @Test
    fun theMenuShowsWhereALinkGoes() {
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val rows = assets.open("link-addresses/shown.tsv").bufferedReader().readLines().drop(1)
        assertTrue(rows.isNotEmpty())
        for (row in rows) {
            val (address, text) = row.split("\t")
            val shown = CoreLibrary.shownAddress(address.encodeToByteArray()).decodeToString()
            assertEquals(text, shown.filterNot { it in "\u2066\u2069" })
        }
    }

    private fun entries(): List<Int> {
        val menu = menu!!
        return List(menu.size()) { menu.getItem(it).itemId }
    }

    private fun viewInWindow(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.setPadding(60, 40, 60, 40)
            view.document = MarkdownDocument(text)
            view.setOnLinkClickListener { _, uri -> taps.add(uri.toString()) }
            view.setOnCreateContextMenuListener { opened, _, info ->
                menu = opened
                address = (info as? MarkdownView.LinkContextMenuInfo)?.uri?.toString()
            }
            view.layoutAt()
        }
        return view
    }

    private fun TestScreen<*>.waitFor(failure: String, condition: () -> Boolean) {
        var count = 0
        frames { !condition() && ++count < MOST_FRAMES }
        assertTrue(onScreen(condition), failure)
    }

    private fun TestScreen<*>.rightClick(view: MarkdownView, place: Rect) = onScreen {
        view.touch(ACTION_DOWN, place, MotionEvent.BUTTON_SECONDARY)
        view.touch(ACTION_UP, place, MotionEvent.BUTTON_SECONDARY)
    }

    /**
     * Sends a touch or the click of a mouse in the middle of a place in the view, 10 ms after the one
     * before.
     */
    private fun View.touch(action: Int, place: Rect, button: Int = 0) {
        time += 10
        val pointer = MotionEvent.PointerProperties().apply { id = 0 }
        val point = MotionEvent.PointerCoords()
        val (left, top) = IntArray(2).also(::getLocationOnScreen)
        point.x = place.exactCenterX() + left
        point.y = place.exactCenterY() + top
        val source =
            if (button == 0) InputDevice.SOURCE_TOUCHSCREEN else InputDevice.SOURCE_MOUSE
        val event =
            MotionEvent.obtain(
                time, time, action, 1, arrayOf(pointer), arrayOf(point), 0, button, 1f, 1f, 0, 0,
                source, 0,
            )
        event.offsetLocation(-left.toFloat(), -top.toFloat())
        dispatchTouchEvent(event)
        event.recycle()
    }

    private companion object {
        /** How many frames a test waits, which is much longer than a long press. */
        const val MOST_FRAMES = 600

        val LINK_ENTRIES =
            listOf(R.id.markdown_open_link, R.id.markdown_copy_link, R.id.markdown_share_link)
    }
}

/** Returns the place of the only link of a view, which it finds by its color. */
private fun MarkdownView.link(): Rect {
    val picture = picture()
    val link = Rect()
    for (y in 0 until height) {
        for (x in 0 until width) {
            if (picture.getPixel(x, y) == Color.GREEN) link.union(Rect(x, y, x + 1, y + 1))
        }
    }
    return link
}
