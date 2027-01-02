package com.rork.markdown.core

import com.rork.markdown.accessibility.DocumentStops
import com.rork.markdown.accessibility.StopPlace
import com.rork.markdown.accessibility.TextStop
import com.rork.markdown.drawing.CodeRows
import com.rork.markdown.drawing.DocumentPlaces
import com.rork.markdown.drawing.DrawingPlayer
import com.rork.markdown.drawing.FadingParts
import com.rork.markdown.frames.EndFollower
import com.rork.markdown.frames.ScrollEvent
import com.rork.markdown.images.ImageReader
import com.rork.markdown.selection.CopyFormat
import com.rork.markdown.selection.SelectedPart
import com.rork.markdown.selection.SelectionAreas
import com.rork.markdown.selection.SelectionUnit
import com.rork.markdown.selection.scrolledCards
import com.rork.markdown.text.AndroidFont
import com.rork.markdown.text.DocumentStyle
import com.rork.markdown.text.GlyphFonts
import com.rork.markdown.touch.FocusMark
import com.rork.markdown.touch.FocusStep
import com.rork.markdown.touch.FocusTarget
import com.rork.markdown.touch.TouchedLink
import com.rork.markdown.views.CodeViewPlace
import com.rork.markdown.views.NewCode
import java.nio.ByteBuffer

/**
 * The functions of the Rust core.
 *
 * The first use loads the library that the AAR carries for the device's processor, and throws an
 * `UnsatisfiedLinkError` when there is none. The library registers its functions with this object
 * while it loads, so their names and types match those in `crates/rork-markdown-android`.
 *
 * Objects of the core are addresses here. For each kind of object, one Kotlin class owns the address
 * and calls the functions that take it, as [CoreDocument] does for a document. Nothing else calls
 * them, because an address that was freed crashes the process.
 */
internal object CoreLibrary {
    init {
        System.loadLibrary("rork_markdown")
    }

    external fun parserCreate(): Long

    external fun parserAppend(parser: Long, bytes: ByteArray, offset: Int, length: Int): ByteArray?

    external fun parserFinish(parser: Long): ByteArray?

    external fun parserSnapshot(parser: Long): ByteArray?

    external fun parserFree(parser: Long)

    /**
     * Asks the NDK for a font, as [AndroidFont] does on Android 10 and 11.
     *
     * Only the libraries for Android have this function and those of a font state and a document. The
     * one that the unit tests load has none of them.
     */
    external fun systemFont(
        family: ByteArray,
        weight: Int,
        isItalic: Boolean,
        languages: ByteArray,
        text: ByteArray,
    ): ByteArray

    /**
     * Gives the glyphs of a font characters of their own, for [GlyphFonts], and returns whether that
     * worked.
     *
     * @param file A direct buffer with the whole file, which this changes.
     * @param index The index of the font in a file that holds several, or 0.
     */
    external fun nameGlyphs(file: ByteBuffer, index: Int): Boolean

    /** Returns the file of a font whose glyphs have characters of their own, for [GlyphFonts]. */
    external fun glyphFont(path: ByteArray, index: Int): ByteBuffer?

    external fun fontStateCreate(languages: ByteArray): Long

    external fun fontStateAddFont(
        state: Long,
        typeface: Int,
        weight: Int,
        isItalic: Boolean,
        size: Float,
    ): Int

    external fun fontStateFont(state: Long, index: Int): ByteArray

    external fun fontStateFontCount(state: Long): Int

    external fun fontStateLayout(
        state: Long,
        text: ByteArray,
        runs: IntArray,
        width: Double,
        language: ByteArray?,
    ): ByteArray

    external fun fontStateFree(state: Long)

    /**
     * Creates a document.
     *
     * [mathDelimiters] has a bit for each delimiter that the document reads as math, in the order of
     * `MarkdownMathDelimiter`.
     */
    external fun documentCreate(mathDelimiters: Int): Long

    /**
     * Reads more of a text as UTF-8.
     *
     * Returns where text starts that stays hidden, because it can still turn out to be a formula, in
     * UTF-16 code units from the start of the whole text, or -1 when no text waits.
     */
    external fun documentAppend(document: Long, text: ByteArray): Int

