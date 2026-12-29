package com.rork.markdown

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.SystemClock
import android.util.Size
import android.view.MotionEvent
import android.view.ViewGroup
import android.widget.ListView
import com.rork.markdown.images.LoadedImage
import com.rork.markdown.images.PlacedImage
import com.rork.markdown.selection.SelectionUnit
import java.nio.ByteBuffer
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before

/** Boxes that take the shape of a picture, whose size nobody knows until it is there. */
internal class ImageShapesTest {
    private val loader = TestLoader()
    private val workers = TestWorkers()

    /** The view draws nothing before Android 12. */
    @Before
    fun requireDrawing() = assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)

    @Test
    fun aBoxTakesTheShapeOfItsPicture() {
        loader.sizes["known"] = Size(50, 40)
        val text = "![](known)\n\nText ![](letter) text\n\n![](small)\n\n![](wide)\n\n![](high)"
        val view = viewOf(text)
        TestScreen(view).use { screen ->
            screen.frame {
                val targets = loader.loads.associate { it.image.source to it.target }
                fun show(name: String, width: Int, height: Int) {
                    targets.getValue(name).drawable = picture(Color.RED, width, height)
                }
                assertEquals(VIEW_WIDTH to 2 * VIEW_WIDTH, targets.getValue("wide").room)
                assertEquals(50 to 40, targets.getValue("known").room)
                show("small", 100, 200)
                show("wide", VIEW_WIDTH, 90)
                show("high", 180, 2 * VIEW_WIDTH)
                show("letter", 30, 5)
                show("known", 40, 40)
            }
            screen.runJobs()
            val boxes = screen.onScreen { view.boxes().associate { it.image.source to it } }
            assertEquals(100 to 200, boxes.getValue("small").frame.size)
            assertEquals(VIEW_WIDTH to 90, boxes.getValue("wide").frame.size)
            assertEquals(180 to 2 * VIEW_WIDTH, boxes.getValue("high").frame.size)
            assertEquals(30 to 5, boxes.getValue("letter").frame.size)
            assertEquals(50 to 40, boxes.getValue("known").frame.size)
            assertEquals(5, screen.onScreen { loader.loads.size })
        }
    }

    /** The reader sees one change and never a picture in the box of another shape. */
    @Test
    fun aPictureShowsTogetherWithItsBox() {
        val view = viewOf("![](image)\n\nText")
        val drawn = mutableListOf<Rect>()
        val picture =
            object : GradientDrawable() {
                override fun draw(canvas: Canvas) {
                    drawn += copyBounds()
                }
            }
        picture.setSize(200, 50)
        TestScreen(view).use { screen ->
            val before = screen.onScreen { view.boxes().single().frame.size }
            screen.frame { loader.loads.single().target.drawable = picture }
            screen.rest()
            assertEquals(emptyList(), drawn)
            assertEquals(before, screen.onScreen { view.boxes().single().frame.size })
            screen.runJobs()
            val box = screen.onScreen { view.boxes().single().frame.size }
            assertNotEquals(before, box)
            assertEquals(listOf(Rect(0, 0, box.first, box.second)), drawn.distinct())
        }
    }

    @Test
    fun aPlaceholderShowsWhileThereIsNoPictureAndLeavesTheBox() {
        val view = viewOf("![](image)\n\nText")
        TestScreen(view).use { screen ->
            val target = screen.onScreen { loader.loads.single().target }
            val before = screen.onScreen { view.boxes().single().frame }
            fun shows(color: Int) = color in screen.pictureOf(view).colors()
            screen.frame { target.placeholder = picture(Color.MAGENTA, 90, 10) }
            screen.runJobs()
            assertEquals(before, screen.onScreen { view.boxes().single().frame })
            assertTrue(shows(Color.MAGENTA))

            screen.frame { target.drawable = picture(Color.RED, 100, 100) }
            screen.rest()
            assertEquals(listOf(true, false), listOf(Color.MAGENTA, Color.RED).map(::shows))
            screen.runJobs()
            assertEquals(listOf(false, true), listOf(Color.MAGENTA, Color.RED).map(::shows))

            screen.frame { target.drawable = null }
            assertEquals(listOf(true, false), listOf(Color.MAGENTA, Color.RED).map(::shows))
            screen.frame { target.drawable = ColorDrawable(Color.CYAN) }
            assertTrue(shows(Color.CYAN))
        }
    }

    /** Only one of two animated drawables runs, so that a hidden one costs nothing. */
    @Test
    fun onlyTheDrawableThatShowsRuns() {
        val view = viewOf("![](image)")
        TestScreen(view).use { screen ->
            val (placeholder, picture) = Animation() to Animation()
            val target = screen.onScreen { loader.loads.single().target }
            screen.frame { target.placeholder = placeholder }
            assertEquals(true to false, placeholder.isRunning to picture.isRunning)
            screen.frame { target.drawable = picture }
            assertEquals(false to true, placeholder.isRunning to picture.isRunning)
            screen.frame { target.drawable = null }
            assertEquals(true to false, placeholder.isRunning to picture.isRunning)
        }
    }

    /** A row that comes back shows the picture at its size at once. */
    @Test
    fun anotherViewStartsWithTheShapeOfThePicture() {
        val view = viewOf("![](image)\n\nText\n\n![](image)")
        TestScreen(view).use { screen ->
            screen.frame { loader.loads.first().target.drawable = picture(Color.RED, 700, 100) }
            screen.runJobs()
            val boxes = screen.onScreen { view.boxes().map { it.frame.size } }
            assertEquals(List(2) { 700 to 100 }, boxes)
            screen.onScreen {
                val next = brightView(densityDpi = 160).apply { imageLoader = loader }
                next.document = view.document
                assertEquals(boxes, next.layoutAt().boxes().map { it.frame.size })
            }
        }
    }

    /**
     * Two images with one address can have pictures of different shapes. If each told its size after
     * every layout, their boxes would never come to rest.
     */
    @Test
    fun aPictureTellsItsSizeOnce() = onMainThread {
        val sizes = mutableListOf<Size>()
        val events =
            object : LoadedImage.Events {
                override fun onChanged() = Unit

                override fun onPicture(id: PlacedImage.Id, size: Size, room: Size): Boolean {
                    sizes += size
                    return true
                }

                override fun onFailed(image: MarkdownImage) = Unit
            }
        val view = brightView(densityDpi = 160).apply { imageLoader = loader }
        view.document = MarkdownDocument("![](image)")
        val place = view.layoutAt().boxes().single()
        val image = LoadedImage(place, true, events)
        for (width in listOf(100, 200)) {
            image.drawable = picture(Color.RED, width, 100)
            repeat(3) {
                image.moveTo(place)
                image.followShape()
            }
        }
        assertEquals(listOf(Size(100, 100), Size(200, 100)), sizes)
    }

    /** The picture that is there then gives the box its shape, and nobody loads it again. */
    @Test
    fun aBoxThatLosesItsSizeTakesTheShapeOfThePicture() {
        val sizes =
            object : MarkdownImageLoader by loader {
                override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size? =
                    if (maxWidth == VIEW_WIDTH) Size(VIEW_WIDTH, 2 * VIEW_WIDTH) else null
            }
        val view = viewOf("![](image)\n\nText")
        onMainThread { view.imageLoader = sizes }
        TestScreen(view).use { screen ->
            screen.frame { loader.loads.single().target.drawable = picture(Color.RED, 300, 100) }
            screen.frame { screen.setWidth(VIEW_WIDTH / 2) }
            screen.runJobs()
            assertEquals(300 to 100, screen.onScreen { view.boxes().single().frame.size })
            assertTrue(Color.RED in screen.pictureOf(view).colors())
            assertEquals(1, screen.onScreen { loader.loads.size })
        }
    }

    /** A window that gets wider needs more pixels, but the reader keeps the picture. */
    @Test
    fun aPictureStaysUntilOneForALargerBoxIsThere() {
        val view = viewOf("![](image)\n\nText")
        TestScreen(view).use { screen ->
            screen.onScreen { view.imageLoader = null }
            screen.frame { screen.setWidth(VIEW_WIDTH / 2) }
            screen.frame { view.imageLoader = loader }
            screen.runJobs()
            val first = screen.onScreen { loader.loads.last() }
            screen.frame { first.target.drawable = picture(Color.RED, first.target.maxWidth, 90) }
            screen.runJobs()
            fun colors() = screen.pictureOf(view).colors()
            assertTrue(Color.RED in colors())
            for (width in listOf(VIEW_WIDTH - 100, VIEW_WIDTH)) {
                screen.frame { screen.setWidth(width) }
                screen.runJobs()
                assertTrue(Color.RED in colors())
                assertEquals(2, screen.onScreen { loader.open.size })
            }
            val next = screen.onScreen { loader.loads.last() }
            val placeholder = Animation(Color.MAGENTA)
            screen.frame { next.target.placeholder = placeholder }
            assertFalse(placeholder.isRunning)
            assertTrue(Color.RED in colors() && Color.MAGENTA !in colors())
            screen.frame { next.target.drawable = picture(Color.CYAN, VIEW_WIDTH, 300) }
            screen.rest()
            assertTrue(Color.RED in colors() && Color.CYAN !in colors())
            screen.frame { first.target.drawable = null }
            assertTrue(Color.MAGENTA in colors())
            screen.runJobs()
            assertTrue(Color.CYAN in colors() && Color.RED !in colors())
            assertEquals(1, screen.onScreen { loader.open.size })
        }
    }

    /** Another text can have its first image at the same place as the one before. */
    @Test
    fun anotherTextDoesNotShowThePictureOfTheOneBefore() {
        for (source in listOf("first", "second")) loader.sizes[source] = Size(200, 100)
        val view = viewOf("![](first)")
        TestScreen(view).use { screen ->
            screen.frame { loader.loads.single().target.drawable = picture(Color.RED, 200, 100) }
            assertTrue(Color.RED in screen.pictureOf(view).colors())
            screen.frame { view.document!!.text = "![](second)" }
            screen.runJobs()
            assertFalse(Color.RED in screen.pictureOf(view).colors())
            assertEquals(listOf("second"), screen.onScreen { loader.open })
        }
    }

    /** An address can hold a whole picture, so a document forgets those that its text has lost. */
    @Test
    fun aDocumentRemembersOnlyThePicturesOfItsText() {
        val view = viewOf("![](first)")
        TestScreen(view).use { screen ->
            fun size() = screen.onScreen { view.boxes().first().frame.size }
            val unknown = size()
            screen.frame { loader.loads.single().target.drawable = picture(Color.RED, 200, 100) }
            screen.runJobs()
            screen.frame { view.document!!.text = "![](first)\n\nmore" }
            screen.frame { view.document!!.text = "Now below\n\n![](first)" }
            screen.runJobs()
            assertEquals(200 to 100, size())
            screen.frame { view.document!!.text = "Another text" }
            screen.frame { view.document!!.text = "![](first)" }
            assertEquals(unknown, size())
        }
    }

    /** The document forgets the picture with the first text, but the view still has it. */
    @Test
    fun aPictureShowsAgainWhenItsTextComesBackInTheSameFrame() {
        val view = viewOf("![](first)")
        TestScreen(view).use { screen ->
            screen.frame { loader.loads.single().target.drawable = picture(Color.RED, 200, 100) }
            screen.runJobs()
            screen.frame {
                view.document!!.text = "Another text"
                view.document!!.text = "![](first)"
            }
            screen.runJobs()
            assertEquals(200 to 100, screen.onScreen { view.boxes().single().frame.size })
            assertEquals(Color.RED, screen.pictureOf(view).getPixel(100, 50))
            assertEquals(1, loader.loads.size)
        }
    }

    @Test
    fun aFailedImageLoadsAgainWhenItsTextComesBackInTheSameFrame() {
        val view = viewOf("![](first)")
        TestScreen(view).use { screen ->
            screen.frame {
                loader.loads.single().target.showAlternativeText()
                view.document!!.text = "Another text"
                view.document!!.text = "![](first)"
            }
            screen.runJobs()
            assertEquals(2, loader.loads.size)
        }
    }

    /** An image between words can come first and tell only the shape of a small picture. */
    @Test
    fun aPictureThatTellsMoreAlsoWaitsForItsBox() {
        val view = viewOf("Text ![](image) text\n\n![](image)")
        TestScreen(view).use { screen ->
            val (small, alone) = screen.onScreen { loader.loads.map { it.target } }
            screen.frame { small.drawable = picture(Color.RED, 2 * small.maxHeight, small.maxHeight) }
            screen.runJobs()
            val before = screen.onScreen { view.boxes().last().frame.size }
            assertEquals(VIEW_WIDTH to VIEW_WIDTH / 2, before)
            screen.frame { alone.drawable = picture(Color.MAGENTA, 200, 100) }
            screen.rest()
            assertEquals(before, screen.onScreen { view.boxes().last().frame.size })
            assertFalse(Color.MAGENTA in screen.pictureOf(view).colors())
            screen.runJobs()
            assertEquals(200 to 100, screen.onScreen { view.boxes().last().frame.size })
            assertTrue(Color.MAGENTA in screen.pictureOf(view).colors())
        }
    }

    @Test
    fun aPictureAboveTheReaderLeavesTheTextOnTheScreen() {
        for (create in containers) {
            for (streams in listOf(false, true)) {
                for (height in listOf(20, 1_400)) checkReader(create, streams, height)
            }
        }
    }

    /** Gives every image above the screen a picture, and compares the text in every frame. */
    private fun checkReader(
        create: Context.(MarkdownView) -> ViewGroup,
        streams: Boolean,
        height: Int,
    ) {
        loader.loads.clear()
        val view = viewOf(numbered(IMAGES))
        TestScreen { it.create(view) }.use { screen ->
            screen.runJobs()
            screen.scrollIntoTheMiddle(view)
            val before = screen.onScreen { view.height }
            val text = screen.onScreen(view::shownText)
            assertTrue(text.isNotEmpty())
            screen.afterDrawing = { assertEquals(text, view.shownText()) }
            screen.frames { step ->
                if (streams) view.document!!.append(" more words")
                if (step == 2) assertTrue(view.showPicturesAbove(height) > 0)
                if (step % 2 == 1) workers.runJob()
                step < 12
            }
            screen.runJobs()
            screen.onScreen {
                assertEquals(text, view.shownText())
                assertNotEquals(before, view.height)
            }
        }
    }

    /** The reader reads on below a picture that is partly out of view. */
    @Test
    fun aPictureAcrossTheUpperEdgeLeavesTheTextBelowIt() {
        for (create in containers) {
            for ((cover, height) in listOf(20 to 1_400, 300 to 1_400, 160 to 20)) {
                loader.loads.clear()
                val view = viewOf(numbered(IMAGES))
                TestScreen { it.create(view) }.use { screen ->
                    screen.runJobs()
                    screen.scrollIntoTheMiddle(view)
                    val image =
                        screen.onScreen { view.boxes().first { it.frame.top > view.windowTop() } }
                    screen.frame {
                        screen.scrollBy(image.frame.top - view.windowTop() + cover)
                    }
                    screen.rest()
                    val text = screen.onScreen(view::shownText)
                    screen.afterDrawing = {
                        val shown = view.shownText()
                        assertEquals(text, shown.filterKeys(text::containsKey))
                    }
                    screen.frame {
                        val load = loader.loads.last { it.image.source == image.image.source }
                        load.target.drawable = picture(Color.RED, 700, height)
                    }
                    screen.runJobs()
                    val box = screen.onScreen { view.boxes().single { it.id == image.id }.frame }
                    assertEquals(height, box.height())
                }
            }
        }
    }

    /** The text follows the finger by the same distance in each frame, whatever comes above it. */
    @Test
    fun aPictureAboveTheReaderLeavesTheTextUnderTheFinger() {
        for (create in containers) {
            loader.loads.clear()
            val view = viewOf(numbered(IMAGES))
            TestScreen { it.create(view) }.use { screen ->
                screen.runJobs()
                screen.scrollIntoTheMiddle(view)
                val before = screen.onScreen { view.document!!.core.height }
                val start = SystemClock.uptimeMillis()
                fun touch(action: Int, y: Int) {
                    val (x, time) = VIEW_WIDTH / 2f to SystemClock.uptimeMillis()
                    val event = MotionEvent.obtain(start, time, action, x, y.toFloat(), 0)
                    screen.scrollView.dispatchTouchEvent(event)
                }
                var finger = 500
                var places = emptyMap<ByteBuffer, Int>()
                screen.frames { step ->
                    when {
                        step == 0 -> touch(MotionEvent.ACTION_DOWN, finger)
                        step < 5 || step in 12..16 -> {
                            finger -= 40
                            touch(MotionEvent.ACTION_MOVE, finger)
                        }
                        step == 7 -> {
                            places = view.shownText().mapValues { (_, top) -> top - finger }
                            screen.afterDrawing = {
                                val shown = view.shownText().filterKeys(places::containsKey)
                                assertTrue(shown.isNotEmpty())
                                assertEquals(
                                    shown.mapValues { (text, _) -> places.getValue(text) + finger },
                                    shown,
                                )
                            }
                        }
                        step == 9 -> assertTrue(view.showPicturesAbove(1_400) > 0)
                    }
                    if (step > 9 && step % 2 == 1) workers.runJob()
                    step < 20
                }
                screen.onScreen { touch(MotionEvent.ACTION_CANCEL, finger) }
                assertNotEquals(before, screen.onScreen { view.document!!.core.height })
                screen.runJobs()
                assertNotEquals(before, screen.onScreen { view.height })
            }
        }
    }

    /** A selection of the same words after the change shows where their highlight has to be. */
    @Test
    fun aPictureInASelectionLeavesTheSameWordsSelected() {
        val text = "First words\n\n![](alone)\n\nSome text ![](inside) and words\n\nLast words"
        for (unit in listOf(SelectionUnit.DOCUMENT, SelectionUnit.PARAGRAPH, SelectionUnit.WORD)) {
            loader.loads.clear()
            val view = viewOf(text)
            TestScreen(view).use { screen ->
                screen.runJobs()
                val before =
                    screen.onScreen {
                        val image = view.boxes().last().frame
                        view.select(image.right + 20f, image.exactCenterY(), unit)
                    }
                screen.rest()
                val selected = screen.onScreen { view.selectedText }
                assertTrue("and" in selected!!)
                screen.frame {
                    for (load in loader.loads) load.target.drawable = picture(Color.RED, 400, 20)
                }
                screen.rest()
                assertEquals(before, screen.onScreen { view.selectedAreas() })
                screen.runJobs()
                assertEquals(selected, screen.onScreen { view.selectedText })
                screen.onScreen {
                    val after = view.selectedAreas()
                    assertNotEquals(before, after)
                    val last = after.last()
                    assertEquals(after, view.select(last.centerX(), last.centerY(), unit))
                    assertEquals(selected, view.selectedText)
                }
            }
        }
    }

    /** Several pictures can come between two frames, and the text then needs only one layout. */
    @Test
    fun picturesThatComeTogetherShareOneLayout() {
        val view = viewOf((0 until 20).joinToString("\n\n") { "![]($it)" })
        TestScreen(view).use { screen ->
            screen.runJobs()
            screen.frame {
                for (load in loader.loads) load.target.drawable = picture(Color.RED, 700, 10)
            }
            assertEquals(1, screen.onScreen { workers.jobs.size })
            screen.runJobs()
            assertTrue(screen.onScreen { loader.loads.none(TestLoader.Load::isClosed) })
        }
    }

    private val containers: List<Context.(MarkdownView) -> ViewGroup> =
        listOf({ scrollViewOf(it) }, { listViewOf(it) })

    private fun numbered(images: Int): String =
        (0 until images).joinToString("\n\n") { "Words of number $it\n\n![]($it)" }

    /** Creates a view with one pixel in each dp, so that a picture shows at its own size. */
    private fun viewOf(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView(densityDpi = 160)
            view.imageLoader = loader
            view.document = MarkdownDocument(text).withWorkers(workers)
        }
        return view
    }

    private fun TestScreen<ViewGroup>.scrollIntoTheMiddle(view: MarkdownView) {
        frames {
            scrollBy(400)
            view.windowTop() < view.height / 2
        }
        rest()
    }

    private fun TestScreen<ViewGroup>.scrollBy(distance: Int) {
        val list = scrollView as? ListView
        if (list == null) scrollView.scrollBy(0, distance) else list.scrollListBy(distance)
    }

    /** Gives the images above the screen a picture, and returns how many there are. */
    private fun MarkdownView.showPicturesAbove(height: Int): Int {
        val above = boxes().filter { it.frame.bottom <= windowTop() }.map { it.image.source }
        val loads = loader.loads.filter { !it.isClosed && it.image.source in above }
        for (load in loads) load.target.drawable = picture(Color.RED, 700, height)
        return loads.size
    }

    /** Returns the height of the text at the top of the window. */
    private fun MarkdownView.windowTop(): Int =
        -IntArray(2).also(::getLocationInWindow)[1] - textTop

    /** Returns the highlight of the selection, whose places count from the top of the text. */
    private fun MarkdownView.selectedAreas(): List<RectF> =
        document!!.core.let { it.selectionAreas(0, it.height, NO_CARDS)!!.frames }

    /** Selects from a point of the text, and returns the highlight. */
    private fun MarkdownView.select(x: Float, y: Float, unit: SelectionUnit): List<RectF> {
        assertTrue(document!!.core.select(x, y, unit, NO_CARDS))
        return selectedAreas()
    }

    private val MarkdownImageTarget.room: Pair<Int, Int>
        get() = maxWidth to maxHeight

    private fun TestScreen<*>.runJobs() {
        onScreen { while (workers.runJob()) Unit }
        rest()
    }

    private companion object {
        const val IMAGES = 24
        val NO_CARDS = ByteArray(0)
    }
}
