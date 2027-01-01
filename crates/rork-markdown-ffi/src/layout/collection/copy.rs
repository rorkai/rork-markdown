//! The exports that join the texts of the selected items for the clipboard.

use std::cell::RefCell;
use std::mem::{self, MaybeUninit};
use std::{ptr, slice};

use rork_markdown_layout::collection::CopiedItems;

use super::super::document::RmdDocumentLayout;
use super::RmdDocumentSelection;
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RMD_RECURSIVE_CALL, RmdBuffer, RmdStatus,
    clear, guarded, panic_if_selected,
};

/// A format that `rmd_copied_items_export` writes.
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

/// The text as a reader sees it, without its formatting.
pub const RMD_EXPORT_PLAIN_TEXT: RmdExportFormat = 2_u32;

/// The selected text of one or more items for the clipboard.
///
/// Create one with `rmd_copied_items_create`, add the items of the selection from top to bottom,
/// write it in each format and free it with `rmd_copied_items_free`. It keeps the text of its
/// moment, also after the documents changed. Its calls may run on any thread, but only one at a
/// time.
#[derive(Debug, Default)]
pub struct RmdCopiedItems {
    pub(crate) items: RefCell<CopiedItems>,
}

/// Creates a copy without items.
///
/// On `RMD_OK`, `*out_copy` holds a copy that the caller owns and frees with
/// `rmd_copied_items_free`. The call returns `RMD_INVALID_ARGUMENT` when `out_copy` is null. Any
/// other status than `RMD_OK` leaves `*out_copy` null.
///
/// # Safety
///
/// `out_copy` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_copied_items_create(
    out_copy: Option<&mut MaybeUninit<*mut RmdCopiedItems>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_copy) = clear(out_copy, ptr::null_mut()) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::CopiedItemsCreate);
        *out_copy = Box::into_raw(Box::default());
        RMD_OK
    })
}

/// Frees a copy and sets the caller's pointer to null.
///
/// A null `copy` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. During another call on the copy, such as from a callback of a document whose text
/// it takes, the call returns `RMD_RECURSIVE_CALL` and leaves the copy and the pointer as they are.
///
/// # Safety
///
/// `copy` is null or points to a null pointer or to a copy from `rmd_copied_items_create` that no
/// other thread uses and nothing else frees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_copied_items_free(
    copy: Option<&mut *mut RmdCopiedItems>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = copy else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that the pointer is null or from this library and that
        // nothing has freed the copy. A call that runs now has only a shared reference too.
        let copy = unsafe { slot.as_ref() };
        if copy.is_some_and(|copy| copy.items.try_borrow_mut().is_err()) {
            return RMD_RECURSIVE_CALL;
        }
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that the pointer is from this library and that nothing
            // else frees the copy, and no call on it runs.
            let _freed = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::CopiedItemsFree);
        }
        RMD_OK
    })
}

