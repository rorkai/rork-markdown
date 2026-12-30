package com.rork.markdown.text

import android.annotation.TargetApi
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.os.Build
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList

/**
 * The typefaces of texts, which the core names by numbers.
 *
 * They stay until the process ends, because the core keeps the fonts that it read from them.
 */
internal object Typefaces {
    const val SANS_SERIF = 0
    const val MONOSPACE = 1

    /**
     * The names of the typefaces of the system, by which Android 10 and 11 find their fonts.
     *
     * The core knows the number of the first two and how many there are.
     */
    private val names = listOf("sans-serif", "monospace", "serif")

    private val known =
        CopyOnWriteArrayList(names.map { Typeface.create(it, Typeface.NORMAL) })

    operator fun get(number: Int): Typeface = known[number]

    /** Returns the name of the family that stands for a typeface on Android 10 and 11. */
    fun nameOf(number: Int): String = names.getOrElse(number) { names[SANS_SERIF] }

    /** Returns the number of a typeface, which stays the same for one that equals it. */
    @Synchronized
    fun numberOf(typeface: Typeface): Int {
        val number = known.indexOf(typeface)
        if (number >= 0) return number
        known += typeface
        return known.lastIndex
    }
}

/**
 * The fonts that do not lie in a file of the system, such as those from the resources of an app.
 *
 * The core reads their bytes where Android has them, so a font stays here until the process ends. An
 * app that made a font of its own bytes does not change them any more, because Android draws with
 * the same bytes.
 */
internal object FontsInMemory {
    private val fonts = ConcurrentHashMap<Int, ByteBuffer>()

    /**
     * Keeps a font, and returns the number that Android gave its bytes when the app loaded them.
     *
     * The same font gets another number when the app loads it again.
     */
    @TargetApi(Build.VERSION_CODES.S)
    fun keep(font: Font): Int = font.sourceIdentifier.also { fonts.getOrPut(it) { font.buffer } }

    /** Returns the bytes of a font that was kept. */
    operator fun get(number: Int): ByteBuffer = fonts.getValue(number).duplicate()
}
