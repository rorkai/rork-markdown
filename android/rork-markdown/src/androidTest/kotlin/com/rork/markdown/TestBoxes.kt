package com.rork.markdown

import android.content.Context
import android.graphics.Color
import android.view.View

/** Shows every block of code as a black box. */
internal object TestBoxes : MarkdownCodeBlockRenderer<View> {
    const val HEIGHT = 100

    override fun onCreateView(context: Context): View = View(context)

    override fun onBindView(view: View, code: MarkdownCode) {
        view.minimumHeight = HEIGHT
        view.setBackgroundColor(Color.BLACK)
    }
}
