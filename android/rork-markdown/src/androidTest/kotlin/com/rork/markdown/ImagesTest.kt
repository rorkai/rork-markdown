package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.SystemClock
import android.util.Size
import android.view.MotionEvent
import android.view.View
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.core.LayoutWorkers
import com.rork.markdown.images.LoadedImage
import com.rork.markdown.images.PlacedImage
import com.rork.markdown.selection.SelectionUnit
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue

/** Shows images whose pictures the tests hand over themselves. */
internal class ImagesTest {
    private val loader = TestLoader()

    /** At this density, 320 dp are 320 pixels. */
    @Test
    fun aBoxHasTheSizeThatTheAppKnowsOrThatOfAnUnknownPicture() = onMainThread {
        loader.sizes["known"] = Size(300, 100)
        loader.sizes["wide"] = Size(2 * VIEW_WIDTH, 200)
        loader.sizes["none"] = Size(0, 0)
        val text =
            "![](known)\n\n![](wide)\n\n![](unknown)\n\nText ![](letter) text\n\n- ![](item)\n\n" +
                "![Words](none)\n\n| ![Cell](cell) |\n| - |\n"
        val view = brightView(densityDpi = 160)
        view.document = MarkdownDocument(text)
        assertEquals(emptyList(), view.layoutAt().boxes())
        view.imageLoader = loader
        val boxes = view.layoutAt().boxes().associate { it.image.source to it.frame }
        val sources = listOf("known", "wide", "unknown", "letter", "item", "cell")
        assertEquals(sources, boxes.keys.toList())
        assertEquals(300 to 100, boxes.getValue("known").size)
        assertEquals(VIEW_WIDTH to 100, boxes.getValue("wide").size)
        assertEquals(480 to 320, boxes.getValue("unknown").size)
        val (width, height) = boxes.getValue("letter").size
        assertEquals(width, height)
        assertTrue(width in 14..24, "The letters are $width pixels high.")
        assertEquals(480, boxes.getValue("item").width())
        assertTrue(boxes.getValue("item").left > 0)
        val (side, letters) = boxes.getValue("cell").size
        assertEquals(side, letters)
        assertTrue(side in 20..24, "The square in the cell is $side pixels high.")
        assertTrue(loader.loads.isEmpty())

        view.imageLoader = null
        assertEquals(emptyList(), view.layoutAt().boxes())
        val words = brightView(densityDpi = 160).apply { document = MarkdownDocument(text) }
        assertEquals(words.layoutAt().measuredHeight, view.measuredHeight)
    }

    @Test
    fun theAppGetsWhatTheTextSaysAboutAnImage() = onMainThread {
        val asked = mutableListOf<MarkdownImage>()
        val images =
            object : MarkdownImageLoader {
                override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size? {
                    asked += image
                    return null
                }

                override fun load(image: MarkdownImage, target: MarkdownImageTarget) = null
            }
        val link = "[![A *red* bridge](a\\)b \"At dawn\") ![](b)](/trip)"
        val view = viewWith("$link ![](c) [![](d)](/map)", images).layoutAt()
        val expected =
            listOf(
                MarkdownImage("a)b", "A red bridge", "At dawn", "/trip"),
                MarkdownImage("b", "", linkDestination = "/trip"),
                MarkdownImage("c", ""),
                MarkdownImage("d", "", linkDestination = "/map"),
            )
        assertEquals(expected, view.boxes().map { it.image })
        assertEquals(expected, asked.distinct())
    }

    /** An address can hold a picture of megabytes, which nobody can read again for each new word. */
    @Test
    fun anImageArrivesOnceWhileTheTextGrows() = onMainThread {
        val asked = mutableListOf<MarkdownImage>()
        val images =
            object : MarkdownImageLoader {
                override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size? {
                    asked += image
                    return null
                }

                override fun load(image: MarkdownImage, target: MarkdownImageTarget) = null
            }
        val view = viewWith("![](first)\n\n![](second) and words", images).layoutAt()
        val first = view.boxes().map { it.image }
        val question = asked.last()
        asked.clear()
        view.document!!.append(" and more")
        val second = view.layoutAt().boxes().map { it.image }
        assertEquals(listOf("first", "second"), second.map { it.source })
        for ((earlier, later) in first zip second) assertSame(earlier, later)
        for (image in asked) assertSame(question, image)
        assertTrue(asked.isNotEmpty())
    }

