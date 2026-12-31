package com.example.markdown.demo

import android.content.Context
import android.graphics.Typeface
import android.widget.TextView
import com.rork.markdown.MarkdownCode
import com.rork.markdown.MarkdownStreamingCodeBlockRenderer

/** Shows the blocks in the language `log` as the output of a program, which grows as it arrives. */
internal object LogRenderer : MarkdownStreamingCodeBlockRenderer<TextView> {
    override fun drawsBlocks(language: String?): Boolean = language == "log"

    override fun onCreateView(context: Context): TextView =
        TextView(context).apply {
            val padding = (16 * resources.displayMetrics.density).toInt()
            setPadding(padding, padding, padding, padding)
            setBackgroundResource(R.drawable.log)
            setTextColor(context.getColor(R.color.log_text))
            textSize = 13f
            typeface = Typeface.MONOSPACE
        }

    override fun onBindView(view: TextView, code: MarkdownCode) {
        view.text = code.text
    }

    override fun onAppendCode(view: TextView, code: String) {
        view.append(code)
    }
}
