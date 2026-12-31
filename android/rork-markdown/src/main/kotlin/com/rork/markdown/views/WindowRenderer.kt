package com.rork.markdown.views

import com.rork.markdown.InternalMarkdownApi

/**
 * A renderer whose views can only be measured in a window, such as those of Jetpack Compose.
 *
 * A text without a window shows the built-in block in place of such a view.
 *
 * @suppress
 */
@InternalMarkdownApi
public interface WindowRenderer
