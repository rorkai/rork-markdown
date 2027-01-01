package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.graphics.fonts.FontFamily
import android.os.Build
import android.os.LocaleList
import android.util.TypedValue
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.core.CoreLibrary
import com.rork.markdown.text.AppTypefaces
import com.rork.markdown.text.DocumentStyle
import com.rork.markdown.text.Face
import com.rork.markdown.text.FontState
import com.rork.markdown.text.SharedFonts
import com.rork.markdown.text.Typefaces
import java.io.File
import java.lang.ref.WeakReference
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertSame
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

internal class MarkdownStyleTest {
    private val resources = InstrumentationRegistry.getInstrumentation().targetContext.resources

    /** A property that an app can set, with the name of its part. */
    private class Property(val name: String, val type: Class<*>) {
        fun set(builder: MarkdownStyle.Builder, value: Any) {
            val (part, property) = name.split('.')
            val owner = partsOf(builder).getValue(part)
            owner.javaClass.getMethod("set$property", type).invoke(owner, value)
        }
    }

    /**
     * Finds a property that nothing reads, and a color that a part does not get.
     *
     * Headings and formulas have a border before, because its color and its corners show only then.
     */
    @Test
    fun everyPropertyChangesWhatTheViewShows() = onMainThread {
        val view = brightView()
        view.document = MarkdownDocument(EVERYTHING).apply { finish() }
        val boxes = MarkdownStyle.Builder()
        for (level in 1..6) boxes.heading(level).borderWidth = 2f
        boxes.mathBlock.borderWidth = 2f
        view.style = boxes.build()
        val before = view.layoutAt().picture()
        for (property in properties()) {
            val value: Any =
                when {
                    property.type == java.lang.Float::class.java -> 31f
                    property.type == java.lang.Boolean::class.java -> false
                    property.type == Typeface::class.java -> Typeface.SERIF
                    property.type == Set::class.java -> setOf(MarkdownSide.TOP)
                    property.name.endsWith("eight") -> 900
                    else -> Color.MAGENTA
                }
            val look = MarkdownStyle.Builder(boxes.build())
            property.set(look, value)
            view.style = look.build()
            val picture = view.layoutAt().picture()
            assertFalse(picture.sameAs(before), property.name)
            assertEquals(value == Color.MAGENTA, Color.MAGENTA in picture.colors(), property.name)
        }
    }

    /**
     * The documentation of the style names all of these values.
     *
     * A value of an app also has to grow with the text of the reader as the one that it replaces.
     */
    @Test
    fun aStyleWithTheValuesOfNoStyleLooksTheSame() = onMainThread {
        for (scale in listOf(1f, 2f)) {
            val view = viewAt(scale)
            val before = view.layoutAt().picture()
            view.style = MarkdownStyle {
                for ((name, value) in DEFAULTS) Property(name, value.javaClass).set(this, value)
            }
            assertTrue(view.layoutAt().picture().sameAs(before), "Font scale $scale")
        }
    }

    @Test
    fun aTextSizeOfTheAppIsThatOfATextView() = onMainThread {
        for (scale in listOf(0.85f, 1f, 1.5f, 2f)) {
            val view = viewAt(scale)
            for (size in listOf(10f, 17f, 40f)) {
                val label = TextView(view.context)
                label.setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
                val style = MarkdownStyle { text.size = size }
                val sizes = DocumentStyle(view.resources, style, isRightToLeft = false)
                assertEquals(label.textSize, sizes.numbers[1], "$size sp at $scale")
            }
        }
    }

    @Test
    fun allButCodeTakesTheTypefaceOfTheText() = onMainThread {
        val pictures =
            listOf<MarkdownStyle.Builder.() -> Unit>(
                { text.typeface = AppTypefaces.family },
                {
                    val texts = listOf(text, quote, table) + (1..6).map(::heading)
                    for (part in texts) part.typeface = AppTypefaces.family
                    table.headerTypeface = AppTypefaces.family
                },
                {
                    text.typeface = AppTypefaces.family
                    codeBlock.typeface = Typeface.MONOSPACE
                    codeSpan.typeface = Typeface.MONOSPACE
                },
                {
                    text.typeface = AppTypefaces.family
                    codeBlock.typeface = AppTypefaces.family
                },
            ).map { build ->
                val view = viewAt(fontScale = 1f)
                view.style = MarkdownStyle(build)
                view.layoutAt().picture()
            }
        assertEquals(listOf(true, true, false), pictures.drop(1).map(pictures[0]::sameAs))
    }

