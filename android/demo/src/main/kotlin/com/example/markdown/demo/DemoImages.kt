package com.example.markdown.demo

import android.content.res.Resources
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.util.Size
import com.rork.markdown.MarkdownImage
import com.rork.markdown.MarkdownImageLoader
import com.rork.markdown.MarkdownImageTarget
import java.util.concurrent.Executors
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Draws the images of the demo on another thread, so that the demo needs no network.
 *
 * An address such as `demo:ridge?3x2` is a landscape in this shape whose colors come from its name.
 * One such as `demo:summit#1080x2340` is a landscape with that many pixels, whose size the text
 * learns only with the picture. One such as `demo:🌲` is an emoji between words. Any other address
 * fails to load.
 */
internal class DemoImages(private val resources: Resources) : MarkdownImageLoader {
    override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size? {
        if (!image.isAlone) return Size(lineHeight, lineHeight)
        val (width, height) = SHAPE.find(image.source)?.destructured ?: return null
        return Size(maxWidth, maxWidth * height.toInt() / width.toInt())
    }

    override fun load(image: MarkdownImage, target: MarkdownImageTarget): AutoCloseable {
        val size = sizeOf(image, target)
        if (image.isAlone) target.placeholder = placeholder()
        val work =
            threads.submit {
                val name = image.source.removePrefix("demo:").split('?', '#')[0]
                val picture =
                    when {
                        !image.source.startsWith("demo:") -> null
                        image.isAlone -> landscape(name, size)
                        else -> emoji(name, size)
                    }
                mainThread.post {
                    if (picture == null) {
                        target.showAlternativeText()
                    } else {
                        target.drawable = BitmapDrawable(resources, picture)
                    }
                }
            }
        return AutoCloseable { work.cancel(false) }
    }

    /** Returns the size of a picture, which is no larger than its place. */
    private fun sizeOf(image: MarkdownImage, target: MarkdownImageTarget): Size {
        val room = Size(target.maxWidth, target.maxHeight)
        val (width, height) = PIXELS.find(image.source)?.destructured ?: return room
        val scale = min(room.width / width.toFloat(), room.height / height.toFloat()).coerceAtMost(1f)
        return Size((width.toInt() * scale).roundToInt(), (height.toInt() * scale).roundToInt())
    }

    private fun placeholder(): Drawable =
        GradientDrawable().apply {
            setColor(Color.argb(40, 128, 128, 128))
            cornerRadius = CORNER_RADIUS * resources.displayMetrics.density
        }

    private fun emoji(text: String, size: Size): Bitmap =
        picture(size) { paint ->
            paint.textSize = size.height * 0.8f
            paint.textAlign = Paint.Align.CENTER
            val middle = (paint.descent() + paint.ascent()) / 2
            drawText(text, size.width / 2f, size.height / 2f - middle, paint)
        }

    private fun landscape(name: String, size: Size): Bitmap =
        picture(size) { paint ->
            val (width, height) = size.width.toFloat() to size.height.toFloat()
            val hue = (abs(name.hashCode()) % 360).toFloat()
            val side = min(width, height)
            val radius = side * 0.05f
            clipPath(Path().apply { addRoundRect(0f, 0f, width, height, radius, radius, Path.Direction.CW) })
            val (top, bottom) = color(hue, 0.5f, 0.9f) to color(hue + 60, 0.2f, 1f)
            paint.shader = LinearGradient(0f, 0f, 0f, height, top, bottom, Shader.TileMode.CLAMP)
            drawRect(0f, 0f, width, height, paint)
            paint.shader = null
            paint.color = Color.WHITE
            drawCircle(width * 0.75f, height * 0.3f, side * 0.12f, paint)
            for ((index, ridge) in RIDGES.withIndex()) {
                paint.color = color(hue + 120, 0.35f + 0.15f * index, 0.7f - 0.2f * index)
                val hills = Path()
                hills.moveTo(0f, height)
                for ((place, y) in ridge.withIndex()) {
                    hills.lineTo(width * place / (ridge.size - 1), height * y)
                }
                hills.lineTo(width, height)
                drawPath(hills, paint)
            }
        }

    private fun picture(size: Size, draw: Canvas.(Paint) -> Unit): Bitmap {
        val picture = Bitmap.createBitmap(size.width, size.height, Bitmap.Config.ARGB_8888)
        Canvas(picture).draw(Paint(Paint.ANTI_ALIAS_FLAG))
        return picture
    }

    private fun color(hue: Float, saturation: Float, brightness: Float): Int =
        Color.HSVToColor(floatArrayOf(hue % 360, saturation, brightness))

    private companion object {
        const val CORNER_RADIUS = 12f
        val SHAPE = Regex("""^demo:.*\?(\d+)x(\d+)$""")
        val PIXELS = Regex("""^demo:.*#([1-9]\d{1,3})x([1-9]\d{1,3})$""")

        /** The heights of the hills from left to right, first of those that are far away. */
        val RIDGES =
            listOf(
                listOf(0.7f, 0.45f, 0.6f, 0.35f, 0.55f, 0.5f, 0.65f),
                listOf(0.85f, 0.75f, 0.6f, 0.8f, 0.7f, 0.85f, 0.8f),
            )
        val threads = Executors.newFixedThreadPool(2)
        val mainThread = Handler(Looper.getMainLooper())
    }
}
