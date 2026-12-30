package com.rork.markdown.compose

import android.content.Intent
import android.os.Looper
import android.os.SystemClock
import android.view.Choreographer
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownView
import java.util.concurrent.CountDownLatch

/** The activity that shows what a test composes. */
internal class TestActivity : ComponentActivity()

/** A window that shows a composable. */
internal class TestScreen(content: @Composable () -> Unit) : AutoCloseable {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val activity: TestActivity

    init {
        val intent =
            Intent(instrumentation.context, TestActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        activity = instrumentation.startActivitySync(intent) as TestActivity
        onScreen { activity.setContent(content = content) }
        waitUntil("The window shows nothing.") { root.isLaidOut && root.childCount > 0 }
    }

    private val root: ViewGroup
        get() = activity.window.decorView as ViewGroup

    /** The views of the library in the window, from top to bottom. */
    val views: List<MarkdownView>
        get() = onScreen { markdownViews(root).sortedBy { it.place()[1] } }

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
            val frame = CountDownLatch(1)
            instrumentation.runOnMainSync {
                Choreographer.getInstance().postFrameCallback { frame.countDown() }
            }
            frame.await()
            if (onScreen(condition)) return
        }
        throw AssertionError(failure)
    }

    /** Taps the start of the text in a view, with touches that the window passes on. */
    fun tapStartOf(view: MarkdownView) = onScreen {
        val (left, top) = view.place()
        val start = SystemClock.uptimeMillis()
        for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
            val event =
                MotionEvent.obtain(start, start, action, left + INSET, top + INSET, 0)
            event.source = InputDevice.SOURCE_TOUCHSCREEN
            root.dispatchTouchEvent(event)
            event.recycle()
        }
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
