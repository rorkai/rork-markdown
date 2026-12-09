//! The C ABI of the rork-markdown core.
//!
//! A host app creates a parser, appends the UTF-8 text of a streamed reply as it arrives and
//! applies the patches that the parser returns. Every patch and every export comes back in a
//! buffer that owns its bytes until the host releases it.
//!
//! Every export except `rmd_abi_version` returns a status code. Before an export does anything
//! else, it sets each output pointer and length to null or zero, so an output the call did not
//! produce is always empty. `rmd_buffer_release` and `rmd_free` take the address of the caller's
//! pointer instead, and they set that pointer to null. The byte array that a caller passes to
//! `rmd_last_error` is written only when the whole message fits.
//!
//! Each export catches a panic inside itself and returns `RMD_PANIC` with empty outputs, so a
//! panic never unwinds into the caller. A parser is not thread-safe. The host calls it from one
//! thread at a time.
//!
//! The parser itself is not built yet. Until it is, `rmd_create` and the exports that need a
//! parser check their arguments and then return `RMD_UNSUPPORTED`.

use std::any::Any;
use std::mem::MaybeUninit;
use std::panic::{self, AssertUnwindSafe};
use std::ptr;

/// A status code that every export except `rmd_abi_version` returns.
pub type RmdStatus = u32;

/// The call succeeded and its outputs are set.
pub const RMD_OK: RmdStatus = 0_u32;

/// Nothing visible changed. No buffer comes back, and the revision stays the same.
pub const RMD_NO_CHANGE: RmdStatus = 1_u32;

/// A buffer from this parser is still out. The parser is unchanged, and the call's outputs are
/// empty.
pub const RMD_BUSY: RmdStatus = 2_u32;

/// An argument is invalid, such as a null pointer where a call needs a value. Each export lists
/// its other invalid cases. The parser is unchanged, and the call's output pointers and lengths
/// are empty.
pub const RMD_INVALID: RmdStatus = 3_u32;

/// The parser already served a snapshot at its current revision.
pub const RMD_SNAPSHOT_SERVED: RmdStatus = 4_u32;

/// An earlier panic poisoned the parser.
///
/// Every later call on the parser returns this, except `rmd_last_error` and `rmd_free`.
pub const RMD_POISONED: RmdStatus = 5_u32;

/// The call caught a panic, and its outputs are empty.
pub const RMD_PANIC: RmdStatus = 6_u32;

/// This build does not implement the export or the option.
pub const RMD_UNSUPPORTED: RmdStatus = 7_u32;

/// The version of this C ABI, which `rmd_abi_version` returns.
///
/// The version changes whenever an export's signature or meaning changes. It is never 0, because
/// `rmd_abi_version` returns 0 only when it fails.
pub const RMD_ABI_VERSION: u32 = 1_u32;

/// The export format for the plain text that a reader sees.
pub const RMD_EXPORT_PLAIN_TEXT: u32 = 0_u32;

/// The export format for HTML that escapes all text and attributes and leaves out raw HTML.
pub const RMD_EXPORT_HTML: u32 = 1_u32;

/// A streaming parser for one reply.
///
/// Create one with `rmd_create` and destroy it with `rmd_free`. The host never reads its fields.
pub struct RmdParser {
    _private: (),
}

/// Bytes that a parser returns, such as a patch or an export.
///
/// The buffer owns its bytes. Read them with `rmd_buffer_bytes` and release the buffer with
/// `rmd_buffer_release`.
pub struct RmdBuffer {
    bytes: Box<[u8]>,
}

/// Returns the version of this C ABI.
///
/// A host compares the result with the `RMD_ABI_VERSION` of the header it was built with, once
/// before it creates a parser. A result of 0 means the call failed, and the host treats the core
/// as incompatible.
#[unsafe(no_mangle)]
pub extern "C" fn rmd_abi_version() -> u32 {
    guarded(0, || RMD_ABI_VERSION)
}

/// Creates a parser at generation 1.
///
/// No option flags are defined yet, so `flags` must be 0. A flag that this build does not know
/// returns `RMD_UNSUPPORTED`. A null `out_parser` returns `RMD_INVALID`.
///
/// This build has no parser yet. Until the parser lands, a call with a valid `out_parser` returns
/// `RMD_UNSUPPORTED` for every value of `flags` and leaves `out_parser` null.
///
/// # Safety
///
/// `out_parser` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_create(
    flags: u32,
    out_parser: Option<&mut MaybeUninit<*mut RmdParser>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        if clear(out_parser, ptr::null_mut()).is_none() {
            return RMD_INVALID;
        }
        if flags != 0 {
            return RMD_UNSUPPORTED;
        }
        RMD_UNSUPPORTED
    })
}

