package com.example.markdown.demo

import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import com.rork.markdown.MarkdownCode
import com.rork.markdown.MarkdownContentTransition
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownStyle
import com.rork.markdown.compose.Markdown
import com.rork.markdown.compose.composableCodeBlock
import kotlinx.coroutines.delay

/**
 * Shows the texts of the demo as the rows of a list in Jetpack Compose.
 *
 * With the extra `fromEnd` as `true`, the list starts at its end, where one more text arrives in
 * pieces. A reader who stays there follows it, and one who scrolls up keeps their line.
 */
class ComposeActivity : ComponentActivity() {
    private val samples: SampleDocuments by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val isFromEnd = intent.getBooleanExtra("fromEnd", false)
        setContent {
            if (isFromEnd) {
                LaunchedEffect(samples) { samples.addPieces() }
                DocumentList(samples, samples.documents + samples.arriving, isFromEnd = true)
            } else {
                DocumentList(samples, samples.documents, isFromEnd = false)
            }
        }
    }
}

/** The documents of the list, which stay while the screen turns. */
internal class SampleDocuments : ViewModel() {
    val documents = Sample.entries.map { MarkdownDocument(it.text).apply { finish() } }

    /** The text that arrives in pieces at the end of a list that starts there. */
    val arriving = MarkdownDocument()

    /** The long charts that the reader opened, which stay open when they come back to the screen. */
    val openedCharts = mutableStateListOf<Pair<MarkdownDocument, MarkdownCode>>()

    /** The part of that text that has not arrived yet. */
    private var rest = Sample.CHARTS.text

    /** Adds piece after piece, and goes on where it stopped when another activity calls it. */
    suspend fun addPieces() {
        while (rest.isNotEmpty()) {
            arriving.append(rest.take(PIECE_LENGTH))
            rest = rest.drop(PIECE_LENGTH)
            delay(PIECE_INTERVAL)
        }
        arriving.finish()
    }

    override fun onCleared() = (documents + arriving).forEach(MarkdownDocument::close)
}

@Composable
private fun DocumentList(
    samples: SampleDocuments,
    documents: List<MarkdownDocument>,
    isFromEnd: Boolean,
) {
    val context = LocalContext.current
    val textColor = colorResource(R.color.ink).toArgb()
    val linkColor = colorResource(R.color.accent).toArgb()
    val style = remember(textColor, linkColor) {
        MarkdownStyle {
            text.color = textColor
            link.color = linkColor
        }
    }
    val images = remember(context) { DemoImages(context.resources) }
    val state = rememberLazyListState()
    val opened = samples.openedCharts
    val logs = composableCodeBlock("log", isStreaming = true) { code -> LogCard(code) }
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        state = state,
        contentPadding = WindowInsets.safeDrawing.asPaddingValues(),
        reverseLayout = isFromEnd,
        verticalArrangement = Arrangement.spacedBy(48.dp),
    ) {
        items(if (isFromEnd) documents.asReversed() else documents) { document ->
            val charts = composableCodeBlock("chart") { code ->
                val chart = document to code
                ChartCard(code, isOpen = chart in opened) { opened += chart }
            }
            Markdown(
                document = document,
                modifier = Modifier.padding(horizontal = 16.dp),
                style = style,
                scrollState = state,
                imageLoader = images,
                codeBlockRenderers = listOf(charts, logs),
                contentTransition = MarkdownContentTransition.FADE_IN,
                onTaskClick = { task ->
                    val isFinished = document.isFinished
                    document.text = task.toggleIn(document.text)
                    if (isFinished) document.finish()
                },
                onImageClick = { image ->
                    Toast.makeText(context, image.alternativeText, Toast.LENGTH_SHORT).show()
                },
            )
        }
    }
}
