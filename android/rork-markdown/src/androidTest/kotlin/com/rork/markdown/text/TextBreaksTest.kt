package com.rork.markdown.text

import android.graphics.text.LineBreaker
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import kotlin.math.ceil
import kotlin.test.Test
import kotlin.test.assertEquals

internal class TextBreaksTest {
    @Test
    fun aLineEndsWhereATextViewEndsIt() {
        val texts =
            mapOf(
                "ฉัน" to "ชอบอ่านหนังสือในห้องสมุดทุกวัน",
                "ຂ້ອຍ" to "ມັກອ່ານປຶ້ມຢູ່ຫໍສະໝຸດທຸກມື້",
                "ខ្ញុំ" to "ចូលចិត្តអានសៀវភៅនៅបណ្ណាល័យរាល់ថ្ងៃ",
                "ကျွန်တော်" to "စာကြည့်တိုက်မှာနေ့တိုင်းစာဖတ်ရတာကြိုက်တယ်",
            )
        for ((first, rest) in texts) {
            val text = first + rest
            val paint = TextPaint().apply { textSize = 100f }
            val breaks = TextBreaks.LINES.find(text)
            assertEquals(breaks.toList(), firstLineEnds(text, first.length, paint), text)
        }
    }

    /** Returns where the first line ends in the layouts that fit at least the first word. */
    private fun firstLineEnds(text: String, firstWord: Int, paint: TextPaint): List<Int> =
        (firstWord..text.length)
            .map { end ->
                val width = ceil(paint.measureText(text, 0, end)).toInt() + 1
                StaticLayout.Builder.obtain(text, 0, text.length, paint, width)
                    .setAlignment(Layout.Alignment.ALIGN_NORMAL)
                    .setBreakStrategy(LineBreaker.BREAK_STRATEGY_SIMPLE)
                    .setHyphenationFrequency(Layout.HYPHENATION_FREQUENCY_NONE)
                    .build()
                    .getLineEnd(0)
            }
            .distinct()
}
