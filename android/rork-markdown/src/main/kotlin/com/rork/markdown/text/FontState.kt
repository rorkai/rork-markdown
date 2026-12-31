package com.rork.markdown.text

import android.graphics.Typeface
import android.graphics.fonts.Font
import android.os.LocaleList
import com.rork.markdown.core.CoreLibrary
import com.rork.markdown.core.CoreObject
import java.io.ByteArrayOutputStream
import java.lang.ref.Reference
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap

/**
 * The fonts of the system that the core lays out text in, and what the layouts share.
 *
 * Every function may run on any thread, also at the same time as others. The core keeps its part
 * until the garbage collector finds that nothing uses this object any more and the library creates
 * its next [CoreObject]. The part of the last font state can therefore stay as long as the process,
 * so an app needs only one.
 *
 * @param languages The languages of the device, in the order of preference. They decide which font
 *   shows a character that several languages write in their own ways, and which form of a letter a
 *   font draws when some languages have a form of their own.
 * @property typefaces The typefaces of the app that the texts need. The core asks for their fonts by
 *   number, so every document and every job that has the state keeps this object.
 */
internal class FontState(
    private val languages: LocaleList,
    val typefaces: Set<TextTypeface> = emptySet(),
) {
    private val state =
        CoreObject(
            this,
            CoreLibrary.fontStateCreate(languages.toLanguageTags().encodeToByteArray()),
            CoreLibrary::fontStateFree,
        )
    private val fonts = ConcurrentHashMap<Int, SizedFont>()

    /** The fonts of the system by what the core writes for them, which all their sizes share. */
    private val androidFonts = ConcurrentHashMap<ByteBuffer, AndroidFont>()

    /**
     * Returns the index of a font, which stays the same for the same arguments.
     *
     * @param typeface The number of the typeface in [Typefaces].
     * @param weight The weight from 1 to 1000, where 400 is regular and 700 is bold.
     * @param size The size in pixels, which is finite and at least 0.
     * @throws IllegalStateException The core cannot read the font's file.
     */
    fun addFont(typeface: Int, weight: Int, isItalic: Boolean, size: Float): Int =
        call { CoreLibrary.fontStateAddFont(it, typeface, weight, isItalic, size) }

    /**
     * Returns the font at an index, to draw glyphs with it.
     *
     * @throws IllegalArgumentException The state has no font at the index.
     */
    fun font(index: Int): SizedFont =
        fonts.getOrPut(index) {
            val font = ByteBuffer.wrap(call { CoreLibrary.fontStateFont(it, index) })
            val size = font.getFloat()
            val androidFont =
                if (font.hasRemaining()) {
                    androidFonts.getOrPut(font.slice()) { AndroidFont.read(font, typefaces) }
                } else {
                    null
                }
            SizedFont(size, androidFont)
        }

    /**
     * Lays out one paragraph.
     *
     * The core takes other fonts for the characters that the font of their run lacks, and adds them
     * to the state. In scripts without spaces between words, such as Thai, lines break where the
     * dictionaries of Android allow it.
     *
     * @param width The width in pixels that the lines fit in, at least 0, or infinity for lines of
     *   any length.
     * @param language The language of the text as a BCP 47 tag, which comes before those of the
     *   device, or `null` when it is not known.
     * @return The line groups of the paragraph's display list, one after another, as
     *   `docs/DisplayList.md` describes them. Its positions and lengths are in pixels.
     * @throws IllegalArgumentException A run names a font that the state does not have, or a number
     *   lies outside the range that this class and [TextRun] give for it.
     */
    fun layout(runs: List<TextRun>, width: Double, language: String? = null): ByteArray {
        val text = ByteArrayOutputStream()
        val numbers =
            runs.filter { it.text.isNotEmpty() }.flatMap { run ->
                val bytes = run.text.encodeToByteArray()
                text.write(bytes)
                listOf(bytes.size, run.font, run.style)
            }
        return call {
            CoreLibrary.fontStateLayout(
                it,
                text.toByteArray(),
                numbers.toIntArray(),
                width,
                language?.encodeToByteArray(),
            )
        }
    }

    /**
     * Whether the state has so many fonts that the next text should get a new one.
     *
     * Each size of a font counts on its own, and the state never drops one.
     */
    val isFull: Boolean
        get() = call(CoreLibrary::fontStateFontCount) >= MOST_FONTS

    /** Calls the core with the address of the state, which it keeps until the call returns. */
    inline fun <T> call(work: (Long) -> T): T =
        try {
            work(state.requireAddress())
        } finally {
            Reference.reachabilityFence(this)
        }

    companion object {
        /**
         * The number of fonts that make a state full.
         *
         * A text in many scripts takes about 50 fonts in one size, and each of them about 1 KB. The
         * core has no room for more than 65,536, which an app can reach that changes the size in
         * every frame.
         */
        private const val MOST_FONTS = 1_000

        private var latest: FontState? = null

        /** The states with typefaces of the app, which go together with the last text in them. */
        private val ofApps = ArrayList<WeakReference<FontState>>()

        /**
         * Returns the state that all views share, or the one that those with some typefaces of the
         * app do.
         *
         * A new list of languages replaces the first one, and so does the first text after it is
         * full. The state never drops a font, so those of the app need one of their own. Their files
         * would otherwise stay in memory after the app has no use for them any more.
         */
        @Synchronized
        fun shared(languages: LocaleList, typefaces: Set<TextTypeface>): FontState {
            ofApps.removeAll { it.get() == null }
            Typefaces.forgetUnused()
            val known = if (typefaces.isEmpty()) listOfNotNull(latest) else ofApps.mapNotNull { it.get() }
            known
                .find { it.languages == languages && it.typefaces == typefaces && !it.isFull }
                ?.let { return it }
            val state = FontState(languages, typefaces)
            if (typefaces.isEmpty()) latest = state else ofApps += WeakReference(state)
            return state
        }
    }
}

/** A font of the system, or the math font when [font] is `null`, in a size in pixels. */
internal class SizedFont(val size: Float, val font: AndroidFont?) {
    /** The font to draw glyphs with. */
    val opened: Font
        get() = font?.opened ?: checkNotNull(MathFont.font)

    /** The typeface to draw glyphs with as [GlyphFonts] does, or `null` when there is none. */
    val glyphs: Typeface?
        get() = if (font == null) MathFont.glyphs else font.glyphs
}

/**
 * A part of a paragraph in one font and one style.
 *
 * @property text The characters of the part. No grapheme cluster lies in two parts, so an emoji is
 *   never cut in half. A part without characters is left out, whatever its font and style.
 * @property font The index of the font in the [FontState].
 * @property style The number of the style from 0 to 65,535, which the display list repeats for its
 *   glyphs.
 */
internal class TextRun(val text: String, val font: Int, val style: Int)
