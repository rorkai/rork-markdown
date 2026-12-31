package com.rork.markdown

import android.animation.ValueAnimator
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Rect
import android.os.Handler
import android.os.Looper
import android.view.Choreographer
import android.view.PixelCopy
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.ViewTreeObserver
import android.widget.ArrayAdapter
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.core.LayoutWorkers
import com.rork.markdown.drawing.DocumentPlaces
import com.rork.markdown.drawing.Drawing.Layer
import com.rork.markdown.frames.EndScroller
import com.rork.markdown.frames.FirstLayoutTime
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch

/** The empty activity whose window shows the views of a test. */
internal class TestActivity : Activity()

/** Workers that lay out text only when a test says so, on the main thread. */
internal class TestWorkers : LayoutWorkers {
    /** The work of each job with what follows on the main thread, in the order of their start. */
    val jobs = ArrayDeque<Pair<() -> Unit, () -> Unit>>()

    override fun run(work: () -> Unit) = work()

    override fun run(work: () -> Unit, followUp: () -> Unit) {
        jobs += work to followUp
    }

    /** Runs the oldest job, and returns whether there was one. */
    fun runJob(): Boolean {
        val (work, followUp) = jobs.removeFirstOrNull() ?: return false
        work()
        followUp()
        return true
    }
}

/**
 * Lets the layout of a document away from the screen wait for [workers], and so also the next text
 * that is long.
 */
internal fun MarkdownDocument.withWorkers(workers: LayoutWorkers): MarkdownDocument = apply {
    core.readNow()
    core.workers = workers
}

/** Opens a window with some views below each other in a [ScrollView]. */
internal fun TestScreen(vararg views: View): TestScreen<ScrollView> =
    TestScreen { it.scrollViewOf(*views) }

/** Creates a [ScrollView] with some views below each other. */
internal fun Context.scrollViewOf(vararg views: View): ScrollView {
    val content = LinearLayout(this)
    content.orientation = LinearLayout.VERTICAL
    for (view in views) content.addView(view, MATCH_PARENT, WRAP_CONTENT)
    return ScrollView(this).apply { addView(content) }
}

/** Creates a [ListView] with some views as its rows, which its [ArrayAdapter] can remove. */
internal fun Context.listViewOf(vararg views: View): ListView {
    val rows =
        object : ArrayAdapter<View>(this, 0, views.toMutableList()) {
            override fun getView(position: Int, row: View?, parent: ViewGroup): View =
                getItem(position)!!
        }
    return ListView(this).apply { adapter = rows }
}

/**
 * Runs a test with or without the animations of Android, which Gradle turns off.
 *
 * An app reads that setting when it creates its first view. The first test of a run does so here,
 * because its own choice would otherwise be gone after that.
 */
internal fun withAnimations(isOn: Boolean = true, test: () -> Unit) {
    val setScale = ValueAnimator::class.java.getMethod("setDurationScale", Float::class.java)
    var wereOn = false
    onMainThread {
        View(InstrumentationRegistry.getInstrumentation().context)
        wereOn = ValueAnimator.areAnimatorsEnabled()
        setScale.invoke(null, if (isOn) 1f else 0f)
    }
    try {
        test()
    } finally {
        onMainThread { setScale.invoke(null, if (wereOn) 1f else 0f) }
    }
}

/**
 * A window with a scrolling view, whose frames a test steps through.
 *
 * The scrolling view has no scroll bar, because that draws more frames while it fades. The first
 * layout stops at the end of the screen, so that the speed of the device changes nothing.
 */
internal class TestScreen<Container : ViewGroup>(create: (Context) -> Container) : AutoCloseable {
    private var activity: Activity
    private lateinit var content: View
    lateinit var scrollView: Container
        private set

    /** Runs on the main thread after each drawing of a [frame], and can fail the test. */
    var afterDrawing: () -> Unit = {}
    private var failure: Throwable? = null

    /** The number of frames that the window has drawn. */
    var drawnFrames = 0
        private set

    /** The number of frames that the window has prepared, drawn or not. */
    var preparedFrames = 0
        private set