/// Adds the selected part of a document.
///
/// The core builds the text of an element again that holds an end of the selection, and asks the
/// callbacks of the document for it. It builds that of the elements between them without the
/// callbacks, once `rmd_copied_items_export` writes the copy for the first time. So a document that is
/// selected whole costs little here, and one that is not laid out has all of its text too.
///
/// The call returns `RMD_INVALID_ARGUMENT` for a null argument, `RMD_RECURSIVE_CALL` while a call on
/// the document or the copy runs, and `RMD_POISONED` when an earlier call on the document panicked.
/// Any other status than `RMD_OK` leaves the copy as it was.
///
/// # Safety
///
/// `copy` is null or a copy from `rmd_copied_items_create`, and `document` is null or a layout from
/// `rmd_document_layout_create`. No other thread uses either of them. `selection` is null or points
/// to a readable selection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_copied_items_push_document(
    copy: Option<&RmdCopiedItems>,
    document: Option<&RmdDocumentLayout>,
    selection: Option<&RmdDocumentSelection>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let (Some(copy), Some(document), Some(selection)) = (copy, document, selection) else {
            return RMD_INVALID_ARGUMENT;
        };
        let Ok(mut items) = copy.items.try_borrow_mut() else {
            return RMD_RECURSIVE_CALL;
        };
        match document.copied(Function::CopiedItemsPushDocument, &selection.into()) {
            Ok(text) => {
                items.push_document(text);
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Adds the text that stands for a view of the app, which is UTF-8.
///
/// Bytes that are no UTF-8 show as replacement characters. The call returns `RMD_INVALID_ARGUMENT`
/// when `copy` is null and when `text` is null with a nonzero `length`, and `RMD_RECURSIVE_CALL`
/// while another call on the copy runs.
///
/// # Safety
///
/// `copy` is null or a copy from `rmd_copied_items_create` that no other thread uses. `text` points
/// to `length` readable bytes unless `length` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_copied_items_push_view(
    copy: Option<&RmdCopiedItems>,
    text: *const u8,
    length: usize,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(copy) = copy.filter(|_| length == 0 || !text.is_null()) else {
            return RMD_INVALID_ARGUMENT;
        };
        let text = if length == 0 {
            &[]
        } else {
            // SAFETY: The caller guarantees that `text` points to `length` readable bytes that
            // nothing changes during the call.
            unsafe { slice::from_raw_parts(text, length) }
        };
        let Ok(mut items) = copy.items.try_borrow_mut() else {
            return RMD_RECURSIVE_CALL;
        };
        panic_if_selected(Function::CopiedItemsPushView);
        items.push_view(String::from_utf8_lossy(text));
        RMD_OK
    })
}

/// Tells whether the copy has any text, which one of a thematic break or of empty code does not.
///
/// Without text, `rmd_copied_items_export` writes nothing in any format. The answer costs little,
/// because the search ends at the first text.
///
/// The call returns `RMD_INVALID_ARGUMENT` for a null argument and `RMD_RECURSIVE_CALL` while
/// another call on the copy runs. Any other status than `RMD_OK` leaves `*out_has_text` false.
///
/// # Safety
///
/// `copy` is null or a copy from `rmd_copied_items_create` that no other thread uses. `out_has_text`
/// is null or points to storage for a `bool`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_copied_items_has_text(
    copy: Option<&RmdCopiedItems>,
    out_has_text: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_has_text = clear(out_has_text, false);
        let (Some(copy), Some(out_has_text)) = (copy, out_has_text) else {
            return RMD_INVALID_ARGUMENT;
        };
        let Ok(items) = copy.items.try_borrow() else {
            return RMD_RECURSIVE_CALL;
        };
        panic_if_selected(Function::CopiedItemsHasText);
        *out_has_text = items.has_text();
        RMD_OK
    })
}

/// Writes the copy in a format.
///
/// `format` is `RMD_EXPORT_MARKDOWN`, `RMD_EXPORT_HTML` or `RMD_EXPORT_PLAIN_TEXT`. An empty line
/// stands between two items in Markdown and plain text. HTML is empty when the text has no
/// formatting.
///
/// On `RMD_OK`, `*out_buffer` holds a buffer of UTF-8 that the caller owns and frees with
/// `rmd_buffer_free`. A null argument and another format return `RMD_INVALID_ARGUMENT`, and a call
/// while another one on the copy runs returns `RMD_RECURSIVE_CALL`. Any other status than `RMD_OK`
/// leaves `*out_buffer` null.
///
/// # Safety
///
/// `copy` is null or a copy from `rmd_copied_items_create` that no other thread uses. `out_buffer` is
/// null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_copied_items_export(
    copy: Option<&RmdCopiedItems>,
    format: RmdExportFormat,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        let (Some(copy), Some(out_buffer)) = (copy, out_buffer) else {
            return RMD_INVALID_ARGUMENT;
        };
        let Ok(items) = copy.items.try_borrow() else {
            return RMD_RECURSIVE_CALL;
        };
        panic_if_selected(Function::CopiedItemsExport);
        let text = match format {
            RMD_EXPORT_MARKDOWN => items.markdown(),
            RMD_EXPORT_HTML => items.html().unwrap_or_default(),
            RMD_EXPORT_PLAIN_TEXT => items.plain_text(),
            _ => return RMD_INVALID_ARGUMENT,
        };
        *out_buffer = Box::into_raw(Box::new(RmdBuffer::new(text)));
        RMD_OK
    })
}
