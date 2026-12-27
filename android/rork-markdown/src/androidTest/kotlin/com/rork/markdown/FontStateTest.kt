package com.rork.markdown

import android.os.Build
import android.os.LocaleList
import android.text.Layout
import android.text.StaticLayout
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotEquals
import org.junit.Assume.assumeTrue

internal class FontStateTest {
    private val state = FontState(LocaleList.forLanguageTags("en-US"))

    @Test
    fun eachSampleHasTheGlyphsThatAndroidDraws() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val differences =
            forEachSample { sample, face ->
                val expected = AndroidText.glyphs(sample.text, face.paint(sample.language))
                val actual = layout(sample.text, face, sample.language).glyphs
                val androidGlyphs = expected.map { "${it.id} of ${it.font.file?.name} ${it.font.ttcIndex}" }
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
                        val expected = SystemFont.pick(face.family, face.weight, face.isItalic, languages, cluster)
                        val actual = state.font(layout(cluster, face, sample.language).glyphs.first().font)
                        actual.size != SIZE || properties(actual.font) != properties(expected)
                    }
                if (changed.isEmpty()) null else "$changed"
            }
        assertEquals(emptyList(), differences)
    }

    @Test
    fun eachLineIsAsHighAsInATextView() {
        val differences =
            forEachSample { sample, face ->
                val expected = androidLayout(sample.text, face, sample.language, width = 5000)
                val actual = layout(sample.text, face, sample.language).lines.single()
                val androidLine = listOf(-expected.getLineAscent(0), expected.getLineBottom(0)).map(Int::toFloat)
                val coreLine = listOf(actual.baseline, actual.height)
                if (coreLine == androidLine) null else "$coreLine instead of $androidLine"
            }
        assertEquals(emptyList(), differences)
    }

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
        val japanese = FontState(LocaleList.forLanguageTags("ja"))
        val font = japanese.addFont("sans-serif", 400, isItalic = false, SIZE)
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

    private fun glyphs(text: String, family: String, device: String, language: String?): List<Int> {
        val state = FontState(LocaleList.forLanguageTags(device))
        val font = state.addFont(family, 400, isItalic = false, SIZE)
        val bytes = state.layout(listOf(TextRun(text, font, 0)), Double.POSITIVE_INFINITY, language)
        return DisplayListReader(bytes).glyphs.map { it.id }
    }

    @Test
    fun severalThreadsGetTheLayoutsOfOne() {
        val expected = describeAll(state)
        val shared = FontState(LocaleList.forLanguageTags("en-US"))
        val results = arrayOfNulls<List<String>>(4)
        val threads = results.indices.map { index -> thread { results[index] = describeAll(shared) } }
        threads.forEach(Thread::join)
        results.forEach { assertEquals(expected, it) }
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
            val font = state.addFont(face.family, face.weight, face.isItalic, SIZE)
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
    ): DisplayListReader {
        val font = state.addFont(face.family, face.weight, face.isItalic, SIZE)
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

    private fun properties(font: SystemFont): List<Any> =
        listOf(font.file, font.collectionIndex, font.axes, font.isMadeBolder, font.isSlanted)

    private fun name(state: FontState, index: Int): String =
        state.font(index).font.let { "${it.file.name} ${it.collectionIndex}" }

    private companion object {
        const val SIZE = 100f

        /** How far apart two places are in pixels when both sides round their numbers differently. */
        const val TOLERANCE = 0.1f
    }
}
