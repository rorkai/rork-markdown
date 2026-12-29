package com.rork.markdown.selection

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.TransactionTooLargeException

/**
 * Puts a text on the clipboard, and returns whether it is there.
 *
 * Android passes a copy on in one piece of less than 1 MB, and how much of the text that is depends
 * on the version and on the letters. A text that is too long with its formatting is copied without
 * it. If it is still too long, the clipboard keeps what it had.
 *
 * @param html The text with its formatting, or `null` when it has none.
 */
internal fun Context.copyText(text: String, html: String?): Boolean {
    val clipboard = getSystemService(ClipboardManager::class.java) ?: return false
    val formatted = html?.let { ClipData.newHtmlText(null, text, it) }
    val copies = listOfNotNull(formatted, ClipData.newPlainText(null, text))
    return copies.any(clipboard::take)
}

private fun ClipboardManager.take(copy: ClipData): Boolean =
    try {
        setPrimaryClip(copy)
        true
    } catch (failure: RuntimeException) {
        if (failure.cause !is TransactionTooLargeException) throw failure
        false
    }
