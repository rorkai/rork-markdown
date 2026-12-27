package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.graphics.fonts.FontFamily
import android.os.LocaleList
import java.util.Locale
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue

internal class SystemFontTest {
    /**
     * Android draws a cluster with another font when that of the paint has no glyph for it, so equal
     * pixels alone do not prove that the font is the right one.
     */
    @Test
    fun eachClusterLooksLikeTheOneThatAndroidDraws() {
        val differences =
            forEachCluster { sample, face, cluster ->
                val paint = paint(sample, face)
                val expected = draw(cluster, paint)
                val font = pick(sample, face, cluster)
                val family = FontFamily.Builder(font.open()).build()
                paint.typeface = Typeface.CustomFallbackBuilder(family).build()
                paint.isFakeBoldText = font.isMadeBolder
                paint.textSkewX = if (font.isSlanted) SystemFont.SLANT else 0f
                when {
                    !expected.sameAs(draw(cluster, paint)) -> "other pixels in ${name(font.open())}"
                    !hasGlyph(font, cluster.codePointAt(0)) -> "no glyph in ${name(font.open())}"
                    else -> null
                }
            }
        assertEquals(emptyList(), differences)
    }

    @Test
    fun theLanguageDecidesTheFormOfAnIdeograph() {
        val fonts = listOf("zh-Hans", "ja", "ko").map { name(pick(Sample(it, "骨"), Face.all.first(), "骨").open()) }
        assertEquals(3, fonts.toSet().size, fonts.toString())
    }

    @Test
    fun aKeycapTakesTheEmojiFontAndNotThatOfItsDigit() {
        for (face in Face.all) {
            val (keycap, emoji, digit) = listOf("1️⃣", "👍", "1").map { pick(Sample("en", it), face, it).file }
            assertEquals(emoji, keycap, face.toString())
            assertNotEquals(digit, keycap, face.toString())
        }
    }

    @Test
    fun aTextWithoutAnyFontStillGetsOne() {
        val font = pick(Sample("en", "\uE123"), Face.all.first(), "\uE123")
        assertTrue(font.file.canRead())
        assertFalse(hasGlyph(font, 0xE123))
    }

    private fun forEachCluster(check: (Sample, Face, String) -> String?): List<String> =
        Face.all.flatMap { face ->
            Sample.all.flatMap { sample ->
                sample.clusters.mapNotNull { cluster ->
                    check(sample, face, cluster)?.let { "$cluster of $sample in $face: $it" }
                }
            }
        }

    private fun pick(sample: Sample, face: Face, cluster: String): SystemFont =
        SystemFont.pick(
            face.family,
            face.weight,
            face.isItalic,
            LocaleList.forLanguageTags(sample.language),
            cluster,
        )

    private fun paint(sample: Sample, face: Face): Paint =
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            textSize = 100f
            textLocale = Locale.forLanguageTag(sample.language)
            typeface = Typeface.create(Typeface.create(face.family, Typeface.NORMAL), face.weight, face.isItalic)
        }

    private fun hasGlyph(font: SystemFont, codePoint: Int): Boolean =
        CharacterMap(font.open().buffer, font.collectionIndex).has(codePoint)

    private fun draw(text: String, paint: Paint): Bitmap =
        Bitmap.createBitmap(300, 250, Bitmap.Config.ARGB_8888).also {
            Canvas(it).drawText(text, 60f, 150f, paint)
        }

    private fun name(font: Font): String =
        "${font.file?.name} ${font.ttcIndex} ${font.axes.orEmpty().joinToString { "${it.tag} ${it.styleValue}" }}"
}
