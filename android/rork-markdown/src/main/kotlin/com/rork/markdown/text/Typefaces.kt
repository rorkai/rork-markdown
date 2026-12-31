package com.rork.markdown.text

import android.annotation.TargetApi
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.graphics.fonts.FontFamily
import android.graphics.fonts.FontStyle
import android.os.Build
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

/**
 * The typefaces of texts, which the core names by numbers.
 *
 * Those of the system stay until the process ends. One of an app stays as long as a [DocumentStyle]
 * or a [FontState] has it.
 */
internal object Typefaces {
    const val SANS_SERIF = 0
    const val MONOSPACE = 1

    /** The number of the first typeface that is not of the system. */
    const val FIRST_OF_APP = 3

    /**
     * The typefaces of the system, by the names that Android 10 and 11 find their fonts with.
     *
     * The core knows the numbers of the first two and [FIRST_OF_APP].
     */
    private val ofSystem =
        listOf("sans-serif", "monospace", "serif").mapIndexed { number, name ->
            TextTypeface(number, Typeface.create(name, Typeface.NORMAL), name, family = null)
        }

    /** The typefaces of the app. */
    private val ofApp = ArrayList<WeakReference<TextTypeface>>()

    /** The number of the next typeface of the app, which no other one gets later. */
    private var nextNumber = FIRST_OF_APP

    /** The typefaces that [create] made with their fonts, which Android itself does not tell. */
    private val created = ArrayList<Pair<WeakReference<Typeface>, FontFamily>>()

    /** Creates a typeface with the fonts of a family, and with those of the system for the rest. */
    @Synchronized
    fun create(family: FontFamily): Typeface {
        forgetUnused()
        val typeface = Typeface.CustomFallbackBuilder(family).build()
        created += WeakReference(typeface) to family
        return typeface
    }

    /** Returns the typeface with a number, or that of the system once nothing has it any more. */
    @Synchronized
    operator fun get(number: Int): TextTypeface =
        ofSystem.getOrNull(number)
            ?: ofApp.firstNotNullOfOrNull { it.get()?.takeIf { known -> known.number == number } }
            ?: ofSystem[SANS_SERIF]

    /** Returns what the core knows a typeface by, which is the same for one that equals it. */
    @Synchronized
    fun of(typeface: Typeface): TextTypeface {
        val known = ofSystem.asSequence() + ofApp.asSequence().mapNotNull { it.get() }
        known.find { it.typeface == typeface }?.let { return it }
        val family = created.find { it.first.get() == typeface }?.second
        val added = TextTypeface(nextNumber++, typeface, ofSystem[SANS_SERIF].name, family)
        ofApp += WeakReference(added)
        return added
    }

    /** Lets go of the fonts of the typefaces that nothing has any more. */
    @Synchronized
    fun forgetUnused() {
        ofApp.removeAll { it.get() == null }
        created.removeAll { it.first.get() == null }
    }

    /** Returns the one of some typefaces, or of those of the system, that keeps a font. */
    fun withFont(number: Int, typefaces: Set<TextTypeface>): TextTypeface =
        (typefaces.asSequence() + ofSystem).first { it.font(number) != null }
}

/**
 * A typeface with those of its fonts that lie in no file of the system, such as fonts of the app.
 *
 * The core reads their bytes where Android has them. An app that made a font of its own bytes does
 * not change them any more, because Android draws with the same bytes.
 *
 * @property number The number by which the core knows the typeface.
 * @property name The family of the system that stands for the typeface on Android 10 and 11, also
 *   for the characters that its own fonts lack.
 * @property family The fonts of the typeface, or `null` when [Typefaces.create] did not make it.
 */
internal class TextTypeface(
    val number: Int,
    val typeface: Typeface,
    val name: String,
    val family: FontFamily?,
) {
    /** The fonts by their numbers, which no other font of a typeface has. */
    private val fonts = ConcurrentHashMap<Int, Font>()

    /** Copies of the files of these fonts for the canvas of Android 10 and 11, by the same numbers. */
    private val glyphFiles = ConcurrentHashMap<Int, ByteBuffer>()

    /**
     * Returns the typeface for text of a weight, as `Typeface.create` does.
     *
     * Android keeps what that function returns until the process ends, and so the files of the fonts.
     * One that is made from the [family] goes with its last user.
     */
    fun styled(weight: Int, isItalic: Boolean): Typeface {
        val family = family ?: return Typeface.create(typeface, weight, isItalic)
        val slant = if (isItalic) FontStyle.FONT_SLANT_ITALIC else FontStyle.FONT_SLANT_UPRIGHT
        val style = FontStyle(weight, slant)
        return Typeface.CustomFallbackBuilder(family).setStyle(style).build()
    }

    /** Whether the typeface is not one of the system. */
    val isOfApp: Boolean
        get() = number >= Typefaces.FIRST_OF_APP

    /**
     * Keeps a font, and returns the number that Android gave its bytes when the app loaded them.
     *
     * The same font gets another number when the app loads it again.
     */
    @TargetApi(Build.VERSION_CODES.S)
    fun keep(font: Font): Int = font.sourceIdentifier.also { fonts.putIfAbsent(it, font) }

    /**
     * Keeps a font of the [family] with a copy of its file from [GlyphFonts], and returns its number,
     * or `null` when there can be no such copy.
     */
    @Synchronized
    fun keepWithGlyphs(font: Font): Int? {
        for ((number, known) in fonts) if (known === font) return number
        val file = GlyphFonts.fileOf(font) ?: return null
        val number = nextNumber.getAndIncrement()
        fonts[number] = font
        glyphFiles[number] = file
        return number
    }

    /** Returns a font that the typeface keeps, or `null` when it has none with the number. */
    fun font(number: Int): Font? = fonts[number]

    /** Returns the copy of the file of a font, or `null` for one that [keep] took. */
    fun glyphFile(number: Int): ByteBuffer? = glyphFiles[number]

    private companion object {
        /** The number of the next font on Android 10 and 11, where fonts have no number of their own. */
        val nextNumber = AtomicInteger(1)
    }
}
