package com.rork.markdown.selection

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.TransactionTooLargeException
import android.widget.Toast
import com.rork.markdown.R

/**
 * Puts a text on the clipboard, and returns whether it is there.
 *
 * Android passes a copy on in one piece of less than 1 MB, and how much of the text that is depends
 * on the version and on the letters. A text that is too long with its formatting is copied without
 * it. If it is still too long, the clipboard keeps what it had, and a message tells the reader so.
 *
 * @param html The text with its formatting, or `null` when it has none.
 */
internal fun Context.copyText(text: String, html: String?): Boolean {
    val clipboard = getSystemService(ClipboardManager::class.java) ?: return false
    val formatted = html?.let { ClipData.newHtmlText(null, text, it) }
    val copies = listOfNotNull(formatted, ClipData.newPlainText(null, text))
    val isCopied = copies.any(clipboard::take)
    if (!isCopied) {
        Toast.makeText(this, R.string.markdown_text_too_long_to_copy, Toast.LENGTH_SHORT).show()
    }
    return isCopied
}

private fun ClipboardManager.take(copy: ClipData): Boolean =
    try {
        setPrimaryClip(copy)
        true
    } catch (failure: RuntimeException) {
        if (failure.cause !is TransactionTooLargeException) throw failure
        false
    }
