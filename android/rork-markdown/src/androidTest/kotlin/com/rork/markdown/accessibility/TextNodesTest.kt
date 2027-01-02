package com.rork.markdown.accessibility

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.text.Spanned
import android.text.style.ClickableSpan
import android.text.style.LocaleSpan
import android.util.Size
import android.view.ContextMenu
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownCode
import com.rork.markdown.MarkdownCodeBlockRenderer
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownImage
import com.rork.markdown.MarkdownImageLoader
import com.rork.markdown.MarkdownImageTarget
import com.rork.markdown.MarkdownSelection
import com.rork.markdown.MarkdownSelectionAction
import com.rork.markdown.MarkdownTask
import com.rork.markdown.MarkdownView
import com.rork.markdown.R
import com.rork.markdown.TestScreen
import com.rork.markdown.TestWorkers
import com.rork.markdown.VIEW_WIDTH
import com.rork.markdown.accessibility.FormulaToken.Kind
import com.rork.markdown.brightView
import com.rork.markdown.longText
import com.rork.markdown.onMainThread
import com.rork.markdown.passedOn
import com.rork.markdown.selection.LONGEST_SHARED_TEXT
import com.rork.markdown.selection.placeFromScreen
import com.rork.markdown.sharedText
import com.rork.markdown.withWorkers
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before

/** What a screen reader reads in a view. */
internal class TextNodesTest {
    private val addresses = mutableListOf<String>()
    private val formula = Regex("""\{(.*?)\}""")

