package com.example.markdown.demo

import android.os.Build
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
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownStyle
import com.rork.markdown.compose.Markdown

/** Shows the texts of the demo as the rows of a list in Jetpack Compose. */
class ComposeActivity : ComponentActivity() {
    private val samples: SampleDocuments by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { DocumentList(samples.documents) }
    }
}

/** The documents of the list, which stay while the screen turns. */
internal class SampleDocuments : ViewModel() {
    val documents = Sample.entries.map { MarkdownDocument(it.text).apply { finish() } }

    override fun onCleared() = documents.forEach(MarkdownDocument::close)
}

@Composable
private fun DocumentList(documents: List<MarkdownDocument>) {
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
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        state = state,
        contentPadding = WindowInsets.safeDrawing.asPaddingValues(),
        verticalArrangement = Arrangement.spacedBy(48.dp),
    ) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            item {
                BasicText(
                    text = stringResource(R.string.no_text_yet),
                    modifier = Modifier.padding(horizontal = 16.dp),
                    style = TextStyle(colorResource(R.color.ink)),
                )
            }
        }
        items(documents) { document ->
            Markdown(
                document = document,
                modifier = Modifier.padding(horizontal = 16.dp),
                style = style,
                scrollState = state,
                imageLoader = images,
                onTaskClick = { task ->
                    document.text = task.toggleIn(document.text)
                    document.finish()
                },
                onImageClick = { image ->
                    Toast.makeText(context, image.alternativeText, Toast.LENGTH_SHORT).show()
                },
            )
        }
    }
}
