package com.example.markdown.check

import android.app.Activity
import android.os.Bundle
import android.widget.ScrollView
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownView

/** Shows a text that gets one more piece in each frame, in the view of the library. */
class CheckActivity : Activity() {
    private val document = MarkdownDocument()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val markdownView = MarkdownView(this)
        markdownView.document = document
        setContentView(ScrollView(this).apply { addView(markdownView) })
        val pieces = TEXT.chunked(8).iterator()
        val append =
            object : Runnable {
                override fun run() {
                    if (isDestroyed) return
                    if (pieces.hasNext()) {
                        document.append(pieces.next())
                        markdownView.postOnAnimation(this)
                    } else {
                        document.finish()
                    }
                }
            }
        markdownView.postOnAnimation(append)
    }

    override fun onDestroy() {
        document.close()
        super.onDestroy()
    }

    private companion object {
        const val TEXT = "# Prices\n\nThe total is \$t = p \\cdot n\$.\n\n- [x] Add the parts\n"
    }
}
