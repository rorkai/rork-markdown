package com.rork.markdown

import android.annotation.TargetApi
import android.content.Context
import android.content.res.Configuration
import android.graphics.Canvas
import android.os.Build
import android.util.AttributeSet
import android.view.View
import com.rork.markdown.core.checkMainThread
import com.rork.markdown.drawing.DocumentColors
import com.rork.markdown.drawing.DocumentRenderer
import com.rork.markdown.text.DocumentStyle
import com.rork.markdown.text.FontState
import kotlin.math.max

/**
 * A view that shows the Markdown text of a [document].
 *
 * The view fills the width that its parent gives it and is as high as its text. It does not scroll,
 * so an app puts a long text into a scrolling view. It follows the text while pieces arrive.
 *
 * The colors come from the Android theme of the view's context, in which `textColorPrimary` colors
 * the text, `textColorSecondary` quotes and the markers of lists, and `textColorLink` links. The
 * body text has 16 sp and follows the text size and the bold text that the reader chose in the
 * settings.
 *
 * Formulas show their TeX source and images their alternative text so far. TalkBack cannot read the
 * text yet, and a reader can neither select it nor open its links.
 *
 * On Android 10 and 11 the view does not draw its text yet. It takes the room that the text needs
 * and stays empty there. The view draws single glyphs, which Android allows from version 12 on.
 */
public class MarkdownView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0,
    defStyleRes: Int = 0,
) : View(context, attrs, defStyleAttr, defStyleRes) {
    /** The settings of the reader that the style, the fonts and the colors come from. */
    private var settings = Configuration(resources.configuration)
    private var style = DocumentStyle(resources)
    private var renderer: DocumentRenderer? = null

    /**
     * The fonts that the text is laid out in, which the renderer needs to find its glyphs.
     *
     * The view keeps them, because [FontState.shared] forgets them once another view asks for the
     * fonts of other languages.
     */
    private var fonts: FontState? = null

    /** Whether the document is laid out in the fonts and the style of this view. */
    private var hasCurrentLayout = false

    /**
     * The document that the view shows, or `null` for an empty view.
     *
     * A document shows in one view at a time. A view that gets the document of another one takes
     * it over, and the other view becomes empty.
     *
     * @throws IllegalStateException The document that the view gets is closed, or the call runs on
     *   another thread than the main one.
     */
    public var document: MarkdownDocument? = null
        get() {
            checkMainThread()
            return field
        }
        set(value) {
            checkMainThread()
            if (value === field) return
            value?.requireOpen()
            field?.leave(this)
            field = value
            value?.moveTo(this)
            renderer = null
            onTextChanged()
        }

    /** Lays out and draws the view again in the next frame, after the text changed. */
    internal fun onTextChanged() {
        hasCurrentLayout = false
        requestLayout()
        invalidate()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val width =
            if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED) {
                resources.displayMetrics.widthPixels
            } else {
                MeasureSpec.getSize(widthMeasureSpec)
            }
        val height = layoutDocument(width) + paddingTop + paddingBottom
        setMeasuredDimension(
            width,
            resolveSize(max(height, suggestedMinimumHeight), heightMeasureSpec),
        )
    }

    /** Lays out the text again when the parent measured it at another width before. */
    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        layoutDocument(right - left)
    }

    override fun onDraw(canvas: Canvas) {
        val document = document ?: return
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || contentWidth(width) <= 0) return
        if (!hasCurrentLayout) layoutDocument(width)
        val save = canvas.save()
        canvas.translate(paddingLeft.toFloat(), paddingTop.toFloat())
        renderer().draw(document, contentWidth(width), canvas)
        canvas.restoreToCount(save)
    }

    /** Reads the settings again if they changed while the view was in no window. */
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (resources.configuration.diff(settings) != 0) readSettings()
    }

    override fun onConfigurationChanged(newConfig: Configuration?) {
        super.onConfigurationChanged(newConfig)
        readSettings()
    }

    private fun readSettings() {
        if (resources.configuration.locales != settings.locales) fonts = null
        settings = Configuration(resources.configuration)
        style = DocumentStyle(resources)
        renderer = null
        onTextChanged()
    }

    /** Returns the height of the text in pixels at a width of the view, without the padding. */
    private fun layoutDocument(viewWidth: Int): Int {
        val document = document ?: return 0
        val width = contentWidth(viewWidth)
        if (width <= 0) return 0
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) renderer?.onLayoutChanged()
        return document.layout(fonts(), style, width).also { hasCurrentLayout = true }
    }

    @TargetApi(Build.VERSION_CODES.S)
    private fun renderer(): DocumentRenderer =
        renderer ?: DocumentRenderer(fonts(), DocumentColors(context)).also { renderer = it }

    private fun contentWidth(viewWidth: Int): Int = viewWidth - paddingLeft - paddingRight

    private fun fonts(): FontState =
        fonts ?: FontState.shared(settings.locales).also { fonts = it }
}
