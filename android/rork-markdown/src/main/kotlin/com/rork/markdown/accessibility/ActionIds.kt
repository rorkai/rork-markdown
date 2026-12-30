package com.rork.markdown.accessibility

import com.rork.markdown.MarkdownSelectionAction
import com.rork.markdown.R

/**
 * The ids by which a screen reader names the actions that an app adds to its text.
 *
 * TalkBack takes only the ids of resources, so their number is fixed. A screen reader can hold an
 * id while the app changes its list. An action keeps its id as long as the list has its title, and
 * a new title takes the id that was free for the longest time. There are twice as many ids as
 * actions, so an id that the app took away names no action until [MOST_ACTIONS] other titles came.
 * A reader who chooses it in the meantime runs nothing instead of another action.
 */
internal class ActionIds {
    private val free = ArrayDeque(ALL)

    /** The titles of the first [MOST_ACTIONS] actions. */
    var titles = emptyList<String>()
        private set

    /** The id of each of the [titles]. */
    var ids = emptyList<Int>()
        private set

    /** Gives each action an id, and returns whether the titles changed. */
    fun follow(actions: List<MarkdownSelectionAction>): Boolean {
        val next = actions.take(MOST_ACTIONS).map { it.title }
        if (next == titles) return false
        val earlier = titles.zip(ids).toMutableList()
        val kept =
            next.map { title -> earlier.find { it.first == title }?.also(earlier::remove)?.second }
        ids = kept.map { it ?: free.removeFirst() }
        free += earlier.map { it.second }
        titles = next
        return true
    }

    companion object {
        /** How many actions have an id. */
        const val MOST_ACTIONS = 16

        private val ALL =
            listOf(
                R.id.markdown_action_1, R.id.markdown_action_2, R.id.markdown_action_3,
                R.id.markdown_action_4, R.id.markdown_action_5, R.id.markdown_action_6,
                R.id.markdown_action_7, R.id.markdown_action_8, R.id.markdown_action_9,
                R.id.markdown_action_10, R.id.markdown_action_11, R.id.markdown_action_12,
                R.id.markdown_action_13, R.id.markdown_action_14, R.id.markdown_action_15,
                R.id.markdown_action_16, R.id.markdown_action_17, R.id.markdown_action_18,
                R.id.markdown_action_19, R.id.markdown_action_20, R.id.markdown_action_21,
                R.id.markdown_action_22, R.id.markdown_action_23, R.id.markdown_action_24,
                R.id.markdown_action_25, R.id.markdown_action_26, R.id.markdown_action_27,
                R.id.markdown_action_28, R.id.markdown_action_29, R.id.markdown_action_30,
                R.id.markdown_action_31, R.id.markdown_action_32,
            )
    }
}
