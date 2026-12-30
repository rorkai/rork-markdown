package com.example.markdown.benchmark

import android.content.Intent

/** What the intent says about a run. */
internal class Options(intent: Intent) {
    /** The names of the groups to run, or `null` for all. */
    val groups: List<String>? = intent.getStringExtra("groups")?.split(',')

    /** How often the groups that time a single call repeat it. */
    val rounds: Int = intent.getIntExtra("rounds", 10)

    /** How often the groups that measure frames run each scenario, and for how many seconds. */
    val runs: Int = intent.getIntExtra("runs", 3)
    val seconds: Int = intent.getIntExtra("seconds", 10)

    /** Whether new text fades in while it streams into a `MarkdownView`. */
    val fadesNewText: Boolean = intent.getBooleanExtra("fades", false)

    /**
     * Whether the frames count at any refresh rate.
     *
     * A rehearsal on an emulator, whose display has only one rate, takes the same time as a phone
     * this way.
     */
    val takesAnyRate: Boolean = intent.getBooleanExtra("anyRate", false)

    /** The time in milliseconds after which a group counts as failed, far more than one needs. */
    val longestGroup: Long
        get() = 600_000L + rounds * 10_000L + runs * seconds * 10_000L

    /** Fails if a run with these options would measure nothing. */
    fun check() {
        require(rounds > 0 && runs > 0 && seconds > 0) { "A number in the options is below 1." }
    }
}
