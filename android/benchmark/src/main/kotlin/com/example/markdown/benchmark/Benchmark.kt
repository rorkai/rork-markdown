package com.example.markdown.benchmark

import android.app.KeyguardManager
import android.content.Context
import android.content.res.Configuration
import android.os.Build
import android.os.LocaleList
import android.os.PowerManager
import android.view.ContextThemeWrapper
import android.view.View
import android.view.View.MeasureSpec.EXACTLY
import android.view.View.MeasureSpec.UNSPECIFIED
import android.view.View.MeasureSpec.makeMeasureSpec
import android.widget.ScrollView
import android.widget.TextView
import com.rork.markdown.MarkdownContentTransition
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownView
import java.util.Timer
import kotlin.concurrent.schedule
import kotlin.math.roundToInt

/** The groups of measurements, which run on the main thread like an app that uses the library. */
internal class Benchmark(private val activity: BenchmarkActivity, private val options: Options) {
    private val texts = Texts(activity.assets)
    private val power = checkNotNull(activity.getSystemService(PowerManager::class.java))
    private val keyguard = checkNotNull(activity.getSystemService(KeyguardManager::class.java))

    /** Ends a run whose main thread hangs, because it has a thread of its own. */
    private val timer = Timer(true)
    private val groups =
        mapOf<String, suspend () -> Unit>(
            "memory" to ::memory,
            "layout" to ::layout,
            "append" to ::append,
            "first-frame" to ::firstFrame,
            "frames-60" to { frames(60) },
            "frames-120" to { frames(120) },
            "turns" to ::turns,
        )

    /** Runs the groups, each once the phone is cool enough for it. */
    suspend fun run() {
        options.check()
        Results.add("device", device())
        for (name in options.groups.orEmpty()) {
            require(name in groups) { "There is no group $name." }
        }
        for ((name, group) in groups) {
            if (options.groups?.contains(name) == false) continue
            val (_, waited) = timed { waitUntilCool() }
            check(power.isInteractive && !keyguard.isKeyguardLocked) { "The phone is locked." }
            val before = conditions()
            val limit =
                timer.schedule(options.longestGroup) { Results.fail("The group $name does not end.") }
            val (_, seconds) = timed { group() }
            limit.cancel()
            val result = mapOf("waited" to waited, "seconds" to seconds)
            Results.add(name, result + mapOf("before" to before, "after" to conditions()))
        }
        Results.finish()
    }

    private fun device(): Map<String, Any> {
        val metrics = activity.resources.displayMetrics
        val rates = checkNotNull(activity.display).supportedModes.map { it.refreshRate.roundToInt() }
        return mapOf(
            "model" to "${Build.MANUFACTURER} ${Build.MODEL}",
            "processor" to Build.SOC_MODEL,
            "version" to Build.VERSION.SDK_INT,
            "width" to metrics.widthPixels,
            "density" to metrics.density,
            "rates" to rates.distinct().sorted().joinToString(" "),
        )
    }

    /** Returns what can slow the phone, where a thermal status of 0 is a cool phone. */
    private fun conditions(): String =
        "thermal status ${power.currentThermalStatus}, " +
            if (power.isPowerSaveMode) "battery saver" else "no battery saver"

    /** Lets the phone rest for some seconds, and for up to two minutes when it is hot. */
    private suspend fun waitUntilCool() {
        pause(5_000)
        repeat(115) {
            if (power.currentThermalStatus <= PowerManager.THERMAL_STATUS_LIGHT) return
            pause(1_000)
        }
    }

    /** Lets the script measure the memory before, with and after a long text, in a new process. */
    private suspend fun memory() {
        MemoryReceiver.measure("before")
        showForMemory()
        Runtime.getRuntime().gc()
        pause(1_000)
        MemoryReceiver.measure("closed")
    }

    private suspend fun showForMemory() {
        val document = MarkdownDocument(texts.mixed(300_000))
        lateinit var scrollView: ScrollView
        val window =
            TextActivity.open(activity) { context ->
                context.markdown(document).also { scrollView = it }
            }
        window.meter.first()
        pause(2_000)
        MemoryReceiver.measure("opened")
        window.measure(Fling(scrollView))
        MemoryReceiver.measure("scrolled")
        window.close()
        document.close()
    }

