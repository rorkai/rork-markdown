package com.rork.markdown.drawing

import android.content.Context
import android.graphics.Color
import android.os.Build
import android.os.ParcelFileDescriptor
import android.view.ContextThemeWrapper
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownStyle
import com.rork.markdown.MarkdownView
import com.rork.markdown.TestScreen
import com.rork.markdown.brightView
import com.rork.markdown.onMainThread
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

/** How a document follows the contrast that the reader asks for. */
internal class ContrastTest {
    private val context: Context = InstrumentationRegistry.getInstrumentation().context

    /** The guidelines for web content ask for 3 to 1 between the lines of a control and what is around. */
    @Test
    fun linesStandOutAtTheHighestContrast() {
        val themes =
            listOf(android.R.style.Theme_Material_Light, android.R.style.Theme_Material)
        for (theme in themes) {
            val themed = ContextThemeWrapper(context, theme)
            val background = themed.themeColor(android.R.attr.colorBackground)
            val (usual, highest) = listOf(0f, 1f).map {
                DocumentColors(themed, MarkdownStyle.DEFAULT, contrast = it)
            }
            for (line in LINES) {
                val before = contrast(usual[line.ordinal], background)
                assertTrue(contrast(highest[line.ordinal], background) >= 3, "$line in $theme")
                assertTrue(before < 3, "$line in $theme")
            }
            val text = highest[ColorRole.TEXT.ordinal]
            assertEquals(text, highest[ColorRole.CODE_HEADER.ordinal])
        }
    }

    @Test
    fun theColorsOfTheAppStay() {
        val style = MarkdownStyle {
            quote.borderColor = Color.CYAN
            codeBlock.borderColor = Color.CYAN
            table.borderColor = Color.CYAN
            thematicBreak.color = Color.CYAN
        }
        val colors = DocumentColors(context, style, contrast = 1f)
        for (line in LINES) assertEquals(Color.CYAN, colors[line.ordinal], "$line")
    }

    @Test
    fun aViewInAWindowFollowsTheSetting() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.document = MarkdownDocument("> Quote\n\n---")
        }
        TestScreen(view).use { screen ->
            val before = screen.pictureOf(screen.scrollView)
            val setting = shell("settings get secure contrast_level").trim()
            try {
                val level = if (setting == "1.0") "0.0" else "1.0"
                shell("settings put secure contrast_level $level")
                var frames = 0
                while (before.sameAs(screen.pictureOf(screen.scrollView))) {
                    assertTrue(frames++ < 200, "The view never changes.")
                }
            } finally {
                val end = "secure contrast_level"
                shell(if (setting == "null") "settings delete $end" else "settings put $end $setting")
            }
        }
    }

    private fun shell(command: String): String {
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        val output = ParcelFileDescriptor.AutoCloseInputStream(automation.executeShellCommand(command))
        return output.use { it.readBytes() }.decodeToString()
    }

    /** Returns how much a color on a background differs from it, from 1 to 21. */
    private fun contrast(color: Int, background: Int): Double {
        val alpha = Color.alpha(color) / 255f
        fun part(of: (Int) -> Int) = (of(color) * alpha + of(background) * (1 - alpha)) / 255f
        val shown = Color.valueOf(part(Color::red), part(Color::green), part(Color::blue))
        val lights = listOf(shown.luminance(), Color.luminance(background)).sorted()
        return (lights[1] + 0.05) / (lights[0] + 0.05)
    }

    private companion object {
        val LINES =
            listOf(
                ColorRole.CODE_BORDER,
                ColorRole.CODE_HEADER_BORDER,
                ColorRole.TABLE_BORDER,
                ColorRole.QUOTE_RULE,
                ColorRole.RULE,
            )
    }
}
