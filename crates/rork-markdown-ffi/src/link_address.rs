//! The export that writes the address of a link for the menu of the link.

use std::mem::MaybeUninit;
use std::ptr;

use rork_markdown_layout::link_address;

use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdBuffer, RmdStatus, clear, guarded, input,
    panic_if_selected,
};

/// Writes the text that tells the reader where a link goes before they open it.
///
/// `address` holds `length` bytes of UTF-8 and is the address that the host opens. A host that turns
/// the destination of a link into an address of the system passes that one, because the system can
/// find another server in it than a browser does. Bytes that are not UTF-8 read as U+FFFD.
///
/// The text leaves out a user name and a password. A long address loses its end but not its server,
/// and a server of more than 120 characters loses its start. The text begins with U+2066 and ends
/// with U+2069, so it reads from left to right wherever it stands. It is UTF-8.
///
/// On `RMD_OK`, `*out_buffer` holds a buffer that the caller owns and frees with `rmd_buffer_free`.
/// `address` may be null when `length` is 0. A null `out_buffer` and a null `address` with another
/// length return `RMD_INVALID_ARGUMENT`. A panic leaves `*out_buffer` null. The call reads `address`
/// only while it runs, and several threads may call it at once.
///
/// # Safety
///
/// `address` points to `length` readable bytes unless `length` is 0. `out_buffer` is null or points
/// to aligned storage for a pointer, which may be uninitialized and is not a part of `address`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_shown_address(
    address: *const u8,
    length: usize,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        // SAFETY: The caller guarantees that `address` points to `length` readable bytes unless
        // `length` is 0, and `input` checks the null pointer.
        let address = unsafe { input(address, length) };
        let (Some(address), Some(out_buffer)) = (address, out_buffer) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::ShownAddress);
        let shown = link_address::shown_address(&String::from_utf8_lossy(address));
        *out_buffer = Box::into_raw(Box::new(RmdBuffer::new(shown)));
        RMD_OK
    })
}
