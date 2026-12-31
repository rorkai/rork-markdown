package com.rork.markdown.text

import android.os.LocaleList
import java.lang.ref.WeakReference

/**
 * The fonts that all texts with the same typefaces share.
 *
 * It keeps only the latest [FontState], so one that another one replaced goes with the last text in
 * it. Every function may run on any thread, also at the same time as others.
 *
 * @property typefaces The typefaces of the app that the texts need, or none for texts in the fonts of
 *   the system.
 */
internal class SharedFonts private constructor(val typefaces: Set<TextTypeface>) {
    private var latest: FontState? = null

    /**
     * Returns the fonts for the languages of the device.
     *
     * A new list of languages replaces the state, and so does the first text after it is full.
     */
    @Synchronized
    fun state(languages: LocaleList): FontState =
        latest?.takeIf { it.languages == languages && !it.isFull }
            ?: FontState(languages, this).also { latest = it }

    companion object {
        private val ofSystem = SharedFonts(emptySet())

        /** Those with typefaces of the app, which go with the last style, view and document. */
        private val ofApps = ArrayList<WeakReference<SharedFonts>>()

        /**
         * Returns the fonts for some typefaces of the app, or those of the system for none.
         *
         * A state never drops a font, so those of the app need one of their own. Their files would
         * otherwise stay in memory after the app has no use for them any more.
         */
        @Synchronized
        fun of(typefaces: Set<TextTypeface>): SharedFonts {
            ofApps.removeAll { it.get() == null }
            Typefaces.forgetUnused()
            if (typefaces.isEmpty()) return ofSystem
            val known = ofApps.mapNotNull { it.get() }.find { it.typefaces == typefaces }
            return known ?: SharedFonts(typefaces.toSet()).also { ofApps += WeakReference(it) }
        }
    }
}
