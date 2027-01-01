package com.rork.markdown

import android.content.Context
import android.graphics.Rect
import android.os.Build
import android.os.SystemClock
import android.util.Size
import android.view.ContextMenu
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import org.junit.After
import org.junit.Assume.assumeTrue

/** How a keyboard reaches what reacts to a tap. */
internal class KeyboardFocusTest {
    private val taps = mutableListOf<String>()

    /** The touch mode belongs to the device and not to a test. */
    @After
    fun returnToTouchMode() = InstrumentationRegistry.getInstrumentation().setInTouchMode(true)

    /** The last button stands for the rest of the page, to which the focus has to get as well. */
    @Test
    fun aKeyboardReachesWhatReactsToATap() {
        val text =
            """
            |Read [one](/1) and [two](/2).
            |
            |- [ ] Buy [milk](/milk)
            |
            |```kotlin
            |val a = 1
            |```
            |
            || [three](/3) | b [four](/4) |
            ||---|---|
            || c | ![A bridge](bridge.png) |
            |
            |![A tower](tower.png)
            """.trimMargin()
        val links = listOf("one", "two", "milk", "Copy", "three", "four")
        val pictures = listOf("A bridge", "A tower")
        val all = listOf("one", "two", "Buy milk", "milk", "Copy", "three", "four") + pictures
        for (listens in listOf(false, true)) {
            taps.clear()
            val view = view(text)
            onMainThread { if (listens) view.listen() }
            keyboardScreen(view).use { screen ->
                val stops = if (listens) all else links
                for (stop in stops) {
                    screen.press(KeyEvent.KEYCODE_TAB)
                    assertEquals(stop, screen.focus(view))
                    screen.press(KeyEvent.KEYCODE_ENTER)
                    assertEquals(stop, screen.focus(view))
                }
                screen.press(KeyEvent.KEYCODE_TAB)
                assertEquals("After", screen.focus(view))
                for (stop in stops.reversed()) {
                    screen.pressBack()
                    assertEquals(stop, screen.focus(view))
                }
                screen.pressBack()
                assertEquals("Before", screen.focus(view))
            }
            val opened = listOf("/1", "/2", "/milk", "/3", "/4")
            val tapped = if (listens) opened.toMutableList() else opened
            if (listens) {
                (tapped as MutableList).add(2, "task")
                tapped += listOf("bridge.png", "tower.png")
            }
            assertEquals(tapped, taps)
        }
    }

    /** A screen reader has a single stop for the task, and passes over the wordless picture. */
    @Test
    fun aKeyReachesPicturesWithoutWordsAndBothPartsOfATask() {
        val view = view("- [ ] [![A photo](a.png)](/photo)\n\n![](b.png)")
        onMainThread { view.listen() }
        keyboardScreen(view).use { screen ->
            repeat(3) {
                screen.press(KeyEvent.KEYCODE_TAB)
                screen.press(KeyEvent.KEYCODE_ENTER)
            }
            assertEquals(listOf("task", "/photo", "b.png"), taps)
            val frames = List(3) {
                screen.pressBack()
                screen.onScreen { Rect().also(view::getFocusedRect) }
            }
            assertEquals(3, frames.toSet().size)
        }
    }

    /** Android would go to the links after all buttons, because it finds views and not links. */
    @Test
    fun theViewsOfTheAppAreInTheOrderOfTheText() {
        fun block(name: String) = "```$name\ncode\n```\n\n"
        val view =
            view("${block("a")}[one](/1)\n\n${block("none")}[two](/2)\n\n${block("b")}${block("c")}")
        onMainThread { view.codeBlockRenderers = listOf(Buttons) }
        keyboardScreen(view).use { screen ->
            val stops = listOf("a 1", "a 2", "one", "two", "b 1", "b 2", "c 1", "c 2")
            for (key in listOf(KeyEvent.KEYCODE_TAB, KeyEvent.KEYCODE_DPAD_DOWN)) {
                for (stop in stops + "After") {
                    screen.press(key)
                    assertEquals(stop, screen.focus(view))
                }
                for (stop in stops.reversed() + "Before") {
                    if (key == KeyEvent.KEYCODE_TAB) screen.pressBack()
                    else screen.press(KeyEvent.KEYCODE_DPAD_UP)
                    assertEquals(stop, screen.focus(view))
                }
            }
        }
    }