    /** Returns the whole text of a document as UTF-8. */
    external fun documentText(document: Long): ByteArray

    /**
     * Replaces the whole text of a document, and returns whether the document starts over.
     *
     * After this and after [documentAppend], [documentTakeReading] can have a job.
     */
    external fun documentSetText(document: Long, text: ByteArray): Boolean

    /** Returns where text starts that stays hidden, as [documentAppend] does. */
    external fun documentHiddenStart(document: Long): Int

    /** Returns whether the text ever had a formula, or the start of one at its end. */
    external fun documentHasFormula(document: Long): Boolean

    external fun documentFinish(document: Long)

    external fun documentShowWaitingText(document: Long)

    /** Lets another thread read the first text of a document, for which it then has a reading. */
    external fun documentReadLater(document: Long, text: ByteArray, isFinished: Boolean)

    /** Lets jobs lay out all of a document in a [DocumentStyle] at a width in pixels. */
    external fun documentPrepare(document: Long, fonts: Long, style: FloatArray, width: Int)

    /** Returns how far the layout is, as the place of a value in [LayoutState]. */
    external fun documentLayoutState(document: Long): Int

    /** Lays out all of a document at a width in pixels, and returns its height in pixels. */
    external fun documentLayout(document: Long, fonts: Long, style: FloatArray, width: Int): Int

    /**
     * Returns the height in pixels of a document in a [DocumentStyle] at a width in pixels.
     *
     * The first layout starts no more text after a time in nanoseconds, and the height of the rest
     * is estimated.
     */
    external fun documentMeasure(
        document: Long,
        fonts: Long,
        style: FloatArray,
        width: Int,
        nanoseconds: Long,
    ): Int

    external fun documentSetWidth(document: Long, width: Int)

    external fun documentSetVisibleArea(document: Long, top: Int, height: Int, anchor: Int)

    /** Lays out what the visible area shows, and at first more for a time in nanoseconds. */
    external fun documentLayoutVisible(document: Long, nanoseconds: Long)

    external fun documentLayoutArea(document: Long, top: Int, bottom: Int)

    external fun documentDiscardLines(document: Long)

    external fun documentNeedsFirstLayout(document: Long): Boolean

    external fun documentNeedsLayout(document: Long, top: Int, bottom: Int): Boolean

    external fun documentHeight(document: Long): Int

    /** Returns how far the text at the anchor moved down since the last call. */
    external fun documentTakeShift(document: Long): Int

    /** Returns a number that changes when the places of the fragments do. */
    external fun documentRevision(document: Long): Long

    /** Returns a number that grows when the document gets more text or ends. */
    external fun documentUpdateCount(document: Long): Long

    /**
     * Returns the link at a point of the text, as [TouchedLink] reads it.
     *
     * @param block The first number of the id of the card at the point, or -1 without one. Its
     *   other numbers follow.
     * @param cardOffset How far the content of that card moved to the left.
     */
    external fun documentLinkAt(
        document: Long,
        x: Float,
        y: Float,
        block: Long,
        formula: Int,
        part: Int,
        cardOffset: Int,
    ): ByteArray

    /** Returns whether the document has a link to an address, which is UTF-8. */
    external fun documentHasLink(document: Long, address: ByteArray): Boolean

    /**
     * Returns the offset of the marker of the task whose box a finger at a point means, or -1
     * without one.
     *
     * @param reach The shortest side of the area around a box, and how far the area can reach past
     *   the left and the right edge of the text.
     */
    external fun documentTaskAt(
        document: Long,
        x: Float,
        y: Float,
        reach: FloatArray,
        block: Long,
        formula: Int,
        part: Int,
        cardOffset: Int,
    ): Int

    /**
     * Remembers a task that [documentTaskAt] found until the next [documentReleaseTask], or forgets
     * it for -1.
     */
    external fun documentPressTask(document: Long, markerStart: Int)

    /**
     * Forgets the task that a finger pressed, and returns the offset of its marker, or -1 when the
     * task can be another one by now.
     */
    external fun documentReleaseTask(document: Long): Int

