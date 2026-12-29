package com.rork.markdown.text

import android.content.res.AssetManager
import android.graphics.fonts.Font
import java.io.IOException
import java.nio.ByteBuffer

/**
 * The font of formulas, which the library brings along because Android has none.
 *
 * A text without formulas never opens it. Once open, it stays in memory until the process ends,
 * because the core reads its [bytes] in place.
 */
internal object MathFont {
    private const val FILE = "com.rork.markdown/STIXTwoMath-Regular.otf"

    /** The assets of the app, which every view sets before it lays out text. */
    @Volatile
    var assets: AssetManager? = null

    /**
     * The font to draw glyphs with, or `null` in an app that leaves its file out. Formulas then
     * show their source.
     */
    val font: Font? by lazy {
        try {
            assets?.let { Font.Builder(it, FILE).build() }
        } catch (_: IOException) {
            null
        }
    }

    /** The file of the font. */
    val bytes: ByteBuffer? by lazy { font?.buffer }
}