    /**
     * Lays out a whole paragraph on the main thread.
     *
     * No window shows the view, so the limit for the text that a frame lays out does not count.
     */
    private suspend fun layout() {
        val width = makeMeasureSpec(activity.resources.displayMetrics.widthPixels, EXACTLY)
        for (script in Script.entries) {
            for (length in listOf(500, 1_000, 2_000, 4_000, 8_000, 16_000, 32_000)) {
                val text = script.paragraph(length)
                for (hasNewFonts in listOf(true, false)) {
                    val times =
                        (0..options.rounds).map { round ->
                            nextFrame()
                            val view = MarkdownView(context(if (hasNewFonts) round % 2 else 0))
                            MarkdownDocument(text).use { document ->
                                document.finish()
                                view.document = document
                                time { view.measure(width, makeMeasureSpec(0, UNSPECIFIED)) }
                            }
                        }
                    val result = mapOf("script" to script.name, "characters" to length)
                    val fonts = if (hasNewFonts) "new" else "used"
                    val milliseconds = times.drop(1).summary()
                    Results.add(
                        "layout",
                        result + mapOf("fonts" to fonts, "milliseconds" to milliseconds),
                    )
                }
            }
        }
    }

    /**
     * Returns a context with one of two lists of languages.
     *
     * The library opens the fonts of the system again when the list is another than before.
     */
    private fun context(list: Int): Context {
        val configuration = Configuration()
        configuration.setLocales(LocaleList.forLanguageTags(listOf("en-US", "en-GB")[list]))
        return ContextThemeWrapper(activity, activity.theme).apply {
            applyOverrideConfiguration(configuration)
        }
    }

    /** Adds a long text at once, to a document that no window shows and to one on the screen. */
    private suspend fun append() {
        for (length in listOf(10_000, 100_000, 1_000_000)) {
            val text = texts.mixed(length)
            for (isShown in listOf(false, true)) {
                val times =
                    List(options.rounds) {
                        val document = MarkdownDocument("The start of the text.\n\n")
                        val window =
                            if (isShown) TextActivity.open(activity) { it.markdown(document) } else null
                        window?.meter?.first()
                        nextFrame()
                        val time = time { document.append(text) }
                        nextFrame()
                        window?.close()
                        document.close()
                        time
                    }
                val result = mapOf("characters" to length, "isShown" to isShown)
                Results.add("append", result + mapOf("milliseconds" to times.summary()))
            }
        }
    }

    /** Opens a window with a text, and measures until its first frame is ready. */
    private suspend fun firstFrame() {
        for (length in listOf(1_000, 100_000)) {
            val text = texts.mixed(length)
            for (isMarkdown in listOf(true, false)) {
                val untilShown = mutableListOf<Long>()
                val frames =
                    List(options.rounds) {
                        val start = System.nanoTime()
                        val document = if (isMarkdown) MarkdownDocument(text) else null
                        val window =
                            TextActivity.open(activity) { context ->
                                document?.let(context::markdown) ?: context.plain(text)
                            }
                        val frame = window.meter.first()
                        untilShown += frame.end - start
                        window.close()
                        document?.close()
                        frame
                    }
                val result = mapOf("characters" to length, "view" to viewName(isMarkdown))
                val times =
                    mapOf(
                        "millisecondsUntilShown" to untilShown.summary(),
                        "layoutMilliseconds" to frames.map(Frame::layout).summary(),
                        "mainThreadMilliseconds" to frames.map(Frame::mainThread).summary(),
                    )
                Results.add("first-frame", result + times)
            }
        }
    }

    /** Measures the frames of a text that moves, next to a `TextView` with the same text. */
    private suspend fun frames(rate: Int) {
        for (scenario in listOf("fling", "stream", "jumps")) {
            repeat(options.runs) { run ->
                for (isMarkdown in listOf(true, false)) {
                    val result = mapOf("scenario" to scenario, "view" to viewName(isMarkdown))
                    val frames = measureFrames(rate, scenario, isMarkdown)
                    if (frames == null) {
                        Results.add("frames-$rate", mapOf("skipped" to "The phone shows no $rate Hz."))
                        return
                    }
                    Results.add("frames-$rate", result + mapOf("run" to run + 1) + frames)
                }
            }
        }
    }

    /** Returns the frames of a scenario, or `null` on a display without the refresh rate. */
    private suspend fun measureFrames(
        rate: Int,
        scenario: String,
        isMarkdown: Boolean,
    ): Map<String, Any>? {
        val start = texts.mixed(if (scenario == "stream") 20_000 else 40_000)
        val document = if (isMarkdown) MarkdownDocument(start) else null
        lateinit var scrollView: ScrollView
        val window =
            TextActivity.open(activity) { context ->
                val fades = options.fadesNewText && scenario == "stream"
                (document?.let { context.markdown(it, fades) } ?: context.plain(start))
                    .also { scrollView = it }
            }
        window.meter.first()
        val motion =
            when (scenario) {
                "fling" -> Fling(scrollView)
                "jumps" -> Jumps(scrollView)
                else -> {
                    val view = scrollView.getChildAt(0) as? TextView
                    val rest = texts.mixed(start.length + (options.seconds + 5) * 500)
                    Stream(scrollView, rest.drop(start.length)) { piece ->
                        document?.append(piece) ?: view?.append(piece)
                    }
                }
            }
        val frames = if (window.show(rate)) window.measure(motion) else null
        window.close()
        document?.close()
        return frames
    }

