package com.rork.markdown.core

import android.util.Size
import com.rork.markdown.MarkdownCodeBlockRenderer
import com.rork.markdown.MarkdownImage
import com.rork.markdown.MarkdownImageLoader
import com.rork.markdown.MarkdownMathDelimiter
import com.rork.markdown.accessibility.DocumentStops
import com.rork.markdown.accessibility.StopPlace
import com.rork.markdown.accessibility.TextStop
import com.rork.markdown.drawing.CodeRows
import com.rork.markdown.drawing.DocumentPlaces
import com.rork.markdown.drawing.Drawing
import com.rork.markdown.drawing.FadingParts
import com.rork.markdown.drawing.Heights
import com.rork.markdown.highlight.CodeHighlighting
import com.rork.markdown.highlight.HighlightCall
import com.rork.markdown.images.ImageReader
import com.rork.markdown.images.ImageSizes
import com.rork.markdown.images.PlacedImage
import com.rork.markdown.selection.CopyFormat
import com.rork.markdown.selection.SelectedPart
import com.rork.markdown.selection.SelectionAreas
import com.rork.markdown.selection.SelectionUnit
import com.rork.markdown.selection.scrolledCards
import com.rork.markdown.text.DocumentStyle
import com.rork.markdown.text.FontState
import com.rork.markdown.text.MathFont
import com.rork.markdown.touch.FocusMark
import com.rork.markdown.touch.FocusStep
import com.rork.markdown.touch.FocusTarget
import com.rork.markdown.touch.TouchedLink
import com.rork.markdown.views.CodeViewPlace
import com.rork.markdown.views.DrawnCode
import com.rork.markdown.views.NewCode
import java.lang.ref.Reference
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import java.util.SortedSet

/** How far the layout of a document is, which the core names by its place in this list. */
internal enum class LayoutState {
    /** All of the text is laid out. */
    COMPLETE,

    /** Text with an exact height lacks its lines. */
    LACKS_LINES,

    /** The height of some text is an estimate. */
    ESTIMATED,

    /** The text had no layout yet. */
    MISSING,
}

/**
 * The document of the core, which holds a text and its layout.
 *
 * Every call belongs on the main thread, also while [workers] lay out a part of the text, because
 * no two calls may use the document at the same time. Distances are in pixels, and heights count
 * from the top of the text.
 *
 * @param mathDelimiters The delimiters that the core reads as math.
 * @param beforeLayoutChange Runs before the text gets the heights that the workers found, which move
 *   the text of the reader.
 * @param onLayoutChanged Runs after the workers laid out more of the text.
 * @param onTextRead Runs after the workers read a long text, and tells whether the document starts
 *   over with blocks that take the ids of those that showed until then.
 * @param onFirstTextRead Runs after the core read the text of [start].
 * @param onHighlighted Runs after the highlighter colored all code that waited.
 */
