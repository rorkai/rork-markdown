package com.rork.markdown.compose

import androidx.compose.runtime.RememberObserver
import com.rork.markdown.MarkdownDocument

/** The document of a composable that shows a text, which closes once the composition forgets it. */
internal class TextContent : RememberObserver {
    val document = MarkdownDocument()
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
