package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Canvas
import android.widget.ScrollView
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** How a text shows that another thread reads because it is long. */
internal class LongTextTest {
    private val workers = TestWorkers()

    /** The text below shows that the height stays the same while the long one arrives. */
    @Test
    fun aLongTextKeepsItsHeightUntilItsFirstScreenShows() {
        val (document, view) = shownDocument("Short text")
        TestScreen(view).use { screen ->
            screen.frame { document.text = TEXT }
            val height = screen.onScreen { view.height }
            assertTrue(height > TestScreen.SCREEN_HEIGHT)
            assertTrue(screen.isBlank())

            screen.frame { assertTrue(workers.runJob()) }
            assertEquals(height, screen.onScreen { view.height })
            assertTrue(screen.isBlank())

            screen.frame { assertTrue(workers.runJob()) }
            assertFalse(screen.isBlank())
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            screen.onScreen { assertEquals(wholeHeight(TEXT), document.core.height) }
        }
    }

    /** The boxes on the screen are the only part of the text that changes. */
    @Test
    fun aCheckedTaskInALongTextLeavesTheTextOnTheScreen() {
        val open = "- [ ] Milk\n- [ ] Tea\n\n$TEXT"
        val checked = open.replaceFirst("[ ]", "[x]")
        val (document, view) = shownDocument(open)
        TestScreen(view).use { screen ->
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            val before = screen.shown()
            screen.frame { document.text = checked }
            assertTrue(before.sameAs(screen.shown()))
            assertEquals(checked, screen.onScreen { document.text })

            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            assertFalse(before.sameAs(screen.shown()))
            screen.onScreen { assertEquals(wholeHeight(checked), document.core.height) }
        }
    }

    /** The last paragraph goes on and the reader is far above it, where nothing changes. */
    @Test
    fun aFinishedLongTextStaysOnTheScreenWhileMoreOfItIsRead() {
        val (document, view) = shownDocument(TEXT.trimEnd())
        val whole = "${TEXT.trimEnd()} and more\n\n# The end"
        TestScreen(view).use { screen ->
            screen.frame { document.finish() }
            screen.onScreen { while (workers.runJob()) Unit }
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
            screen.rest()
            val before = screen.shown()
            screen.frame { document.text += " and more" }
            assertTrue(screen.onScreen { document.core.isReading })
            assertTrue(before.sameAs(screen.shown()))
            screen.frame {
                document.append("\n\n# The end")
                document.finish()
            }
            assertTrue(before.sameAs(screen.shown()))

            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            assertTrue(before.sameAs(screen.shown()))
            screen.onScreen {
                assertEquals(whole, document.text)
                assertEquals(wholeHeight(whole), document.core.height)
            }
        }
    }

    /**
     * Each change comes while the workers read the text before it. The address makes that text long
     * and does not show, so a picture has room for all of it.
     */
    @Test
    fun whatChangesWhileALongTextIsReadShowsLikeANewText() = onMainThread {
        val address = "[a]: /${"a".repeat(41_000)}\n\n"
        val tasks = "$address- [ ] Milk\n- [ ] Tea\n\nThe [link][a]"
        val changes =
            mapOf<String, (MarkdownDocument) -> Unit>(
                "a piece" to { it.append(" and *more*") },
                "a line break in two pieces" to {
                    it.append("\r")
                    it.append("\n\nMore")
                },
                "a longer text" to { it.text += " and *more*" },
                "a checked task" to { it.text = it.text.replaceFirst("[ ]", "[x]") },
                "another long text" to { it.text = "${address}Other text" },
                "a short text" to { it.text = "Other text" },
                "an empty text" to { it.text = "" },
            )
        for ((name, change) in changes) for (earlier in listOf("", "Text", tasks)) {
            for (isFinished in listOf(false, true)) {
                val names = "$name after ${earlier.length} characters, finished: $isFinished"
                val document = MarkdownDocument().withWorkers(workers)
                document.text = earlier
                while (workers.runJob()) Unit
                document.text = if (earlier == tasks) tasks.replace("[ ]", "[X]") else tasks
                assertEquals(1, workers.jobs.size, names)
                change(document)
                if (isFinished) document.finish()
                val text = document.text
                while (workers.runJob()) Unit
                assertEquals(text, document.text, names)
                assertEquals(isFinished, document.isFinished, names)
                assertFalse(document.core.isReading, names)

                val view = brightView().also { it.document = document }
                val whole = brightView()
                whole.document = MarkdownDocument(text).apply { if (isFinished) finish() }
                val height = whole.layoutAt().height
                assertEquals(height, view.layoutAt().height, names)
                val isSame = height == 0 || whole.picture().sameAs(view.picture())
                assertTrue(isSame, names)
            }
        }
    }

    @Test
    fun aViewOutsideAWindowReadsALongTextItself() = onMainThread {
        val document = MarkdownDocument().withWorkers(workers)
        document.text = TEXT
        val view = brightView().also { it.document = document }
        assertEquals(wholeHeight(TEXT), view.layoutAt().height)
        assertTrue(workers.runJob())
        assertFalse(workers.runJob())
        assertEquals(wholeHeight(TEXT), view.layoutAt().height)
    }

    /** A picture comes before the workers read the text, and one before they lay it out. */
    @Test
    fun aPictureOfAViewShowsALongTextThatIsNotThereYet() {
        for (jobs in 0..1) {
            workers.jobs.clear()
            val (document, view) = shownDocument("Short text")
            TestScreen(view).use { screen ->
                screen.frame { document.text = TEXT }
                screen.onScreen {
                    repeat(jobs) { workers.runJob() }
                    val picture = Bitmap.createBitmap(view.width, 400, Bitmap.Config.ARGB_8888)
                    view.draw(Canvas(picture))
                    assertFalse(picture.isBlank(), "After $jobs jobs")
                }
            }
        }
    }

    /** A window without hardware acceleration asks for the layout of its area in every frame. */
    @Test
    fun aFrameWithoutRenderNodesLeavesTheFirstScreenToItsJob() {
        val (document, view) = shownDocument("Short text")
        TestScreen(view).use { screen ->
            screen.frame { document.text = TEXT }
            screen.onScreen {
                workers.runJob()
                document.core.startJob()
                val jobs = workers.jobs.size
                document.core.layoutArea(0, TestScreen.SCREEN_HEIGHT)
                document.core.startJob()
                assertEquals(jobs, workers.jobs.size)
                workers.runJob()
            }
            screen.rest()
            assertFalse(screen.isBlank())
        }
    }

    private fun shownDocument(text: String): Pair<MarkdownDocument, MarkdownView> {
        lateinit var shown: Pair<MarkdownDocument, MarkdownView>
        onMainThread {
            val document = MarkdownDocument(text).withWorkers(workers)
            shown = document to brightView().also { it.document = document }
        }
        return shown
    }

    private fun TestScreen<ScrollView>.shown(): Bitmap = pictureOf(scrollView)

    private fun TestScreen<ScrollView>.isBlank(): Boolean = shown().isBlank()

    private fun Bitmap.isBlank(): Boolean {
        val pixels = IntArray(width * height)
        getPixels(pixels, 0, width, 0, 0, width, height)
        return pixels.all { it == pixels[0] }
    }

    private companion object {
        val TEXT = longText(400)
    }
}