    /**
     * Selects a unit of text at a point, and returns whether there is any.
     *
     * A [SelectionUnit.CHARACTER] selects nothing yet, but [documentDragSelection] goes on from its
     * place.
     *
     * @param unit The place of a unit in [SelectionUnit].
     * @param cards The cards that are not at their start, as [scrolledCards] writes them.
     */
    external fun documentSelect(
        document: Long,
        x: Float,
        y: Float,
        unit: Int,
        cards: ByteArray,
    ): Boolean

    /**
     * Moves an end of the selection to a point, which is that of the handle that the reader holds.
     *
     * Without a handle, the selection grows from what [documentSelect] found by the same unit.
     */
    external fun documentDragSelection(document: Long, x: Float, y: Float, cards: ByteArray)

    /** Lets the next [documentDragSelection] move the start or the end of the selection. */
    external fun documentGrabHandle(document: Long, isEnd: Boolean)

    external fun documentClearSelection(document: Long)

    /**
     * Returns how much of the text is selected, as a place in [SelectedPart]. A change of the text
     * can end the selection.
     */
    external fun documentSelectedPart(document: Long): Int

    /**
     * Returns whether a copy of the selection has any text, which one of a thematic break or of empty
     * code does not.
     */
    external fun documentHasTextToCopy(document: Long): Boolean

    /**
     * Returns whether the plain text of a copy of the selection has at most [length] UTF-16 code
     * units, without the copy.
     */
    external fun documentCopyFits(document: Long, length: Int): Boolean

    /**
     * Returns what the selection covers in some heights, as [SelectionAreas] reads it, or nothing
     * without a selection.
     */
    external fun documentSelectionAreas(
        document: Long,
        top: Int,
        bottom: Int,
        cards: ByteArray,
    ): ByteArray

    /**
     * Returns the selected text as UTF-8, which is empty without a selection.
     *
     * @param format The place of a format in [CopyFormat]. HTML is empty for text without
     *   formatting.
     */
    external fun documentSelectedText(document: Long, format: Int): ByteArray

    /**
     * Follows the text, and returns the number of the stop with the focus of a screen reader in the
     * upper 32 bits and the code of the [FocusTarget] of a keyboard in the lower ones. Either is -1
     * without one.
     *
     * @param reader The number of the stop with the focus of a screen reader, or -1.
     * @param keyboard The code of what has the focus of a keyboard, or -1.
     * @param tasks Whether the app listens for tasks, whose boxes a keyboard then reaches.
     * @param images Whether the app listens for images, which a keyboard then reaches.
     */
    external fun documentFollowStops(
        document: Long,
        reader: Int,
        keyboard: Int,
        tasks: Boolean,
        images: Boolean,
    ): Long

    /**
     * Returns the stops of the text as the latest [documentFollowStops] found them, which
     * [DocumentStops] reads.
     */
    external fun documentStops(document: Long): ByteArray

    /**
     * Returns the code of the [FocusTarget] that takes the focus of a keyboard, or -1 when none does.
     *
     * @param focused The code of what has the focus, or -1.
     * @param isComing Whether the page still scrolls to it.
     * @param step The place of a step in [FocusStep].
     * @param bottom Where the view ends in the text, below which nothing takes the focus.
     * @param cards The cards that are not at their start, as [scrolledCards] writes them.
     * @param skipped The numbers of the stops whose views of the app take no focus, in order.
     */
    external fun documentNextFocus(
        document: Long,
        focused: Int,
        isComing: Boolean,
        step: Int,
        bottom: Int,
        tasks: Boolean,
        images: Boolean,
        cards: ByteArray,
        skipped: IntArray,
    ): Int

    /** Returns what marks the [FocusTarget] with a code, as [FocusMark] reads it. */
    external fun documentFocusMark(document: Long, focused: Int, cards: ByteArray): ByteArray

    /**
     * Returns what a stop is and says, as [TextStop] reads it.
     *
     * This function and the next ones name a stop by its index in the latest [documentStops].
     */
    external fun documentStop(document: Long, index: Int): ByteArray

    /** Returns where a stop lies, as [StopPlace] reads it. */
    external fun documentStopPlace(document: Long, index: Int): ByteArray

    /**
     * Returns the index of the stop under a finger, or -1 without one.
     *
     * @param cards The cards that are not at their start, as [scrolledCards] writes them.
     */
    external fun documentStopAt(document: Long, x: Float, y: Float, cards: ByteArray): Int

