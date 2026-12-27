package com.rork.markdown.text

import android.content.res.Configuration
import android.os.Build
import android.util.TypedValue
import android.widget.TextView
import androidx.test.platform.app.InstrumentationRegistry
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

internal class TextSettingsTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun aTextHasTheSizeThatATextViewGivesIt() {
        for (scale in listOf(0.85f, 1f, 1.5f, 2f)) {
            val scaled = context.createConfigurationContext(Configuration().apply { fontScale = scale })
            val settings = TextSettings(scaled.resources)
            for (size in listOf(10f, 16f, 17.5f, 32f, 60f)) {
                val view = TextView(scaled).apply { setTextSize(TypedValue.COMPLEX_UNIT_SP, size) }
                assertEquals(view.textSize, settings.pixels(size), "$size sp at $scale")
            }
        }
    }

    @Test
    fun aLargeTextGrowsLessThanASmallOneFromAndroid14On() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE)
        val scaled = context.createConfigurationContext(Configuration().apply { fontScale = 2f })
        val settings = TextSettings(scaled.resources)
        assertTrue(settings.pixels(40f) / settings.pixels(16f) < 40f / 16f)
    }

    @Test
    fun theSettingForBoldTextRaisesTheWeight() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val (regular, bold) =
            listOf(0, 300).map { adjustment ->
                val configuration = Configuration().apply { fontWeightAdjustment = adjustment }
                TextSettings(context.createConfigurationContext(configuration).resources)
            }
        assertEquals(400, regular.weight(400))
        assertEquals(700, bold.weight(400))
        assertEquals(1000, bold.weight(900))
    }
}