    /** The next document can start with the image that the one before asked about last. */
    @Test
    fun anImageArrivesAgainInAnotherDocument() = onMainThread {
        for (count in 1..2) {
            val view = viewWith("![](image) and words", loader).layoutAt()
            assertEquals(listOf("image"), view.boxes().map { it.image.source })
            view.document!!.close()
        }
    }

    /** The core sends the destination of a link only with the first image that it did not send. */
    @Test
    fun anImageThatComesNearKeepsItsLink() = onMainThread {
        val view = viewWith("[![](first)\\\n![](second)](/trip)", loader).layoutAt()
        val core = view.document!!.core
        assertEquals(listOf("first"), core.images(0, 1).map { it.image.source })
        val images = core.images(0, core.height).map { it.image }
        assertEquals(listOf("first", "second"), images.map { it.source })
        assertEquals(List(2) { "/trip" }, images.map { it.linkDestination })
    }

    @Test
    fun onlyImagesNearTheWindowLoad() {
        val view = viewInWindow((0 until 60).joinToString("\n\n") { "Text $it\n\n![]($it)" })
        TestScreen(view).use { screen ->
            for (place in listOf(0, view.height / 2, view.height, 0)) {
                screen.frame { screen.scrollView.scrollTo(0, place) }
                screen.rest()
                screen.onScreen {
                    val window = view.window()
                    window.inset(0, -window.height() / 2)
                    val expected = view.boxes().filter { Rect.intersects(it.frame, window) }
                    assertTrue(expected.size in 2..30, "${expected.size} images are near.")
                    assertEquals(expected.map { it.image.source }.toSet(), loader.open.toSet())
                    assertEquals(expected.size, loader.open.size)
                }
            }
            screen.frame { screen.removeViews() }
            screen.onScreen { assertEquals(emptyList(), loader.open) }
        }
    }

    /** The images in the window come before those around it. */
    @Test
    fun imagesInTheWindowLoadFirst() {
        val view = viewInWindow((0 until 60).joinToString("\n\n") { "![]($it)" })
        TestScreen(view).use { screen ->
            screen.rest()
            screen.onScreen { loader.loads.clear() }
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
            screen.onScreen {
                val first = loader.loads.first().image.source
                val box = view.boxes().single { it.image.source == first }.frame
                assertTrue(Rect.intersects(box, view.window()))
            }
        }
    }

    @Test
    fun aRowThatShowsAnotherTextNeverShowsTheImageOfTheFirst() {
        val view = viewInWindow("![](first)")
        TestScreen(view).use { screen ->
            screen.frame {
                view.document = MarkdownDocument("![](second)").withWorkers(ThreadedWorkers)
            }
            screen.rest()
            screen.onScreen {
                val (first, second) = loader.loads
                assertTrue(first.isClosed)
                assertFalse(second.isClosed)
                first.target.drawable = picture(Color.RED)
                first.target.showAlternativeText()
                second.target.drawable = picture(Color.BLUE)
            }
            screen.rest()
            val colors = screen.pictureOf(view).colors()
            assertTrue(Color.BLUE in colors)
            assertFalse(Color.RED in colors)
            assertEquals(1, screen.onScreen { view.boxes().size })
        }
    }

    /** The app can have the picture in memory, and then no frame shows an empty box. */
    @Test
    fun aPictureFromMemoryIsInTheFirstFrame() {
        val drawings = mutableListOf<Int>()
        val picture =
            object : ColorDrawable(Color.RED) {
                var count = 0

                override fun draw(canvas: Canvas) {
                    count++
                    super.draw(canvas)
                }
            }
        loader.onLoad = { it.target.drawable = picture }
        val view = viewInWindow("![](image)")
        TestScreen().use { screen ->
            screen.afterDrawing = { drawings += picture.count }
            screen.show { it.scrollViewOf(view) }
            screen.onScreen { assertEquals(1, drawings.first()) }
        }
    }

    @Test
    fun aPictureKeepsItsShapeInTheMiddleOfTheBox() {
        loader.sizes["image"] = Size(300, 100)
        val view = viewInWindow("Text\n\n![](image)")
        TestScreen(view).use { screen ->
            screen.onScreen { loader.loads.single().target.drawable = picture(Color.RED, 50, 50) }
            screen.rest()
            val box = screen.onScreen { view.boxes().single().frame }
            val expected = Rect(box.left + 100, box.top, box.left + 200, box.bottom)
            assertEquals(expected, screen.pictureOf(view).areaOf(Color.RED))
            assertEquals(expected, screen.onScreen { view.picture() }.areaOf(Color.RED))
        }
    }

