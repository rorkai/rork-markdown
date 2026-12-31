package com.rork.markdown.touch

import android.graphics.PointF
import android.net.Uri
import android.util.TypedValue
import android.view.ContextMenu
import android.view.ContextThemeWrapper
import android.view.Menu
import android.view.View
import android.view.WindowManager
import android.widget.TextView
import com.rork.markdown.MarkdownView
import com.rork.markdown.R
import com.rork.markdown.core.CoreLibrary
import com.rork.markdown.drawing.themeColor
import com.rork.markdown.selection.copyText

/**
 * A link that the reader wants the menu of.
 *
 * @property place The point of the view that the finger or the mouse pressed, or `null` for a screen
 *   reader.
 * @property isMouse Whether a mouse pressed it.
 */
internal class LinkPress(
    val destination: String,
    val place: PointF? = null,
    val isMouse: Boolean = false,
)

/**
 * The menu of a link, which a long press, a right click and a screen reader open.
 *
 * It is the context menu of the view, so the app and the views around this one can add entries. It
 * opens as a dialog with the address above the entries. The menu that Android shows beside the
 * finger has a single line for a title and cuts off its end, where the host tells who owns the page.
 */
internal class LinkMenu(private val view: MarkdownView, private val taps: TextTaps) {
    private var opened: LinkPress? = null

    /** The link that a menu would belong to now, or `null` without one. */
    private val link: LinkPress?
        get() = opened ?: taps.pressedLink

    /** What the listener of the app gets for the menu of a link. */
    val info: MarkdownView.LinkContextMenuInfo?
        get() = link?.let { MarkdownView.LinkContextMenuInfo(Uri.parse(it.destination)) }

    /** Opens the menu of a link, and returns whether it shows. */
    fun open(link: LinkPress): Boolean {
        opened = link
        return view.showContextMenu().also { opened = null }
    }

    /**
     * Adds the entries for a link to a menu, and returns whether the menu belongs to a link.
     *
     * A long press on other text selects a word, so the menu has an entry that selects the link.
     */
    fun addTo(menu: ContextMenu): Boolean {
        val link = link ?: return false
        val destination = link.destination
        menu.setHeaderView(header(destination))
        menu.add(R.id.markdown_open_link, R.string.markdown_open_link) {
            taps.openLink(destination)
        }
        menu.add(R.id.markdown_copy_link, R.string.markdown_copy_link) {
            view.context.copyText(destination, html = null)
        }
        menu.add(R.id.markdown_share_link, R.string.markdown_share_link) {
            view.context.shareLink(destination)
        }
        if (link.place != null && view.textSelection.canSelect) {
            menu.add(R.id.markdown_select_link, android.R.string.selectTextMode) {
                if (taps.isOn(link)) view.textSelection.select(link.place, link.isMouse)
            }
        }
        return true
    }

    private fun Menu.add(id: Int, title: Int, command: () -> Unit) {
        add(Menu.NONE, id, Menu.NONE, title).setOnMenuItemClickListener {
            command()
            true
        }
    }

    /** Creates the view that shows the whole address in as many lines as it needs. */
    private fun header(destination: String): View {
        val theme = TypedValue()
        view.context.theme.resolveAttribute(android.R.attr.alertDialogTheme, theme, true)
        val context = ContextThemeWrapper(view.context, theme.resourceId)
        val header = TextView(context)
        val address = CoreLibrary.shownAddress(destination.encodeToByteArray())
        header.text = address.decodeToString()
        header.setTextColor(context.themeColor(android.R.attr.textColorPrimary))
        val density = view.resources.displayMetrics.density
        val (side, top, bottom) = listOf(SIDE, TOP, BOTTOM).map { (it * density).toInt() }
        header.setPadding(side, top, side, bottom)
        header.addOnAttachStateChangeListener(WindowName(header.text))
        return header
    }

    private companion object {
        /** The space around the address in dp, as Material dialogs have it beside and above a title. */
        const val SIDE = 24
        const val TOP = 20
        const val BOTTOM = 4
    }
}

/**
 * Names the window of a dialog after its header, once the window shows.
 *
 * Android gives the dialog of a context menu no name when the menu has a header of its own. A screen
 * reader then reads a technical name, such as `AtchDlg:com.example.app`.
 */
private class WindowName(private val name: CharSequence) : View.OnAttachStateChangeListener {
    override fun onViewAttachedToWindow(header: View) {
        val window = header.rootView
        val parameters = window.layoutParams as? WindowManager.LayoutParams ?: return
        parameters.title = name
        header.context.getSystemService(WindowManager::class.java)
            .updateViewLayout(window, parameters)
    }

    override fun onViewDetachedFromWindow(header: View) {}
}
