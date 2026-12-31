package com.example.markdown.demo

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.rork.markdown.MarkdownCode

/** Shows the bars that a block of code describes, and a button for those after the first ones. */
@Composable
internal fun ChartCard(code: MarkdownCode, isOpen: Boolean, onOpen: () -> Unit) {
    val bars = remember(code) { readBars(code.text) }
    val shown = if (isOpen) bars else bars.take(FIRST_BARS)
    val longest = bars.maxOfOrNull(ChartBar::value) ?: return
    val direction = if (code.isRightToLeft) LayoutDirection.Rtl else LayoutDirection.Ltr
    CompositionLocalProvider(LocalLayoutDirection provides direction) {
        Column(
            Modifier
                .fillMaxWidth()
                .background(colorResource(R.color.soft), RoundedCornerShape(12.dp))
                .padding(16.dp),
            Arrangement.spacedBy(10.dp),
        ) {
            val accent = colorResource(R.color.accent)
            for (bar in shown) {
                Column {
                    BasicText(bar.toString(), style = textStyle())
                    val size = Modifier.fillMaxWidth(bar.value / longest).height(10.dp)
                    Box(size.background(accent, RoundedCornerShape(5.dp)))
                }
            }
            val rest = bars.size - shown.size
            if (rest > 0) {
                val button = Modifier.clip(RoundedCornerShape(8.dp)).clickable(onClick = onOpen)
                BasicText(
                    pluralStringResource(R.plurals.more_bars, rest, rest),
                    button.padding(horizontal = 12.dp, vertical = 8.dp),
                    textStyle().copy(accent, fontWeight = FontWeight.Bold),
                )
            }
        }
    }
}

/** Shows the output of a program. */
@Composable
internal fun LogCard(code: MarkdownCode) {
    val style =
        TextStyle(colorResource(R.color.log_text), 13.sp, fontFamily = FontFamily.Monospace)
    val card =
        Modifier.fillMaxWidth().background(colorResource(R.color.log), RoundedCornerShape(12.dp))
    BasicText(code.text, card.padding(16.dp), style)
}

@Composable
private fun textStyle(): TextStyle = TextStyle(colorResource(R.color.ink), 14.sp)