    /** Android 10 and 11 do not tell the font of a typeface, so the core never tries to read it. */
    @Test
    fun theFontOfTheSystemStandsInForOneThatTheCoreCannotRead() = onMainThread {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val view = viewAt(fontScale = 1f)
        val before = view.layoutAt().picture()
        view.style = MarkdownStyle { text.typeface = AppTypefaces.unreadable }
        assertTrue(view.layoutAt().picture().sameAs(before))
        val face = Face("unreadable", AppTypefaces.unreadable, 400, isItalic = false)
        assertNull(face.pick(LocaleList.forLanguageTags("en"), "a").file)
    }

    /** The files of a family can take megabytes. */
    @Test
    fun theFontsOfTheAppGoWithTheLastTextInThem() {
        val file = AppTypefaces.copyOf("NotoSerif-Regular.ttf")
        fun isInMemory() = File("/proc/self/maps").readText().contains(file.canonicalPath)
        onMainThread {
            val family = FontFamily.Builder(Font.Builder(file).build()).build()
            val view = viewAt(fontScale = 1f)
            view.style = MarkdownStyle { text.typeface = MarkdownStyle.createTypeface(family) }
            view.document = MarkdownDocument("A **bold** *and* `other` text")
            view.layoutAt().picture()
            assertTrue(isInMemory())
        }
        assertTrue(leavesTheMemory(::isInMemory))
    }

    /** To read the fonts again takes most of a frame. */
    @Test
    fun theFontsOfTheAppStayWithTheStyle() {
        val style = stylesWithAFontOfTheApp().first()
        onMainThread {
            val view = viewAt(fontScale = 1f)
            view.style = style
            view.layoutAt()
        }
        repeat(5) { collectGarbage() }
        val languages = resources.configuration.locales
        assertTrue(fontsOf(style, languages).call(CoreLibrary::fontStateFontCount) > 0)
    }

    /** An app has a style that it does not show right now, such as one for the dark theme. */
    @Test
    fun otherLanguagesReplaceTheFontsOfEveryStyleWithATypeface() {
        val (light, dark) = stylesWithAFontOfTheApp()
        val earlier = passingFontsOf(dark, LocaleList.forLanguageTags("en"))
        val fonts = fontsOf(light, LocaleList.forLanguageTags("ja"))
        assertTrue(leavesTheMemory { earlier.get() != null })
        assertSame(fonts, fontsOf(dark, LocaleList.forLanguageTags("ja")))
    }

    /** Returns two styles with the same typeface, which no other test has. */
    private fun stylesWithAFontOfTheApp(): List<MarkdownStyle> {
        val typeface = AppTypefaces.all.first { (name) -> name == "created" }.second
        return listOf(Color.BLACK, Color.WHITE).map {
            MarkdownStyle {
                text.typeface = typeface
                text.color = it
            }
        }
    }

    private fun fontsOf(style: MarkdownStyle, languages: LocaleList): FontState =
        DocumentStyle(resources, style, isRightToLeft = false).fonts.state(languages)

    /**
     * Returns the fonts of a style without keeping them.
     *
     * A debug build keeps what a function read until the function returns, so this is one of its own.
     */
    private fun passingFontsOf(style: MarkdownStyle, languages: LocaleList) =
        WeakReference(fontsOf(style, languages))

    /** Returns whether something is gone after the garbage collector ran often enough. */
    private fun leavesTheMemory(isInMemory: () -> Boolean): Boolean {
        repeat(100) {
            if (!isInMemory()) return true
            collectGarbage()
        }
        return !isInMemory()
    }

    /** Frees what nothing keeps, also in the core, which waits for the next object. */
    private fun collectGarbage() {
        Runtime.getRuntime().gc()
        Runtime.getRuntime().runFinalization()
        onMainThread { viewAt(fontScale = 1f).layoutAt() }
        drawOtherText()
    }