    /** Returns the text that a copy of a stop takes in a format, as [documentSelectedText] does. */
    external fun documentCopiedStop(document: Long, index: Int, format: Int): ByteArray

    /**
     * Returns the unit of a text in UTF-8 beside an offset, with its start in the upper 32 bits and
     * its end in the lower ones, or -1 when the text has no more on that side.
     *
     * The offsets count UTF-16 code units.
     *
     * @param unit The place of a unit in [SelectionUnit].
     */
    external fun textBeside(text: ByteArray, offset: Int, unit: Int, isForward: Boolean): Long

    /** Returns the address of a [CoreJob] that lays out text, or 0 when none is needed now. */
    external fun documentTakeJob(document: Long): Long

    /**
     * Returns the address of a [CoreJob] that reads a long text, or 0 when none waits for a thread.
     */
    external fun documentTakeReading(document: Long): Long

    /**
     * Takes the results of a [CoreJob] after it ran.
     *
     * Returns whether blocks go that showed until now, because the document starts over.
     */
    external fun documentInstall(document: Long, job: Long): Boolean

    /** Returns whether another thread reads the text. */
    external fun documentIsReading(document: Long): Boolean

    /** Reads the text in place of the other thread, and returns what [documentInstall] does. */
    external fun documentReadNow(document: Long): Boolean

    external fun fadesCreate(): Long

    /** Forgets what a view has shown, so that nothing fades in when it shows the document again. */
    external fun fadesForget(fades: Long)

    external fun fadesFree(fades: Long)

    /**
     * Finds what a document gained since the last call for a view, and returns what fades in now in
     * some heights, as [FadingParts] reads it. There are no bytes when nothing does.
     *
     * @param now The time in seconds, on a clock that the view chooses.
     */
    external fun documentFades(
        document: Long,
        fades: Long,
        top: Int,
        bottom: Int,
        now: Double,
    ): ByteArray

    /** Lets go of what [documentFades] keeps, because no view fades in the text any more. */
    external fun documentForgetFades(document: Long)

    /**
     * Returns the places of the fragments in some heights and what lies behind them, as
     * [DocumentPlaces] reads it.
     */
    external fun documentPlaces(document: Long, top: Int, bottom: Int): ByteArray

    /** Returns the rows above the code in some heights, as [CodeRows] reads them. */
    external fun documentCodeRows(document: Long, top: Int, bottom: Int): ByteArray

    /**
     * Returns the id and the version of the block of code whose button a finger at a point means, or
     * no bytes without one.
     */
    external fun documentCodeButtonAt(document: Long, x: Float, y: Float): ByteArray

    /**
     * Asks [CoreCallbacks.codeView] again which code the app draws, or shows all code in the built-in
     * blocks.
     */
    external fun documentSetCodeViews(document: Long, hasCodeViews: Boolean)

    /** Returns the blocks on the screen that the app draws, as [CodeViewPlace] reads them. */
    external fun documentCodeViewsOnScreen(document: Long): ByteArray

    /** Returns the blocks in some heights that the app draws, as [CodeViewPlace] reads them. */
    external fun documentCodeViews(document: Long, top: Int, bottom: Int): ByteArray

    /** Returns a block that the app draws, or no bytes once it draws the block no longer. */
    external fun documentCodeView(document: Long, block: Long): ByteArray

    /** Returns the word that names the language of a block as UTF-8, or nothing without one. */
    external fun documentCodeLanguage(document: Long, block: Long): ByteArray

    /**
     * Returns the code that a view of a block lacks while the block still arrives, as [NewCode] reads
     * it, or no bytes when the view has all of it.
     *
     * @param isNewView Whether the view has no code yet.
     */
    external fun documentNewCode(document: Long, block: Long, isNewView: Boolean): ByteArray

    /**
     * Takes the heights of some views at their latest width.
     *
     * @param heights The upper and the lower half of the id of each block and the height in pixels.
     */
    external fun documentSetViewHeights(document: Long, heights: IntArray)

    /** Returns whether a block that the app draws has no height at the latest width. */
    external fun documentLacksViewHeights(document: Long): Boolean

