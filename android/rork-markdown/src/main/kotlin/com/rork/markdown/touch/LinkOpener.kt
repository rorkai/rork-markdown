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
 * Returns the address of a link if a web page could open it, or `null` for any other.
 *
 * Whoever writes the text chooses the address. Nothing opens a relative address, and Android lets no
 * app pass on that of a file. A `content:` address does not open either, because Android would first
 * wait on the main thread for the app that it names.
 */
internal fun Uri.webAddress(): Uri? =
    normalizeScheme().takeUnless { it.isRelative || it.scheme in LOCAL_SCHEMES }

/**
 * Opens a [webAddress] in the app that the reader uses for it, or does nothing without one and for
 * an address that is too long for Android to pass on.
 *
 * It only reaches activities that take links from a web page.
 */
internal fun Context.openLink(address: Uri) {
    val intent =
        Intent(Intent.ACTION_VIEW, address)
            .addCategory(Intent.CATEGORY_BROWSABLE)
            .putExtra(Browser.EXTRA_APPLICATION_ID, packageName)
    start(intent)
}

/**
 * Lets the reader pick an app that gets a text, such as the address of a link, or does nothing for one
 * that is too long for Android to pass on.
 */
internal fun Context.shareText(text: String) {
    val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    start(Intent.createChooser(intent, null))
}

/** Starts an activity of another app, or does nothing if Android refuses it. */
internal fun Context.start(intent: Intent) {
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