    /**
     * Only a view can tell whether it takes the focus, and one far from the screen does not exist. The
     * tall one moves the last link below the place where the text ended before.
     */
    @Test
    fun aKeyFindsTheViewsOfTheAppFarFromTheScreen() {
        fun block(name: String) = "```$name\ncode\n```\n\n"
        val gap = "Text\n\n".repeat(200)
        val view = view("[one](/1)\n\n$gap${block("none")}${block("a")}$gap${block("tall")}[two](/2)")
        onMainThread { view.codeBlockRenderers = listOf(Buttons) }
        keyboardScreen(view).use { screen ->
            val stops = listOf("one", "a 1", "a 2", "two")
            for (stop in stops) {
                screen.press(KeyEvent.KEYCODE_TAB)
                assertEquals(stop, screen.focus(view))
            }
            for (stop in stops.reversed().drop(1)) {
                screen.pressBack()
                assertEquals(stop, screen.focus(view))
            }
        }
    }

    /**
     * The view had nothing for the focus while it was on the screen. It stays when it is less than a
     * window away, but gets no new code there.
     */
    @Test
    fun aKeyFindsAButtonThatNewCodeBringsOutOfSight() {
        for (isNear in listOf(true, false)) {
            val view = view("Text\n\n".repeat(20))
            onMainThread { view.codeBlockRenderers = listOf(Steps) }
            keyboardScreen(view).use { screen ->
                screen.frame {
                    val near = view.rootView.height * 7 / 4 * 20 / view.height
                    val gap = "Text\n\n".repeat(if (isNear) near else 200)
                    view.document = MarkdownDocument("[one](/1)\n\n$gap```\nsteps")
                }
                for (isAtEnd in listOf(true, false)) {
                    screen.rest()
                    screen.frame { screen.scrollView.scrollTo(0, if (isAtEnd) view.height else 0) }
                    screen.rest()
                    assertEquals(isAtEnd || isNear, screen.onScreen { view.childCount == 1 })
                }
                screen.frame { view.document!!.append("\nstart") }
                for (stop in listOf("one", "start")) {
                    screen.press(KeyEvent.KEYCODE_TAB)
                    assertEquals(stop, screen.focus(view))
                }
            }
        }
    }

