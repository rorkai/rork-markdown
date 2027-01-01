package com.rork.markdown.compose

import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Rect
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Choreographer
import android.view.InputDevice
import android.view.MotionEvent
import android.view.PixelCopy
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownView
import com.rork.markdown.focusedWindow
import com.rork.markdown.pressWait
import java.util.concurrent.CountDownLatch

/** The activity that shows what a test composes. */
internal class TestActivity : ComponentActivity()

/** A window that shows a composable. */
internal class TestScreen(private val content: @Composable () -> Unit) : AutoCloseable {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private var activity: TestActivity

    init {
        val intent =
            Intent(instrumentation.context, TestActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        activity = instrumentation.startActivitySync(intent) as TestActivity
        show()
    }

    private fun show() {
        onScreen { activity.setContent(content = content) }
        waitUntil("The window shows nothing.") { root.isLaidOut && root.childCount > 0 }
    }

    /** Shows the composable in a new activity, as the system does when the screen turns. */
    fun turn(change: () -> Unit) {
        val monitor = instrumentation.addMonitor(TestActivity::class.java.name, null, false)
        onScreen {
            change()
            activity.recreate()
        }
        activity = monitor.waitForActivity() as TestActivity
        instrumentation.removeMonitor(monitor)
        show()
    }

    private val root: ViewGroup
        get() = activity.window.decorView as ViewGroup

    /** The views of the library in the window, from top to bottom. */
    val views: List<MarkdownView>
        get() = onScreen { markdownViews(root).sortedBy { it.place()[1] } }

    /** The top of each view of the library in the window, with its height. */
    fun places(): List<Pair<Int, Int>> = onScreen { views.map { it.place()[1] to it.height } }

    /** Runs something on the main thread, and returns what it gives or passes on what it throws. */
    fun <T> onScreen(work: () -> T): T {
        if (Looper.getMainLooper().isCurrentThread) return work()
        var result: Result<T>? = null
        instrumentation.runOnMainSync { result = runCatching(work) }
        return result!!.getOrThrow()
    }

    /** Returns once a condition holds after a frame, and fails if it does not after many frames. */
    fun waitUntil(failure: String, condition: () -> Boolean) {
        repeat(MOST_FRAMES) {
            nextFrame()
            if (onScreen(condition)) return
        }
        throw AssertionError(failure)
    }

    private fun nextFrame() {
        val frame = CountDownLatch(1)
        instrumentation.runOnMainSync {
            Choreographer.getInstance().postFrameCallback { frame.countDown() }
        }
        frame.await()
    }

    /**
     * Returns once the window has the focus, without which Android gives a key to another window.
     *
     * Another window can keep the focus, so the failure names the one that has it.
     */
    fun waitForFocus() {
        val automation = instrumentation.uiAutomation
        var frames = 0
        while (!onScreen(root::hasWindowFocus)) {
            check(frames++ < MOST_FRAMES) {
                "The window has no focus. ${automation.focusedWindow()}"
            }
            automation.pressWait()
            nextFrame()
        }
    }

    /** Taps the start of the text in a view, with touches that the window passes on. */
    fun tapStartOf(view: MarkdownView) = onScreen {
        touchStartOf(view, MotionEvent.ACTION_DOWN)
        touchStartOf(view, MotionEvent.ACTION_UP)
    }

    /** Passes one touch at the start of the text in a view on to the window. */
    fun touchStartOf(view: MarkdownView, action: Int) = onScreen {
        val (left, top) = view.place()
        touch(action, left + INSET, top + INSET)
    }

    /** Passes one touch of a finger on to the window. */
    fun touch(action: Int, x: Float, y: Float) = onScreen {
        val time = SystemClock.uptimeMillis()
        if (action == MotionEvent.ACTION_DOWN) touchStart = time
        val event = MotionEvent.obtain(touchStart, time, action, x, y, 0)
        event.source = InputDevice.SOURCE_TOUCHSCREEN
        root.dispatchTouchEvent(event)
        event.recycle()
    }

    private var touchStart = 0L

    /** Returns the colors that the window shows [left] pixels from its edge, from top to bottom. */
    fun column(left: Int): IntArray = columns(left, 1).single()

    /**
     * Makes a change and returns the colors [left] pixels from the edge in each of the next frames.
     *
     * The first ones still show the time before the change.
     */
    fun columns(left: Int, count: Int, change: () -> Unit = {}): List<IntArray> {
        val columns = mutableListOf<IntArray>()
        val end = CountDownLatch(count)
        var failures = 0
        fun copyFrame() {
            val part = Rect(left, 0, left + 1, root.height)
            val picture = Bitmap.createBitmap(1, part.height(), Bitmap.Config.ARGB_8888)
            val onEnd = PixelCopy.OnPixelCopyFinishedListener { result ->
                if (result != PixelCopy.SUCCESS) failures++
                val column = IntArray(part.height())
                picture.getPixels(column, 0, 1, 0, 0, 1, column.size)
                columns += column
                end.countDown()
            }
            PixelCopy.request(activity.window, part, picture, onEnd, Handler(Looper.getMainLooper()))
        }
        onScreen {
            change()
            val frames = Choreographer.getInstance()
            var frame = 0
            fun onFrame(time: Long) {
                copyFrame()
                if (++frame < count) frames.postFrameCallback(::onFrame)
            }
            frames.postFrameCallback(::onFrame)
        }
        end.await()
        check(failures == 0) { "The device gives no picture of $failures frames." }
        return columns
    }

    override fun close() = onScreen(activity::finish)

    private fun View.place(): IntArray = IntArray(2).also(::getLocationInWindow)

    private fun markdownViews(view: View): List<MarkdownView> =
        when (view) {
            is MarkdownView -> listOf(view)
            is ViewGroup -> (0 until view.childCount).flatMap { markdownViews(view.getChildAt(it)) }
            else -> emptyList()
        }

    private companion object {
        /** The frames after which a test gives up, which take 10 seconds at 60 Hz. */
        const val MOST_FRAMES = 600

        /** How far inside the first letters the finger lands, in pixels. */
        const val INSET = 20f
    }
}
