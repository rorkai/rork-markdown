package com.rork.markdown

import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.HardwareRenderer
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.RenderNode
import android.hardware.HardwareBuffer
import android.media.ImageReader
import android.os.Build
import android.os.LocaleList
import android.view.ContextThemeWrapper
import android.view.View.MeasureSpec
import androidx.annotation.RequiresApi
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.test.R

/** The width in pixels at which the tests show texts. */
internal const val VIEW_WIDTH = 720

/** Runs a test on the main thread, and passes on what it throws. */
internal fun onMainThread(test: () -> Unit) {
    var result = Result.success(Unit)
    InstrumentationRegistry.getInstrumentation().runOnMainSync { result = runCatching(test) }
    result.getOrThrow()
}

/**
 * Creates a view in a theme with blue text, red quotes, green links, a yellow highlight and a white
 * background.
 *
 * It takes the density of the screen without a [densityDpi].
 */
internal fun brightView(
    languages: LocaleList = LocaleList.getDefault(),
    densityDpi: Int = Configuration.DENSITY_DPI_UNDEFINED,
    fontScale: Float = 1f,
): MarkdownView {
    val context = InstrumentationRegistry.getInstrumentation().context
    val configuration =
        Configuration().apply {
            setLocales(languages)
            this.densityDpi = densityDpi
            this.fontScale = fontScale
        }
    return MarkdownView(
        ContextThemeWrapper(
            context.createConfigurationContext(configuration),
            R.style.BrightColors,
        ),
    )
}

/** Measures and places a view as its parent does before a frame. */
internal fun MarkdownView.layoutAt(width: Int = VIEW_WIDTH): MarkdownView {
    measure(
        MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
        MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED),
    )
    layout(0, 0, measuredWidth, measuredHeight)
    return this
}

/** Draws a view that is laid out on white. */
internal fun MarkdownView.picture(): Bitmap {
    val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
    bitmap.eraseColor(Color.WHITE)
    draw(Canvas(bitmap))
    return bitmap
}

/** Draws a view that is laid out on white with the graphics hardware, as a window does. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
internal fun MarkdownView.hardwarePicture(): Bitmap {
    val content = RenderNode("Test")
    content.setPosition(0, 0, width, height)
    val canvas = content.beginRecording()
    canvas.drawColor(Color.WHITE)
    draw(canvas)
    content.endRecording()
    val usage = HardwareBuffer.USAGE_GPU_COLOR_OUTPUT or HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE
    ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 1, usage).use { reader ->
        val renderer = HardwareRenderer()
        renderer.setSurface(reader.surface)
        renderer.setContentRoot(content)
        renderer.createRenderRequest().setWaitForPresent(true).syncAndDraw()
        val picture =
            reader.acquireNextImage().use { image ->
                image.fence.awaitForever()
                image.hardwareBuffer!!.use { buffer ->
                    Bitmap.wrapHardwareBuffer(buffer, null)!!.copy(Bitmap.Config.ARGB_8888, false)
                }
            }
        renderer.destroy()
        return picture
    }
}

/** Returns the smallest box that holds everything that is not white. */
internal fun Bitmap.ink(): Rect {
    val box = Rect()
    for (y in 0 until height) {
        for (x in 0 until width) {
            if (getPixel(x, y) != Color.WHITE) box.union(Rect(x, y, x + 1, y + 1))
        }
    }
    return box
}

/**
 * Returns the colors in a picture, each once.
 *
 * Most pixels look like the one before, and a set of all of them would take most of a test's time.
 */
internal fun Bitmap.colors(): Set<Int> {
    val pixels = IntArray(width * height)
    getPixels(pixels, 0, width, 0, 0, width, height)
    val colors = HashSet<Int>()
    for ((index, color) in pixels.withIndex()) {
        if (index == 0 || color != pixels[index - 1]) colors += color
    }
    return colors
}

/** Returns the number of lines that run below or through all text in a color. */
internal fun Bitmap.linesIn(color: Int): Int {
    val rows = (0 until height).map { y -> (0 until width).filter { getPixel(it, y) == color } }
    val columns = rows.flatten()
    if (columns.isEmpty()) return 0
    val isLine = rows.map { it.size > (columns.max() - columns.min()) * 9 / 10 }
    return isLine.indices.count { isLine[it] && !isLine.getOrElse(it - 1) { false } }
}
