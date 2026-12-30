package com.example.markdown.demo

import android.app.Activity
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import com.rork.markdown.MarkdownContentTransition
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownStyle
import com.rork.markdown.MarkdownView

/**
 * Shows a Markdown text in a scrolling view, whole or as it arrives in pieces.
 *
 * A tap on the box of a task checks it, also while the text arrives.
 *
 * The extra `sample` of the intent names the text that shows first, such as `ARABIC`. With the extra
 * `style` as `true`, the text has the style of the app from the start.
 */
class DemoActivity : Activity() {
    private lateinit var view: MarkdownView
    private lateinit var document: MarkdownDocument
    private var sample = Sample.ENGLISH
    private var isStyled = false

    /** The part of the sample that has not arrived yet. */
    private var rest = ""

    private val addPiece =
        object : Runnable {
            override fun run() {
                document.append(rest.take(PIECE_LENGTH))
                rest = rest.drop(PIECE_LENGTH)
                if (rest.isEmpty()) document.finish() else view.postDelayed(this, PIECE_INTERVAL)
            }
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val margin = (16 * resources.displayMetrics.density).toInt()
        view = MarkdownView(this)
        view.setPadding(margin, margin, margin, margin)
        view.imageLoader = DemoImages(resources)
        view.codeHighlighter = DemoHighlighter(this)
        view.contentTransition = MarkdownContentTransition.FADE_IN
        view.setOnTaskClickListener { _, task ->
            document.text = task.toggleIn(document.text)
            if (rest.isEmpty()) document.finish()
        }
        view.setOnImageClickListener { _, image ->
            Toast.makeText(this, image.alternativeText, Toast.LENGTH_SHORT).show()
        }
        val content = LinearLayout(this)
        content.orientation = LinearLayout.VERTICAL
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            val notice = TextView(this)
            notice.setText(R.string.no_text_yet)
            notice.setPadding(margin, margin, margin, 0)
            content.addView(notice)
        }
        content.addView(view, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        val scrollView = ScrollView(this)
        scrollView.addView(content)
        val screen = LinearLayout(this)
        screen.orientation = LinearLayout.VERTICAL
        screen.fitsSystemWindows = true
        screen.addView(HorizontalScrollView(this).apply { addView(buttons()) })
        screen.addView(scrollView, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
        setContentView(screen)

        val kept = lastNonConfigurationInstance as? KeptText
        if (kept == null) {
            val sample = Sample.entries.find { it.name == intent.getStringExtra("sample") }
            show(sample ?: Sample.ENGLISH)
            isStyled = intent.getBooleanExtra("style", false)
        } else {
            document = kept.document
            sample = kept.sample
            rest = kept.rest
            isStyled = kept.isStyled
            view.document = document
            if (rest.isNotEmpty()) view.post(addPiece)
        }
        showStyle()
    }

    override fun onRetainNonConfigurationInstance(): Any =
        KeptText(document, sample, rest, isStyled)

    override fun onDestroy() {
        view.removeCallbacks(addPiece)
        super.onDestroy()
    }

    private fun buttons(): LinearLayout {
        val row = LinearLayout(this)
        val actions =
            listOf(
                R.string.english to { show(Sample.ENGLISH) },
                R.string.arabic to { show(Sample.ARABIC) },
                R.string.images to { show(Sample.IMAGES) },
                R.string.stream to { stream(sample) },
                R.string.style to {
                    isStyled = !isStyled
                    showStyle()
                },
                R.string.compose to { showList(isFromEnd = false) },
                R.string.compose_from_end to { showList(isFromEnd = true) },
            )
        for ((title, action) in actions) {
            val button = Button(this)
            button.setText(title)
            button.setOnClickListener { action() }
            button.minWidth = 0
            button.minimumWidth = 0
            row.addView(button)
        }
        return row
    }

    private fun show(sample: Sample) {
        view.removeCallbacks(addPiece)
        this.sample = sample
        rest = ""
        document = MarkdownDocument(sample.text)
        document.finish()
        view.document = document
    }

    private fun showList(isFromEnd: Boolean) {
        startActivity(Intent(this, ComposeActivity::class.java).putExtra("fromEnd", isFromEnd))
    }

    private fun showStyle() {
        view.style = if (isStyled) magazineStyle(this) else MarkdownStyle.DEFAULT
    }

    private fun stream(sample: Sample) {
        view.removeCallbacks(addPiece)
        rest = sample.text
        document = MarkdownDocument()
        view.document = document
        view.post(addPiece)
    }

    /** What the next activity takes over while the screen turns. */
    private class KeptText(
        val document: MarkdownDocument,
        val sample: Sample,
        val rest: String,
        val isStyled: Boolean,
    )
}