    /**
     * Tab goes to a link far below the screen, and the arrow key follows before a worker laid out the
     * text there. The link can also end a paragraph that is too long for the main thread.
     */
    @Test
    fun anArrowKeyGoesOnFromALinkWhoseTextHasNoLayoutYet() {
        val (gap, words) = "\n\nText".repeat(200) to " Some more text".repeat(400)
        val (tab, down) = KeyEvent.KEYCODE_TAB to KeyEvent.KEYCODE_DPAD_DOWN
        val back = listOf(tab, down, KeyEvent.KEYCODE_DPAD_UP)
        val links = "[two](/2)\n\n[three](/3)"
        val table = "| [two](/2) | [beside](/b) |\n|--|--|\n| [three](/3) | Text |"
        for ((text, keys, stop) in listOf(
            Triple("$gap\n\n$links", listOf(tab, down), "three"),
            Triple("$gap\n\n$links", back, "two"),
            Triple("$words $links", listOf(tab, down), "three"),
            Triple("$words $links", back, "two"),
            Triple("$words $links", listOf(tab, KeyEvent.KEYCODE_DPAD_UP), "two"),
            Triple("$gap\n\n$table", listOf(tab, down), "three"),
            Triple("$gap\n\n$links$gap", listOf(tab, down, down), "three"),
        )) {
            val workers = TestWorkers()
            val view = view("")
            onMainThread {
                view.document = MarkdownDocument("[one](/1)$text").withWorkers(workers)
            }
            keyboardScreen(view).use { screen ->
                screen.onScreen {
                    view.requestFocus(View.FOCUS_FORWARD)
                    for (key in keys) view.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, key))
                    while (workers.runJob()) Unit
                }
                screen.rest()
                assertEquals(stop, screen.focus(view))
            }
        }
    }

    /** An arrow key looks half a screen ahead, where the first view does not take the focus. */
    @Test
    fun anArrowKeyPassesViewsBelowTheScreenThatTakeNoFocus() {
        val view = view("Text\n\n".repeat(60) + "```none\ncode\n```\n\n".repeat(20))
        onMainThread { view.codeBlockRenderers = listOf(Buttons) }
        keyboardScreen(view).use { screen ->
            for (step in 1..20) screen.press(KeyEvent.KEYCODE_DPAD_DOWN)
            assertEquals("After", screen.focus(view))
        }
    }

    /** Shows a button for each line after the first one. */
    private object Steps : MarkdownStreamingCodeBlockRenderer<LinearLayout> {
        override fun onCreateView(context: Context): LinearLayout =
            LinearLayout(context).apply { minimumHeight = 50 }

        override fun onBindView(view: LinearLayout, code: MarkdownCode) {
            view.removeAllViews()
            onAppendCode(view, code.text)
        }

        override fun onAppendCode(view: LinearLayout, code: String) {
            for (step in code.lines().drop(1)) {
                view.addView(Button(view.context).apply { text = step })
            }
        }
    }

    /** Shows two buttons below each other, or nothing that takes the focus. */
    private object Buttons : MarkdownCodeBlockRenderer<LinearLayout> {
        override fun onCreateView(context: Context): LinearLayout =
            LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }

        override fun onBindView(view: LinearLayout, code: MarkdownCode) {
            view.removeAllViews()
            view.minimumHeight = if (code.language == "tall") 5000 else 50
            if (code.language == "none" || code.language == "tall") return
            for (number in 1..2) {
                view.addView(Button(view.context).apply { text = "${code.language} $number" })
            }
        }
    }

    /** A screen reader goes to the focus of the keyboard, and finds the text beside it there. */
    @Test
    fun aPictureWithoutWordsIsForAScreenReaderOnlyWithTheFocus() {
        val view = view("![](a.png)\n\n[Link](/link)")
        onMainThread { view.listen() }
        keyboardScreen(view).use { screen ->
            screen.press(KeyEvent.KEYCODE_TAB)
            val picture = focusedNode()
            assertTrue(picture.isClickable && picture.isImportantForAccessibility, "$picture")
            assertEquals(picture, picture.parent.getChild(0))
            assertTrue(picture.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
            screen.press(KeyEvent.KEYCODE_TAB)
            assertTrue(picture.refresh() && picture.isAccessibilityFocused, "$picture")
            val link = focusedNode()
            assertTrue(link.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
            assertTrue(picture.refresh())
            assertFalse(picture.isClickable || picture.isImportantForAccessibility, "$picture")
        }
    }

    /** The end of a selection takes the view out of the reach of keys again. */
    @Test
    fun anAppKeepsKeysAwayFromTheTextAlsoWhileItIsSelected() {
        val view = view("Some words before [one](/1).")
        onMainThread { view.isFocusable = false }
        keyboardScreen(view).use { screen ->
            screen.press(KeyEvent.KEYCODE_TAB)
            assertEquals("After", screen.focus(view))
            screen.tap(view, view.paddingLeft + 20, view.paddingTop + 20, times = 2)
            screen.rest()
            assertEquals("Some", screen.onScreen { view.selectedText })
            screen.press(KeyEvent.KEYCODE_TAB)
            assertEquals("After", screen.focus(view))
        }
    }

    /** An app shows only the start of a text in a view that is lower than the text. */
    @Test
    fun aKeyLeavesOutTheLinksThatTheViewCutsOff() {
        val view = view((1..9).joinToString("\n\n") { "[$it](/$it)" })
        keyboardScreen(view).use { screen ->
            screen.cutOff(view)
            screen.rest()
            val seen = List(4) {
                screen.press(KeyEvent.KEYCODE_TAB)
                screen.focus(view)
            }
            assertEquals(listOf("1", "2", "3", "After"), seen)
            screen.pressBack()
            assertEquals("3", screen.focus(view))
            screen.press(KeyEvent.KEYCODE_DPAD_DOWN)
            assertEquals("After", screen.focus(view))
            screen.press(KeyEvent.KEYCODE_DPAD_UP)
            assertEquals("3", screen.focus(view))
            screen.onScreen { view.scrollBy(0, view.height) }
            repeat(2) { screen.press(KeyEvent.KEYCODE_TAB) }
            assertEquals("5", screen.focus(view))
            screen.onScreen { view.scrollTo(0, 0) }
            screen.pressBack()
            assertEquals("3", screen.focus(view))
        }
    }

    /** The view is above the screen, so nothing of its text is in sight. */
    @Test
    fun aKeyGoesBackToTheLastLinkInAViewThatCutsItsTextOff() {
        val view = view((1..9).joinToString("\n\n") { "[$it](/$it)" })
        keyboardScreen(view, space = 5000).use { screen ->
            screen.cutOff(view)
            screen.onScreen { screen.scrollView.fullScroll(View.FOCUS_DOWN) }
            screen.rest()
            assertEquals("After", screen.focus(view))
            screen.pressBack()
            assertEquals("3", screen.focus(view))
            assertTrue(screen.onScreen { view.showsFocus() })
        }
    }

    @Test
    fun aTextWithNothingToTapIsLeftOut() {
        val view = view("Nothing to tap here.")
        keyboardScreen(view).use { screen ->
            screen.press(KeyEvent.KEYCODE_TAB)
            assertEquals("After", screen.focus(view))
            screen.pressBack()
            assertEquals("Before", screen.focus(view))
        }
    }

    /**
     * The links are far apart, so the page scrolls until the second one is near. The padding stands
     * for the bars of the system, behind which a `ScrollView` would leave a link.
     */
    @Test
    fun anArrowKeyGoesToALinkNearbyAndElseScrollsThePage() {
        val lines = "\n\nSome other text".repeat(40)
        val view = view("[One](/1) or [two](/2)\n\n[three](/3)$lines\n\n[Four](/4)")
        keyboardScreen(view).use { screen ->
            screen.frame { screen.scrollView.setPadding(0, 100, 0, 200) }
            screen.press(KeyEvent.KEYCODE_TAB)
            assertEquals("One", screen.focus(view))
            screen.press(KeyEvent.KEYCODE_DPAD_RIGHT)
            assertEquals("two", screen.focus(view))
            screen.press(KeyEvent.KEYCODE_DPAD_DOWN)
            assertEquals("three", screen.focus(view))
            assertEquals(0, screen.onScreen { screen.scrollView.scrollY })

            screen.press(KeyEvent.KEYCODE_DPAD_DOWN)
            screen.rest()
            val scrolled = screen.onScreen { screen.scrollView.scrollY }
            assertTrue(scrolled in 1..TestScreen.SCREEN_HEIGHT / 2, "$scrolled")
            assertEquals("three", screen.focus(view))

            var presses = 0
            while (screen.focus(view) != "Four") {
                screen.press(KeyEvent.KEYCODE_DPAD_DOWN)
                screen.rest()
                assertTrue(presses++ < 20, "No key reaches the last link.")
            }
            assertTrue(screen.onScreen { view.showsFocus() })
        }
    }

    /**
     * A `RecyclerView` scrolls to the start of a row that gets the focus, and an arrow key alone takes
     * it to the next row.
     */
    @Test
    fun aListShowsTheLinkWithTheFocusInALongRow() {
        val lines = "\n\nSome other text".repeat(40)
        val views = listOf("[One](/1)$lines\n\n[Two](/2)$lines", "[Three](/3)").map(::view)
        InstrumentationRegistry.getInstrumentation().setInTouchMode(false)
        val screen = TestScreen { context ->
            RecyclerView(context).apply {
                layoutManager = LinearLayoutManager(context)
                adapter = Rows(views)
            }
        }
        screen.use {
            screen.waitForFocus()
            val (first, second) = views
            onMainThread { assertTrue(first.requestFocus(View.FOCUS_BACKWARD)) }
            screen.rest()
            assertEquals("Two", screen.focus(first))
            assertTrue(screen.onScreen { first.showsFocus() })

            screen.press(KeyEvent.KEYCODE_DPAD_DOWN)
            screen.rest()
            assertEquals("Two", screen.focus(first))
            var presses = 0
            while (screen.onScreen(first::isFocused)) {
                screen.press(KeyEvent.KEYCODE_DPAD_DOWN)
                screen.rest()
                assertTrue(presses++ < 20, "No key reaches the next row.")
            }
            assertTrue(presses > 1, "The key left out the end of the text.")
            assertEquals("Three", screen.focus(second))
            assertTrue(screen.onScreen { second.showsFocus() })
        }
    }

    /** A `ListView` scrolls toward the end of a long row that gets the focus. */
    @Test
    fun aListViewShowsTheLinkWithTheFocus() {
        val view = view("[One](/1)" + "\n\nSome other text".repeat(40))
        InstrumentationRegistry.getInstrumentation().setInTouchMode(false)
        lateinit var button: Button
        onMainThread { button = Button(view.context) }
        val screen = TestScreen { context ->
            context.listViewOf(button, view).apply { itemsCanFocus = true }
        }
        screen.use {
            screen.waitForFocus()
            onMainThread { button.requestFocus() }
            screen.press(KeyEvent.KEYCODE_TAB)
            screen.rest()
            assertEquals("One", screen.focus(view))
            assertTrue(screen.onScreen { view.showsFocus() })
        }
    }

    /** The first picture fills its cell, and the second one is out of sight beside words. */
    @Test
    fun aTableScrollsToThePictureWithTheFocus() {
        val words = "many words of a column ".repeat(8)
        val view = view("| ![](one) | $words | Text ![](two) |\n|---|---|---|\n| a | b | c |")
        onMainThread { view.listen() }
        keyboardScreen(view).use { screen ->
            screen.press(KeyEvent.KEYCODE_TAB)
            screen.press(KeyEvent.KEYCODE_ENTER)
            screen.press(KeyEvent.KEYCODE_TAB)
            assertTrue(screen.onScreen { view.offset(view.cards.single()) } > 0)
            assertTrue(screen.onScreen { view.showsFocus() })
            screen.press(KeyEvent.KEYCODE_ENTER)
            assertEquals(listOf("one", "two"), taps)
        }
    }

    /**
     * A column of the table is wider than the view, so the second link is out of sight. A key that
     * taps brings it back when the reader scrolled it away.
     */
    @Test
    fun aTableScrollsToTheLinkWithTheFocus() {
        val words = "many words of a column ".repeat(4)
        val row = "| [one](/1) $words | $words | [two](/2) |"
        val view = view("$row\n|---|---|---|\n| a | b | c |")
        keyboardScreen(view).use { screen ->
            screen.press(KeyEvent.KEYCODE_TAB)
            assertEquals("one", screen.focus(view))
            screen.press(KeyEvent.KEYCODE_DPAD_RIGHT)
            assertEquals("two", screen.focus(view))
            val card = screen.onScreen { view.cards.single() }
            assertTrue(screen.onScreen { view.offset(card) } > 0)
            val frame = screen.onScreen { Rect().also(view::getFocusedRect) }
            assertTrue(frame.width() > 20 && frame.right <= view.width, "$frame")

            screen.frame { view.scroll(card, 0) }
            screen.press(KeyEvent.KEYCODE_ENTER)
            assertEquals(emptyList(), taps)
            screen.press(KeyEvent.KEYCODE_ENTER)
            assertEquals(listOf("/2"), taps)
        }
    }

    /**
     * A formula makes the column wider than the view, and the link stands at its right edge. A screen
     * reader that follows the keyboard leaves the link there.
     */
    @Test
    fun aTableScrollsToTheLinkInACellWiderThanTheView() {
        val formula = "$\\mathrm{${"wide".repeat(60)}}$"
        val view = view("| Day | $formula |\n|---|--:|\n| 1 | [link](/link) |")
        keyboardScreen(view).use { screen ->
            val card = screen.onScreen { view.cards.single() }
            assertTrue(card.offsets.last > view.width, "${card.offsets}")
            screen.press(KeyEvent.KEYCODE_TAB)
            val frame = screen.onScreen { Rect().also(view::getFocusedRect) }
            assertTrue(frame.left > 0 && frame.right <= view.width, "$frame")
            val offset = screen.onScreen { view.offset(card) }
            val link = focusedNode()
            assertTrue(link.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
            assertEquals(offset, screen.onScreen { view.offset(card) })
            screen.press(KeyEvent.KEYCODE_ENTER)
            assertEquals(listOf("/link"), taps)
        }
    }

    @Test
    fun holdingEnterOpensTheMenuOfALinkAndIsNoTap() {
        val view = view("[One](/1)")
        var menu: ContextMenu? = null
        var address: String? = null
        onMainThread {
            view.setOnCreateContextMenuListener { opened, _, info ->
                menu = opened
                address = (info as MarkdownView.LinkContextMenuInfo).uri.toString()
            }
        }
        keyboardScreen(view).use { screen ->
            screen.press(KeyEvent.KEYCODE_TAB)
            screen.hold(KeyEvent.KEYCODE_ENTER)
            assertEquals("/1", address)
            assertEquals(emptyList(), taps)
            screen.onScreen { menu!!.close() }
            screen.waitForFocus()
            assertEquals("One", screen.focus(view))
            screen.press(KeyEvent.KEYCODE_SPACE)
            assertEquals(listOf("/1"), taps)
        }
    }

    /** The first change comes above the link, and the second one takes it away. */
    @Test
    fun theFocusStaysOnItsLinkWhileTheTextChanges() {
        val view = view("Read [one](/1).\n\nAnd [two](/2).\n\nAnd [three](/3).")
        keyboardScreen(view).use { screen ->
            repeat(2) { screen.press(KeyEvent.KEYCODE_TAB) }
            assertEquals("two", screen.focus(view))
            screen.frame { view.document!!.text = "New [zero](/0).\n\n${view.document!!.text}" }
            assertEquals("two", screen.focus(view))
            screen.frame { view.document!!.text = view.document!!.text.replace("[two](/2)", "two") }
            assertEquals("three", screen.focus(view))
            screen.frame { view.document!!.text = "No link." }
            assertNull(screen.focus(view))
            screen.press(KeyEvent.KEYCODE_TAB)
            assertEquals("After", screen.focus(view))
        }
    }

    /** The mark of the button has another color than that of the link. */
    @Test
    fun onlyThePartWithTheFocusHasAMark() {
        val view = view("Read [one](/1).\n\n- [ ] Milk\n\n```\ncode\n```\n\n![A tower](tower.png)")
        onMainThread { view.listen() }
        keyboardScreen(view).use { screen ->
            fun picture() = screen.onScreen(view::picture)
            val unmarked = picture()
            repeat(4) {
                screen.press(KeyEvent.KEYCODE_TAB)
                val marked = picture()
                val frame = screen.onScreen { Rect().also(view::getFocusedRect) }
                val changed = Rect()
                for (y in 0 until view.height) for (x in 0 until view.width) {
                    if (marked.getPixel(x, y) != unmarked.getPixel(x, y)) {
                        changed.union(Rect(x, y, x + 1, y + 1))
                    }
                }
                assertFalse(changed.isEmpty, "${screen.focus(view)} has no mark.")
                val near = Rect(frame).apply { inset(-20, -20) }
                assertTrue(near.contains(changed), "$changed is not in $frame.")
            }
            screen.press(KeyEvent.KEYCODE_TAB)
            assertEquals("After", screen.focus(view))
            assertTrue(unmarked.sameAs(picture()))
        }
    }

    /** A text field would lose the focus and what the reader types. */
    @Test
    fun aTouchLeavesTheFocusWhereItIs() {
        val view = view("[One](/1)")
        lateinit var field: EditText
        onMainThread { field = EditText(view.context) }
        TestScreen(field, view).use { screen ->
            screen.waitForFocus()
            onMainThread { field.requestFocus() }
            screen.tap(view, view.paddingLeft + 20, view.paddingTop + 20)
            assertEquals(listOf("/1"), taps)
            assertTrue(screen.onScreen(field::isFocused))
        }
    }

    /** Later versions of Android keep these keys for the list of the open apps. */
    @Test
    fun theMetaKeyWithTabPassesATextWithoutLinks() {
        assumeTrue(Build.VERSION.SDK_INT == Build.VERSION_CODES.Q)
        for ((text, stop) in listOf("Words" to "After", "A [link](/1)" to "link")) {
            val view = view(text)
            keyboardScreen(view, space = 40).use { screen ->
                onMainThread {
                    val gap = (view.parent as ViewGroup).run { getChildAt(indexOfChild(view) + 1) }
                    gap.isFocusable = true
                    for (group in listOf(screen.scrollView.findFocus(), gap)) {
                        group.isKeyboardNavigationCluster = true
                    }
                }
                val modifiers = KeyEvent.META_META_ON or KeyEvent.META_META_LEFT_ON
                screen.press(KeyEvent.KEYCODE_TAB, modifiers)
                assertEquals("View", screen.focus(view))
                screen.press(KeyEvent.KEYCODE_TAB, modifiers)
                assertEquals(stop, screen.focus(view))
            }
        }
    }

    /** A `ListView` leaves out the clicks on a row with something that takes the focus itself. */
    @Test
    fun aRowOfAListStillTakesClicks() {
        val view = view("A [link](/1)\n\nMore text")
        onMainThread { view.isTextSelectable = false }
        var clicks = 0
        TestScreen<ListView> { it.listViewOf(view) }.use { screen ->
            screen.waitForFocus()
            onMainThread { screen.scrollView.setOnItemClickListener { _, _, _, _ -> clicks++ } }
            screen.tap(view, view.width - 40, view.height - 60)
            screen.rest()
            assertEquals(1, clicks)
        }
    }

    /** The end of a selection takes the focus from the view, which the link would lose with it. */
    @Test
    fun aKeyMovesTheFocusFromSelectedTextToALink() {
        val view = view("Some words before [one](/1).")
        keyboardScreen(view).use { screen ->
            screen.tap(view, view.paddingLeft + 20, view.paddingTop + 20, times = 2)
            screen.rest()
            assertEquals("Some", screen.onScreen { view.selectedText })
            assertNull(screen.focus(view))
            screen.press(KeyEvent.KEYCODE_TAB)
            screen.rest()
            assertNull(screen.onScreen { view.selectedText })
            assertEquals("one", screen.focus(view))
        }
    }

    /** The link is in the paragraph of the selected word, but more than a screen away from it. */
    @Test
    fun aKeyGoesFromSelectedTextToALinkFarAwayInTheSameParagraph() {
        val words = " and many other words of a long paragraph".repeat(150)
        for (isBefore in listOf(false, true)) {
            val view = view(if (isBefore) "[far](/far)$words" else "Some$words [far](/far)")
            keyboardScreen(view).use { screen ->
                if (isBefore) screen.onScreen { screen.scrollView.scrollTo(0, view.bottom) }
                screen.rest()
                val inLine = view.paddingTop + 20
                val y = if (isBefore) view.height - inLine else inLine
                screen.tap(view, view.paddingLeft + 20, y, times = 2)
                screen.rest()
                assertTrue(screen.onScreen { view.selectedText != null })
                if (isBefore) screen.pressBack() else screen.press(KeyEvent.KEYCODE_TAB)
                assertEquals("far", screen.focus(view))
            }
        }
    }

    private fun view(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.setPadding(40, 40, 40, 40)
            view.imageLoader = Squares
            view.document = MarkdownDocument(text).apply { finish() }
            view.setOnLinkClickListener { _, uri -> taps.add(uri.toString()) }
            view.layoutAt()
        }
        return view
    }

    private fun MarkdownView.listen() {
        setOnTaskClickListener { _, _ -> taps += "task" }
        setOnImageClickListener { _, image -> taps += image.source }
    }

    /** Opens a window with a button above the view and one below it, after some pixels of space. */
    private fun keyboardScreen(view: MarkdownView, space: Int = 0): TestScreen<ScrollView> {
        lateinit var buttons: List<Button>
        lateinit var gap: View
        onMainThread {
            buttons = listOf("Before", "After").map { name ->
                Button(view.context).apply { text = name }
            }
            gap = View(view.context).apply { minimumHeight = space }
        }
        InstrumentationRegistry.getInstrumentation().setInTouchMode(false)
        val screen = TestScreen(buttons[0], view, gap, buttons[1])
        screen.waitForFocus()
        onMainThread { buttons[0].requestFocus() }
        assertEquals("Before", screen.focus(view))
        return screen
    }

    /** Limits a view to a third of the height of its text. */
    private fun TestScreen<*>.cutOff(view: MarkdownView) = frame {
        view.layoutParams = view.layoutParams.apply { height = view.height / 3 }
    }

    /** Returns what a screen reader finds as the focus of the keyboard. */
    private fun focusedNode(): AccessibilityNodeInfo {
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        return automation.rootInActiveWindow.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
    }

    /**
     * Returns the name of what has the focus, or `null` for the whole view and without a focus.
     *
     * Android 10 has the state of a part after its words, such as "Copied".
     */
    private fun TestScreen<*>.focus(view: MarkdownView): String? = onScreen {
        when (val focused = scrollView.rootView.findFocus()) {
            is Button -> focused.text.toString()
            is MarkdownView -> {
                assertSame(view, focused)
                val nodes = view.accessibilityNodeProvider!!
                val node = nodes.findFocus(AccessibilityNodeInfo.FOCUS_INPUT)
                assertTrue(node?.isFocused != false)
                (node?.text ?: node?.contentDescription)?.toString()?.substringBefore(", ")
            }
            else -> focused?.javaClass?.simpleName
        }
    }

    /** Returns whether the screen shows all of the part with the focus. */
    private fun MarkdownView.showsFocus(): Boolean {
        val frame = Rect().also(::getFocusedRect)
        return visiblePart()?.contains(frame) == true
    }

    private fun TestScreen<*>.press(key: Int, modifiers: Int = 0) {
        val time = SystemClock.uptimeMillis()
        for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
            send(KeyEvent(time, time, action, key, 0, modifiers))
        }
        idleFrame()
    }

    private fun TestScreen<*>.pressBack() =
        press(KeyEvent.KEYCODE_TAB, KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON)

    private fun holdDown(key: Int) {
        val time = SystemClock.uptimeMillis()
        send(KeyEvent(time, time, KeyEvent.ACTION_DOWN, key, 0))
        val held = KeyEvent(time, time, KeyEvent.ACTION_DOWN, key, 1)
        send(KeyEvent.changeFlags(held, KeyEvent.FLAG_LONG_PRESS))
        send(KeyEvent(time, time, KeyEvent.ACTION_UP, key, 0))
    }

    private fun TestScreen<*>.hold(key: Int) = holdDown(key).also { idleFrame() }

    private fun send(event: KeyEvent) =
        InstrumentationRegistry.getInstrumentation().sendKeySync(event)

    /** All events have the same time, so that two taps count as a double tap on a busy computer. */
    private fun TestScreen<*>.tap(view: View, x: Int, y: Int, times: Int = 1) {
        val place = onScreen { IntArray(2).also(view::getLocationOnScreen) }
        val (screenX, screenY) = (place[0] + x).toFloat() to (place[1] + y).toFloat()
        val time = SystemClock.uptimeMillis()
        repeat(times) {
            for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
                val event = MotionEvent.obtain(time, time, action, screenX, screenY, 0)
                InstrumentationRegistry.getInstrumentation().sendPointerSync(event)
                event.recycle()
            }
        }
        idleFrame()
    }

    /** Shows each view in a row of its own. */
    private class Rows(private val views: List<View>) : RecyclerView.Adapter<Rows.Row>() {
        class Row(view: View) : RecyclerView.ViewHolder(view)

        override fun getItemCount(): Int = views.size

        override fun getItemViewType(position: Int): Int = position

        override fun onCreateViewHolder(parent: ViewGroup, type: Int): Row {
            views[type].layoutParams = RecyclerView.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
            return Row(views[type])
        }

        override fun onBindViewHolder(row: Row, position: Int) {}
    }

    /** Gives each image a square. */
    private object Squares : MarkdownImageLoader {
        override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size = Size(60, 60)

        override fun load(image: MarkdownImage, target: MarkdownImageTarget): AutoCloseable =
            AutoCloseable {}
    }
}
