//! The export that writes a selection as Markdown or as HTML.

use std::mem::MaybeUninit;
use std::ptr;

use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::excerpt;

use crate::content::RmdTextElement;
use crate::layout::values;
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdBuffer, RmdStatus, clear, guarded,
    panic_if_selected,
};

/// A format that `rmd_text_elements_export` writes.
pub type RmdExportFormat = u32;

/// Markdown that shows the selection as the document does.
///
/// Its blocks have an empty line between them, and none follows the last one.
pub const RMD_EXPORT_MARKDOWN: RmdExportFormat = 0_u32;

/// HTML for apps that paste text with its formatting, without a document around it.
///
/// It names no typeface and no color. It is empty when the selection has no formatting, because
/// plain text then pastes the same.
pub const RMD_EXPORT_HTML: RmdExportFormat = 1_u32;

/// Writes the selected part of a document as Markdown or as HTML.
///
/// `elements` holds each element that the selection touches, in the order of the document. The
/// first element of a table or a code block comes with the others of its block even if the
/// selection does not touch it, because only that element holds the header row or the language.
/// `start` and `end` are the UTF-16 offsets of the selection in the source text, which includes
/// `start` and not `end`. It holds the marker of a list item if it holds the start of the item. An
/// offset inside a grapheme cluster splits the cluster, so the host moves it to an edge first.
///
/// A selection inside a single block leaves out the lists, quotes and tables around it that it does
/// not need. A formula comes whole. `format` is `RMD_EXPORT_MARKDOWN` or `RMD_EXPORT_HTML`. The
/// buffer holds UTF-8, and it is empty when the selection holds no text.
///
/// On `RMD_OK`, `*out_buffer` holds a buffer that the caller owns and frees with `rmd_buffer_free`.
/// A null element, a null argument, another format and a `start` after `end` return
/// `RMD_INVALID_ARGUMENT`, but `elements` may be null if `element_count` is 0. A panic leaves
/// `*out_buffer` null. The call borrows the elements only while it runs, and several threads may
/// call it with the same elements at once.
///
/// # Safety
///
/// `elements` points to `element_count` pointers that nothing changes during the call, unless
/// `element_count` is 0. Each of them is null or an element from `rmd_document_content_element`
/// that has not been freed. `out_buffer` is null or points to aligned storage for a pointer, which
/// may be uninitialized and is not a part of `elements`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_text_elements_export(
    elements: *const *const RmdTextElement,
    element_count: usize,
    start: u32,
    end: u32,
    format: RmdExportFormat,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        // SAFETY: The caller guarantees that `elements` points to `element_count` pointers.
        let elements = unsafe { values(elements, element_count) };
        let (Some(elements), Some(out_buffer)) = (elements, out_buffer) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that each pointer is null or an element that nothing frees
        // during the call.
        let elements = elements.iter().map(|element| unsafe { element.as_ref() });
        let elements: Option<Vec<&TextElement>> = elements
            .map(|element| element.map(RmdTextElement::element))
            .collect();
        let Some(elements) = elements.filter(|_| start <= end) else {
            return RMD_INVALID_ARGUMENT;
        };
        let write = match format {
            RMD_EXPORT_MARKDOWN => {
                |elements: &[&TextElement], range: &_| excerpt::markdown(elements, range, false)
            }
            RMD_EXPORT_HTML => |elements: &[&TextElement], range: &_| {
                excerpt::html(elements, range, false).unwrap_or_default()
            },
            _ => return RMD_INVALID_ARGUMENT,
        };
        panic_if_selected(Function::TextElementsExport);
        let buffer = RmdBuffer::new(write(&elements, &(start..end)));
        *out_buffer = Box::into_raw(Box::new(buffer));
        RMD_OK
    })
}
