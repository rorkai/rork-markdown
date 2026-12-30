package com.rork.markdown.core

import com.rork.markdown.drawing.FadingParts
import com.rork.markdown.drawing.Heights
import java.lang.ref.Reference

/**
 * What one view of a document has shown, from which the core tells what is new and fades in.
 *
 * Every call belongs on the main thread. The core has no clock, so each time is that of the view in
 * seconds.
 */
internal class CoreFades {
    private val fades = CoreObject(this, CoreLibrary.fadesCreate(), CoreLibrary::fadesFree)

    /** The document of the last [update], which keeps more of its layouts from then on. */
    private var document: CoreDocument? = null

    /**
     * Finds what the document gained since the last call, and returns what fades in now in the
     * heights that the view draws, or `null` when nothing does.
     *
     * What the first call for a document finds in it does not fade in, and neither does what arrives
     * outside the heights. The document lets go of its earlier layouts when a call finds nothing, so a
     * view also calls this once everything has faded in.
     */
    fun update(document: CoreDocument, heights: Heights, now: Double): FadingParts? {
        this.document = document
        return call { document.fades(it, heights, now) }
    }

    /** Forgets what the view has shown, so that nothing fades in when it shows the document again. */
    fun forget() {
        document?.forgetFades()
        document = null
        call(CoreLibrary::fadesForget)
    }

    private inline fun <T> call(work: (Long) -> T): T =
        try {
            work(fades.requireAddress())
        } finally {
            Reference.reachabilityFence(this)
        }
}
