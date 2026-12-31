package com.rork.markdown.drawing

import android.app.UiModeManager
import android.content.Context
import android.os.Build

/**
 * How much contrast the reader asks for in the settings of Android 14 and later.
 *
 * @param onChange Runs on the main thread after the reader changed the setting.
 */
internal class ContrastSetting(private val context: Context, private val onChange: () -> Unit) {
    private var release: (() -> Unit)? = null

    /** The setting, from 0 for the usual contrast or less to 1 for the highest one. */
    val level: Float
        get() =
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                0f
            } else {
                manager()?.contrast?.coerceIn(0f, 1f) ?: 0f
            }

    /** Calls [onChange] while a window shows the view, or no longer. */
    fun follow(isShown: Boolean) {
        release?.invoke()
        release = null
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE || !isShown) return
        val manager = manager() ?: return
        val listener = UiModeManager.ContrastChangeListener { onChange() }
        manager.addContrastChangeListener(context.mainExecutor, listener)
        release = { manager.removeContrastChangeListener(listener) }
    }

    private fun manager(): UiModeManager? = context.getSystemService(UiModeManager::class.java)
}
