package com.rork.markdown.selection

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import com.rork.markdown.MarkdownSelectionAction
import com.rork.markdown.touch.start

/**
 * The longest text in UTF-16 code units that goes to another app, which is that of a `TextView`.
 *
 * Android passes on less than 1 MB at a time, and the intent of a share holds its text more than once.
 * The app that gets a longer text could fail as well, where this one cannot help.
 */
internal const val LONGEST_SHARED_TEXT = 100_000

/**
 * Returns an entry for each app that takes selected text, such as a translator, with the name that the
 * app gives it.
 *
 * Since Android 11, an app sees those of most others only if its manifest asks for them. The library
 * does not ask, because the app decides what it can see on the phone.
 */
@SuppressLint("QueryPermissionsNeeded")
@Suppress("DEPRECATION")
internal fun Context.actionsOfOtherApps(): List<MarkdownSelectionAction> {
    val intent = Intent(Intent.ACTION_PROCESS_TEXT).setType("text/plain")
    val found = packageManager.queryIntentActivities(intent, 0).filter { canStart(it.activityInfo) }
    return found.map { receiver ->
        MarkdownSelectionAction("${receiver.loadLabel(packageManager)}") { selection ->
            val activity = receiver.activityInfo
            start(
                Intent(intent)
                    .setClassName(activity.packageName, activity.name)
                    .putExtra(Intent.EXTRA_PROCESS_TEXT, selection.text)
                    .putExtra(Intent.EXTRA_PROCESS_TEXT_READONLY, true),
            )
        }
    }
}

private fun Context.canStart(activity: ActivityInfo): Boolean {
    if (activity.packageName == packageName) return true
    val permission = activity.permission ?: return activity.exported
    return activity.exported &&
        checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
}
