package com.rork.markdown.selection

import android.graphics.Rect
import android.view.ActionMode
import android.view.Menu
import android.view.MenuItem
import android.view.View
import com.rork.markdown.MarkdownSelectionAction
import com.rork.markdown.R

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

        /**
         * Whether a copy has any text, which one of a thematic break does not. The toolbar then has
         * only "Select all", also when everything is selected, so that it is never empty.
         */
        val hasTextToCopy: Boolean

        /** Whether the text can go to another app, for which it can be too long. */
        val canShare: Boolean

        /** The entries that the app adds. */
        val actions: List<MarkdownSelectionAction>

        /**
         * Puts where the selection and its handles show in the view into [frame], which is a place
         * outside the view when none of the selection shows.
         */
        fun frame(frame: Rect)

        fun copy()

        fun share()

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

        /** The commands that the toolbar hides, which are not those that the app hid. */
        private val hidden = HashSet<Int>()

        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
            mode.title = null
            mode.subtitle = null
            mode.titleOptionalHint = true
            menu.add(Menu.NONE, android.R.id.copy, 0, android.R.string.copy)
                .setShowAsAction(MenuItem.SHOW_AS_ACTION_ALWAYS)
            menu.add(Menu.NONE, android.R.id.shareText, 1, R.string.markdown_share)
                .setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM)
            menu.add(Menu.NONE, android.R.id.selectAll, 2, android.R.string.selectAll)
                .setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM)
            items =
                SelectionActionItems(menu, view.context.actionsOfOtherApps()).apply {
                    follow(selection.actions, selection.canShare)
                }
            return custom?.onCreateActionMode(mode, menu) ?: true
        }

        override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean {
            val all = menu.findItem(android.R.id.selectAll)
            heldEverything = selection.holdsEverything
            val hasText = selection.hasTextToCopy
            val canSelectMore = !heldEverything || !hasText
            val offersOther = all != null && all.isVisible != canSelectMore
            all?.isVisible = canSelectMore
            val canShare = selection.canShare
            val offersCopy = offer(android.R.id.copy, hasText, menu)
            val offersShare = offer(android.R.id.shareText, canShare, menu)
            val actions = if (hasText) selection.actions else emptyList()
            val hasNewTitles = items?.follow(actions, canShare) == true
            val hasChanged = offersOther || offersCopy || offersShare || hasNewTitles
            return (custom?.onPrepareActionMode(mode, menu) ?: false) || hasChanged
        }

        /**
         * Shows or hides a command, and returns whether that changed.
         *
         * It shows a command only where it hid it before, because the app can have hidden it too.
         */
        private fun offer(id: Int, isOffered: Boolean, menu: Menu): Boolean {
            if (id in hidden != isOffered) return false
            val item = menu.findItem(id) ?: return false
            if (item.isVisible == isOffered) return false
            if (isOffered) hidden -= id else hidden += id
            item.isVisible = isOffered
            return true
        }

        override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
            if (custom?.onActionItemClicked(mode, item) == true) return true
            when (item.itemId) {
                android.R.id.copy -> selection.copy()
                android.R.id.shareText -> selection.share()
                android.R.id.selectAll -> selection.selectAll()
                else -> selection.run(items?.action(item, selection.actions) ?: return false)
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
