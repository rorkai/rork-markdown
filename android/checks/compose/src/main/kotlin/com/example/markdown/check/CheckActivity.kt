package com.example.markdown.check

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.compose.Markdown

/** Shows a text that gets one more piece in each frame, in the composable of the library. */
class CheckActivity : ComponentActivity() {
    private val document = MarkdownDocument()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            val state = rememberScrollState()
            Column(Modifier.verticalScroll(state)) {
                Markdown(document, scrollState = state)
            }
            LaunchedEffect(document) {
                for (piece in TEXT.chunked(8)) {
                    withFrameNanos { document.append(piece) }
                }
                document.finish()
            }
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        document.close()
    }

    private companion object {
        const val TEXT = "# Prices\n\nThe total is \$t = p \\cdot n\$.\n\n- [x] Add the parts\n"
    }
}