    @Before
    fun skipVersionsWithoutQueries() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
    }

    @Test
    fun theNodesReadWhatTheFixturesSay() {
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val names = assets.list("short-documents").orEmpty()
        assertTrue(names.isNotEmpty())
        val views = names.map { viewInWindow(read("short-documents/$it")) { imageLoader = SmallImages } }
        TestScreen(*views.toTypedArray()).use { screen ->
            val fixtures = names.map { read("accessibility/${it.removeSuffix(".md")}.tsv") }
            val lines = fixtures.flatMap { it.trimEnd('\n').split('\n').drop(1) }
            val read = transcript(screen)
            for ((line, node) in lines.zip(read)) assertEquals(expected(line), node)
            assertEquals(lines.size, read.size)
        }
    }

    @Test
    fun formulasReadInTheLanguageOfTheTextAroundThem() {
        val rows = read("formula-words/formulas.tsv").trimEnd('\n').split('\n').drop(1)
        val formulas = rows.map { it.split('\t') }
        for ((language, text) in listOf(1 to "The text.", 2 to "Это текст.")) {
            val blocks = formulas.map { (tex) -> "$$\n$tex\n$$" }
            val view = viewInWindow((listOf(text) + blocks).joinToString("\n\n"))
            TestScreen(view).use { screen ->
                val expected = listOf(text) + formulas.map { it[language] }
                assertEquals(expected, screen.stops().map { it.words })
            }
        }
    }

    @Test
    fun theFocusStaysOnItsTextAndMovesOnlyWhenThatIsGone() {
        val view = viewInWindow("One\n\nTw", isFinished = false)
        TestScreen(view).use { screen ->
            screen.stops()[1].takeFocus()
            screen.onScreen { view.document!!.append("o\n\nThree") }
            screen.waitUntil { screen.focusedText() == "Two" }
            val event =
                eventAfter(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED) {
                    screen.onScreen { view.document!!.text = "One\n\nAnother\n\nThree" }
                }
            assertEquals("Another", event.source?.words)
            assertEquals("Another", screen.focusedText())
        }
    }

    /**
     * A double tap that holds reaches the view as a press on the middle of the stop with the focus,
     * which can lie beside a link that goes on in another line. A stylus presses what it points at.
     */
    @Test
    fun aLinkOpensItsMenuForAScreenReader() {
        var opened: ContextMenu? = null
        val view =
            viewInWindow("One [two three four five six seven eight nine ten eleven](/a)\n\n[Two](/b)") {
                setOnCreateContextMenuListener { menu, _, info ->
                    addresses += (info as MarkdownView.LinkContextMenuInfo).uri.toString()
                    opened = menu
                }
            }
        val offered =
            listOf(R.id.markdown_open_link, R.id.markdown_copy_link, R.id.markdown_share_link)
        fun closeMenu(): List<Int> {
            val menu = checkNotNull(opened)
            opened = null
            menu.close()
            return List(menu.size()) { menu.getItem(it).itemId }
        }
        TestScreen(view).use { screen ->
            val (text, link, other) = screen.stops()
            assertFalse(text.isLongClickable)
            assertTrue(link.isLongClickable)
            link.performAction(AccessibilityNodeInfo.ACTION_LONG_CLICK)
            assertEquals(offered, screen.onScreen(::closeMenu))

            link.takeFocus()
            exploreByTouch {
                val (place, otherPlace) =
                    listOf(link, other).map { Rect().also(it::getBoundsInScreen) }
                fun hold(x: Int, y: Int, tool: Int): List<Int> {
                    screen.touch(view, MotionEvent.ACTION_DOWN, x, y, tool)
                    screen.frames { opened == null }
                    screen.touch(view, MotionEvent.ACTION_UP, x, y, tool)
                    return screen.onScreen(::closeMenu)
                }
                val finger = MotionEvent.TOOL_TYPE_FINGER
                assertEquals(offered, hold(place.centerX(), place.bottom - 2, finger))
                hold(otherPlace.left + 8, otherPlace.centerY(), MotionEvent.TOOL_TYPE_STYLUS)
            }
            assertEquals(listOf("/a", "/a", "/b"), addresses)
        }
    }

    /** Android draws its frame around the stop with the focus only when the window draws again. */
    @Test
    fun theWindowDrawsAgainWhenTheFocusMoves() {
        TestScreen(viewInWindow("One\n\nTwo")).use { screen ->
            for (stop in screen.stops()) {
                screen.rest()
                val before = screen.onScreen { screen.drawnFrames }
                stop.takeFocus()
                screen.rest()
                assertTrue(screen.onScreen { screen.drawnFrames } > before)
            }
        }
    }

    /**
     * Android looks for the node with the focus each time something in the window changed, such as the
     * height of a view, and that can be before this view told of the new stop.
     */
    @Test
    fun theFocusMovesOnWhenAndroidLooksForItRightAfterAnEdit() {
        val view = viewInWindow("One\n\nTwo")
        TestScreen(view).use { screen ->
            screen.stops()[1].takeFocus()
            val event =
                eventAfter(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED) {
                    screen.onScreen {
                        view.document!!.text = "One\n\nAnother\n\nThree"
                        val change = AccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
                        change.contentChangeTypes = AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE
                        view.sendAccessibilityEventUnchecked(change)
                    }
                }
            assertEquals("Another", event.source?.words)
            assertEquals("Another", screen.focusedText())
        }
    }

    /**
     * Another view takes the focus right after an edit, before this one told of the new stop.
     *
     * The second stop of the first document that a view shows has the id 1.
     */
    @Test
    fun theFocusDoesNotComeBackToAViewThatLostIt() {
        val view = viewInWindow("One\n\nTwo")
        TestScreen(view).use { screen ->
            val focus = AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS
            val clear = AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS
            val nodes = screen.onScreen { view.accessibilityNodeProvider!! }
            fun focused() = nodes.findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY)?.words
            eventAfter(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED) {
                screen.onScreen {
                    assertTrue(nodes.performAction(1, focus, null))
                    assertEquals("Two", focused())
                    view.document!!.text = "One\n\nAnother"
                    assertEquals("Another", focused())
                    assertTrue(nodes.performAction(1, clear, null))
                }
            }
            assertNull(screen.onScreen { focused() })
        }
    }

    /** Android takes the focus from a node that is gone, and looks at each change in the window. */
    @Test
    fun theFocusStaysOnItsTextWhileAnotherThreadReadsALongOne() {
        val workers = TestWorkers()
        val view = viewInWindow("One\n\nTwo")
        onMainThread { view.document!!.withWorkers(workers) }
        TestScreen(view).use { screen ->
            val stop = screen.stops().last()
            stop.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS)
            screen.onScreen { view.document!!.text = "${longText(400)}\n\nTwo" }
            assertTrue(stop.refresh())
            assertNull(stop.text)

            screen.onScreen { while (workers.runJob()) Unit }
            assertEquals("Two", screen.focusedText())
            assertTrue(stop.refresh())
            assertEquals("Two", stop.words)
        }
    }

    /** A long document has its nodes in sections, whose ids are negative. */
    @Test
    fun aNodeOfAnEarlierDocumentIsGone() {
        val next = "[Two](/two)\n\n".repeat(300)
        for (text in listOf("[One](/one)", next)) {
            val view = viewInWindow(text)
            TestScreen(view).use { screen ->
                val (paragraph, link) = screen.stops()
                val section = if (text == next) paragraph.parent else link
                assertTrue(section.refresh())
                screen.onScreen { view.document = MarkdownDocument(next) }
                assertFalse(link.performAction(AccessibilityNodeInfo.ACTION_CLICK))
                for (node in listOf(section, paragraph, link)) assertFalse(node.refresh())
                assertEquals(emptyList(), screen.onScreen { addresses.toList() })
            }
        }
    }

    /** The steps go through the words of a formula, and a family of four people is one letter. */
    @Test
    fun aReaderGoesThroughAStopByLettersAndWords() {
        val family = "\uD83D\uDC68\u200D\uD83D\uDC69\u200D\uD83D\uDC67\u200D\uD83D\uDC66"
        val view = viewInWindow("# A ${'$'}x^2${'$'} $family")
        TestScreen(view).use { screen ->
            val stop = screen.stops().single()
            val words = "A x superscript 2 baseline $family"
            assertEquals(words, stop.words)
            val word = AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD
            val letter = AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER
            assertEquals(listOf("A", "x", "superscript"), List(3) { stop.step(word) })
            assertEquals("t", stop.step(letter, isForward = false))
            assertEquals(listOf("t", " "), List(2) { stop.step(letter) })
            assertEquals(listOf("2", "baseline"), List(2) { stop.step(word) })
            assertEquals(listOf(" ", family), List(2) { stop.step(letter) })
            val forward = AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
            assertFalse(stop.performAction(forward, granularity(letter)))
        }
    }

    /** The address of a link arrives below its paragraph, which then loses the name of the link. */
    @Test
    fun aReaderMissesNoWordWhenTheTextGetsShorter() {
        val word = AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD
        for ((isForward, read, rest) in
            listOf(
                Triple(true, listOf("Read", "one", "id"), listOf("one", "two")),
                Triple(false, listOf("three"), listOf("two", "one")),
            )) {
            val view = viewInWindow("Read [one][id] two three", isFinished = false)
            TestScreen(view).use { screen ->
                val stop = screen.stops().first()
                assertEquals(read, read.map { stop.step(word, isForward) })
                screen.onScreen { view.document!!.apply { append("\n\n[id]: /one") }.finish() }
                screen.waitUntil { stop.refresh() && stop.words == "Read one two three" }
                assertEquals(rest, rest.map { stop.step(word, isForward) })
            }
        }
    }

    @Test
    fun aCopyTakesTheTextOfItsStop() {
        val view = viewInWindow("One **two** [three](/three)\n\n- [ ] Milk")
        TestScreen(view).use { screen ->
            val clipboard = view.context.getSystemService(ClipboardManager::class.java)
            val stops = screen.stops()
            assertEquals(listOf(true, false, true), stops.map { it.canCopy })
            for ((stop, text) in listOf(stops[0] to "One two three", stops[2] to "☐\tMilk")) {
                assertTrue(stop.performAction(R.id.markdown_copy))
                val copy = screen.onScreen { clipboard.primaryClip?.getItemAt(0)?.text.toString() }
                assertEquals(text, copy)
                val shared = passedOn { assertTrue(stop.performAction(android.R.id.shareText)) }
                assertEquals(text, shared.single().sharedText)
            }
            screen.onScreen { view.isTextSelectable = false }
            screen.waitUntil { !screen.stops()[0].canCopy }
            for (action in listOf(R.id.markdown_copy, android.R.id.shareText)) {
                assertFalse(stops[0].performAction(action))
            }
        }
    }

    @Test
    fun aStopThatIsTooLongForOtherAppsCanOnlyBeCopied() {
        val view = viewInWindow("One\n\n" + "two ".repeat(LONGEST_SHARED_TEXT / 4 + 1))
        TestScreen(view).use { screen ->
            screen.waitUntil { screen.stops().size == 2 }
            val stops = screen.stops()
            assertEquals(listOf(true, true), stops.map { it.canCopy })
            val share = android.R.id.shareText
            val canShare = stops.map { stop -> stop.actionList.any { it.id == share } }
            assertEquals(listOf(true, false), canShare)
            assertFalse(stops[1].performAction(share))
        }
    }

    @Test
    fun theActionsOfTheAppGetTheTextOfAStop() {
        val chosen = mutableListOf<Pair<String, MarkdownSelection>>()
        fun action(title: String, name: String = title) =
            MarkdownSelectionAction(title) { chosen += name to it }
        val view = viewInWindow("One **two** [three](/three)")
        TestScreen(view).use { screen ->
            screen.onScreen { view.selectionActions = listOf(action("Quote"), action("Reply")) }
            screen.waitUntil { screen.stops()[0].actionOf("Reply") != null }
            val (sentence, link) = screen.stops()
            assertNull(link.actionOf("Quote"))

            val quote = checkNotNull(sentence.actionOf("Quote"))
            val reply = checkNotNull(sentence.actionOf("Reply"))
            screen.onScreen { view.selectionActions = listOf(action("Reply", "newest"), action("Ask")) }
            assertFalse(sentence.performAction(quote), "An action that is gone ran another one.")
            assertTrue(sentence.performAction(reply))
            val selection = MarkdownSelection("One two three", "One **two** [three](/three)")
            assertEquals(listOf("newest" to selection), chosen)

            screen.waitUntil { screen.stops()[0].actionOf("Ask") != null }
            screen.onScreen { view.isTextSelectable = false }
            assertFalse(sentence.performAction(reply))
        }
    }

    @Test
    fun theIdOfAnActionThatIsGoneNamesNoOther() {
        val ids = ActionIds()
        fun follow(titles: List<String>) = ids.follow(titles.map { MarkdownSelectionAction(it) {} })
        val titles = List(ActionIds.MOST_ACTIONS) { "Action $it" }
        follow(titles)
        val gone = ids.ids.last()
        follow(listOf("New") + titles.dropLast(1))
        assertEquals(ActionIds.MOST_ACTIONS, ids.ids.toSet().size)
        assertFalse(gone in ids.ids)
    }

    @Test
    fun aCellThatItsTableHidesShowsOnceItHasTheFocus() {
        val words = "a wide column of a table"
        for (text in listOf(words, "عمود عريض في هذا الجدول")) {
            val row = List(6) { "| $text $it " }.joinToString("") + "|"
            val view = viewInWindow("$row\n${"|---".repeat(6)}|\n$row [link](/link) |")
            TestScreen(view).use { screen ->
                val card = screen.onScreen { view.cards.single() }
                assertEquals(0, screen.onScreen { view.offset(card) })
                val cells = screen.stops()
                fun assertShows(cell: AccessibilityNodeInfo) {
                    assertTrue(cell.refresh())
                    val place = Rect().also(cell::getBoundsInScreen)
                    val (left, right) =
                        listOf(card.frame.left, card.frame.right).map { view.viewX(it.toInt()) }
                    assertTrue(place.width() > 40, "$place")
                    assertTrue(place.left >= left && place.right <= right, "$place")
                }
                for (cell in listOf(cells[5], cells[6], cells.last())) {
                    assertTrue(cell.isVisibleToUser)
                    cell.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS)
                    assertShows(cell)
                }
                val offset =
                    screen.onScreen {
                        assertNotEquals(0, view.offset(card))
                        view.document!!.text = "New\n\n${view.document!!.text}"
                        view.offset(card)
                    }
                assertEquals(0, offset)
                screen.waitUntil { screen.onScreen { view.offset(view.cards.single()) } != 0 }
                assertShows(cells.last())
                val much = "New\n\n".repeat(20_000)
                screen.onScreen { view.document!!.text = much + view.document!!.text }
                val far = { view.document!!.core.places(0, Int.MAX_VALUE).cards.singleOrNull() }
                screen.waitUntil { screen.onScreen { far()?.let(view::offset) ?: 0 } != 0 }
            }
        }
    }

    @Test
    fun aClickDoesWhatATapDoes() {
        val text = "- [ ] Milk\n\n![A bridge](bridge.png) ![A tower](tall.png)"
        val view = viewInWindow(text) { imageLoader = SmallImages }
        TestScreen(view).use { screen ->
            assertEquals(List(3) { false }, screen.stops().map { it.isClickable })
            val images = mutableListOf<String>()
            screen.onScreen {
                view.setOnTaskClickListener { _, task ->
                    view.document!!.text = task.toggleIn(view.document!!.text)
                }
                view.setOnImageClickListener { _, image -> images += image.source }
            }
            screen.waitUntil { screen.stops().all { it.isClickable } }
            val (task, image) = screen.stops()
            assertTrue(task.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
            val event =
                eventAfter(
                    AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED,
                    AccessibilityEvent.CONTENT_CHANGE_TYPE_STATE_DESCRIPTION,
                ) {
                    task.performAction(AccessibilityNodeInfo.ACTION_CLICK)
                }
            assertEquals("Milk", event.source?.words)
            assertEquals("- [x] Milk", screen.onScreen { view.document!!.text.lines().first() })
            assertTrue(image.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            assertEquals(listOf("bridge.png"), screen.onScreen { images.toList() })
            screen.onScreen { view.isEnabled = false }
            assertFalse(task.performAction(AccessibilityNodeInfo.ACTION_CLICK))
        }
    }

    @Test
    fun aClickOnTheButtonAboveCodeCopiesItAndTellsSoForAWhile() {
        val view = viewInWindow("```js\none\n```")
        TestScreen(view).use { screen ->
            screen.waitForFocus()
            val (name, button) = screen.stops()
            assertFalse(name.isClickable)
            assertNull(button.stateDescription)
            assertTrue(button.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
            val change = AccessibilityEvent.CONTENT_CHANGE_TYPE_STATE_DESCRIPTION
            val event =
                eventAfter(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED, change) {
                    button.performAction(AccessibilityNodeInfo.ACTION_CLICK)
                }
            assertEquals("Copied", event.source?.stateDescription)
            val clipboard = view.context.getSystemService(ClipboardManager::class.java)
            assertEquals("one", screen.onScreen { clipboard.primaryClip?.getItemAt(0)?.text })
            screen.waitUntil { button.apply { refresh() }.stateDescription == null }
        }
    }

    @Test
    fun aTaskAtTheStartOfAQuoteTellsWhetherItIsDone() {
        val view = viewInWindow("> - [ ] Water\n> - [x] Book")
        TestScreen(view).use { screen ->
            val task = screen.stops().first()
            assertEquals("not checked, Blockquote", task.stateDescription)
            screen.onScreen { view.document!!.text = "> - [x] Water\n> - [x] Book" }
            screen.waitUntil { task.refresh() && task.stateDescription == "checked, Blockquote" }
        }
    }

    /** A picture that fills its cell is the cell, and one beside words comes after them. */
    @Test
    fun aPictureInATableReactsToAClick() {
        val text = "| ![A boat](boat.png) | On ![the lake](lake.png) |\n| --- | --- |"
        val view = viewInWindow(text) { imageLoader = SmallImages }
        val images = mutableListOf<String>()
        onMainThread { view.setOnImageClickListener { _, image -> images += image.source } }
        TestScreen(view).use { screen ->
            val stops = screen.stops()
            assertEquals(listOf("A boat", "On the lake", "the lake"), stops.map { it.words })
            val imageView = "android.widget.ImageView"
            assertEquals(listOf(true, false, true), stops.map { it.className == imageView })
            assertEquals(listOf(0, 1, null), stops.map { it.collectionItemInfo?.columnIndex })
            assertEquals(listOf(true, false, true), stops.map { it.isClickable })
            for (stop in listOf(stops[0], stops[2])) {
                assertTrue(stop.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            }
            assertEquals(listOf("boat.png", "lake.png"), screen.onScreen { images.toList() })
        }
    }

    /** A service opens a link from a list of links by the span in the text of its node. */
    @Test
    fun aTaskWithOnlyALinkedImageIsCheckedAndItsLinkOpensToo() {
        val view = viewInWindow("- [ ] [![Photo](photo.png)](/photo)") { imageLoader = SmallImages }
        TestScreen(view).use { screen ->
            val tasks = mutableListOf<MarkdownTask>()
            val link = screen.stops().single()
            assertTrue(link.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            assertEquals(listOf("/photo"), screen.onScreen { addresses.toList() })
            screen.onScreen { view.setOnTaskClickListener { _, task -> tasks += task } }
            assertTrue(link.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            assertEquals(2 until 5, screen.onScreen { tasks.single().markerRange })
            val text = link.text as Spanned
            text.getSpans(0, text.length, ClickableSpan::class.java).single().onClick(view)
            assertEquals(listOf("/photo", "/photo"), screen.onScreen { addresses.toList() })
        }
    }

    @Test
    fun aLanguageHasAFrameOnACardWithoutRoomForItsName() {
        val view = viewInWindow("```js\none\n```") { setPadding(100, 0, VIEW_WIDTH - 150, 0) }
        TestScreen(view).use { screen ->
            val frames = screen.stops().map { stop -> Rect().also(stop::getBoundsInScreen) }
            assertEquals(3, frames.size)
            assertFalse(frames.any { it.isEmpty }, "$frames")
        }
    }

    @Test
    fun aListEndsWithTheTextOfItsLastItemAndNotWithTheLinkInIt() {
        val view = viewInWindow("- One\n- [Two](/two) ${"goes on over some lines ".repeat(20)}")
        TestScreen(view).use { screen ->
            val item = screen.stops()[1]
            val places = listOf(item, item.parent).map { Rect().also(it::getBoundsInScreen) }
            assertEquals(places[0].bottom, places[1].bottom)
        }
    }

    @Test
    fun aCellWithTheFocusShowsAgainInANarrowerView() {
        val row = List(5) { "| column $it " }.joinToString("") + "|"
        val view = viewInWindow("$row\n${"|---".repeat(5)}|")
        TestScreen(view).use { screen ->
            val cell = screen.stops()[1]
            assertTrue(cell.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
            assertEquals(0, screen.onScreen { view.offset(view.cards.single()) })
            val place = Rect().also(cell::getBoundsInScreen)
            screen.onScreen { view.setPadding(0, 0, view.width - place.centerX(), 0) }
            screen.waitUntil { screen.onScreen { view.offset(view.cards.single()) } != 0 }
        }
    }

    /** The section ends after 200 stops, between a cell and the link at the end of its text. */
    @Test
    fun aSectionThatStartsWithALinkHasTheCellsBesideIt() {
        val row = "| a | b | c |\n"
        val long = "goes on over some lines ".repeat(9)
        val text = "$row|---|---|---|\n${row.repeat(65)}| a | $long [link](/link) | c |"
        val view = viewInWindow(text)
        TestScreen(view).use { screen ->
            val (link, cell) = screen.stops().takeLast(2)
            assertEquals("link", link.words)
            val section = cell.parent
            assertEquals(2, section.childCount)
            val (above, inside) = listOf(section, cell).map { Rect().also(it::getBoundsInScreen) }
            assertEquals(inside.top, above.top)
        }
    }

    @Test
    fun aStopBelowTheScreenScrollsIntoView() {
        val view = viewInWindow(List(100) { "Paragraph $it" }.joinToString("\n\n"))
        TestScreen(view).use { screen ->
            val last = screen.stops().last()
            assertFalse(last.isVisibleToUser)
            val action = AccessibilityNodeInfo.AccessibilityAction.ACTION_SHOW_ON_SCREEN.id
            assertTrue(last.performAction(action))
            screen.rest()
            assertTrue(last.refresh())
            assertTrue(last.isVisibleToUser)
        }
    }

    @Test
    fun aViewWithoutRoomForItsTextHasNoStops() {
        val view = viewInWindow("One")
        TestScreen(view).use { screen ->
            val stop = screen.stops().single()
            screen.onScreen { view.setPadding(view.width, 0, 0, 0) }
            assertFalse(stop.performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
            assertFalse(stop.refresh())
        }
    }

    /** An app can scroll the view itself, which moves the text inside it. */
    @Test
    fun aReaderSeesWhatShowsOfATextThatTheAppScrolled() {
        val view = viewInWindow(List(100) { "Paragraph $it" }.joinToString("\n\n"))
        TestScreen(view).use { screen ->
            screen.frame { view.scrollTo(0, view.height / 2) }
            val window = Rect().also(screen.scrollNode()::getBoundsInScreen)
            val stops = screen.stops()
            for (stop in stops) {
                val place = Rect().also(stop::getBoundsInScreen)
                assertEquals(Rect.intersects(window, place), stop.isVisibleToUser, stop.words)
            }
            val last = stops.last()
            assertFalse(last.isVisibleToUser)
            val action = AccessibilityNodeInfo.AccessibilityAction.ACTION_SHOW_ON_SCREEN.id
            assertTrue(last.performAction(action))
            screen.rest()
            assertTrue(last.refresh() && last.isVisibleToUser)
        }
    }

    /** A mouse sends the same events, which find no stop while nobody explores by touch. */
    @Test
    fun aFingerThatExploresFindsTheStopUnderIt() {
        val view = viewInWindow("One [two](/two) three\n\n> - [ ] Four\n\n1. ```js\n   Five\n   ```")
        TestScreen(view).use { screen ->
            val stops = screen.stops()
            val two = stops[1]
            val found = mutableListOf<String>()
            fun hover(action: Int, node: AccessibilityNodeInfo) {
                val place = Rect().also(node::getBoundsInScreen)
                screen.onScreen {
                    val x = if (node === two) place.centerX() else place.left + 2
                    val point = view.placeFromScreen(x.toFloat(), place.exactCenterY())
                    val event = MotionEvent.obtain(0, 0, action, point.x, point.y, 0)
                    val isFound = view.onHoverEvent(event)
                    event.recycle()
                    found += "${node.words} $isFound"
                }
            }
            hover(MotionEvent.ACTION_HOVER_ENTER, two)
            assertEquals(listOf("two false"), found)
            exploreByTouch {
                val type = AccessibilityEvent.TYPE_VIEW_HOVER_ENTER
                for (node in stops) {
                    val event = eventAfter(type) { hover(MotionEvent.ACTION_HOVER_MOVE, node) }
                    assertEquals(node.words, event.source?.words)
                }
                screen.onScreen {
                    val move = MotionEvent.ACTION_HOVER_MOVE
                    val below = MotionEvent.obtain(0, 0, move, 9f, view.height + 100f, 0)
                    assertTrue(view.onHoverEvent(below), "The finger leaves the last stop.")
                    assertFalse(view.onHoverEvent(below))
                    below.recycle()
                }
            }
        }
    }

    /**
     * A view of the app reads as itself where it has something to say, which can be in its node
     * alone. Any other block in such a view reads as its code.
     */
    @Test
    fun aViewOfTheAppReadsInThePlaceOfItsCode() {
        val far = "Far\n\n".repeat(200)
        val item = "- Two\n\n  ```sum\n  1\n  2\n  ```"
        val text = "One\n\n$item\n\n```\n3\n```\n\n```drawn\n5\n```\n\n$far```sum\n4\n```"
        val view = viewInWindow(text) { codeBlockRenderers = listOf(Sums) }
        TestScreen(view).use { screen ->
            val stops = screen.stops()
            val words = stops.map { it.words }
            val first = listOf("One", "Two", "Sum of 1 2", "3", "Drawn 5", "Far")
            assertEquals(first, words.take(first.size))
            assertEquals("4", words.last())
            exploreByTouch {
                val (label, code) = stops[2] to stops[3]
                for (node in listOf(label, code)) {
                    val place = Rect().also(node::getBoundsInScreen)
                    val move = MotionEvent.ACTION_HOVER_MOVE
                    eventAfter(
                        AccessibilityEvent.TYPE_VIEW_HOVER_ENTER,
                        isMeant = { it.source?.text?.toString() == node.words },
                    ) {
                        screen.onScreen {
                            val (x, y) = place.exactCenterX() to place.exactCenterY()
                            val point = view.placeFromScreen(x, y)
                            val hover = MotionEvent.obtain(0, 0, move, point.x, point.y, 0)
                            hover.source = InputDevice.SOURCE_TOUCHSCREEN
                            view.dispatchGenericMotionEvent(hover)
                            hover.recycle()
                        }
                    }
                }
                stops.last().takeFocus()
                screen.frame { screen.scrollView.scrollTo(0, view.height) }
                screen.waitUntil { screen.focusedText() == "Sum of 4" }
            }
        }
    }

    /** Shows a label for the code in one language, draws another, and leaves out the rest. */
    private object Sums : MarkdownCodeBlockRenderer<TextView> {
        override fun onCreateView(context: Context): TextView = TextView(context)

        override fun onBindView(view: TextView, code: MarkdownCode) {
            view.minimumHeight = 80
            view.text = if (code.language == "sum") "Sum of ${code.text.replace('\n', ' ')}" else ""
            view.accessibilityDelegate = Drawing(code.text).takeIf { code.language == "drawn" }
        }

        private class Drawing(val code: String) : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(
                host: View,
                info: AccessibilityNodeInfo,
            ) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.text = "Drawn $code"
            }
        }
    }

    private fun read(path: String): String =
        InstrumentationRegistry.getInstrumentation().context.assets.open(path).use {
            it.bufferedReader().readText()
        }

    /** Creates a view for a window, where the main thread is another one than that of the test. */
    private fun viewInWindow(
        text: String,
        isFinished: Boolean = true,
        setUp: MarkdownView.() -> Unit = {},
    ): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.document = MarkdownDocument(text).apply { if (isFinished) finish() }
            view.setOnLinkClickListener { _, uri -> addresses.add(uri.toString()) }
            view.setUp()
        }
        return view
    }

    /**
     * Returns a line of a fixture as the nodes of Android have it.
     *
     * TalkBack tells the place of an item itself, so its bullet is left out. Android has no level
     * for a heading, and the name of a language is text there. The node of a list also has the code and the tables between its items, so only
     * an item tells its list here.
     */
    private fun expected(line: String): String {
        val (kind, words, place) = (line + "\t\t").split('\t')
        if (kind == "language") return "text\t$words\t"
        if (kind == "copy button") return "copy button\tCopy\t"
        val spoken =
            if (kind == "text") {
                words.removePrefix("•")
            } else {
                words.removePrefix("•").replace(formula) { formulaWords(it.groupValues[1]) }
            }
        val isItem = place.contains("item ")
        val places =
            place.split(", ").filterNot {
                it.startsWith("level ") || !isItem && it.startsWith("list ")
            }
        return "$kind\t$spoken\t${places.joinToString()}"
    }

    /** Returns the English words of a formula that a fixture writes as its tokens. */
    private fun formulaWords(tokens: String): String {
        val kinds = Kind.entries.associateBy { it.name.replace("_", "").lowercase() }
        val rest = ArrayDeque(tokens.split(' '))
        val found = ArrayList<FormulaToken>()
        while (rest.isNotEmpty()) {
            val token = rest.removeFirst()
            val isMark = token.length > 1 && token[0].isUpperCase()
            val kind = kinds[token.lowercase()]?.takeIf { isMark }
            val count =
                when (kind) {
                    Kind.START_MATRIX -> 2
                    Kind.ROW, Kind.COLUMN -> 1
                    else -> 0
                }
            val numbers = List(count) { rest.removeFirst().toInt() } + listOf(0, 0)
            val isCharacter = token.codePointCount(0, token.length) == 1
            val textKind =
                when {
                    token.first().isDigit() -> Kind.NUMBER
                    isCharacter -> Kind.SYMBOL
                    else -> Kind.NAME
                }
            val text = if (kind == null) token else ""
            found += FormulaToken(kind ?: textKind, numbers[0], numbers[1], text)
        }
        return FormulaWords(FormulaLanguage.ENGLISH).of(found)
    }

    /** Returns the stops of a view in the order of its nodes, as the fixtures write them. */
    private fun transcript(screen: TestScreen<*>): List<String> {
        val lines = ArrayList<String>()
        screen.scrollNode().forEachStop { node, around -> lines += line(node, around) }
        return lines
    }

    private fun line(node: AccessibilityNodeInfo, around: List<AccessibilityNodeInfo>): String {
        val words = node.text ?: node.contentDescription ?: ""
        val cell = node.collectionItemInfo
        val group = around.lastOrNull()
        val lists = around.count { it.className == "android.widget.ListView" }
        val spans = (words as? Spanned)?.getSpans(0, words.length, LocaleSpan::class.java)
        val isLink = node.extras.containsKey("AccessibilityNodeInfo.roleDescription")
        val kind =
            when {
                group?.className == "android.widget.GridView" && cell != null -> "cell"
                node.isHeading -> "heading"
                isLink -> "link"
                node.className == "android.widget.ImageView" -> "image"
                node.className == "android.widget.Button" -> "copy button"
                spans?.any { words.getSpanEnd(it) == words.length } == true -> "formula"
                else -> "text"
            }
        val places = ArrayList<String>()
        if (group != null && kind == "cell") {
            places += "row ${cell.rowIndex + 1} of ${group.collectionInfo.rowCount}"
            places += "column ${cell.columnIndex + 1} of ${group.collectionInfo.columnCount}"
        } else if (group != null && cell != null) {
            places += "item ${cell.rowIndex + 1} of ${group.collectionInfo.rowCount}"
            places += "list $lists"
        }
        @Suppress("DEPRECATION")
        if (node.isCheckable) places += if (node.isChecked) "done" else "to do"
        if (node.stateDescription != null) places += "quote"
        if (isLink) {
            assertTrue(node.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            places += "opens ${addresses.last()}"
        }
        val written =
            words.toString().replace("\\", "\\\\").replace("\n", "\\n").replace("\t", "\\t")
        return "$kind\t$written\t${places.joinToString()}"
    }

    /** Gives images small boxes, in which nothing loads. */
    private object SmallImages : MarkdownImageLoader {
        override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size =
            Size(10, if (image.source == "tall.png") 300 else 10)

        override fun load(image: MarkdownImage, target: MarkdownImageTarget) = AutoCloseable {}
    }
}

private val automation
    get() = InstrumentationRegistry.getInstrumentation().uiAutomation

private val AccessibilityNodeInfo.words: String
    get() = (text ?: contentDescription).toString()

private val AccessibilityNodeInfo.canCopy: Boolean
    get() = actionList.any { it.id == R.id.markdown_copy }

/** Returns the id of the action with a title, or `null` when the node does not offer it. */
private fun AccessibilityNodeInfo.actionOf(title: String): Int? =
    actionList.find { it.label == title }?.id

/** Sends a touch of a finger or a stylus at a point of the screen. */
private fun TestScreen<*>.touch(
    view: MarkdownView,
    action: Int,
    x: Int,
    y: Int,
    tool: Int,
) = onScreen {
    val pointer =
        MotionEvent.PointerProperties().apply {
            id = 0
            toolType = tool
        }
    val place = view.placeFromScreen(x.toFloat(), y.toFloat())
    val point =
        MotionEvent.PointerCoords().apply {
            this.x = place.x
            this.y = place.y
        }
    val (pointers, points) = arrayOf(pointer) to arrayOf(point)
    val time = SystemClock.uptimeMillis()
    val touch =
        MotionEvent.obtain(
            time, time, action, 1, pointers, points, 0, 0, 1f, 1f, 0, 0,
            InputDevice.SOURCE_TOUCHSCREEN, 0,
        )
    view.dispatchTouchEvent(touch)
    touch.recycle()
}

private fun TestScreen<*>.focusedText(): String? =
    scrollNode().findFocus(AccessibilityNodeInfo.FOCUS_ACCESSIBILITY)?.words

private fun TestScreen<*>.stops(): List<AccessibilityNodeInfo> =
    buildList { scrollNode().forEachStop { node, _ -> add(node) } }

private fun granularity(unit: Int): Bundle =
    Bundle().apply {
        putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT, unit)
    }

/** Goes to the next or the previous letter or word of a stop, and returns it. */
private fun AccessibilityNodeInfo.step(unit: Int, isForward: Boolean = true): String {
    val action =
        if (isForward) AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY
        else AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY
    val type = AccessibilityEvent.TYPE_VIEW_TEXT_TRAVERSED_AT_MOVEMENT_GRANULARITY
    val event = eventAfter(type) { assertTrue(performAction(action, granularity(unit))) }
    return event.text.single().substring(event.fromIndex, event.toIndex)
}

/** Returns once a screen reader can see what a test expects, which is some time after a change. */
private fun TestScreen<*>.waitUntil(isThere: () -> Boolean) {
    repeat(MOST_FRAMES) {
        if (isThere()) return
        idleFrame()
    }
    error("No screen reader ever sees the change.")
}

/** Returns the event that an action sends to the services of Android. */
private fun eventAfter(
    type: Int,
    change: Int = 0,
    isMeant: (AccessibilityEvent) -> Boolean = { true },
    action: () -> Unit,
): AccessibilityEvent {
    val context = InstrumentationRegistry.getInstrumentation().context
    return automation.executeAndWaitForEvent(
        action,
        {
            it.packageName == context.packageName && it.eventType == type &&
                it.contentChangeTypes and change == change && isMeant(it)
        },
        LONGEST_WAIT,
    )
}

/**
 * Gives a stop the focus of the screen reader, and returns once its event arrived.
 *
 * Android takes an event of the same millisecond for one of the next action, so a test that waits for
 * the next move of the focus could get this one.
 */
private fun AccessibilityNodeInfo.takeFocus() {
    eventAfter(AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED) {
        assertTrue(performAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS))
    }
}

/** Runs a test while a service asks to explore the screen by touch, as TalkBack does. */
private fun exploreByTouch(test: () -> Unit) {
    val context = InstrumentationRegistry.getInstrumentation().context
    val manager = context.getSystemService(AccessibilityManager::class.java)
    val states = LinkedBlockingQueue<Boolean>()
    val listener = AccessibilityManager.TouchExplorationStateChangeListener { states += it }
    val exploration = AccessibilityServiceInfo.FLAG_REQUEST_TOUCH_EXPLORATION_MODE
    manager.addTouchExplorationStateChangeListener(listener)
    try {
        automation.serviceInfo = automation.serviceInfo.apply { flags = flags or exploration }
        assertEquals(true, states.poll(LONGEST_WAIT, TimeUnit.MILLISECONDS))
        test()
    } finally {
        automation.serviceInfo =
            automation.serviceInfo.apply { flags = flags and exploration.inv() }
        manager.removeTouchExplorationStateChangeListener(listener)
    }
}

/** How many frames a test waits for Android to tell its services of a change. */
private const val MOST_FRAMES = 1_000

/** How long in milliseconds a test waits for what Android does in another process. */
private const val LONGEST_WAIT = 10_000L

/**
 * Returns the node of the scrolling view, whose children answer as they do for a screen reader.
 *
 * Android tells its services of a new window only after some time. From Android 14 on, a test can
 * ask the window itself.
 */
private fun TestScreen<*>.scrollNode(): AccessibilityNodeInfo {
    rest()
    return onScreen {
        scrollView.createAccessibilityNodeInfo().apply {
            setQueryFromAppProcessEnabled(scrollView, true)
        }
    }
}

private fun AccessibilityNodeInfo.children(): Sequence<AccessibilityNodeInfo> =
    (0 until childCount).asSequence().map { getChild(it) ?: error("A child of $this is gone.") }

/**
 * Calls a function with each node at which a screen reader stops, in their order, with the nodes of
 * the lists and the tables around it.
 */
private fun AccessibilityNodeInfo.forEachStop(
    around: List<AccessibilityNodeInfo> = emptyList(),
    found: (AccessibilityNodeInfo, List<AccessibilityNodeInfo>) -> Unit,
) {
    if (isScreenReaderFocusable) found(this, around)
    val inside = if (collectionInfo == null) around else around + this
    for (child in children()) child.forEachStop(inside, found)
}
