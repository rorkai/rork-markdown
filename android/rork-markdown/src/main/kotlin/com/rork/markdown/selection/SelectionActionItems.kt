package com.rork.markdown.selection

import android.view.Menu
import android.view.MenuItem
import com.rork.markdown.MarkdownSelectionAction

/**
 * The entries of a menu for the actions of an app, which can change while the menu is open, and below
 * them those of other apps, which stay the same.
 *
 * An entry knows only the place of its action in the list. The app can therefore pass new actions at
 * any time, and only a new title changes the menu.
 *
 * @param otherActions The actions of other apps, which get the selected text.
 * @param prepare Gets each new entry.
 */
internal class SelectionActionItems(
    private val menu: Menu,
    private val otherActions: List<MarkdownSelectionAction>,
    private val prepare: (MenuItem) -> Unit = {},
) {
    private var titles = emptyList<String>()

    /**
     * The id of each entry, which no other entry of the menu has or had.
     *
     * Android finds the entry of a button by its id where the system draws the toolbar. The ids are
     * negative, because apps count the ids of their own entries from [Menu.FIRST], and so does
     * `View.generateViewId`.
     */
    private val ids = ArrayList<Int>()
    private var nextId = -1

    /**
     * Gives each action an entry with its title, and returns whether the menu changed.
     *
     * Those of other apps get one only if [canShare] is `true`.
     *
     * An action with another title gets a new entry. Android keeps the entries that a toolbar shows
     * and compares them with those of the menu, so it would not see a new title of the same entry.
     */
    fun follow(actions: List<MarkdownSelectionAction>, canShare: Boolean): Boolean {
        val next = (if (canShare) actions + otherActions else actions).map { it.title }
        if (next == titles) return false
        for ((index, title) in next.withIndex()) {
            if (title == titles.getOrNull(index)) continue
            val id = nextId--
            prepare(menu.add(Menu.NONE, id, FIRST_ORDER + index, title))
            if (index < ids.size) menu.removeItem(ids.set(index, id)) else ids += id
        }
        while (ids.size > next.size) menu.removeItem(ids.removeAt(ids.lastIndex))
        titles = next
        return true
    }

    /**
     * Returns the action of an entry, or `null` for any other entry of the menu.
     *
     * @param actions The newest actions of the app.
     */
    fun action(item: MenuItem, actions: List<MarkdownSelectionAction>): MarkdownSelectionAction? =
        (actions + otherActions).getOrNull(ids.indexOf(item.itemId))

    private companion object {
        /** The order of the first entry, which comes after those of the view. */
        const val FIRST_ORDER = 3
    }
}
