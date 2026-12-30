package com.rork.markdown.selection

import android.graphics.Rect
import android.view.ActionMode
import android.view.Menu
import android.view.MenuItem
import android.view.View
import com.rork.markdown.MarkdownSelectionAction

/**
 * The floating toolbar beside a selection.
 *
 * An app can change it with the callback that it gives to the view, as in a `TextView`.
 */
internal class SelectionToolbar(private val view: View, private val selection: Selection) {
    /** The selection as the toolbar needs it. */
    interface Selection {
        /** Whether all of the text is selected, so that there is nothing more to select. */
        val holdsEverything: Boolean

        /** The entries that the app adds. */
        val actions: List<MarkdownSelectionAction>

        /**
         * Puts where the selection and its handles show in the view into [frame], which is a place
         * outside the view when none of the selection shows.
         */
        fun frame(frame: Rect)

        fun copy()

        fun selectAll()

        /** Ends the selection and runs an action with it. */
        fun run(action: MarkdownSelectionAction)

        /** Runs when the reader or the app closed the toolbar, which ends the selection. */
        fun onToolbarClosed()
    }

    /** What the app wants to change, or `null` for the usual commands. */
    var callback: ActionMode.Callback? = null
    private var mode: ActionMode? = null

    /** Whether it is there, also while a finger that moves hides it. */
    val isOpen: Boolean
        get() = mode != null

    /** Whether everything was selected when the toolbar got its commands. */
    private var heldEverything = false

    fun show() {
        val mode = mode
        if (mode != null) {
            mode.hide(0)
            mode.invalidate()
            mode.invalidateContentRect()
        } else {
            this.mode = view.startActionMode(Actions(callback), ActionMode.TYPE_FLOATING)
        }
    }

    /** Hides the toolbar while a finger changes the selection, for as long as Android allows. */
    fun hide() {
        mode?.hide(ActionMode.DEFAULT_HIDE_DURATION.toLong())
    }

    /** Follows the titles of [Selection.actions], and leaves a toolbar without a new title alone. */
    fun followActions() {
        mode?.invalidate()
    }

    /** Moves the toolbar with the text, and offers to select all when text arrived. */
    fun follow() {
        val mode = mode ?: return
        if (selection.holdsEverything != heldEverything) mode.invalidate()
        mode.invalidateContentRect()
    }

    /** Closes the toolbar for a selection that ended by itself. */
    fun close() {
        val closed = mode ?: return
        mode = null
        closed.finish()
    }

    private inner class Actions(private val custom: ActionMode.Callback?) : ActionMode.Callback2() {
        private var items: SelectionActionItems? = null

        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
            mode.title = null
            mode.subtitle = null
            mode.titleOptionalHint = true
            menu.add(Menu.NONE, android.R.id.copy, 0, android.R.string.copy)
                .setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS)
            menu.add(Menu.NONE, android.R.id.selectAll, 1, android.R.string.selectAll)
                .setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM)
            items = SelectionActionItems(menu).apply { follow(selection.actions) }
            return custom?.onCreateActionMode(mode, menu) ?: true
        }

        override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean {
            val all = menu.findItem(android.R.id.selectAll)
            heldEverything = selection.holdsEverything
            val canSelectMore = !heldEverything
            val offersOther = all != null && all.isVisible != canSelectMore
            all?.isVisible = canSelectMore
            val hasNewTitles = items?.follow(selection.actions) == true
            return (custom?.onPrepareActionMode(mode, menu) ?: false) || offersOther || hasNewTitles
        }

        override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
            if (custom?.onActionItemClicked(mode, item) == true) return true
            when (item.itemId) {
                android.R.id.copy -> selection.copy()
                android.R.id.selectAll -> selection.selectAll()
                else -> {
                    val index = items?.indexOf(item) ?: return false
                    selection.run(selection.actions.getOrNull(index) ?: return false)
                }
            }
            return true
        }

        override fun onDestroyActionMode(mode: ActionMode) {
            custom?.onDestroyActionMode(mode)
            if (this@SelectionToolbar.mode !== mode) return
            this@SelectionToolbar.mode = null
            selection.onToolbarClosed()
        }

        override fun onGetContentRect(mode: ActionMode, view: View, outRect: Rect) =
            selection.frame(outRect)
    }
}