    /** A bitmap of the whole text needs the text above the window, whose heights were estimates. */
    @Test
    fun aBitmapOfTheTextHasThePicturesInTheirBoxes() {
        loader.onLoad = { it.target.drawable = picture(Color.RED) }
        val text = (0 until 100).joinToString("\n\n") { "${"Wide words ".repeat(20)}\n\n![]($it)" }
        for (index in 0 until 100) loader.sizes["$index"] = Size(30, 20)
        val view = viewInWindow(text)
        onMainThread { view.document!!.withWorkers(IdleWorkers) }
        TestScreen(view).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
            screen.onScreen {
                val bitmap = view.picture()
                val loaded = view.boxes().filter { it.image.source in loader.open }
                assertTrue(loaded.isNotEmpty())
                for (box in loaded.map { it.frame }) {
                    val y = view.textTop + box.centerY()
                    assertEquals(Color.RED, bitmap.getPixel(box.centerX(), y))
                }
            }
        }
    }

    @Test
    fun aPictureThatIsMuchWiderThanItsBoxStaysVisible() {
        loader.sizes["image"] = Size(20, 20)
        val view = viewInWindow("Text ![](image)")
        TestScreen(view).use { screen ->
            screen.onScreen { loader.loads.single().target.drawable = picture(Color.RED, 1_000, 5) }
            screen.rest()
            assertEquals(20 to 1, screen.pictureOf(view).areaOf(Color.RED).size)
        }
    }

    @Test
    fun aFailedImageShowsItsWordsUntilTheAppTriesAgain() {
        val view = viewInWindow("![Words](image)\n\n![Other](other)")
        TestScreen(view).use { screen ->
            screen.rest()
            val height = view.height
            screen.frame { loader.loads.first().target.showAlternativeText() }
            screen.rest()
            assertEquals(listOf("other"), screen.onScreen { loader.open })
            assertEquals(listOf("other"), screen.onScreen { view.boxes().map { it.image.source } })
            assertTrue(view.height < height)

            val next = screen.onScreen { viewWith("") }
            screen.show {
                next.document = view.document
                it.scrollViewOf(next)
            }
            screen.rest()
            assertEquals(2, screen.onScreen { loader.loads.count { it.image.source == "other" } })
            assertEquals(1, screen.onScreen { loader.loads.count { it.image.source == "image" } })

            screen.frame { next.retryFailedImages() }
            screen.rest()
            assertEquals(setOf("image", "other"), screen.onScreen { loader.open.toSet() })
            assertEquals(height, next.height)
        }
    }

    /** The app can find out within the call that it cannot load an image, or lose its document. */
    @Test
    fun aLoaderCanFailOrCloseTheDocumentAtOnce() {
        val view = viewInWindow("![Words](image)\n\n![](other)")
        loader.onLoad = { if (it.image.source == "image") it.target.showAlternativeText() }
        TestScreen(view).use { screen ->
            screen.rest()
            assertEquals(listOf("other"), screen.onScreen { loader.open })
            loader.onLoad = { view.document!!.close() }
            screen.frame { view.document = MarkdownDocument("![](image)\n\n![](other)") }
            screen.rest()
            assertEquals(emptyList(), screen.onScreen { loader.open })
            assertEquals(3, screen.onScreen { loader.loads.size })
        }
    }

    /** The selection comes after the images in a frame, and the text can be gone by then. */
    @Test
    fun aLoaderCanCloseOrReplaceADocumentWithASelection() {
        for (next in listOf(null, "Other text")) {
            loader.onLoad = {}
            val view = viewInWindow("Some words\n\n![](image)")
            TestScreen(view).use { screen ->
                screen.frame { view.document!!.core.selectEverything() }
                screen.rest()
                assertEquals("Some words", screen.onScreen { view.selectedText?.trim() })
                loader.onLoad = {
                    view.document!!.close()
                    view.document = next?.let(::MarkdownDocument)
                }
                screen.frame { view.document!!.append("\n\n![](late)") }
                screen.rest()
                assertNull(screen.onScreen { view.selectedText })
                assertEquals(emptyList(), screen.onScreen { loader.open })
            }
        }
    }

    /** The app can know the size of a picture that it did not know when the text was laid out. */
    @Test
    fun aSelectionLiesOnTheLinesOfTheScreen() = onMainThread {
        val text = "Some words before ![Words](image) and some more words after the image"
        for (first in listOf(null, Size(0, 0))) {
            var size = first
            val changing =
                object : MarkdownImageLoader {
                    override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int) = size

                    override fun load(image: MarkdownImage, target: MarkdownImageTarget) = null
                }
            val (areas, words) =
                listOf(first, Size(300, 150)).map { next ->
                    size = first
                    val view = viewWith(text, changing).layoutAt()
                    size = next
                    val core = view.document!!.core
                    core.selectEverything()
                    val areas = core.selectionAreas(0, core.height, ByteArray(0))!!
                    areas.frames + RectF(0f, 0f, areas.end.x.toFloat(), areas.end.bottom.toFloat()) to
                        view.selectedText
                }.unzip()
            assertEquals(areas[0], areas[1])
            assertEquals(words[0], words[1])
        }
    }

    /** The text of the element changes with its image, and a selection finds the same words. */
    @Test
    fun aCopyHasAnImageAsTheTextDoes() = onMainThread {
        val text = "Look at ![a bridge](bridge.jpg) here"
        val view = viewWith(text).layoutAt()
        val core = view.document!!.core
        repeat(2) {
            core.selectEverything()
            assertEquals(text, view.selectedMarkdown)
            assertEquals("Look at a bridge here", view.selectedText)
            core.imageFailed("bridge.jpg")
            view.layoutAt()
        }
    }

    /** Android throws for a bitmap of this size, which takes 205 MB, when a window draws it. */
    @Test
    fun aBitmapThatIsTooLargeShowsTheWords() {
        val view = viewInWindow("![Words](large)\n\n![](small)")
        TestScreen(view).use { screen ->
            val bitmap = Bitmap.createBitmap(8_000, 6_400, Bitmap.Config.ARGB_8888)
            screen.frame {
                val (large, small) = loader.loads
                large.target.drawable = BitmapDrawable(view.resources, bitmap)
                small.target.drawable = picture(Color.RED)
            }
            screen.rest()
            assertEquals(listOf("small"), screen.onScreen { loader.open })
            assertEquals(listOf("small"), screen.onScreen { view.boxes().map { it.image.source } })
            assertTrue(Color.RED in screen.pictureOf(view).colors())
        }
    }

    @Test
    fun aMistakeInADrawableReachesTheApp() = onMainThread {
        val broken =
            object : ColorDrawable() {
                override fun draw(canvas: Canvas) = throw IllegalStateException("Broken")
            }
        val view = viewWith("![](image)").layoutAt()
        val events =
            object : LoadedImage.Events {
                override fun onChanged() = Unit

                override fun onPicture(id: PlacedImage.Id, size: Size, room: Size) = false

                override fun onFailed(image: MarkdownImage) = Unit
            }
        val loaded = LoadedImage(view.boxes().single(), true, events)
        loaded.drawable = broken
        val canvas = Canvas(Bitmap.createBitmap(10, 10, Bitmap.Config.ARGB_8888))
        assertFailsWith<IllegalStateException> { loaded.draw(canvas, null) }
    }

    /** The picture was loaded for a smaller box, so a larger one needs another. */
    @Test
    fun aLargerBoxLoadsItsImageAgainAndASmallerOneDoesNot() {
        val view = viewInWindow("![](image)")
        TestScreen(view).use { screen ->
            for ((width, count) in listOf(VIEW_WIDTH / 2 to 1, VIEW_WIDTH to 1, 1_000 to 2)) {
                screen.frame { screen.setWidth(width) }
                screen.rest()
                assertEquals(count, screen.onScreen { loader.loads.size })
                assertEquals(1, screen.onScreen { loader.open.size })
            }
        }
    }

    @Test
    fun aTapOnAnImageGoesToItsListenerOrOpensItsLink() {
        val view =
            viewInWindow(
                "Text ![Small](inline) text\n\n![Words](alone)\n\n" +
                    "[![](linked)](https://example.com/trip)\n\n![Failed](failed)",
            )
        val taps = mutableListOf<String>()
        var clicks = 0
        onMainThread {
            loader.sizes["failed"] = Size(0, 0)
            view.setOnClickListener { clicks++ }
            view.setOnLinkClickListener { _, uri -> taps.add("$uri") }
            view.setOnImageClickListener { _, image -> taps += image.source }
        }
        TestScreen(view).use { screen ->
            screen.rest()
            fun tapImagesAndText(): Pair<List<String>, Int> {
                screen.onScreen {
                    taps.clear()
                    clicks = 0
                    for (box in view.boxes()) {
                        view.tap(box.frame.exactCenterX(), box.frame.exactCenterY())
                        view.tap(box.frame.left + 0.5f, box.frame.bottom - 0.5f)
                    }
                    view.tap(view.width - 1f, view.boxes()[0].frame.exactCenterY())
                    view.tap(4f, view.height - 4f)
                }
                return screen.onScreen { taps.toList() to clicks }
            }
            val link = "https://example.com/trip"
            val expected = listOf("inline", "inline", "alone", "alone", link, link)
            assertEquals(expected to 2, tapImagesAndText())
            screen.onScreen { view.setOnImageClickListener(null) }
            assertEquals(listOf(link, link) to 6, tapImagesAndText())
        }
    }

    /** A new text can have another image in this place, and the finger can move away. */
    @Test
    fun aTapGoesToTheImageThatTheFingerLandedOn() {
        val view = viewInWindow("![](first)")
        val taps = mutableListOf<String>()
        onMainThread {
            view.setOnClickListener { taps += "view" }
            view.setOnImageClickListener { _, image -> taps += image.source }
        }
        TestScreen(view).use { screen ->
            fun colorOfPicture(): Int {
                screen.rest()
                screen.frame {
                    for (load in loader.loads) load.target.drawable = picture(Color.RED, 200, 100)
                }
                return screen.pictureOf(view).getPixel(40, 40)
            }
            assertEquals(Color.RED, colorOfPicture())
            screen.frame { view.touch(MotionEvent.ACTION_DOWN, 40f, 40f) }
            screen.frame { view.document!!.append("\n\nMore text") }
            assertNotEquals(Color.RED, colorOfPicture())
            screen.frame { view.document!!.text = "![](second)\n\n![](first)" }
            assertEquals(Color.RED, colorOfPicture())
            screen.onScreen { view.touch(MotionEvent.ACTION_UP, 40f, 40f) }
            assertEquals(listOf("first"), screen.onScreen { taps.toList() })
            screen.onScreen {
                view.touch(MotionEvent.ACTION_DOWN, 40f, 40f)
                view.touch(MotionEvent.ACTION_MOVE, 240f, 40f)
                view.touch(MotionEvent.ACTION_UP, 240f, 40f)
            }
            assertEquals(listOf("first"), screen.onScreen { taps.toList() })
        }
    }

    /** The mark of a pressed link lies below the text, where an opaque picture hides it. */
    @Test
    fun aPressedImageLooksPressedWhereItHasAPicture() {
        val round = picture(Color.RED, 200, 100) as GradientDrawable
        round.cornerRadius = 40f
        loader.sizes["image"] = Size(200, 100)
        for (text in listOf("![](image)", "[![](image)](https://example.com)")) {
            val view = viewInWindow(text)
            onMainThread { view.setOnImageClickListener { _, _ -> } }
            TestScreen(view).use { screen ->
                screen.frame { loader.loads.last().target.drawable = round }
                val before = screen.pictureOf(view)
                assertEquals(Color.RED, before.getPixel(100, 50))
                screen.frame { view.touch(MotionEvent.ACTION_DOWN, 100f, 50f) }
                val pressed = screen.pictureOf(view)
                assertNotEquals(Color.RED, pressed.getPixel(100, 50))
                if (text == "![](image)") assertEquals(before.getPixel(1, 1), pressed.getPixel(1, 1))
                screen.frame { view.touch(MotionEvent.ACTION_CANCEL, 100f, 50f) }
                assertTrue(screen.pictureOf(view).sameAs(before))
            }
        }
    }

    @Test
    fun aPictureCanChangeWhileItDraws() {
        val fading =
            object : ColorDrawable(Color.RED) {
                var drawings = 0

                override fun draw(canvas: Canvas) {
                    super.draw(canvas)
                    if (++drawings < 3) invalidateSelf()
                }
            }
        val view = viewInWindow("![](image)")
        TestScreen(view).use { screen ->
            screen.frame { loader.loads.single().target.drawable = fading }
            screen.rest()
            assertEquals(3, screen.onScreen { fading.drawings })
        }
    }

    @Test
    fun anAnimationRunsWhileTheReaderCanSeeTheView() {
        val animation = Animation()
        loader.onLoad = { it.target.drawable = animation }
        val view = viewInWindow("![](image)")
        TestScreen(view).use { screen ->
            assertTrue(screen.onScreen { animation.isRunning })
            screen.frame { screen.scrollView.visibility = View.INVISIBLE }
            assertFalse(screen.onScreen { animation.isRunning })
            screen.frame { screen.scrollView.visibility = View.VISIBLE }
            assertTrue(screen.onScreen { animation.isRunning })
            screen.frame { screen.removeViews() }
            assertFalse(screen.onScreen { animation.isRunning })
        }
    }

    /** A row that gets another view with the same loader keeps the layout of its text. */
    @Test
    fun onlyAnotherLoaderSizesTheImagesAgain() {
        val view = viewInWindow("![](image)")
        TestScreen(view).use { screen ->
            val asked = screen.onScreen { loader.askedSizes }
            screen.frame { view.imageLoader = TestLoader(loader.name) }
            screen.rest()
            assertEquals(asked, screen.onScreen { loader.askedSizes })
            val other = TestLoader("other").apply { sizes["image"] = Size(200, 100) }
            screen.frame { view.imageLoader = other }
            screen.rest()
            assertEquals(200 to 100, screen.onScreen { view.boxes().single().frame.size })
            assertEquals(emptyList(), screen.onScreen { loader.open })
            assertEquals(listOf("image"), screen.onScreen { other.open })
        }
    }

    /** An animation can tell the app that it ends, while the document changes its view. */
    @Test
    fun anAnimationThatEndsLeavesTheNextViewItsLoader() {
        val earlier = viewInWindow("![](image)")
        val animation = Animation { earlier.imageLoader = TestLoader("late") }
        loader.onLoad = { it.target.drawable = animation }
        TestScreen(earlier).use { screen ->
            screen.rest()
            screen.onScreen {
                assertTrue(animation.isRunning)
                val document = earlier.document!!
                val next = brightView()
                next.imageLoader = TestLoader("next")
                next.document = document
                assertFalse(animation.isRunning)
                assertEquals<Any?>(TestLoader("late"), earlier.imageLoader)
                assertEquals<Any?>(TestLoader("next"), document.core.imageLoader)
            }
        }
    }

    /** The animation that a picture replaces can also be what makes the app close the document. */
    @Test
    fun aPictureStaysAwayWhenTheOneBeforeClosesTheDocument() {
        val view = viewInWindow("![](image)")
        TestScreen(view).use { screen ->
            screen.rest()
            screen.frame {
                val target = loader.loads.single().target
                target.drawable = Animation { view.document!!.close() }
                val next = Animation()
                target.drawable = next
                assertNull(target.drawable)
                assertFalse(next.isRunning)
            }
            screen.rest()
        }
    }

    /** The text keeps the boxes of the loader before until it has another layout. */
    @Test
    fun aLoaderGetsOnlyImagesThatItSized() {
        val view = viewInWindow((0 until 60).joinToString("\n\n") { "Text $it\n\n![Words]($it)" })
        TestScreen(view).use { screen ->
            screen.rest()
            val other = TestLoader("other")
            for (hidden in 0 until 60 step 2) other.sizes["$hidden"] = Size(0, 0)
            screen.frame { view.imageLoader = other }
            screen.rest()
            val loaded = screen.onScreen { other.loads.map { it.image.source.toInt() } }
            assertTrue(loaded.isNotEmpty())
            assertEquals(emptyList(), loaded.filter { it % 2 == 0 })
        }
    }

    /** Glide throws when an app ends a request inside of a call that Glide makes. */
    @Test
    fun aRequestEndsAfterTheCallThatEndsIt() {
        var isInCall = false
        var ended = 0
        val targets = mutableListOf<MarkdownImageTarget>()
        val images = MarkdownImageLoader { _, target ->
            targets += target
            AutoCloseable {
                check(!isInCall) { "The request ends inside of a call." }
                ended++
            }
        }
        val view = viewInWindow("![Words](first)\n\n![](second)", images)
        TestScreen(view).use { screen ->
            val ends = listOf({ targets.first().showAlternativeText() }, { view.document = null })
            for ((index, end) in ends.withIndex()) {
                screen.frame {
                    isInCall = true
                    end()
                    isInCall = false
                }
                screen.rest()
                assertEquals(index + 1, screen.onScreen { ended })
            }
        }
    }

    /** An app can measure another text to find the size of an image. */
    @Test
    fun aLoaderCanLayOutAnotherTextWithImages() = onMainThread {
        val other = viewWith("![](image)")
        val sizes =
            object : MarkdownImageLoader {
                override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size {
                    other.layoutAt()
                    return Size(200, 100)
                }

                override fun load(image: MarkdownImage, target: MarkdownImageTarget) = null
            }
        val view = viewWith("![](first) ![](second)", sizes).layoutAt()
        assertEquals(List(2) { 200 to 100 }, view.boxes().map { it.frame.size })
    }

    /** The app can choose another picture for an image between words than for one on its own. */
    @Test
    fun anImageLoadsAgainWhenTextFollowsIt() {
        val view = viewInWindow("[![](linked)")
        TestScreen(view).use { screen ->
            screen.rest()
            screen.frame { view.document!!.append("](https://example.com)\n\n![](image)") }
            screen.rest()
            assertEquals(2, screen.onScreen { loader.loads.size })
            screen.frame { view.document!!.append(" and words") }
            screen.rest()
            assertEquals(listOf("linked", "image"), screen.onScreen { loader.open })
            assertEquals(
                listOf(true, true, false),
                screen.onScreen { loader.loads.map { it.image.isAlone } },
            )
        }
    }

    @Test
    fun aWorkerAsksTheLoaderForSizes() {
        val threads = mutableSetOf<Thread>()
        val sizes =
            object : MarkdownImageLoader {
                override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size {
                    synchronized(threads) { threads += Thread.currentThread() }
                    return Size(200, 100)
                }

                override fun load(image: MarkdownImage, target: MarkdownImageTarget) = null
            }
        val view = viewInWindow((0 until 300).joinToString("\n\n") { "Text\n\n![]($it)" }, sizes)
        TestScreen(view).use { screen ->
            screen.rest()
            assertTrue(screen.onScreen { view.boxes().all { it.frame.size == 200 to 100 } })
            assertEquals(300, screen.onScreen { view.boxes().size })
            assertTrue(synchronized(threads) { threads.size } > 1)
        }
    }

    private fun viewWith(text: String, images: MarkdownImageLoader = loader): MarkdownView =
        brightView().apply {
            document = MarkdownDocument(text).withWorkers(ThreadedWorkers)
            imageLoader = images
        }

    /** Creates a view as [viewWith] does, for a test that steps through the frames of a window. */
    private fun viewInWindow(text: String, images: MarkdownImageLoader = loader): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread { view = viewWith(text, images) }
        return view
    }

    private fun MarkdownView.tap(x: Float, y: Float) {
        touch(MotionEvent.ACTION_DOWN, x, y)
        touch(MotionEvent.ACTION_UP, x, y)
    }

    private fun MarkdownView.touch(action: Int, x: Float, y: Float) {
        val time = SystemClock.uptimeMillis()
        dispatchTouchEvent(MotionEvent.obtain(time, time, action, x, y, 0))
    }

    private fun CoreDocument.selectEverything() {
        assertTrue(select(1f, 1f, SelectionUnit.DOCUMENT, ByteArray(0)))
    }

    /** Returns the part of the view that the window covers. */
    private fun MarkdownView.window(): Rect {
        val top = -IntArray(2).also(::getLocationInWindow)[1]
        return Rect(0, top, width, top + rootView.height)
    }

    private fun Bitmap.areaOf(color: Int): Rect {
        val area = Rect()
        for (y in 0 until height) {
            for (x in 0 until width) {
                if (getPixel(x, y) == color) area.union(Rect(x, y, x + 1, y + 1))
            }
        }
        return area
    }

    /** Lays out nothing outside the window. */
    private object IdleWorkers : LayoutWorkers {
        override fun run(work: () -> Unit) = Unit

        override fun run(work: () -> Unit, followUp: () -> Unit) = Unit
    }
}
