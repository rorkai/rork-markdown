package com.example.markdown.benchmark

import android.app.Activity
import android.os.Bundle
import android.util.Log
import android.view.Gravity
import android.view.WindowManager
import android.widget.TextView
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine

/**
 * Runs the groups of measurements one after the other, and writes their results to the log.
 *
 * `android/scripts/benchmark.sh` installs and starts it. The extras of the intent, which [Options]
 * reads, make a run shorter or pick some of the groups.
 */
class BenchmarkActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val notice = TextView(this)
        notice.setText(R.string.running)
        notice.gravity = Gravity.CENTER
        setContentView(notice)
        if (savedInstanceState != null) {
            Results.fail(Results.CHANGED_SETTINGS)
            return
        }
        val benchmark = Benchmark(this, Options(intent))
        benchmark::run.startCoroutine(
            Continuation(EmptyCoroutineContext) { result ->
                result.onFailure { failure ->
                    Log.w("Benchmark", failure)
                    Results.fail(failure.message ?: failure.toString())
                }
                finish()
            },
        )
    }
}
