package com.rork.markdown.text

import android.graphics.Color
import android.graphics.Typeface
import android.os.Build
import android.os.LocaleList
import android.text.Layout
import android.text.SpannableString
import android.text.StaticLayout
import android.text.style.ForegroundColorSpan
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotEquals
import kotlin.test.assertNotSame
import kotlin.test.assertSame
import org.junit.Assume.assumeTrue

internal class FontStateTest {
    private val state = FontState(LocaleList.forLanguageTags("en-US"), SharedFonts.of(Face.typefaces))

    @Test
    fun eachSampleHasTheGlyphsThatAndroidDraws() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val differences =
            forEachSample { sample, face ->
                val expected = AndroidText.glyphs(sample.text, face.paint(sample.language))
                val actual = layout(sample.text, face, sample.language).glyphs
                val androidGlyphs = expected.map { "${it.id} of ${AndroidText.name(it.font)}" }
                val coreGlyphs = actual.map { "${it.id} of ${name(state, it.font)}" }
                if (coreGlyphs == androidGlyphs) null else "$coreGlyphs instead of $androidGlyphs"
            }
        assertEquals(emptyList(), differences)
    }

    /**
     * Android shapes each word alone, so it leaves out the kerning between a letter and a space that
     * the core applies. Within a word both put a glyph in the same place.
     */
    @Test
    fun eachWordHasItsGlyphsWhereAndroidDrawsThem() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val differences =
            forEachWord { word, sample, face ->
                val expected = AndroidText.glyphs(word, face.paint(sample.language))
                val actual = layout(word, face, sample.language).glyphs
                assertEquals(expected.size, actual.size, "$word of $sample in $face")
                val distances = expected.zip(actual) { a, b -> maxOf(abs(a.x - b.x), abs(a.y - b.y)) }
                distances.max().takeIf { it > TOLERANCE }?.let { "$it pixels apart" }
            }
        assertEquals(emptyList(), differences)
    }

    @Test
    fun eachWordIsAsWideAsInATextView() {
        val differences =
            forEachWord { word, sample, face ->
                val expected = androidLayout(word, face, sample.language, width = 5000).getLineWidth(0)
                val actual = layout(word, face, sample.language).lines.single().right
                if (abs(actual - expected) <= TOLERANCE) null else "$actual pixels instead of $expected"
            }
        assertEquals(emptyList(), differences)
    }

    @Test
    fun theFontOfAGlyphKeepsAllThatAndroidPicked() {
        val differences =
            forEachSample { sample, face ->
                val languages = LocaleList.forLanguageTags("${sample.language},en-US")
                val changed =
                    sample.clusters.filter { cluster ->
                        val expected = face.pick(languages, cluster)
                        val actual = state.font(layout(cluster, face, sample.language).glyphs.first().font)
                        actual.size != SIZE || properties(actual.font!!) != properties(expected)
                    }
                if (changed.isEmpty()) null else "$changed"
            }
        assertEquals(emptyList(), differences)
    }

    /** Flags are pictures, and Android makes their lines up to a pixel higher than their font asks for. */
    @Test
    fun eachLineIsAsHighAsInATextView() {
        val differences =
            forEachSample { sample, face ->
                val androidLine = androidLine(sample.text, face, sample.language)
                val coreLine = coreLine(sample.text, face, sample.language)
                val tolerance = if ("🇺🇦" in sample.text) 1f else 0f
                val isSame = coreLine.zip(androidLine).all { (a, b) -> abs(a - b) <= tolerance }
                if (isSame) null else "$coreLine instead of $androidLine"
            }
        assertEquals(emptyList(), differences)
    }

    @Test
    fun aFontCanTakeTheHeightOfItsLinesFromAnotherTable() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val tall = Face("tall", AppTypefaces.tall, 400, isItalic = false)
        val lines = listOf(tall, Face("monospace", 400, isItalic = false)).map { androidLine("Hello", it, "en") }
        assertNotEquals(lines[0], lines[1])
        assertEquals(lines[0], coreLine("Hello", tall, "en"))
    }

    /** Returns how far the baseline and the bottom of a line lie below its top. */
    private fun androidLine(text: String, face: Face, language: String): List<Float> =
        androidLayout(text, face, language, width = 5000).run {
            listOf(-getLineAscent(0), getLineBottom(0)).map(Int::toFloat)
        }

    private fun coreLine(text: String, face: Face, language: String): List<Float> =
        layout(text, face, language).lines.single().run { listOf(baseline, height) }

    @Test
    fun aTextWithoutSpacesBreaksWhereATextViewBreaksIt() {
        val texts =
            mapOf(
                "th" to "สวัสดีชาวโลก ภาษาไทยเป็นภาษาที่มีระดับเสียงของคำแน่นอน 😀 การเขียนไม่มีการเว้นวรรคระหว่างคำ",
                "lo" to "ສະບາຍດີຊາວໂລກ ພາສາລາວເປັນພາສາທີ່ມີສຽງວັນນະຍຸດ",
                "km" to "សួស្តីពិភពលោក ភាសាខ្មែរជាភាសាផ្លូវការរបស់ប្រទេសកម្ពុជា",
                "my" to "မင်္ဂလာပါကမ္ဘာလောက မြန်မာဘာသာစကားသည် မြန်မာနိုင်ငံ၏ ရုံးသုံးဘာသာစကားဖြစ်သည်",
            )
        val face = Face.all.first()
        for ((language, text) in texts) {
            for (width in 600..1300 step 100) {
                val expected = androidLayout(text, face, language, width)
                assertEquals(
                    List(expected.lineCount, expected::getLineStart),
                    layout(text, face, language, width.toDouble()).lines.map { it.start },
                    "$language in $width pixels",
                )
            }
        }
    }

    @Test
    fun aTabEndsWhereItDoesInATextView() {
        val face = Face.all.first()
        for (text in listOf("WWWW\tA", "Hello\t\tA")) {
            val expected = androidLayout(text, face, "en", width = 5000).getLineWidth(0)
            assertEquals(expected, layout(text, face, "en").lines.single().right, TOLERANCE, text)
        }
    }

    @Test
    fun theLanguageOfATextComesBeforeThatOfTheDevice() {
        val japanese = FontState(LocaleList.forLanguageTags("ja"), SharedFonts.of(Face.typefaces))
        val font = japanese.addFont(Typefaces.SANS_SERIF, 400, isItalic = false, SIZE)
        val (unknown, sameAsDevice, chinese) =
            listOf(null, "ja", "zh-Hans").map { language ->
                val bytes = japanese.layout(listOf(TextRun("骨", font, 0)), Double.POSITIVE_INFINITY, language)
                name(japanese, DisplayListReader(bytes).glyphs.single().font)
            }
        assertEquals(sameAsDevice, unknown)
        assertNotEquals(sameAsDevice, chinese)
    }

    @Test
    fun aLetterTakesTheFormOfTheFirstLanguageThatIsWrittenInItsScript() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val text = "fi ş ţ श ल вгд گ a ۴ 骨"
        val lists =
            listOf(
                "en", "tr", "ro", "mr", "ur", "bg", "en,tr", "tr,ro", "en,mr", "hi,mr", "mr-Latn,en", "en,mr-Latn",
                "pa,ur", "fa,ur", "en,ur-PK", "ja,tr", "ko,ro", "zh-Hant,ro", "nb,tr", "az-Cyrl,bg", "en,zh-Hant-HK",
            )
        for (family in listOf("sans-serif", "serif")) {
            for (tags in lists) {
                val paint = Face(family, 400, isItalic = false).paint("en")
                paint.textLocales = LocaleList.forLanguageTags(tags)
                val expected = AndroidText.glyphs(text, paint).map { it.id }
                assertEquals(expected, glyphs(text, family, device = tags, language = null), "$tags in $family")
                val (first, others) = tags.substringBefore(',') to tags.substringAfter(',')
                assertEquals(expected, glyphs(text, family, others, first), "$first before $others in $family")
            }
        }
    }

    /** Android gives a comma the font of the word before it only when both run in the same direction. */
    @Test
    fun aMarkAfterAWordOfAnotherDirectionHasTheFontThatAndroidGivesIt() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        for (text in listOf("The word سلام, or سلام! is Arabic: سلام.", "سلام, سلام: Word! سلام. Word, سلام")) {
            for (face in Face.all) {
                assertEquals(androidGlyphs(text, face), sortedGlyphs(layout(text, face, "en")), "$text in $face")
            }
        }
    }

    /** Android gives a comma the font of the word before it only when both have the same color. */
    @Test
    fun aMarkAfterAWordOfAnotherStyleHasTheFontThatAndroidGivesIt() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val text = "한국어, 한국어! 한국어."
        for (colored in listOf(0..2, 3..3, 0..3, 5..6)) {
            val styled = SpannableString(text)
            styled.setSpan(ForegroundColorSpan(Color.RED), colored.first, colored.last + 1, 0)
            for (face in Face.all) {
                val font = state.addFont(face.number, face.weight, face.isItalic, SIZE)
                val runs =
                    listOf(
                        TextRun(text.substring(0, colored.first), font, 0),
                        TextRun(text.substring(colored), font, 1),
                        TextRun(text.substring(colored.last + 1), font, 0),
                    )
                val actual = DisplayListReader(state.layout(runs, Double.POSITIVE_INFINITY, "en"))
                assertEquals(androidGlyphs(styled, face), sortedGlyphs(actual), "$colored of $text in $face")
            }
        }
    }

    private fun androidGlyphs(text: CharSequence, face: Face): List<String> =
        AndroidText.glyphsOfAllRuns(text, face.paint("en")).map { (font, id) ->
            "$id of ${AndroidText.name(font)}"
        }.sorted()

    private fun sortedGlyphs(layout: DisplayListReader): List<String> =
        layout.glyphs.map { "${it.id} of ${name(state, it.font)}" }.sorted()

    /**
     * The table that the core reads holds each character that Android draws in the font of a Korean
     * letter or of an emoji before it, and in another font on its own.
     */
    @Test
    fun theTableOfKeptCharactersIsThatOfAndroid() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val table =
            assets.open("kept-in-fallback-font.txt").bufferedReader().readLines()
                .filterNot { it.startsWith('#') }
                .map { it.substringBefore(' ').toInt(16) }
        val paint = Face.all.first().paint("en")
        val fonts = { text: String -> AndroidText.glyphs(text, paint).map { it.font.file }.distinct() }
        val keptAfter = { before: String ->
            val font = fonts(before)
            charactersThatStartACluster.filter { character ->
                val text = String(Character.toChars(character))
                fonts(text).let { it.isNotEmpty() && it != font } && fonts(before + text) == font
            }
        }
        val afterEmoji = keptAfter("😀").filter { !colorsSymbolsAfterEmoji || it in table }
        assertEquals(table, (keptAfter("한") + afterEmoji).distinct().sorted())
    }

    /** The characters of Unicode without the ideographs, the Hangul syllables and those that join others. */
    private val charactersThatStartACluster =
        listOf(0x20..0x33FF, 0xA000..0xABFF, 0xF900..0xFFFF, 0x1F000..0x1FAFF).flatten().filter {
            when (Character.getType(it).toByte()) {
                Character.UNASSIGNED, Character.CONTROL, Character.NON_SPACING_MARK, Character.ENCLOSING_MARK,
                Character.COMBINING_SPACING_MARK,
                -> false
                else -> true
            }
        }

    private fun glyphs(text: String, family: String, device: String, language: String?): List<Int> {
        val state = FontState(LocaleList.forLanguageTags(device), SharedFonts.of(Face.typefaces))
        val font = state.addFont(Face(family, 400, isItalic = false).number, 400, isItalic = false, SIZE)
        val bytes = state.layout(listOf(TextRun(text, font, 0)), Double.POSITIVE_INFINITY, language)
        return DisplayListReader(bytes).glyphs.map { it.id }
    }

    @Test
    fun severalThreadsGetTheLayoutsOfOne() {
        val expected = describeAll(state)
        val shared = FontState(LocaleList.forLanguageTags("en-US"), SharedFonts.of(Face.typefaces))
        val results = arrayOfNulls<List<String>>(4)
        val threads = results.indices.map { index -> thread { results[index] = describeAll(shared) } }
        threads.forEach(Thread::join)
        results.forEach { assertEquals(expected, it) }
    }

    /** Android takes memory for each font that is opened, also when the file is the same. */
    @Test
    fun allSizesOfAFontDrawWithOneOpenedFont() {
        val fonts =
            listOf(400, 400, 700).mapIndexed { index, weight ->
                state.font(state.addFont(Typefaces.SANS_SERIF, weight, isItalic = false, SIZE + index))
            }
        assertEquals(listOf(SIZE, SIZE + 1, SIZE + 2), fonts.map { it.size })
        assertSame(fonts[0].opened, fonts[1].opened)
        assertNotSame(fonts[0].opened, fonts[2].opened)
    }

    /** The font with the Latin letters has these characters as well. */
    @Test
    fun aTypefaceWithoutLatinLettersKeepsItsDigitsAndMarks() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val text = "2026: 1, 2!"
        for (typeface in AppTypefaces.arabic) {
            val face = Face("arabic", typeface, 400, isItalic = false)
            val state = FontState(LocaleList.forLanguageTags("en-US"), SharedFonts.of(setOf(face.known)))
            val expected = AndroidText.glyphs(text, face.paint("en")).map { AndroidText.name(it.font) }
            assertEquals(expected, layout(text, face, "en", state = state).glyphs.map { name(state, it.font) })
            assertEquals(1, expected.distinct().size)
        }
    }

    /** An app can load its font again for each view. */
    @Test
    fun theSameFontOfAnAppIsKeptOnce() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val typefaces =
            List(3) {
                val typeface = Typeface.createFromAsset(assets, "com.rork.markdown/STIXTwoMath-Regular.otf")
                Typefaces.of(typeface)
            }
        val (typeface) = typefaces.distinct().also { assertEquals(1, it.size) }
        val state = FontState(LocaleList.forLanguageTags("en-US"), SharedFonts.of(setOf(typeface)))
        val fonts = listOf(400, 700).map { state.font(state.addFont(typeface.number, it, isItalic = false, SIZE)) }
        assertEquals(1, fonts.map { it.font!!.source }.distinct().size)
    }

    @Test
    fun aRunWithAnUnknownFontThrows() {
        assertFailsWith<IllegalArgumentException> {
            state.layout(listOf(TextRun("a", font = 500, style = 0)), Double.POSITIVE_INFINITY)
        }
        assertFailsWith<IllegalArgumentException> { state.font(500) }
    }

    private fun describeAll(state: FontState): List<String> =
        Face.all.flatMap { face ->
            val font = state.addFont(face.number, face.weight, face.isItalic, SIZE)
            Sample.all.flatMap { sample ->
                val runs = listOf(TextRun(sample.text, font, 0))
                DisplayListReader(state.layout(runs, width = 300.0, sample.language)).glyphs.map {
                    "${it.id} of ${name(state, it.font)} at ${it.x}, ${it.y}"
                }
            }
        }

    private fun layout(
        text: String,
        face: Face,
        language: String,
        width: Double = Double.POSITIVE_INFINITY,
        state: FontState = this.state,
    ): DisplayListReader {
        val font = state.addFont(face.number, face.weight, face.isItalic, SIZE)
        return DisplayListReader(state.layout(listOf(TextRun(text, font, 0)), width, language))
    }

    private fun androidLayout(text: String, face: Face, language: String, width: Int): StaticLayout =
        StaticLayout.Builder.obtain(text, 0, text.length, face.paint(language), width)
            .setIncludePad(false)
            .setUseLineSpacingFromFallbacks(true)
            .setBreakStrategy(Layout.BREAK_STRATEGY_SIMPLE)
            .build()

    private fun forEachSample(check: (Sample, Face) -> String?): List<String> =
        Face.all.flatMap { face ->
            Sample.all.mapNotNull { sample -> check(sample, face)?.let { "$sample in $face: $it" } }
        }

    private fun forEachWord(check: (String, Sample, Face) -> String?): List<String> =
        Face.all.flatMap { face ->
            Sample.all.flatMap { sample ->
                sample.text.split(' ').mapNotNull { word ->
                    check(word, sample, face)?.let { "$word of $sample in $face: $it" }
                }
            }
        }

    private fun properties(font: AndroidFont): List<Any> =
        listOf(name(font), font.axes, font.isMadeBolder, font.isSlanted)

    private fun name(state: FontState, index: Int): String = name(state.font(index).font!!)

    private fun name(font: AndroidFont): String =
        "${font.file?.name ?: font.source} ${font.collectionIndex}"

    private companion object {
        const val SIZE = 100f

        /** How far apart two places are in pixels when both sides round their numbers differently. */
        const val TOLERANCE = 0.1f
    }
}