    init {
        FirstLayoutTime.nanoseconds = 0
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val intent =
            Intent(instrumentation.context, TestActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        activity = instrumentation.startActivitySync(intent)
        onMainThread(::countFrames)
        show(create = create)
    }

    private fun countFrames() {
        val window = activity.window.decorView.viewTreeObserver
        window.addOnDrawListener(ViewTreeObserver.OnDrawListener { drawnFrames++ })
        window.addOnPreDrawListener {
            preparedFrames++
            true
        }
    }

    /**
     * Shows other views in the same window, and returns after their first frame.
     *
     * This takes much less time than another window. A slow device can take any time until that
     * frame, so only a window that keeps preparing frames without drawing one fails the test, and
     * one that the system closed, as it does when the resources of the device change.
     */
    fun show(width: Int = VIEW_WIDTH, create: (Context) -> Container) {
        onMainThread {
            scrollView = create(activity)
            scrollView.isVerticalScrollBarEnabled = false
            val content =
                object : FrameLayout(activity) {
                    override fun dispatchDraw(canvas: Canvas) {
                        super.dispatchDraw(canvas)
                        runCatching(afterDrawing).onFailure { failure = failure ?: it }
                    }
                }
            content.addView(scrollView, FrameLayout.LayoutParams(width, SCREEN_HEIGHT))
            activity.setContentView(content)
            this.content = content
            drawnFrames = 0
            preparedFrames = 0
        }
        while (onScreen { drawnFrames } == 0) {
            check(onScreen { preparedFrames } < MOST_FRAMES) { "The window drew nothing." }
            check(!activity.isDestroyed) { "The system closed the window of the test." }
            idleFrame()
        }
    }

    /** Shows other views at a width in a new activity, as the system does when the screen turns. */
    fun turn(width: Int, create: (Context) -> Container) {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val monitor = instrumentation.addMonitor(TestActivity::class.java.name, null, false)
        onMainThread { activity.recreate() }
        activity = monitor.waitForActivity()
        instrumentation.removeMonitor(monitor)
        onMainThread(::countFrames)
        show(width, create)
    }

    /** Runs a change on the main thread, and returns after the frame that shows it. */
    fun frame(change: () -> Unit) = frames { step ->
        if (step == 0) change()
        step == 0
    }

    /**
     * Runs a step on the main thread at the start of each frame until it returns `false`.
     *
     * The window draws every one of these frames.
     */
    fun frames(step: (Int) -> Boolean) = run(step, content::invalidate)

    /** Returns after a frame in which the test asks for no drawing. */
    fun idleFrame() = run({ it == 0 }, {})

    /**
     * Returns once the window prepares no more frames and no content glides to its end.
     *
     * A layout on another thread can still run then, because the window learns of it only at its end.
     * A test that needs such a layout runs it itself with [TestWorkers].
     *
     * A text that is drawn away from its usual place waits some frames before it asks for the next
     * one.
     */
    fun rest() {
        var restingFrames = 0
        var frames = 0
        while (restingFrames < if (onScreen { isWaiting(content) }) 20 else 3) {
            check(frames++ < MOST_FRAMES) { "The window never comes to rest." }
            val before = onScreen { preparedFrames }
            idleFrame()
            val rests = onScreen { preparedFrames == before && !isGliding }
            restingFrames = if (rests) restingFrames + 1 else 0
        }
    }

    /**
     * Returns once the window has the focus, without which Android lets no app read the clipboard.
     *
     * Another window can keep the focus, so the failure names the one that has it.
     */
    fun waitForFocus() {
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        var frames = 0
        while (!onScreen(content::hasWindowFocus)) {
            check(frames++ < MOST_FRAMES) {
                "The window has no focus. ${automation.focusedWindow()}"
            }
            automation.pressWait()
            idleFrame()
        }
    }

    /** Whether some content glides to its end, for a question on the main thread. */
    val isGliding: Boolean
        get() = isGliding(content)

    private fun isGliding(view: View): Boolean =
        view is ViewGroup &&
            (EndScroller.of(view)?.isWaiting == true ||
                (0 until view.childCount).any { isGliding(view.getChildAt(it)) })

    private fun isWaiting(view: View): Boolean =
        when (view) {
            is MarkdownView -> view.textTop != view.paddingTop
            is ViewGroup -> (0 until view.childCount).any { isWaiting(view.getChildAt(it)) }
            else -> false
        }

    private fun run(step: (Int) -> Boolean, draw: () -> Unit) {
        val end = CountDownLatch(1)
        var result = Result.success(Unit)
        val callback =
            object : Choreographer.FrameCallback {
                private var count = 0

                override fun doFrame(time: Long) {
                    val goesOn =
                        runCatching {
                            failure?.let { throw it }
                            check(count < MOST_FRAMES) { "The test asked for too many frames." }
                            step(count++)
                        }
                    goesOn.onFailure { result = Result.failure(it) }
                    if (goesOn.getOrDefault(false)) {
                        draw()
                        Choreographer.getInstance().postFrameCallback(this)
                    } else {
                        end.countDown()
                    }
                }
            }
        onMainThread { Choreographer.getInstance().postFrameCallback(callback) }
        end.await()
        result.getOrThrow()
    }

    /** Returns what a question gives on the main thread. */
    fun <T> onScreen(question: () -> T): T {
        var answer: Result<T>? = null
        onMainThread { answer = runCatching(question) }
        return answer!!.getOrThrow()
    }

    /**
     * Returns what the window shows of a view, as the device drew it.
     *
     * The device draws on a thread of its own, and the window can still have an earlier frame when
     * the main thread is done with the latest. The picture therefore waits for a frame that the
     * window got.
     */
    fun pictureOf(view: View): Bitmap {
        val frame = CountDownLatch(1)
        onMainThread {
            content.viewTreeObserver.registerFrameCommitCallback(frame::countDown)
            content.invalidate()
        }
        frame.await()
        val picture = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        val end = CountDownLatch(1)
        var result = PixelCopy.ERROR_UNKNOWN
        onMainThread {
            val (left, top) = IntArray(2).also(view::getLocationInWindow)
            val part = Rect(left, top, left + view.width, top + view.height)
            val onEnd = PixelCopy.OnPixelCopyFinishedListener {
                result = it
                end.countDown()
            }
            PixelCopy.request(activity.window, part, picture, onEnd, Handler(Looper.getMainLooper()))
        }
        end.await()
        check(result == PixelCopy.SUCCESS) { "The device gives no picture, for the reason $result." }
        return picture
    }

    /** Gives the views another width. */
    fun setWidth(width: Int) {
        scrollView.layoutParams = scrollView.layoutParams.apply { this.width = width }
    }

    /** Gives the scrolling view another size. */
    fun setSize(width: Int, height: Int) {
        scrollView.layoutParams =
            scrollView.layoutParams.apply {
                this.width = width
                this.height = height
            }
    }

    /** Takes the views out of the window. */
    fun removeViews() = scrollView.removeAllViews()

    override fun close() {
        onMainThread { activity.finish() }
        FirstLayoutTime.nanoseconds = FirstLayoutTime.NANOSECONDS
    }

    companion object {
        const val SCREEN_HEIGHT = 1000

        /** More frames than any test needs, so that a test which waits for nothing ends. */
        private const val MOST_FRAMES = 2_000
    }
}

/** Returns where the fragments of the whole text lie. */
internal fun CoreDocument.allPlaces(): List<DocumentPlaces.Fragment> =
    places(0, height + 1).fragments

/** The part of a view that its scrolling view shows, or `null` when it shows none. */
internal fun MarkdownView.visiblePart(): Rect? = Rect().takeIf(::getLocalVisibleRect)

/** Returns whether the screen shows text of a view that has only an estimated height. */
internal fun MarkdownView.showsEstimate(): Boolean {
    val visible = visiblePart() ?: return false
    return document!!.core.needsLayout(visible.top - textTop, visible.bottom - textTop)
}

/**
 * Returns where the fragments on the screen lie in the window, by what they draw.
 *
 * It leaves out those that draw the same as another one.
 */
internal fun MarkdownView.shownText(): Map<ByteBuffer, Int> {
    val visible = visiblePart() ?: return emptyMap()
    val place = IntArray(2)
    getLocationInWindow(place)
    val core = document!!.core
    return core.places(visible.top - textTop, visible.bottom - textTop).fragments
        .groupBy({ core.drawing(it)[Layer.CONTENT] }) { place[1] + textTop + it.top }
        .filterValues { it.size == 1 }
        .mapValues { (_, tops) -> tops.single() }
}
