package com.rork.markdown.touch

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.net.Uri
import android.os.TransactionTooLargeException
import android.provider.Browser

/** Returns the activity that a context belongs to, or `null` for one without. */
internal fun Context.activity(): Activity? =
    generateSequence(this) { (it as? ContextWrapper)?.baseContext }
        .firstNotNullOfOrNull { it as? Activity }

/**
 * Opens a link in the app that the reader uses for its address, or does nothing without one and for
 * an address that is too long for Android to pass on.
 *
 * Whoever writes the text chooses the address, so it only reaches activities that take links from
 * a web page. Nothing opens a relative address, and Android lets no app pass on that of a file. A
 * `content:` address does not open either, because Android would first wait on the main thread for
 * the app that it names.
 */
internal fun Context.openLink(uri: Uri) {
    val address = uri.normalizeScheme()
    if (address.isRelative || address.scheme in LOCAL_SCHEMES) return
    val intent =
        Intent(Intent.ACTION_VIEW, address)
            .addCategory(Intent.CATEGORY_BROWSABLE)
            .putExtra(Browser.EXTRA_APPLICATION_ID, packageName)
    if (activity() == null) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    try {
        startActivity(intent)
    } catch (failure: RuntimeException) {
        val isRefused =
            failure is ActivityNotFoundException ||
                failure is SecurityException ||
                failure.cause is TransactionTooLargeException
        if (!isRefused) throw failure
    }
}

/** The schemes of addresses on the device, which no web page can open. */
private val LOCAL_SCHEMES = setOf("file", "content")
