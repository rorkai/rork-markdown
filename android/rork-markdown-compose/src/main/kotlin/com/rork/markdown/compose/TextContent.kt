package com.rork.markdown.compose

import androidx.compose.runtime.RememberObserver
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownMathDelimiter

/** The document of a composable that shows a text, which closes once the composition forgets it. */
internal class TextContent(mathDelimiters: Set<MarkdownMathDelimiter>) : RememberObserver {
    val document = MarkdownDocument(mathDelimiters = mathDelimiters)
    private var text = ""

    /** Shows a whole text, and reads only what is new if it goes on from the one before. */
    fun show(text: String, isComplete: Boolean) {
        val opensAgain = document.isFinished && !isComplete
        if (text != this.text || opensAgain) document.text = text
        this.text = text
        if (isComplete) document.finish()
    }

    override fun onRemembered(): Unit = Unit

    override fun onForgotten(): Unit = document.close()

    override fun onAbandoned(): Unit = document.close()
}
