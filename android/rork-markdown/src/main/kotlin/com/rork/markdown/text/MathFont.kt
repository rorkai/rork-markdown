package com.rork.markdown.text

import android.content.res.AssetManager
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.os.Build
import com.rork.markdown.core.SharedLayoutWorkers
import java.io.IOException
import java.nio.ByteBuffer

/**
 * The font of formulas, which the library brings along because Android has none.
 *
 * A text opens it only when it has a formula, or when its end can still become one, as after the
 * dollar sign of a price. Once open, it stays in memory until the process ends, because the core
 * reads its [bytes] in place.
 */
internal object MathFont {
    private const val FILE = "com.rork.markdown/STIXTwoMath-Regular.otf"

    /** The assets of the app, which every view sets as soon as there is one. */
    @Volatile
    var assets: AssetManager? = null
        set(value) {
            field = value
            openAhead()
        }

    /** Whether a text has a formula, so that a layout is going to need the font. */
    @Volatile var isExpected = false

    @Volatile private var isOpening = false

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

    private val openedGlyphs = lazy { GlyphFonts.typeface(GlyphFonts.MATH_FONT, 0, emptyList()) }

    /** The typeface to draw glyphs with as [GlyphFonts] does, or `null` without the font. */
    val glyphs: Typeface? by openedGlyphs

    /** Whether [glyphs] is there, so that a frame does not wait for it. */
    val hasGlyphs: Boolean
        get() = openedGlyphs.isInitialized()

    /** Opens the [glyphs] on another thread, and then runs something on the main thread. */
    fun openGlyphs(followUp: () -> Unit) = SharedLayoutWorkers.run({ glyphs }, followUp)

    /**
     * Opens the font on another thread, now or once a view gives the [assets].
     *
     * Android unpacks the whole file, which takes about 6 ms on an emulator (2026-12-29). A layout
     * that needs the font earlier waits for the rest of that time, so no frame shows the source of
     * a formula in between.
     */
    fun prepare() {
        isExpected = true
        openAhead()
    }

    private fun openAhead() {
        if (!isExpected || isOpening || assets == null) return
        isOpening = true
        SharedLayoutWorkers.run {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) glyphs else bytes
        }
    }
}
