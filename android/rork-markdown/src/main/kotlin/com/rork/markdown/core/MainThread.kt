package com.rork.markdown.core

import android.os.Looper

/** Throws an [IllegalStateException] on any other thread than the main one. */
internal fun checkMainThread() {
    check(Looper.getMainLooper().isCurrentThread) {
        "A Markdown document and its view belong to the main thread."
    }
}
