package com.rork.markdown

import android.accessibilityservice.AccessibilityServiceInfo
import android.app.UiAutomation
import android.os.ParcelFileDescriptor
import android.view.accessibility.AccessibilityNodeInfo
import androidx.test.runner.AndroidJUnitRunner

/**
 * Closes a dialog about an app that does not respond before the first test.
 *
 * The system UI of a slow emulator can take so long to start that Android reports it. The dialog
 * has the focus until somebody closes it. Android lets only an app with the focus read the
 * clipboard, and gives keys to no other window.
 */
internal class TestRunner : AndroidJUnitRunner() {
    override fun onStart() {
        var tries = 0
        while (uiAutomation.pressWait() && tries < MOST_TRIES) tries++
        super.onStart()
    }

    private companion object {
        /** Android can take some tries until it shows the dialog to an automation. */
        const val MOST_TRIES = 100
    }
}

/**
 * Presses "Wait" if a dialog about an app that does not respond has the focus, and returns whether
 * one had it.
 *
 * Android can also close its dialogs by a broadcast, but that would end the app.
 */
internal fun UiAutomation.pressWait(): Boolean {
    if ("Application Not Responding" !in focusedWindow()) return false
    serviceInfo =
        serviceInfo.apply { flags = flags or AccessibilityServiceInfo.FLAG_REPORT_VIEW_IDS }
    rootInActiveWindow
        ?.findAccessibilityNodeInfosByViewId("android:id/aerr_wait")
        ?.firstOrNull()
        ?.performAction(AccessibilityNodeInfo.ACTION_CLICK)
    return true
}

/** Returns how Android describes the window that has the focus. */
internal fun UiAutomation.focusedWindow(): String =
    ParcelFileDescriptor.AutoCloseInputStream(executeShellCommand("dumpsys window displays"))
        .bufferedReader()
        .use { it.readLines() }
        .filter { "mCurrentFocus" in it }
        .joinToString(transform = String::trim)