/// Appends UTF-8 bytes to the reply and returns a patch for what changed.
///
/// An append that changes nothing visible, including an empty one, returns `RMD_NO_CHANGE` and no
/// buffer. `bytes` may be null when `len` is 0. An append after `rmd_finish` returns
/// `RMD_INVALID`.
///
/// The bytes may end inside a UTF-8 sequence or between a CR and an LF. The parser keeps those
/// trailing bytes, at most three, until the next append or the finish, so the host passes each
/// transport chunk as it arrives. Malformed UTF-8 does not fail the call. Each maximal invalid
/// subpart reads as U+FFFD, and the patch flags that it replaced input.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_create` that no other thread is using. `bytes` points
/// to `len` readable bytes unless `len` is 0. `out_buffer` is null or points to aligned storage
/// for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_append(
    parser: Option<&mut RmdParser>,
    bytes: *const u8,
    len: usize,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        if parser.is_none() || out_buffer.is_none() || (bytes.is_null() && len > 0) {
            return RMD_INVALID;
        }
        RMD_UNSUPPORTED
    })
}

/// Ends the reply and returns a patch that resolves every marker the parser still withholds.
///
/// After this call, the visible model equals a fresh parse of the whole reply. If an input limit
/// tripped earlier, the text it covers keeps the plain-text form that earlier patches gave it, and
/// the rest of the reply follows a fresh parse. A finish that changes nothing visible returns
/// `RMD_NO_CHANGE`.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_create` that no other thread is using. `out_buffer` is
/// null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_finish(
    parser: Option<&mut RmdParser>,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        if parser.is_none() || out_buffer.is_none() {
            return RMD_INVALID;
        }
        RMD_UNSUPPORTED
    })
}

/// Replaces the reply with a full text under a newer generation.
///
/// The result is a full replacement for `generation`. The parser frees the old generation before
/// it allocates for the new one. A generation that is not newer than the parser's returns
/// `RMD_INVALID`.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_create` that no other thread is using. `bytes` points
/// to `len` readable bytes unless `len` is 0. `out_buffer` is null or points to aligned storage
/// for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_reset(
    parser: Option<&mut RmdParser>,
    generation: u64,
    bytes: *const u8,
    len: usize,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        if parser.is_none()
            || out_buffer.is_none()
            || (bytes.is_null() && len > 0)
            || generation == 0
        {
            return RMD_INVALID;
        }
        RMD_UNSUPPORTED
    })
}

/// Returns a full replacement of the live generation at the parser's current revision.
///
/// A host asks for one when it finds a gap in the revisions it applied or rejects a patch. The
/// parser serves at most one snapshot per revision, so a second request without new input returns
/// `RMD_SNAPSHOT_SERVED`.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_create` that no other thread is using. `out_buffer` is
/// null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_snapshot(
    parser: Option<&mut RmdParser>,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        if parser.is_none() || out_buffer.is_none() {
            return RMD_INVALID;
        }
        RMD_UNSUPPORTED
    })
}

/// Exports a range of the reply as plain text or HTML.
///
/// `start` and `end` are UTF-16 offsets into the reply's source text. The range is half-open, so
/// it covers `start` up to but not including `end`, and an empty range exports nothing. If `start`
/// is greater than `end` or `end` is past the end of the source, the call returns `RMD_INVALID`.
/// An endpoint inside a grapheme cluster moves outward to the edge of that cluster, so an export
/// never splits one.
///
/// A host maps a selection to these offsets through the source map of each block it touches.
/// `format` is `RMD_EXPORT_PLAIN_TEXT` or `RMD_EXPORT_HTML`, and any other value returns
/// `RMD_INVALID`. The buffer holds UTF-8.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_create` that no other thread is using. `out_buffer` is
/// null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_export(
    parser: Option<&mut RmdParser>,
    start: u32,
    end: u32,
    format: u32,
    out_buffer: Option<&mut MaybeUninit<*mut RmdBuffer>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_buffer = clear(out_buffer, ptr::null_mut());
        if parser.is_none() || out_buffer.is_none() || start > end {
            return RMD_INVALID;
        }
        if format != RMD_EXPORT_PLAIN_TEXT && format != RMD_EXPORT_HTML {
            return RMD_INVALID;
        }
        RMD_UNSUPPORTED
    })
}

/// Returns a pointer to a buffer's bytes and their count.
///
/// The bytes stay valid and unchanged until the buffer is released.
///
/// # Safety
///
/// `buffer` is null or a buffer from this library that has not been released. `out_bytes` and
/// `out_len` are null or point to aligned storage for their types, which may be uninitialized.
/// The two outputs do not overlap, and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_buffer_bytes(
    buffer: Option<&RmdBuffer>,
    out_bytes: Option<&mut MaybeUninit<*const u8>>,
    out_len: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_bytes = clear(out_bytes, ptr::null());
        let out_len = clear(out_len, 0);
        let (Some(buffer), Some(out_bytes), Some(out_len)) = (buffer, out_bytes, out_len) else {
            return RMD_INVALID;
        };
        *out_bytes = buffer.bytes.as_ptr();
        *out_len = buffer.bytes.len();
        RMD_OK
    })
}

