package com.rork.markdown.drawing

import android.annotation.TargetApi
import android.app.UiModeManager
import android.content.Context
import android.os.Build
import android.view.accessibility.AccessibilityManager

/**
 * Calls [onChange] after the setting for outlined text changed.
 *
 * An app can compile against an Android SDK that does not have the interface yet. The rules in
 * `consumer-rules.pro` let such an app shrink its code, and keep the function that Android calls.
 */
@TargetApi(Build.VERSION_CODES.BAKLAVA)
internal class OutlineListener(private val onChange: () -> Unit) :
    AccessibilityManager.HighContrastTextStateChangeListener {
    override fun onHighContrastTextStateChanged(isOn: Boolean) = onChange()
}

/**
 * How much contrast the reader asks for in the settings of Android 14 and later, and whether text
 * gets outlines in those of Android 16 and later.
 *
 * @param onChange Runs on the main thread after the reader changed a setting.
 */
internal class ContrastSetting(private val context: Context, private val onChange: () -> Unit) {
    private var release: (() -> Unit)? = null

    /** The contrast, from 0 for the usual one or less to 1 for the highest one. */
    val level: Float
        get() =
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                0f
            } else {
                modes()?.contrast?.coerceIn(0f, 1f) ?: 0f
            }

    /**
     * Whether letters get an outline and a box behind them.
     *
     * The setting is older than Android 16, which calls it "Outline text". Until then it was "High
     * contrast text", and Android did not tell an app about it.
     */
    val outlinesText: Boolean
        get() =
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.BAKLAVA &&
                accessibility()?.isHighContrastTextEnabled == true

    /** Calls [onChange] while a window shows the view, or no longer. */
    fun follow(isShown: Boolean) {
        release?.invoke()
        release = null
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE || !isShown) return
        val modes = modes()
        val contrast = UiModeManager.ContrastChangeListener { onChange() }
        modes?.addContrastChangeListener(context.mainExecutor, contrast)
        val stopOutlines = followOutlines()
        release = {
            modes?.removeContrastChangeListener(contrast)
            stopOutlines?.invoke()
        }
    }

    private fun followOutlines(): (() -> Unit)? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.BAKLAVA) return null
        val manager = accessibility() ?: return null
        val listener = OutlineListener(onChange)
        manager.addHighContrastTextStateChangeListener(context.mainExecutor, listener)
        return { manager.removeHighContrastTextStateChangeListener(listener) }
    }

    private fun modes(): UiModeManager? = context.getSystemService(UiModeManager::class.java)

    private fun accessibility(): AccessibilityManager? =
        context.getSystemService(AccessibilityManager::class.java)
}
