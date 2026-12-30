@file:Suppress("DEPRECATION")

package com.rork.markdown.accessibility

import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.CollectionInfo
import android.view.accessibility.AccessibilityNodeInfo.CollectionItemInfo

/**
 * Creates the node of a whole view.
 *
 * The constructors of a node and of what belongs to it came with Android 11. The functions here do
 * the same on every version.
 */
internal fun newNode(view: View): AccessibilityNodeInfo = AccessibilityNodeInfo.obtain(view)

/** Creates the node of a part of a view, which has a number of its own. */
internal fun newNode(view: View, id: Int): AccessibilityNodeInfo =
    AccessibilityNodeInfo.obtain(view, id)

/** Creates an event of one of the types in [AccessibilityEvent]. */
internal fun newEvent(type: Int): AccessibilityEvent = AccessibilityEvent.obtain(type)

/** Describes a list or a table. */
internal fun newCollection(rows: Int, columns: Int, isHierarchical: Boolean): CollectionInfo =
    CollectionInfo.obtain(rows, columns, isHierarchical)

/** Describes the place of an item in its list or of a cell in its table. */
internal fun newItem(row: Int, column: Int, isHeading: Boolean): CollectionItemInfo =
    CollectionItemInfo.obtain(row, 1, column, 1, isHeading)