/// Releases a buffer and sets the caller's pointer to null.
///
/// If `buffer` itself is null, the call returns `RMD_INVALID`. If it points to a null pointer, the
/// call does nothing and returns `RMD_OK`, so releasing again through the same cleared pointer is
/// safe. If freeing the buffer panics, the call returns `RMD_PANIC` and the rest of the buffer
/// leaks.
///
/// # Safety
///
/// `buffer` is null or points to a pointer that is null or holds a buffer from this library. No
/// other thread is using that buffer, nothing else releases it, and no pointer from
/// `rmd_buffer_bytes` is read once the release begins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_buffer_release(buffer: Option<&mut *mut RmdBuffer>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = buffer else {
            return RMD_INVALID;
        };
        let raw = std::mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library,
            // that nothing else releases it and that nothing still reads its bytes. The caller's
            // pointer is already null.
            drop(unsafe { Box::from_raw(raw) });
        }
        RMD_OK
    })
}

/// Writes the message of the parser's last failure into a byte array that the caller owns.
///
/// The message is UTF-8 and has no terminating zero. The call writes it only if all of it fits in
/// `capacity` bytes, so the array never holds a partial message. Either way, `out_len` receives
/// the message's length in bytes. A caller can therefore call once with a `capacity` of 0 and then
/// again with an array of that length. This call works on a poisoned parser, and a parser without
/// a failure reports a length of 0.
///
/// # Safety
///
/// `parser` is null or a parser from `rmd_create` that no other thread is using. `out_message`
/// points to `capacity` writable bytes unless `capacity` is 0. `out_len` is null or points to
/// aligned storage for a `size_t`, which may be uninitialized. The two outputs do not overlap,
/// and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_last_error(
    parser: Option<&RmdParser>,
    out_message: *mut u8,
    capacity: usize,
    out_len: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_len = clear(out_len, 0);
        if parser.is_none() || out_len.is_none() || (out_message.is_null() && capacity > 0) {
            return RMD_INVALID;
        }
        RMD_UNSUPPORTED
    })
}

/// Destroys a parser and sets the caller's pointer to null.
///
/// If `parser` itself is null, the call returns `RMD_INVALID`. If it points to a null pointer, the
/// call does nothing and returns `RMD_OK`, so freeing again through the same cleared pointer is
/// safe. Otherwise the call consumes the parser in every outcome, including a poisoned parser and
/// a panic while the parser is dropped, in which case the rest of it leaks.
/// Buffers that the parser returned stay valid until they are released.
///
/// # Safety
///
/// `parser` is null or points to a pointer that is null or holds a parser from `rmd_create` that
/// no other thread is using and nothing else frees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_free(parser: Option<&mut *mut RmdParser>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = parser else {
            return RMD_INVALID;
        };
        let raw = std::mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees it, and the caller's pointer is already null.
            drop(unsafe { Box::from_raw(raw) });
        }
        RMD_OK
    })
}

/// Writes the empty value into an output and hands the output back for the call to fill in.
///
/// An output may point to uninitialized storage, so it arrives as `MaybeUninit` and is written
/// before anything reads it. A null output stays `None`.
fn clear<T>(output: Option<&mut MaybeUninit<T>>, empty: T) -> Option<&mut T> {
    output.map(|output| output.write(empty))
}

/// Runs `body`, or returns `on_panic` if it panics.
///
/// Each export poisons, discards or leaks whatever a panic interrupts, so no later call reads
/// state that a panic left half-updated. That is why the body counts as unwind safe.
fn guarded<T>(on_panic: T, body: impl FnOnce() -> T) -> T {
    match panic::catch_unwind(AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(payload) => {
            discard(payload);
            on_panic
        }
    }
}

/// Drops a caught panic payload, and leaks it if dropping it panics too.
fn discard(payload: Box<dyn Any + Send>) {
    if let Err(nested) = panic::catch_unwind(AssertUnwindSafe(move || drop(payload))) {
        std::mem::forget(nested);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct PanicsOnDrop;

    impl Drop for PanicsOnDrop {
        fn drop(&mut self) {
            panic!("dropping the payload panicked");
        }
    }

    #[test]
    fn a_panic_in_an_export_body_returns_the_fallback() {
        assert_eq!(
            guarded(RMD_PANIC, || -> RmdStatus { panic!("body panicked") }),
            RMD_PANIC
        );
    }

    #[test]
    fn a_payload_that_panics_when_dropped_does_not_escape() {
        let status = guarded(RMD_PANIC, || -> RmdStatus {
            panic::panic_any(PanicsOnDrop)
        });
        assert_eq!(status, RMD_PANIC);
    }
}
