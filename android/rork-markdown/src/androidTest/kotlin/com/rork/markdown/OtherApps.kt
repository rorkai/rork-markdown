package com.rork.markdown

import android.app.Activity
import android.app.Instrumentation.ActivityMonitor
import android.app.Instrumentation.ActivityResult
import android.content.ComponentName
import android.content.Intent
import android.content.pm.PackageManager
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.CopyOnWriteArrayList

/** Takes selected text as a translator does, once [withTranslator] installs it. */
internal class TranslatorActivity : Activity()

/** Runs a test with a translator on the device. */
internal fun withTranslator(test: () -> Unit) {
    val context = InstrumentationRegistry.getInstrumentation().context
    val translator = ComponentName(context, TranslatorActivity::class.java)
    fun enable(state: Int) =
        context.packageManager.setComponentEnabledSetting(
            translator,
            state,
            PackageManager.DONT_KILL_APP,
        )
    enable(PackageManager.COMPONENT_ENABLED_STATE_ENABLED)
    try {
        test()
    } finally {
        enable(PackageManager.COMPONENT_ENABLED_STATE_DEFAULT)
    }
}

/** Runs a test and returns what it passed on to other apps, none of which opens. */
internal fun passedOn(test: () -> Unit): List<Intent> {
    val intents = CopyOnWriteArrayList<Intent>()
    val monitor =
        object : ActivityMonitor() {
            override fun onStartActivity(intent: Intent): ActivityResult? {
                if (intent.action !in listOf(Intent.ACTION_CHOOSER, Intent.ACTION_PROCESS_TEXT)) {
                    return null
                }
                intents += intent
                return ActivityResult(Activity.RESULT_OK, null)
            }
        }
    val instrumentation = InstrumentationRegistry.getInstrumentation()
    instrumentation.addMonitor(monitor)
    try {
        test()
    } finally {
        instrumentation.removeMonitor(monitor)
    }
    return intents
}

/** The text that a chooser passes on to the app that the reader picks. */
internal val Intent.sharedText: String?
    get() {
        @Suppress("DEPRECATION")
        return getParcelableExtra<Intent>(Intent.EXTRA_INTENT)?.getStringExtra(Intent.EXTRA_TEXT)
    }