internal class CoreDocument(
    mathDelimiters: Set<MarkdownMathDelimiter>,
    private val beforeLayoutChange: () -> Unit,
    private val onLayoutChanged: () -> Unit,
    private val onTextRead: (startsOver: Boolean) -> Unit,
    private val onFirstTextRead: () -> Unit,
    onHighlighted: () -> Unit,
) : AutoCloseable {
    /** A whole text, and whether nothing follows it. */
    private class FirstText(val text: String, val isFinished: Boolean)

    private val document =
        CoreObject(this, CoreLibrary.documentCreate(mathDelimiters.bits()), ::free)

    /** The calls of the highlighter for the code. */
    val highlighting = CodeHighlighting(this, onLayoutChanged, onHighlighted)

    /** The threads that read and lay out the text, which a test replaces to decide when they run. */
    var workers: LayoutWorkers = SharedLayoutWorkers

    /**
     * The loader that knows the sizes of the images, which a document in a `ViewModel` can outlive.
     *
     * The core calls it while it lays out text. Without it, no size is known.
     */
    private var sizingLoader = WeakReference<MarkdownImageLoader>(null)

    /** The loader that gave the images their sizes, and that may load them, or `null` without one. */
    val imageLoader: MarkdownImageLoader?
        get() = sizingLoader.get()

    /** The renderers that draw some of the code, which a document in a `ViewModel` can outlive too. */
    private var codeBlockRenderers = WeakReference<List<MarkdownCodeBlockRenderer<*>>>(null)

    /** Whether the app draws some of the code. */
    private var hasCodeViews = false

    /** Whether the renderers that need a window have one. */
    private var hasWindow = true

    /** The font state of the layout, which keeps the typefaces that the core asks for by number. */
    private var fonts: FontState? = null

    /** The images that the core sent last. It does not send those of them again that stay. */
    private var sentImages: Map<PlacedImage.Id, MarkdownImage> = emptyMap()

    /** Whether images have boxes and not their alternative texts. */
    private var showsImages = false

    /**
     * The text that the document starts with, until a call needs its blocks.
     *
     * An app can create many documents before it shows the first one. No thread reads their texts
     * until then, and [readLater] keeps the main thread free of it altogether.
     */
    private var firstText: FirstText? = null

    /** The height of the text, with estimates for what is not laid out. */
    val height: Int
        get() = if (firstText != null) 0 else call(CoreLibrary::documentHeight)

    /** How far the layout of the text is. */
    val layoutState: LayoutState
        get() =
            if (firstText != null) LayoutState.MISSING
            else LayoutState.entries[call(CoreLibrary::documentLayoutState)]

    /** A number that changes when the places of the fragments do. */
    val revision: Long
        get() = call(CoreLibrary::documentRevision)

    /**
     * A number that grows when the document gets more text or ends.
     *
     * The first text of a document does not count, and neither does one that starts over.
     */
    val updateCount: Long
        get() = call(CoreLibrary::documentUpdateCount)

    /** Whether the document got its first text and waits for [measure] to lay it out. */
    val needsFirstLayout: Boolean
        get() = call(CoreLibrary::documentNeedsFirstLayout)

    /** Whether nothing closed the document yet. */
    val isOpen: Boolean
        get() = document.isOpen

    /** Throws an [IllegalStateException] when the document is closed. */
    fun requireOpen() {
        document.requireAddress()
    }

    /** Whether the workers read a long text, whose blocks do not show yet. */
    val isReading: Boolean
        get() = call(CoreLibrary::documentIsReading)

    /** Starts with a text, which the core reads once a call needs its blocks. */
    fun start(text: String) {
        if (text.isNotEmpty()) firstText = FirstText(text, isFinished = false)
    }

    private fun readFirstText() {
        val first = firstText ?: return
        firstText = null
        append(first.text)
        if (first.isFinished) finish()
        onFirstTextRead()
    }

    /** Lets the workers read the text of [start], however short it is, and [onTextRead] follows. */
    fun readLater() {
        val first = firstText ?: return
        firstText = null
        val text = first.text.encodeToByteArray()
        call { CoreLibrary.documentReadLater(it, text, first.isFinished) }
        startReading()
    }

    /**
     * Reads more of the text.
     *
     * The workers read a long text that starts here, and [onTextRead] follows.
     *
     * @return The [hiddenStart] after it, which saves a stream another call for each piece.
     */
    fun append(text: String): Int {
        val hiddenStart = call { CoreLibrary.documentAppend(it, text.encodeToByteArray()) }
        startReading()
        prepareMathFont()
        return hiddenStart
    }

    /** Returns the whole text, which is a new copy for each call. */
    fun text(): String {
        val first = firstText?.text?.encodeToByteArray()
        return (first ?: call(CoreLibrary::documentText)).decodeToString()
    }

    /**
     * Shows a whole text in place of the one so far.
     *
     * The blocks keep their layout if the text only grew or only checks tasks. The workers read a
     * long text unless it goes on from an open one, and [onTextRead] follows. Until then, the
     * document shows the blocks that stay, or it has an estimated height.
     *
     * A shorter text can end above a reader who was in the one before. They would then count as
     * below the document, and all that is added in the same frame would push them on. The document
     * therefore forgets their place until the next frame notes it again.
     *
     * @return Whether the document starts over with blocks that take the ids of earlier ones.
     */
    fun setText(text: String): Boolean {
        if (firstText?.isFinished == false) {
            firstText = FirstText(text, isFinished = false)
            return false
        }
        val startsOver = changeText {
            call { CoreLibrary.documentSetText(it, text.encodeToByteArray()) }
        }
        startReading()
        return startsOver
    }

    /**
     * Reads the text of [start] or a long one now in place of the workers, for a view that cannot
     * wait for them.
     */
    fun readNow() {
        if (!isReading) return
        beforeLayoutChange()
        onTextRead(changeText { call(CoreLibrary::documentReadNow) })
    }

    /** Changes the whole text, and returns whether the document starts over as [change] does. */
    private inline fun changeText(change: () -> Boolean): Boolean {
        val earlierHeight = height
        val startsOver = change()
        if (startsOver) highlighting.stop()
        if (readerTop in height until earlierHeight) setVisibleArea(0, 0)
        prepareMathFont()
        return startsOver
    }

    /** Lets the math font open before the first layout with a formula asks for it. */
    private fun prepareMathFont() {
        if (call(CoreLibrary::documentHasFormula)) MathFont.prepare()
    }

    /**
     * Where the text at the end starts that the core hides because it can still become a formula, in
     * UTF-16 code units from the start of the whole text, or -1 when it hides none.
     */
    val hiddenStart: Int
        get() = if (firstText != null) -1 else call(CoreLibrary::documentHiddenStart)

    /** Ends the text. */
    fun finish() {
        val first = firstText ?: return call(CoreLibrary::documentFinish)
        firstText = FirstText(first.text, isFinished = true)
    }

    /** Shows the text that the core hides because it can still become a formula. */
    fun showWaitingText() {
        call(CoreLibrary::documentShowWaitingText)
    }

    /**
     * Takes the sizes of the images from a loader, or shows their alternative texts for `null`.
     *
     * The images keep their layout if the loader equals the one before.
     *
     * @return Whether the text with images needs another layout.
     */
    fun setImageLoader(loader: MarkdownImageLoader?): Boolean {
        val isSame =
            if (loader == null) !showsImages else showsImages && loader == imageLoader
        sizingLoader = WeakReference(loader)
        if (isSame) return false
        showsImages = loader != null
        call { CoreLibrary.documentShowImages(it, showsImages) }
        return true
    }

    /**
     * Shows the code that some renderers draw in their views, as soon as those have a height.
     *
     * The views keep their heights if the renderers equal those from before.
     *
     * @param hasWindow Whether the renderers that need a window have one. The built-in blocks show
     *   their code without it.
     * @return Whether the text needs another layout.
     */
    fun setCodeBlockRenderers(
        renderers: List<MarkdownCodeBlockRenderer<*>>,
        hasWindow: Boolean = true,
    ): Boolean {
        val isSame =
            if (renderers.isEmpty()) !hasCodeViews
            else renderers == codeBlockRenderers.get() && hasWindow == this.hasWindow
        codeBlockRenderers = WeakReference(renderers)
        this.hasWindow = hasWindow
        if (isSame) return false
        hasCodeViews = renderers.isNotEmpty()
        call { CoreLibrary.documentSetCodeViews(it, hasCodeViews) }
        return true
    }

    /** Returns the blocks on the screen that the app draws, from top to bottom. */
    fun codeViewsOnScreen(): List<CodeViewPlace> =
        CodeViewPlace.list(call(CoreLibrary::documentCodeViewsOnScreen))

    /** Returns the blocks in some heights that the app draws, from top to bottom. */
    fun codeViews(top: Int, bottom: Int): List<CodeViewPlace> =
        CodeViewPlace.list(call { CoreLibrary.documentCodeViews(it, top, bottom) })

    /** Returns a block that the app draws, or `null` once it draws the block no longer. */
    fun codeView(block: Long): CodeViewPlace? =
        call { CoreLibrary.documentCodeView(it, block) }.ifNotEmpty {
            CodeViewPlace(ByteBuffer.wrap(it))
        }

    /** Returns the word that names the language of a block, or `null` without one. */
    fun codeLanguage(block: Long): String? =
        call { CoreLibrary.documentCodeLanguage(it, block) }.ifNotEmpty(ByteArray::decodeToString)

    /**
     * Returns the code that a view of a block lacks while the block still arrives, or `null` when the
     * view has all of it.
     *
     * @param isNewView Whether the view has no code yet.
     */
    fun newCode(block: Long, isNewView: Boolean): NewCode? =
        call { CoreLibrary.documentNewCode(it, block, isNewView) }.ifNotEmpty(::NewCode)

    /**
     * Shows the views of some blocks at their heights in pixels, by the ids of the blocks.
     *
     * [takeShift] tells how far the text of the reader moves.
     */
    fun setViewHeights(heights: List<Pair<Long, Int>>) {
        val numbers = heights.flatMap { (block, height) ->
            listOf((block shr Int.SIZE_BITS).toInt(), block.toInt(), height)
        }
        call { CoreLibrary.documentSetViewHeights(it, numbers.toIntArray()) }
    }

    /** Whether a view of the app has no height yet, which [height] then only estimates. */
    val lacksViewHeights: Boolean
        get() = hasCodeViews && call(CoreLibrary::documentLacksViewHeights)

    /**
     * Gives the images with the address of a picture its shape, unless the app knows their size.
     *
     * @param id One of the images that [images] returned last.
     * @param room The largest size that the app loaded the picture for.
     * @return Whether the text with these images needs another layout.
     */
    fun imageLoaded(id: PlacedImage.Id, size: Size, room: Size): Boolean = call { document ->
        CoreLibrary.documentImageLoaded(
            document,
            id.block,
            id.offset,
            size.width,
            size.height,
            room.width,
            room.height,
        )
    }

    /** Shows the alternative texts of the images with an address from the next layout on. */
    fun imageFailed(source: String) {
        call { CoreLibrary.documentImageFailed(it, source.encodeToByteArray()) }
    }

    /** Gives the images that failed their boxes again with the next layout. */
    fun retryImages() {
        call(CoreLibrary::documentRetryImages)
    }

    /** Returns the images with a box in some heights of the latest layout, from top to bottom. */
    fun images(top: Int, bottom: Int): List<PlacedImage> {
        val reader = ImageReader(call { CoreLibrary.documentImages(it, top, bottom) })
        val images = reader.placedImages(sentImages)
        sentImages = images.associate { it.id to it.image }
        return images
    }

    /**
     * Drops the layout for one in another style or at another width, and lets [startJob] lay out all
     * of the text.
     */
    fun prepare(fonts: FontState, style: DocumentStyle, width: Int) {
        callWith(fonts) { document, state ->
            CoreLibrary.documentPrepare(document, state, style.numbers, width)
        }
    }

    /** Lays out all of the text, and returns its height. */
    fun layout(fonts: FontState, style: DocumentStyle, width: Int): Int =
        callWith(fonts) { document, state ->
            CoreLibrary.documentLayout(document, state, style.numbers, width)
        }

    /**
     * Returns the height at a width, and lays out the start of the text if it has no layout yet.
     *
     * A document that a view drew keeps the width that it has until [setWidth].
     *
     * @param nanoseconds The time after which the first layout starts no more text. The height of
     *   what it does not reach is estimated.
     */
    fun measure(fonts: FontState, style: DocumentStyle, width: Int, nanoseconds: Long): Int =
        callWith(fonts) { document, state ->
            CoreLibrary.documentMeasure(document, state, style.numbers, width, nanoseconds)
        }

    /** Calls the core with a font state, in which the document is laid out from then on. */
    private inline fun <T> callWith(fonts: FontState, work: (Long, Long) -> T): T =
        call { document -> fonts.call { work(document, it) } }.also { this.fonts = fonts }

    /** Drops the layout for one at another width, unless the document has that width. */
    fun setWidth(width: Int) {
        call { CoreLibrary.documentSetWidth(it, width) }
    }

    /**
     * Where the reader reads from in the text, in pixels.
     *
     * It moves with the text there, as [takeShift] reports.
     */
    var readerTop = 0
        private set

    /** Whether [setVisibleArea] told what the screen shows, which it does not before a first frame. */
    var hasVisibleArea = false
        private set

    /**
     * Notes what the screen shows, where the workers then start.
     *
     * @param readerTop Where the reader reads from, which is below [top] when a bar covers the text
     *   there. [takeShift] tells how far this text moves.
     */
    fun setVisibleArea(top: Int, height: Int, readerTop: Int = top) {
        call { CoreLibrary.documentSetVisibleArea(it, top, height, readerTop) }
        this.readerTop = readerTop
        hasVisibleArea = height > 0
    }

    /**
     * Lays out the text of the visible area that has only an estimated height.
     *
     * A paragraph that takes too long for a frame waits for the workers, and nothing shows in its
     * place until then.
     *
     * @param nanoseconds The time for the text around the visible area, which only the first call
     *   lays out.
     */
    fun layoutVisible(nanoseconds: Long) {
        call { CoreLibrary.documentLayoutVisible(it, nanoseconds) }
    }

    /** Lays out all of the text in some heights, for a picture that no frame waits for. */
    fun layoutArea(top: Int, bottom: Int) {
        call { CoreLibrary.documentLayoutArea(it, top, bottom) }
    }

    /**
     * Frees the lines of the text, but keeps its height and all places.
     *
     * [layoutVisible] brings back those that the screen shows, and the workers then do the rest. Some
     * long paragraphs and wide tables keep their lines, because a frame has no time for them. So does
     * selected text. A closed document has no lines.
     */
    fun discardLines() {
        checkMainThread()
        if (document.isOpen && firstText == null) call(CoreLibrary::documentDiscardLines)
    }

    /** Returns whether some heights show text that has only an estimated height or no lines. */
    fun needsLayout(top: Int, bottom: Int): Boolean =
        call { CoreLibrary.documentNeedsLayout(it, top, bottom) }

    /** Returns how far the text at [readerTop] moved down since the last call. */
    fun takeShift(): Int = call(CoreLibrary::documentTakeShift).also { readerTop += it }

    /** Returns where the fragments of the latest layout lie that draw something in some heights. */
    fun places(top: Int, bottom: Int): DocumentPlaces =
        DocumentPlaces(call { CoreLibrary.documentPlaces(it, top, bottom) })

    /**
     * Finds what the document gained since the last call with some fades, and returns what fades in
     * now in some heights, or `null` when nothing does. [CoreFades] holds the address of the fades.
     */
    fun fades(fades: Long, heights: Heights, now: Double): FadingParts? =
        call { CoreLibrary.documentFades(it, fades, heights.top, heights.bottom, now) }
            .ifNotEmpty(::FadingParts)

    /**
     * Lets go of the layouts that the document keeps since the first call of [fades], because no view
     * fades in the text any more. A closed document has none.
     */
    fun forgetFades() {
        if (document.isOpen) call(CoreLibrary::documentForgetFades)
    }

    /** Returns what a fragment of the latest layout draws. */
    fun drawing(fragment: DocumentPlaces.Fragment): Drawing {
        val (serial, line) = fragment.id
        val bytes = call { CoreLibrary.documentDrawing(it, serial, line, fragment.top) }
        return Drawing(ByteBuffer.wrap(bytes))
    }

    /**
     * Returns the link at a point of the text, or `null` without one.
     *
     * @param card The card at the point, whose content moved to the left by an offset.
     */
    fun linkAt(x: Float, y: Float, card: DocumentPlaces.Card?, offset: Int): TouchedLink? {
        val (block, formula, part) = card?.id ?: NO_CARD
        val bytes = call {
            CoreLibrary.documentLinkAt(it, x, y, block, formula, part, offset)
        }
        return if (bytes.isEmpty()) null else TouchedLink(bytes)
    }

    /**
     * Returns whether the document still has a link to an address, as its text can change until a
     * finger lifts.
     *
     * The text that the reader sees counts until another thread has read a newer one.
     */
    fun hasLink(destination: String): Boolean = call {
        CoreLibrary.documentHasLink(it, destination.encodeToByteArray())
    }

    /**
     * Returns the offset of the marker of the task whose box a finger at a point means, or `null`
     * without one.
     *
     * @param reach How far the finger can be from the box, as [CoreLibrary.documentTaskAt] reads
     *   it.
     */
    fun taskAt(
        x: Float,
        y: Float,
        reach: FloatArray,
        card: DocumentPlaces.Card?,
        offset: Int,
    ): Int? {
        val (block, formula, part) = card?.id ?: NO_CARD
        val markerStart = call {
            CoreLibrary.documentTaskAt(it, x, y, reach, block, formula, part, offset)
        }
        return markerStart.takeIf { it >= 0 }
    }

    /** Returns the rows above the code in some heights, or `null` when there are none. */
    fun codeRows(top: Int, bottom: Int): CodeRows? =
        call { CoreLibrary.documentCodeRows(it, top, bottom) }.ifNotEmpty(::CodeRows)

    /** Returns the block of code whose button a finger at a point means, or `null` without one. */
    fun codeButtonAt(x: Float, y: Float): CodeRows.Id? =
        call { CoreLibrary.documentCodeButtonAt(it, x, y) }.ifNotEmpty { bytes ->
            val numbers = ByteBuffer.wrap(bytes)
            CodeRows.Id(numbers.getLong(), numbers.getLong())
        }

    /** Returns all code of a block that has arrived, or no text when the block is gone. */
    fun code(id: CodeRows.Id): String =
        call { CoreLibrary.documentCode(it, id.block, id.version) }.decodeToString()

    /** Remembers a task that [taskAt] just found until [releaseTask], or forgets it for `null`. */
    fun pressTask(markerStart: Int?) {
        call { CoreLibrary.documentPressTask(it, markerStart ?: -1) }
    }

    /**
     * Returns the offset of the marker of the pressed task, or `null` when the text changed so that
     * the task can be another one.
     */
    fun releaseTask(): Int? = call(CoreLibrary::documentReleaseTask).takeIf { it >= 0 }

    /**
     * Selects a unit of text at a point, and returns whether there is any.
     *
     * A character selects nothing yet, but [dragSelection] goes on from its place.
     *
     * @param cards The cards that are not at their start, as [scrolledCards] writes them.
     */
    fun select(x: Float, y: Float, unit: SelectionUnit, cards: ByteArray): Boolean =
        call { CoreLibrary.documentSelect(it, x, y, unit.ordinal, cards) }

    /**
     * Moves the end of the selection that the reader holds to a point.
     *
     * It is that of the handle that [grabHandle] took. Without one, the selection grows from what
     * [select] found by the same unit.
     */
    fun dragSelection(x: Float, y: Float, cards: ByteArray) {
        call { CoreLibrary.documentDragSelection(it, x, y, cards) }
    }

    /** Lets the next [dragSelection] move the start or the end of the selection. */
    fun grabHandle(isEnd: Boolean) {
        call { CoreLibrary.documentGrabHandle(it, isEnd) }
    }

    fun clearSelection() {
        call(CoreLibrary::documentClearSelection)
    }

    /** How much of the text is selected, which can end with a change of the text. */
    val selectedPart: SelectedPart
        get() = SelectedPart.entries[call(CoreLibrary::documentSelectedPart)]

    /**
     * Whether a copy of the selection has any text, which one of a thematic break or of empty code
     * does not.
     */
    val hasTextToCopy: Boolean
        get() = call(CoreLibrary::documentHasTextToCopy)

    /** Returns whether [selectedText] has at most [length] characters in plain text. */
    fun copyFits(length: Int): Boolean = call { CoreLibrary.documentCopyFits(it, length) }

    /** Returns what the selection covers in some heights, or `null` without a selection. */
    fun selectionAreas(top: Int, bottom: Int, cards: ByteArray): SelectionAreas? {
        val bytes = call { CoreLibrary.documentSelectionAreas(it, top, bottom, cards) }
        return if (bytes.isEmpty()) null else SelectionAreas(bytes)
    }

    /** Returns the selected text, which is empty as HTML when it has no formatting. */
    fun selectedText(format: CopyFormat): String =
        call { CoreLibrary.documentSelectedText(it, format.ordinal) }.decodeToString()

    /**
     * Follows the text, and returns the number of the stop that has the focus of a screen reader now
     * and what has that of a keyboard.
     *
     * If the text no longer has one of them, the focus goes to the stop in its place, and for a
     * keyboard to the closest one that reacts to a tap. Both stay before the first layout and while
     * the workers read a text that shows nothing until then.
     *
     * @param tasks Whether tasks react to a tap, because the app listens for them.
     * @param images Whether images do.
     */
    fun followStops(
        reader: Int?,
        keyboard: FocusTarget?,
        tasks: Boolean,
        images: Boolean,
    ): Pair<Int?, FocusTarget?> {
        val target = keyboard?.code ?: -1
        val focused = call {
            CoreLibrary.documentFollowStops(it, reader ?: -1, target, tasks, images)
        }
        fun number(bits: Long) = bits.toInt().takeIf { it >= 0 }
        return number(focused shr Int.SIZE_BITS) to number(focused)?.let(::FocusTarget)
    }

    /** Returns the stops of the text as the latest [followStops] found them, or `null` without any. */
    fun stops(): DocumentStops? =
        call(CoreLibrary::documentStops).ifNotEmpty(::DocumentStops)

    /**
     * Returns what takes the focus of a keyboard after a step, or `null` when nothing does.
     *
     * @param focused What has the focus, or `null` without one.
     * @param isComing Whether the page still scrolls to it.
     * @param bottom Where the view ends in the text, below which nothing takes the focus.
     * @param cards The cards that are not at their start, as [scrolledCards] writes them.
     * @param skipped The numbers of the stops whose views of the app take no focus, in order.
     */
    fun nextFocus(
        focused: FocusTarget?,
        isComing: Boolean,
        step: FocusStep,
        bottom: Int,
        tasks: Boolean,
        images: Boolean,
        cards: ByteArray,
        skipped: SortedSet<Int>,
    ): FocusTarget? {
        val (from, number) = (focused?.code ?: -1) to step.ordinal
        val views = skipped.toIntArray()
        val next = call {
            CoreLibrary.documentNextFocus(
                it, from, isComing, number, bottom, tasks, images, cards, views,
            )
        }
        return if (next < 0) null else FocusTarget(next)
    }

    /**
     * Returns what marks the part with the focus of a keyboard, or `null` while its text has no
     * layout.
     */
    fun focusMark(focused: FocusTarget, cards: ByteArray): FocusMark? =
        call { CoreLibrary.documentFocusMark(it, focused.code, cards) }.ifNotEmpty(::FocusMark)

    /**
     * Returns what the stop at an index of the latest [stops] is and says, or `null` past the last
     * one.
     */
    fun stop(index: Int): TextStop? =
        call { CoreLibrary.documentStop(it, index) }.ifNotEmpty(::TextStop)

    /** Returns where a stop lies in the latest layout, or `null` past the last one. */
    fun stopPlace(index: Int): StopPlace? =
        call { CoreLibrary.documentStopPlace(it, index) }.ifNotEmpty(::StopPlace)

    /**
     * Returns the index of the stop under a finger, or of the closest one, or `null` in a text
     * without stops.
     *
     * @param cards The cards that are not at their start, as [scrolledCards] writes them.
     */
    fun stopAt(x: Float, y: Float, cards: ByteArray): Int? =
        call { CoreLibrary.documentStopAt(it, x, y, cards) }.takeIf { it >= 0 }

    /** Returns the text that a copy of a stop takes, as [selectedText] does for the selection. */
    fun copiedStop(index: Int, format: CopyFormat): String =
        call { CoreLibrary.documentCopiedStop(it, index, format.ordinal) }.decodeToString()

    /**
     * Lets the workers lay out the next part of the text, unless they do so already or nothing
     * waits, and calls the highlighter for new code.
     *
     * The next part follows by itself only when [onLayoutChanged] calls this again. The workers
     * hold no strong reference to the document, so the garbage collector can free one that the app
     * lost.
     */
    fun startJob() {
        highlighting.start()
        runJob(call(CoreLibrary::documentTakeJob)) { document, job ->
            document.beforeLayoutChange()
            document.install(job)
            document.onLayoutChanged()
        }
    }

    /** Lets the workers read a long text that just came, if there is one. */
    private fun startReading() {
        runJob(call(CoreLibrary::documentTakeReading)) { document, job ->
            document.beforeLayoutChange()
            val startsOver = document.changeText { document.install(job) }
            document.startReading()
            document.onTextRead(startsOver)
        }
    }

    /** Lets the workers do a job and then runs [followUp], unless the document is closed by then. */
    private fun runJob(address: Long, followUp: (CoreDocument, CoreJob) -> Unit) {
        if (address == 0L) return
        val job = CoreJob(address)
        val document = WeakReference(this)
        val workers = workers
        val loader = imageLoader
        val fonts = fonts
        val work = {
            ImageSizes.use(loader, job::run)
            Reference.reachabilityFence(fonts)
        }
        workers.run(work) {
            try {
                document.get()?.takeIf { it.isOpen }?.let { followUp(it, job) }
            } finally {
                workers.run(job::close)
            }
        }
    }

    private fun install(job: CoreJob): Boolean =
        call { document -> job.use { CoreLibrary.documentInstall(document, it) } }

    /** Colors code with another highlighter from now on, or with none. */
    fun highlightCode(isOn: Boolean) {
        call { CoreLibrary.documentHighlightCode(it, isOn) }
    }

    /** Returns the address of the next call of the highlighter, or `null` when no code needs one. */
    fun takeHighlight(): Long? = call(CoreLibrary::documentTakeHighlight).takeIf { it != 0L }

    /** Gives the code of a call its colors, and returns whether it needs another layout. */
    fun showHighlight(highlight: HighlightCall): Boolean =
        call { document ->
            highlight.withAddress { CoreLibrary.documentShowHighlight(document, it) }
        }

    /** Lets the code of a call have the next one if it needs one. */
    fun endPause(highlight: HighlightCall) {
        call { document -> highlight.withAddress { CoreLibrary.documentEndPause(document, it) } }
    }

    /** Frees the document and stops its job. Closing it again does nothing. */
    override fun close() {
        checkMainThread()
        highlighting.stop()
        firstText = null
        document.close()
        fonts = null
        sentImages = emptyMap()
    }

    private inline fun <T> call(work: (Long) -> T): T {
        checkMainThread()
        readFirstText()
        try {
            val address = document.requireAddress()
            return ImageSizes.use(imageLoader) {
                DrawnCode.use(codeBlockRenderers.get(), hasWindow) { work(address) }
            }
        } finally {
            Reference.reachabilityFence(this)
        }
    }

    private inline fun <T> ByteArray.ifNotEmpty(read: (ByteArray) -> T): T? =
        if (isEmpty()) null else read(this)

    private companion object {
        /** The id that stands for no card. */
        val NO_CARD = DocumentPlaces.Card.Id(block = -1, formula = -1, part = 0)

        fun free(document: Long) {
            CoreLibrary.documentFree(document)
            ImageSizes.forgetAsked()
        }

        /** Returns a number with a bit for each of the delimiters, in the order of the enum. */
        fun Set<MarkdownMathDelimiter>.bits(): Int = sumOf { 1 shl it.ordinal }
    }
}
