package com.rork.markdown.drawing

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.os.Build
import android.os.ParcelFileDescriptor
import android.view.ContextThemeWrapper
import android.view.View
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownStyle
import com.rork.markdown.MarkdownView
import com.rork.markdown.TestScreen
import com.rork.markdown.brightView
import com.rork.markdown.colors
import com.rork.markdown.onMainThread
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlin.test.fail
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
                val before = contrast(usual[line], background)
                assertTrue(contrast(highest[line], background) >= 3, "$line in $theme")
                assertTrue(before < 3, "$line in $theme")
            }
            val text = highest[ColorRole.TEXT]
            assertEquals(text, highest[ColorRole.CODE_HEADER])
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
        for (line in LINES) assertEquals(Color.CYAN, colors[line], "$line")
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
            val before = screen.pictureOf(view)
            val level = if (setting("contrast_level") == "1.0") "0.0" else "1.0"
            withSetting("contrast_level", level) { screen.awaitChange(view, before) }
        }
    }

    /**
     * Both lines lie on gray, where a black box and a white one show.
     *
     * The rest of the difference is the height of the boxes and the shape of their corners.
     */
    @Test
    fun outlinedTextLooksAsInATextView() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.BAKLAVA)
        withSetting(OUTLINES, "0") {
            for (color in TEXT_COLORS) compareWithTextView(color)
        }
    }

    private fun compareWithTextView(color: Int) {
        lateinit var view: MarkdownView
        lateinit var system: TextView
        onMainThread {
            view = brightView()
            view.style = MarkdownStyle { text.color = color }
            view.document = MarkdownDocument("Outlined text")
            system = TextView(view.context)
            system.text = "Outlined text"
            system.setTextColor(color)
            system.textSize = 16f
            for (line in listOf(view, system)) line.setBackgroundColor(Color.GRAY)
        }
        TestScreen(view, system).use { screen ->
            val usual = screen.pictureOf(view)
            val systemUsual = screen.pictureOf(system)
            val down = (0..usual.height - systemUsual.height).minBy {
                usual.difference(systemUsual, it)
            }
            lateinit var outlined: Bitmap
            withSetting(OUTLINES, "1") {
                outlined = screen.awaitChange(view, usual)
                val expected = screen.awaitChange(system, systemUsual)
                val rest = outlined.difference(expected, down)
                val whole = usual.difference(expected, down)
                val name = Integer.toHexString(color)
                assertTrue(rest < whole / 3, "$rest of $whole is left for $name.")
            }
            assertTrue(screen.awaitChange(view, outlined).sameAs(usual), "The outlines stay.")
        }
    }

    @Test
    fun aSelectionLiesOverOutlinedText() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.BAKLAVA)
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.document = MarkdownDocument("Outlined text")
            view.setBackgroundColor(Color.GRAY)
        }
        withSetting(OUTLINES, "0") {
            TestScreen(view).use { screen ->
                val usual = screen.pictureOf(view)
                withSetting(OUTLINES, "1") {
                    screen.awaitChange(view, usual)
                    screen.frame { view.textSelection.selectAll() }
                    val colors = screen.pictureOf(view).colors()
                    assertTrue(Color.YELLOW in colors, "The highlight is not yellow.")
                    assertTrue(Color.BLACK in colors, "The highlight hides the text.")
                }
            }
        }
    }

    /**
     * Returns a picture of a view once it differs from the one before.
     *
     * A window drops all that it drew when a setting changes, and has no picture for a moment.
     */
    private fun TestScreen<*>.awaitChange(view: View, before: Bitmap): Bitmap {
        repeat(200) {
            val picture = runCatching { pictureOf(view) }.getOrNull()
            if (picture?.sameAs(before) == false) return picture
        }
        fail("The view never changes.")
    }

    /**
     * Returns how much a lower picture of one line differs from a part of this one, from 0 to 1 for
     * black and white.
     *
     * @param down The top of that part.
     */
    private fun Bitmap.difference(other: Bitmap, down: Int): Double {
        var sum = 0L
        for (y in 0 until other.height) {
            for (x in 0 until width) {
                val (one, two) = getPixel(x, down + y) to other.getPixel(x, y)
                for (part in listOf(Color::red, Color::green, Color::blue)) {
                    sum += abs(part(one) - part(two))
                }
            }
        }
        return sum / (3.0 * 255 * width * other.height)
    }

    /** Runs a test with another value of a setting of Android, which gets its own one back. */
    private fun withSetting(name: String, value: String, test: () -> Unit) {
        val earlier = setting(name)
        shell("settings put secure $name $value")
        try {
            test()
        } finally {
            val isSet = earlier != "null"
            shell(if (isSet) "settings put secure $name $earlier" else "settings delete secure $name")
        }
    }

    private fun setting(name: String): String = shell("settings get secure $name").trim()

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
        /** The name that every version of Android has for the setting that outlines text. */
        const val OUTLINES = "high_text_contrast_enabled"

        /** Dark and light grays and colors, some of them close to the middle. */
        val TEXT_COLORS =
            listOf(0x444444, 0x777777, 0xFFFFFF, 0x0B57D0, 0xA8C7FA, 0xFF0000).map { it or Color.BLACK }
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
