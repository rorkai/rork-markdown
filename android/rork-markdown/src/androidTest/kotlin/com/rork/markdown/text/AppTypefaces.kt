package com.rork.markdown.text

import android.annotation.TargetApi
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.graphics.fonts.FontFamily
import android.graphics.fonts.FontStyle
import android.os.Build
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownStyle
import java.io.File
import java.nio.ByteBuffer

/**
 * Typefaces that an app could bring along, by where their fonts come from.
 *
 * Their fonts are copies of fonts that every version of Android has, and the font of formulas.
 */
@TargetApi(Build.VERSION_CODES.S)
internal object AppTypefaces {
    private const val FOLDER = "/system/fonts"

    /** A font of the assets with one face. */
    val asset: Typeface by lazy {
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        Typeface.createFromAsset(assets, "com.rork.markdown/STIXTwoMath-Regular.otf")
    }

    /** A family with a font for each of its four faces, whose bytes the app read itself. */
    val family: Typeface by lazy { typefaceOf(serif()) }

    /** A font with one face that is as bold as its axis says. */
    private val variable: Typeface by lazy { typefaceOf(variableFamily()) }

    /** A family with another one of the app for the letters that it lacks. */
    private val fallback: Typeface by lazy {
        Typeface.CustomFallbackBuilder(serif()).addCustomFallback(arabic()).build()
    }

    /** Typefaces whose first font has digits and marks, but no Latin letters. */
    val arabic: List<Typeface> by lazy {
        val builder = Typeface.CustomFallbackBuilder(arabic()).addCustomFallback(serif())
        listOf(typefaceOf(arabic()), builder.build())
    }

    /** A font that asks for the line heights in its `OS/2` table, which are not those in `hhea`. */
    val tall: Typeface by lazy {
        val bytes = bytesOf("DroidSansMono.ttf")
        val tables = 12 until 12 + 16 * bytes.getShort(4) step 16
        val table = bytes.getInt(tables.first { bytes.getInt(it) == 0x4F532F32 } + 8)
        bytes.putShort(table + 62, (bytes.getShort(table + 62).toInt() or 0x80).toShort())
        for ((offset, height) in listOf(68 to 2500, 70 to -900, 72 to 300)) {
            bytes.putShort(table + offset, height.toShort())
        }
        typefaceOf(FontFamily.Builder(Font.Builder(bytes).build()).build())
    }

    /** A font that the core cannot read, because its bytes changed after Android opened it. */
    val unreadable: Typeface by lazy {
        val bytes = bytesOf("DroidSansMono.ttf")
        typefaceOf(FontFamily.Builder(Font.Builder(bytes).build()).build()).also { bytes.putInt(0, 0) }
    }

    /** Those that the library can show on this version of Android. */
    val all: List<Pair<String, Typeface>>
        get() {
            val created =
                listOf(
                    "created" to MarkdownStyle.createTypeface(serif()),
                    "created variable" to MarkdownStyle.createTypeface(variableFamily()),
                )
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return created
            return created +
                listOf(
                    "asset" to asset,
                    "family" to family,
                    "variable" to variable,
                    "fallback" to fallback,
                    "file" to Typeface.createFromFile(copyOf("DroidSansMono.ttf")),
                )
        }

    /** Copies a font of the system into a file of the app. */
    fun copyOf(name: String): File {
        val folder = InstrumentationRegistry.getInstrumentation().targetContext.cacheDir
        return File(FOLDER, name).copyTo(File(folder, name), overwrite = true)
    }

    private fun arabic(): FontFamily =
        FontFamily.Builder(Font.Builder(bytesOf("NotoNaskhArabic-Regular.ttf")).build()).build()

    private fun variableFamily(): FontFamily {
        val font =
            Font.Builder(bytesOf("Roboto-Regular.ttf"))
                .setFontVariationSettings("'wght' 350")
                .setWeight(350)
                .build()
        return FontFamily.Builder(font).build()
    }

    private fun serif(): FontFamily {
        fun font(face: String, weight: Int, slant: Int) =
            Font.Builder(bytesOf("NotoSerif-$face.ttf")).setWeight(weight).setSlant(slant).build()
        return FontFamily.Builder(font("Regular", 400, FontStyle.FONT_SLANT_UPRIGHT))
            .addFont(font("Bold", 700, FontStyle.FONT_SLANT_UPRIGHT))
            .addFont(font("Italic", 400, FontStyle.FONT_SLANT_ITALIC))
            .addFont(font("BoldItalic", 700, FontStyle.FONT_SLANT_ITALIC))
            .build()
    }

    private fun typefaceOf(family: FontFamily): Typeface =
        Typeface.CustomFallbackBuilder(family).setSystemFallback("sans-serif").build()

    fun bytesOf(name: String): ByteBuffer {
        val bytes = File(FOLDER, name).readBytes()
        return ByteBuffer.allocateDirect(bytes.size).put(bytes).apply { flip() }
    }
}