    /** Asks for a refresh rate for this window only, and returns whether the display took it. */
    private suspend fun TextActivity.show(rate: Int): Boolean {
        val display = checkNotNull(display)
        val current = display.mode
        val mode =
            display.supportedModes.find {
                it.refreshRate.roundToInt() == rate &&
                    it.physicalWidth == current.physicalWidth &&
                    it.physicalHeight == current.physicalHeight
            } ?: return options.takesAnyRate
        window.attributes = window.attributes.apply { preferredDisplayModeId = mode.modeId }
        repeat(240) {
            if (display.refreshRate.roundToInt() == rate) return true
            nextFrame()
        }
        return options.takesAnyRate
    }

    /** Moves the text for the time of a run, and returns what the frames after a second say. */
    private suspend fun TextActivity.measure(motion: Motion): Map<String, Any> {
        val start = nextFrame() + 1_000_000_000
        val end = start + options.seconds * 1_000_000_000L
        val rates = mutableSetOf<Int>()
        var now = nextFrame()
        while (now < end) {
            if (now >= start) rates += checkNotNull(display).refreshRate.roundToInt()
            motion.step(now)
            now = nextFrame()
        }
        val frames = meter.framesBetween(start, end)
        check(frames.isNotEmpty()) { "The window drew nothing during a measurement." }
        val results = frames.results() + ("rates" to rates.sorted().joinToString(" "))
        if (motion !is Jumps) return results
        val times = frames.timesUntilLastFrame(motion.times.filter { it >= start })
        return results + ("millisecondsUntilLastFrame" to times.summary())
    }

    /** Turns a window whose reader is in the middle of a long text. */
    private suspend fun turns() {
        val document = MarkdownDocument(texts.mixed(100_000))
        lateinit var scrollView: ScrollView
        var window =
            TextActivity.open(activity) { context ->
                context.markdown(document).also { scrollView = it }
            }
        window.meter.first()
        nextFrame()
        scrollView.scrollTo(0, scrollView.getChildAt(0).height / 2)
        nextFrame()
        val untilShown = mutableListOf<Long>()
        val frames = mutableListOf<Frame>()
        while (frames.size < options.rounds) {
            window = window.turn() ?: break
            val frame = window.meter.first()
            untilShown += frame.end - window.startTime
            frames += frame
            pause(500)
        }
        window.close()
        document.close()
        if (frames.size < options.rounds) {
            Results.add("turns", mapOf("skipped" to "The window does not turn."))
            return
        }
        Results.add(
            "turns",
            mapOf(
                "millisecondsUntilShown" to untilShown.summary(),
                "layoutMilliseconds" to frames.map(Frame::layout).summary(),
                "mainThreadMilliseconds" to frames.map(Frame::mainThread).summary(),
            ),
        )
    }

    private fun viewName(isMarkdown: Boolean): String =
        if (isMarkdown) "MarkdownView" else "TextView"

    /** Returns what some work gives, with the seconds that it takes. */
    private suspend fun <T> timed(work: suspend () -> T): Pair<T, Int> {
        val start = System.nanoTime()
        val result = work()
        return result to ((System.nanoTime() - start) / 1_000_000_000).toInt()
    }
}

private fun Context.markdown(document: MarkdownDocument, fades: Boolean = false): ScrollView {
    val view = MarkdownView(this)
    if (fades) view.contentTransition = MarkdownContentTransition.FADE_IN
    view.document = document
    return scrollViewOf(view)
}

private fun Context.plain(text: String): ScrollView =
    scrollViewOf(TextView(this).apply { this.text = text })

/** Returns a scroll view without a scroll bar, whose fading would add frames to the results. */
private fun Context.scrollViewOf(view: View): ScrollView {
    val margin = (16 * resources.displayMetrics.density).toInt()
    view.setPadding(margin, margin, margin, margin)
    return ScrollView(this).apply {
        fitsSystemWindows = true
        isVerticalScrollBarEnabled = false
        addView(view)
    }
}