    /** Returns the code of a block for a copy, which is empty when the block is gone. */
    external fun documentCode(document: Long, block: Long, version: Long): ByteArray

    /** Returns what a fragment draws, as [DrawingPlayer] reads it. */
    external fun documentDrawing(document: Long, serial: Long, line: Int, top: Int): ByteArray

    /**
     * Gives the images boxes, whose sizes [CoreCallbacks.imageSize] knows, or shows their alternative
     * texts. The text changes with its next layout. The document forgets which images failed.
     */
    external fun documentShowImages(document: Long, showsImages: Boolean)

    /**
     * Notes the size of a picture that the app loaded for a room, and returns whether the text needs
     * another layout.
     *
     * The block and the offset name one of the images that [documentImages] returned last.
     */
    external fun documentImageLoaded(
        document: Long,
        block: Long,
        offset: Int,
        width: Int,
        height: Int,
        roomWidth: Int,
        roomHeight: Int,
    ): Boolean

    /** Shows the alternative texts of the images with an address in UTF-8 from the next layout on. */
    external fun documentImageFailed(document: Long, source: ByteArray)

    /** Gives the images that failed their boxes again. */
    external fun documentRetryImages(document: Long)

    /** Returns the images with a box in some heights, as [ImageReader] reads them. */
    external fun documentImages(document: Long, top: Int, bottom: Int): ByteArray

    /**
     * Lets [documentTakeHighlight] give calls for another highlighter, or shows all code in the color
     * of the style. Code keeps its colors until the other highlighter gives new ones.
     */
    external fun documentHighlightCode(document: Long, isOn: Boolean)

    /** Returns the address of a call of the highlighter, or 0 when no code needs one now. */
    external fun documentTakeHighlight(document: Long): Long

    /** Gives a block the colors of a call, and returns whether it needs another layout. */
    external fun documentShowHighlight(document: Long, highlight: Long): Boolean

    /** Lets the block of a call have the next one if it needs one. */
    external fun documentEndPause(document: Long, highlight: Long)

    external fun documentFree(document: Long)

    /** Returns the lines that the highlighter gets, as UTF-8. */
    external fun highlightCode(highlight: Long): ByteArray

    /** Returns the word that names the language as UTF-8, or nothing without one. */
    external fun highlightLanguage(highlight: Long): ByteArray

    /**
     * Takes the colors of the highlighter, after [highlightCode].
     *
     * @param colors The start, the end and the ARGB color of each part, with 32 bits each.
     */
    external fun highlightColor(highlight: Long, colors: ByteArray)

    external fun highlightFree(highlight: Long)

    /** Returns the text that shows the address of a link, as UTF-8. */
    external fun shownAddress(address: ByteArray): ByteArray

    external fun jobRun(job: Long)

    external fun jobFree(job: Long)

    /** Returns the address of a follower for an [EndFollower], which counts in whole pixels. */
    external fun endFollowerCreate(density: Float): Long

    external fun endFollowerSetGlides(follower: Long, glides: Boolean)

    /** Notes the event with an index in [ScrollEvent], for which only a scroll has a distance. */
    external fun endFollowerHandle(follower: Long, event: Int, distance: Int)

    /** Returns how far to scroll down in a frame. */
    external fun endFollowerStep(
        follower: Long,
        distance: Int,
        isExact: Boolean,
        height: Int,
        seconds: Float,
    ): Int

    external fun endFollowerNeedsFrame(follower: Long): Boolean

    external fun endFollowerFollowsEnd(follower: Long): Boolean

    /** Takes the reader to the end in the next step, as they were in another view. */
    external fun endFollowerReturnToEnd(follower: Long)

    external fun endFollowerFree(follower: Long)

    /**
     * Returns how far to scroll a table with other columns so that its text stays where the reader
     * sees it.
     *
     * @param offset How far the table is scrolled, in pixels.
     * @param visibleWidth How many pixels of the table the reader sees.
     * @param earlier The columns that the [DocumentPlaces.Card] of the table had at that offset.
     * @param latest The columns that the card has now.
     */
    external fun tableAdjustedOffset(
        offset: Int,
        visibleWidth: Int,
        earlier: ByteArray,
        latest: ByteArray,
    ): Int
}