    /** Draws so much text that Android drops the fonts from its caches that it used before. */
    private fun drawOtherText() {
        val paint = Paint()
        repeat(6_000) { paint.measureText("word$it") }
        val canvas = Canvas(Bitmap.createBitmap(400, 100, Bitmap.Config.ARGB_8888))
        repeat(3_000) {
            paint.textSize = 10f + it / 10f
            canvas.drawText("a", 0f, 50f, paint)
        }
    }

    @Test
    fun aBorderWithoutAWidthDoesNotShow() = onMainThread {
        val view = viewAt(fontScale = 1f)
        for (width in listOf(1f, 0f)) {
            view.style = MarkdownStyle {
                codeBlock.borderWidth = width
                codeBlock.borderColor = Color.MAGENTA
                quote.borderWidth = width
                quote.borderColor = Color.YELLOW
                table.borderWidth = width
                table.borderColor = Color.CYAN
            }
            val shown = view.layoutAt().picture().colors()
            for (color in listOf(Color.MAGENTA, Color.YELLOW, Color.CYAN)) {
                assertEquals(width > 0, color in shown, "$color")
            }
        }
    }

    /**
     * Every number takes part, because one can be fine alone and too much for another one. A style
     * turns all numbers that make no sense into one of these.
     */
    @Test
    fun noNumberEndsTheApp() {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.document = MarkdownDocument(EVERYTHING).apply { finish() }
        }
        val numbers = properties().filter { it.type == java.lang.Float::class.java }
        val odd = listOf(0f, Float.MIN_VALUE, Float.POSITIVE_INFINITY)
        val all = odd.map { number -> MarkdownStyle { for (one in numbers) one.set(this, number) } }
        val almostAll =
            all.flatMap { style ->
                numbers.map { MarkdownStyle.Builder(style).apply { it.set(this, 20f) }.build() }
            }
        val alone = odd.flatMap { number -> numbers.map { MarkdownStyle { it.set(this, number) } } }
        TestScreen(view).use { screen ->
            for (style in all) screen.frame { view.style = style }
        }
        onMainThread {
            for (style in all + almostAll + alone) {
                view.style = style
                view.layoutAt().draw(Canvas(Bitmap.createBitmap(9, 9, Bitmap.Config.ARGB_8888)))
            }
        }
    }

    /** An app can change the size in every frame, and the core has room for 65,536 fonts. */
    @Test
    fun manySizesDoNotFillTheCore() = onMainThread {
        val view = viewAt(fontScale = 1f)
        view.layoutAt()
        val earlier = SharedFonts.of(emptySet()).state(view.resources.configuration.locales)
        var size = 100f
        while (!earlier.isFull) earlier.addFont(Typefaces.SANS_SERIF, 400, false, size++)
        val fontCount = earlier.call(CoreLibrary::fontStateFontCount)
        view.style = MarkdownStyle { text.size = 31f }
        val picture = view.layoutAt().picture()
        assertEquals(fontCount, earlier.call(CoreLibrary::fontStateFontCount))
        val other = viewAt(fontScale = 1f)
        other.style = view.style
        assertTrue(picture.sameAs(other.layoutAt().picture()))
    }

    @Test
    fun newColorsNeedNoLayout() {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.document = MarkdownDocument(EVERYTHING).apply { finish() }
        }
        TestScreen(view).use { screen ->
            screen.rest()
            val revision = screen.onScreen { view.document!!.core.revision }
            screen.frame {
                view.style = MarkdownStyle { heading(1).color = Color.MAGENTA }
                assertFalse(view.isLayoutRequested)
            }
            assertTrue(Color.MAGENTA in screen.pictureOf(view).colors())
            assertEquals(revision, screen.onScreen { view.document!!.core.revision })
        }
    }

    private fun viewAt(fontScale: Float): MarkdownView {
        val view = brightView(fontScale = fontScale)
        view.document = MarkdownDocument(EVERYTHING).apply { finish() }
        return view
    }

    private companion object {
        /** A text with every part that a style can change. */
        val EVERYTHING =
            """
            # One
            ## Two
            ### Three
            #### Four
            ##### Five
            ###### Six

            Text with `code`, a [link](https://example.com) and ${'$'}x^2${'$'} that needs several lines.

            - [ ] Open
            - [x] Done

              More of it

            - Item

            1. Number

            > Quote
            >
            > More
            >
            > | In | Quote |
            > | --- | --- |
            > | 1 | 2 |

            ```js
            code
            more
            ```

            | Name | Size |
            | --- | --- |
            | Acme | 12 |

            ${'$'}${'$'}y = 1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10${'$'}${'$'}

            ---

            End
            """.trimIndent()

        val DEFAULTS: Map<String, Any> =
            mapOf(
                "Document.BlockSpacing" to 12f,
                "Text.Size" to 16f,
                "Text.Weight" to 400,
                "Text.LineHeight" to 24f,
                "Text.Color" to Color.BLUE,
                "Heading1.Size" to 24f,
                "Heading1.Weight" to 700,
                "Heading1.TopPadding" to 0f,
                "Heading1.BottomPadding" to 0f,
                "Heading1.HorizontalPadding" to 0f,
                "Heading1.BorderWidth" to 0f,
                "Heading2.Size" to 20f,
                "Heading2.Weight" to 700,
                "Heading3.Size" to 18f,
                "Heading3.Weight" to 600,
                "Heading4.Size" to 16f,
                "Heading4.Weight" to 600,
                "Heading5.Size" to 14f,
                "Heading5.Weight" to 600,
                "Heading6.Size" to 14f,
                "Heading6.Weight" to 600,
                "CodeBlock.Size" to 14f,
                "CodeBlock.LineHeight" to 14f * 1.43f,
                "CodeBlock.BorderWidth" to 1f,
                "CodeBlock.CornerRadius" to 16f,
                "CodeBlock.HorizontalPadding" to 16f,
                "CodeBlock.VerticalPadding" to 12f,
                "CodeBlock.HeaderVisible" to true,
                "CodeBlock.HeaderSize" to 13f,
                "CodeBlock.HeaderWeight" to 500,
                "CodeBlock.HeaderColor" to Color.RED,
                "CodeBlock.HeaderBorderWidth" to 1f,
                "CodeSpan.Size" to 14.5f,
                "CodeSpan.Weight" to 400,
                "Link.Color" to Color.GREEN,
                "Link.Underlined" to true,
                "Quote.Color" to Color.RED,
                "Quote.Indentation" to 16f,
                "Quote.BorderWidth" to 3f,
                "Quote.ParagraphSpacing" to 8f,
                "List.MarkerSpacing" to 8f,
                "List.MarkerColor" to Color.RED,
                "List.ParagraphSpacing" to 8f,
                "Table.BorderWidth" to 1f,
                "Table.CornerRadius" to 12f,
                "Table.HorizontalPadding" to 12f,
                "Table.VerticalPadding" to 8f,
                "MathBlock.VerticalPadding" to 4f,
                "MathBlock.HorizontalPadding" to 0f,
                "MathBlock.BorderWidth" to 0f,
                "ThematicBreak.VerticalPadding" to 12f,
            )

        /** Returns the parts of a style by their names, as `Text` for `getText`. */
        fun partsOf(builder: MarkdownStyle.Builder): Map<String, Any> =
            builder.javaClass.methods
                .filter { it.name.startsWith("get") && it.returnType.name.endsWith("Style") }
                .associate { it.name.removePrefix("get") to it.invoke(builder)!! } +
                (1..6).associate { "Heading$it" to builder.heading(it) } +
                ("BulletedList1" to builder.list(1, isOrdered = false)) +
                ("Document" to builder)

        /** Returns every property of every part. */
        fun properties(): List<Property> =
            partsOf(MarkdownStyle.Builder()).flatMap { (part, owner) ->
                owner.javaClass.methods
                    .filter { it.name.startsWith("set") && it.parameterCount == 1 }
                    .map { Property("$part.${it.name.removePrefix("set")}", it.parameterTypes[0]) }
            }.sortedBy { it.name }
    }
}
