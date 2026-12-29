package com.rork.markdown

import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.Animatable
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.util.Size
import com.rork.markdown.core.LayoutWorkers
import com.rork.markdown.images.PlacedImage
import kotlin.concurrent.thread

/** A picture that tells when its animation stops. */
internal class Animation(color: Int = Color.RED, private val onStop: () -> Unit = {}) :
    ColorDrawable(color), Animatable {
    private var runs = false

    override fun isRunning(): Boolean = runs

    override fun start() {
        runs = true
    }

    override fun stop() {
        if (!runs) return
        runs = false
        onStop()
    }
}

/** A loader whose images wait until a test answers them. */
internal class TestLoader(val name: String = "loader") : MarkdownImageLoader {
    class Load(val image: MarkdownImage, val target: MarkdownImageTarget) {
        var isClosed = false
    }

    val sizes = HashMap<String, Size>()
    val loads = mutableListOf<Load>()
    var onLoad: (Load) -> Unit = {}

    /** How often the text asked for the size of an image. */
    var askedSizes = 0

    /** The addresses of the images that load or show, in the order of their start. */
    val open: List<String>
        get() = loads.filter { !it.isClosed }.map { it.image.source }

    override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size? {
        synchronized(this) { askedSizes++ }
        return sizes[image.source]
    }

    override fun load(image: MarkdownImage, target: MarkdownImageTarget): AutoCloseable {
        val load = Load(image, target)
        loads += load
        onLoad(load)
        return AutoCloseable {
            check(!load.isClosed) { "The view closed an image twice." }
            load.isClosed = true
        }
    }

    override fun equals(other: Any?): Boolean = other is TestLoader && other.name == name

    override fun hashCode(): Int = name.hashCode()
}

/** Lays out text on a new thread for which the main thread waits, so that no test has to. */
internal object ThreadedWorkers : LayoutWorkers {
    override fun run(work: () -> Unit) = work()

    override fun run(work: () -> Unit, followUp: () -> Unit) {
        thread(block = work).join()
        Handler(Looper.getMainLooper()).post(followUp)
    }
}

/** Returns the images of the whole text that have a box. */
internal fun MarkdownView.boxes(): List<PlacedImage> =
    document!!.core.let { it.images(0, it.height + 1) }

internal val Rect.size: Pair<Int, Int>
    get() = width() to height()

/** Returns a picture of one color with a size in pixels. */
internal fun picture(color: Int, width: Int = 30, height: Int = 20): Drawable =
    GradientDrawable().apply {
        setColor(color)
        setSize(width, height)
    }
