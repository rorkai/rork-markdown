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
 * learns only with the picture. One such as `demo:🌲` is an emoji, and one such as
 * `demo:badge-open` a badge with that word. Any other address fails to load.
 */
internal class DemoImages(private val resources: Resources) : MarkdownImageLoader {
    /** All loaders are equal, so a document keeps the sizes of its images when the phone turns. */
    override fun equals(other: Any?): Boolean = other is DemoImages

    override fun hashCode(): Int = DemoImages::class.hashCode()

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
                val picture = picture(image, size)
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

    private fun picture(image: MarkdownImage, size: Size): Bitmap? {
        val name = nameOf(image)
        return when {
            name.isNullOrEmpty() -> null
            name.startsWith(BADGE) -> badge(name.removePrefix(BADGE).replace('_', ' ')).inDp()
            name.first().isLetter() -> landscape(name, size)
            else -> emoji(name, size).inDp()
        }
    }

    /** Returns what follows `demo:` in an address up to its size, or `null` for another address. */
    private fun nameOf(image: MarkdownImage): String? =
        image.source.takeIf { it.startsWith("demo:") }?.drop(5)?.split('?', '#')?.first()

    /** Lets the view count the size of a sharp picture in dp, as `MarkdownImageLoader` describes. */
    private fun Bitmap.inDp(): Bitmap = apply {
        val screen = resources.displayMetrics
        density = (screen.densityDpi * screen.density).roundToInt()
    }

    /** Returns the size of a picture, which is no larger than its place. */
    private fun sizeOf(image: MarkdownImage, target: MarkdownImageTarget): Size {
        val side = (ICON_SIZE * resources.displayMetrics.density).roundToInt()
        val isIcon = image.isAlone && nameOf(image)?.firstOrNull()?.isLetter() == false
        val largest = if (isIcon) side else Int.MAX_VALUE
        val room = Size(min(target.maxWidth, largest), min(target.maxHeight, largest))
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

    /** Draws a word on a color, in the size that the word needs. */
    private fun badge(word: String): Bitmap {
        val density = resources.displayMetrics.density
        val letters = Paint(Paint.ANTI_ALIAS_FLAG).apply { textSize = BADGE_TEXT * density }
        val width = letters.measureText(word) + 2 * BADGE_PADDING * density
        val size = Size(width.roundToInt(), (BADGE_HEIGHT * density).roundToInt())
        return picture(size) { paint ->
            val radius = BADGE_RADIUS * density
            paint.color = color((abs(word.hashCode()) % 360).toFloat(), 0.75f, 0.55f)
            drawRoundRect(0f, 0f, width, size.height.toFloat(), radius, radius, paint)
            letters.color = Color.WHITE
            val middle = (letters.descent() + letters.ascent()) / 2
            drawText(word, BADGE_PADDING * density, size.height / 2f - middle, letters)
        }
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

        /** The side of an emoji that is alone, in dp like the sizes of a badge. */
        const val ICON_SIZE = 48

        const val BADGE = "badge-"
        const val BADGE_HEIGHT = 20
        const val BADGE_TEXT = 11
        const val BADGE_PADDING = 6
        const val BADGE_RADIUS = 3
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
