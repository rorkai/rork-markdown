package com.rork.markdown.views

/**
 * The code that a view of the app lacks while its block still arrives.
 *
 * `Document::new_code` in `crates/rork-markdown-android/src/document/views.rs` describes the bytes.
 */
internal class NewCode(bytes: ByteArray) {
    /** Whether the code follows what the view has, and otherwise takes its place. */
    val isAdded = bytes[0] != 0.toByte()

    val text = bytes.decodeToString(startIndex = 1)
}
