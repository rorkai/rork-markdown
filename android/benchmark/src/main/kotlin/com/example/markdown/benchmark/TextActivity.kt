package com.example.markdown.benchmark

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.WindowManager
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

/** A window that shows the view that the benchmark asks for, also after a turn. */
class TextActivity : Activity() {
    internal lateinit var meter: FrameMeter
        private set

    /** When the activity started, in the time of `System.nanoTime`. */
    var startTime = 0L
        private set

    override fun onCreate(savedInstanceState: Bundle?) {
        startTime = System.nanoTime()
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        meter = FrameMeter(window)
        setContentView(content(this))
        if (opened == null) Results.fail("The settings of the phone changed during a measurement.")
        opened.resumeLater(this)
        opened = null
    }

    override fun onStop() {
        super.onStop()
        if (!isFinishing && !isChangingConfigurations) {
            Results.fail("The phone was locked, or another app covered the text.")
        }
    }

    override fun onDestroy() {
        super.onDestroy()
        meter.close()
        if (isFinishing) {
            content = ::View
            closed.resumeLater(Unit)
            closed = null
        }
    }

    /** Closes the window, and returns once it is gone. */
    suspend fun close() =
        suspendCoroutine { continuation ->
            closed = continuation
            finish()
        }

    /**
     * Turns the window, and returns the one that takes its place.
     *
     * Android ignores the request on some large screens. The result is `null` then.
     */
    suspend fun turn(): TextActivity? =
        suspendCoroutine { continuation ->
            opened = continuation
            val giveUp = {
                if (opened === continuation) {
                    opened = null
                    continuation.resume(null)
                }
            }
            Handler(Looper.getMainLooper()).postDelayed(giveUp, LONGEST_TURN)
            requestedOrientation =
                if (resources.configuration.orientation == Configuration.ORIENTATION_PORTRAIT) {
                    ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
                } else {
                    ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
                }
        }

    companion object {
        /** The longest time in milliseconds that Android needs for a turn. */
        private const val LONGEST_TURN = 5_000L

        private var content: (Context) -> View = ::View
        private var opened: Continuation<TextActivity>? = null
        private var closed: Continuation<Unit>? = null

        /** Opens a window with a view, which a turn makes again. */
        suspend fun open(from: Activity, content: (Context) -> View): TextActivity {
            this.content = content
            return suspendCoroutine { continuation ->
                opened = continuation
                from.startActivity(Intent(from, TextActivity::class.java))
            }
        }

        private fun <T> Continuation<T>?.resumeLater(value: T) {
            if (this != null) Handler(Looper.getMainLooper()).post { resume(value) }
        }
    }
}
