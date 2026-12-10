//! A stand-in for the rork-markdown core behind the same C ABI.
//!
//! The stub has every export and constant of `crates/rork-markdown-ffi/include/rork_markdown.h`
//! with the same declarations, and `make check-stub-abi` fails when the two crates differ. It
//! parses nothing. Every patch and every export is a fixed byte string that follows no wire
//! format, so apps can link, package and measure the C ABI before the core exists.
//!
//! The stub keeps the parts of the contract that the host can observe without a parser. A parser
//! starts at generation 1 and allows one buffer out at a time, so a call that would return a
//! second one returns `RMD_BUSY`. A parser serves one snapshot per revision. Each export catches
//! a panic inside itself and returns `RMD_PANIC` with empty outputs. A panic in a call that takes
//! a parser poisons that parser, so every later call on it except `rmd_last_error` and `rmd_free`
//! returns `RMD_POISONED`. The release profile unwinds.
//!
//! With the `panic-injection` feature, an export panics while the `RMD_INJECT_PANIC` environment
//! variable holds its name, such as `rmd_append`. The panic comes where the export's own work
//! begins, after it has cleared its outputs and checked its arguments. `rmd_create` panics after
//! it allocates the parser, and `rmd_buffer_release` and `rmd_free` panic after they have taken
//! the caller's pointer and before they drop what it pointed to. A build without the feature
//! holds no injection code.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::mem::{self, MaybeUninit};
use std::panic::{self, AssertUnwindSafe};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(feature = "panic-injection")]
mod injection;

#[cfg(feature = "panic-injection")]
use injection::panic_if_selected;

/// A status code that every export except `rmd_abi_version` returns.
pub type RmdStatus = u32;

/// The call succeeded and its outputs are set.
pub const RMD_OK: RmdStatus = 0_u32;

/// Nothing visible changed. No buffer comes back, and the revision stays the same.
pub const RMD_NO_CHANGE: RmdStatus = 1_u32;

/// A buffer from this parser is still out. The parser is unchanged, and the call's outputs are
/// empty.
pub const RMD_BUSY: RmdStatus = 2_u32;

/// An argument is invalid, such as a null pointer where a call needs a value. The parser is
/// unchanged, and the call's output pointers and lengths are empty.
pub const RMD_INVALID: RmdStatus = 3_u32;

/// The parser already served a snapshot at its current revision.
pub const RMD_SNAPSHOT_SERVED: RmdStatus = 4_u32;

/// An earlier panic poisoned the parser.
pub const RMD_POISONED: RmdStatus = 5_u32;

/// The call caught a panic, and its outputs are empty.
pub const RMD_PANIC: RmdStatus = 6_u32;

/// This build does not implement the export or the option.
pub const RMD_UNSUPPORTED: RmdStatus = 7_u32;

/// The version of the C ABI that the stub implements, which `rmd_abi_version` returns.
pub const RMD_ABI_VERSION: u32 = 1_u32;

/// The export format for the plain text that a reader sees.
pub const RMD_EXPORT_PLAIN_TEXT: u32 = 0_u32;

/// The export format for HTML.
pub const RMD_EXPORT_HTML: u32 = 1_u32;

/// The bytes of every patch that `rmd_append` and `rmd_finish` return.
const PATCH: &[u8] = b"rork-markdown stub patch";

/// The bytes of every full replacement that `rmd_reset` and `rmd_snapshot` return.
const FULL_REPLACEMENT: &[u8] = b"rork-markdown stub full replacement";

/// The bytes of every export that `rmd_export` returns.
const EXPORT: &[u8] = b"rork-markdown stub export";

/// A stub parser for one reply.
///
/// Create one with `rmd_create` and destroy it with `rmd_free`. The host never reads its fields.
pub struct RmdParser {
    state: State,
    poisoned: Cell<bool>,
    last_error: RefCell<Vec<u8>>,
}

/// Bytes that a stub parser returns, such as a patch or an export.
///
/// Read them with `rmd_buffer_bytes` and release the buffer with `rmd_buffer_release`. The buffer
/// stays valid after its parser is freed.
pub struct RmdBuffer {
    bytes: Box<[u8]>,
    _lease: Lease,
}

/// What a stub parser remembers about its reply.
struct State {
    generation: u64,
    revision: u64,
    source: Vec<u8>,
    finished: bool,
    snapshot_revision: Option<u64>,
    buffer_out: Arc<AtomicBool>,
}

/// Keeps a parser busy until the buffer that holds it is dropped.
struct Lease(Arc<AtomicBool>);

/// What a parser's work produced, before the export writes its outputs.
enum Outcome {
    Buffer(Box<RmdBuffer>),
    Status(RmdStatus),
    Failure(RmdStatus, String),
}

/// An export of the C ABI, named in panic messages and by the panic-injection feature.
#[derive(Clone, Copy)]
enum Function {
    AbiVersion,
    Create,
    Append,
    Finish,
    Reset,
    Snapshot,
    Export,
    BufferBytes,
    BufferRelease,
    LastError,
    Free,
}

/// Returns the version of the C ABI that the stub implements.
///
/// A result of 0 means the call failed, and the host treats the core as incompatible.
#[unsafe(no_mangle)]
pub extern "C" fn rmd_abi_version() -> u32 {
    guarded(0, || {
        panic_if_selected(Function::AbiVersion);
        RMD_ABI_VERSION
    })
}

/// Creates a stub parser at generation 1.
///
/// `flags` must be 0, and any other value returns `RMD_UNSUPPORTED`. A null `out_parser` returns
/// `RMD_INVALID`. A panic leaves `out_parser` null, and there is nothing to free.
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
        let Some(out_parser) = clear(out_parser, ptr::null_mut()) else {
            return RMD_INVALID;
        };
        if flags != 0 {
            return RMD_UNSUPPORTED;
        }
        let parser = Box::new(RmdParser::new());
        panic_if_selected(Function::Create);
        *out_parser = Box::into_raw(parser);
        RMD_OK
    })
}

/// Appends UTF-8 bytes to the reply and returns the canned patch.
///
/// The stub keeps the bytes only to check the ranges that `rmd_export` gets. An empty append
/// returns `RMD_NO_CHANGE` and no buffer. An append after `rmd_finish` returns `RMD_INVALID`.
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
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID;
        };
        // SAFETY: The caller guarantees that `bytes` points to `len` readable bytes unless `len`
        // is 0, and `input` checks the null pointer.
        let Some(bytes) = (unsafe { input(bytes, len) }) else {
            return RMD_INVALID;
        };
        parser.run(Function::Append, out_buffer, |state| state.append(bytes))
    })
}

/// Ends the reply and returns the canned patch.
///
/// A second finish returns `RMD_NO_CHANGE`.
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
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID;
        };
        parser.run(Function::Finish, out_buffer, State::finish)
    })
}

/// Replaces the reply with a full text under a newer generation and returns the canned full
/// replacement.
///
/// A generation that is not newer than the parser's returns `RMD_INVALID`.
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
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID;
        };
        // SAFETY: The caller guarantees that `bytes` points to `len` readable bytes unless `len`
        // is 0, and `input` checks the null pointer.
        let Some(bytes) = (unsafe { input(bytes, len) }) else {
            return RMD_INVALID;
        };
        parser.run(Function::Reset, out_buffer, |state| {
            state.reset(generation, bytes)
        })
    })
}

/// Returns the canned full replacement, once per revision.
///
/// A second request at the same revision returns `RMD_SNAPSHOT_SERVED`.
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
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID;
        };
        parser.run(Function::Snapshot, out_buffer, State::snapshot)
    })
}

/// Checks a range of the reply and returns the canned export.
///
/// `start` and `end` are UTF-16 offsets into the appended text, and `end` may be its length. If
/// `start` is greater than `end`, `end` is past the text or `format` is neither
/// `RMD_EXPORT_PLAIN_TEXT` nor `RMD_EXPORT_HTML`, the call returns `RMD_INVALID`.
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
        let (Some(parser), Some(out_buffer)) = (parser, out_buffer) else {
            return RMD_INVALID;
        };
        parser.run(Function::Export, out_buffer, |state| {
            state.export(start, end, format)
        })
    })
}

/// Returns a pointer to a buffer's bytes and their count.
///
/// The bytes stay valid and unchanged until the buffer is released. A panic leaves both outputs
/// empty and the buffer out.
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
        panic_if_selected(Function::BufferBytes);
        *out_bytes = buffer.bytes.as_ptr();
        *out_len = buffer.bytes.len();
        RMD_OK
    })
}

/// Releases a buffer and sets the caller's pointer to null.
///
/// If `buffer` itself is null, the call returns `RMD_INVALID`. If it points to a null pointer, the
/// call does nothing and returns `RMD_OK`. A panic returns `RMD_PANIC` after the caller's pointer
/// is already null, so the buffer is never released twice.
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
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library,
            // that nothing else releases it and that nothing still reads its bytes. The caller's
            // pointer is already null.
            let buffer = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::BufferRelease);
            drop(buffer);
        }
        RMD_OK
    })
}

/// Writes the message of the parser's last failure into a byte array that the caller owns.
///
/// The message is UTF-8 without a terminating zero, and the call writes it only if all of it fits
/// in `capacity` bytes. Either way, `out_len` receives its length in bytes, which is 0 when the
/// parser has not failed. The call works on a poisoned parser. A panic writes nothing, reports a
/// length of 0 and poisons the parser, and the stored message stays for the next call.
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
        let (Some(parser), Some(out_len)) = (parser, out_len) else {
            return RMD_INVALID;
        };
        if out_message.is_null() && capacity > 0 {
            return RMD_INVALID;
        }
        let read = panic::catch_unwind(AssertUnwindSafe(|| {
            panic_if_selected(Function::LastError);
            let message = parser.last_error.borrow();
            if !message.is_empty() && message.len() <= capacity {
                // SAFETY: The caller guarantees that `out_message` points to `capacity` writable
                // bytes that do not overlap the parser, and the message is no longer than that.
                unsafe { ptr::copy_nonoverlapping(message.as_ptr(), out_message, message.len()) };
            }
            message.len()
        }));
        match read {
            Ok(len) => {
                *out_len = len;
                RMD_OK
            }
            Err(payload) => {
                parser.poisoned.set(true);
                discard(payload);
                RMD_PANIC
            }
        }
    })
}

/// Destroys a stub parser and sets the caller's pointer to null.
///
/// If `parser` itself is null, the call returns `RMD_INVALID`. If it points to a null pointer, the
/// call does nothing and returns `RMD_OK`. Otherwise the call consumes the parser in every
/// outcome, poisoned or not. A panic returns `RMD_PANIC` after the caller's pointer is already
/// null, so the parser is never freed twice. Buffers that the parser returned stay valid until
/// they are released.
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
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library
            // and that nothing else frees it, and the caller's pointer is already null.
            let parser = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::Free);
            drop(parser);
        }
        RMD_OK
    })
}

impl RmdParser {
    fn new() -> Self {
        Self {
            state: State {
                generation: 1,
                revision: 0,
                source: Vec::new(),
                finished: false,
                snapshot_revision: None,
                buffer_out: Arc::new(AtomicBool::new(false)),
            },
            poisoned: Cell::new(false),
            last_error: RefCell::new(Vec::new()),
        }
    }

    /// Runs an export's work on the parser and writes the buffer it returns.
    ///
    /// A poisoned parser returns `RMD_POISONED` without running the work. If the work panics, the
    /// parser is poisoned and keeps the panic's message as its last error.
    fn run(
        &mut self,
        function: Function,
        out_buffer: &mut *mut RmdBuffer,
        work: impl FnOnce(&mut State) -> Outcome,
    ) -> RmdStatus {
        if self.poisoned.get() {
            return RMD_POISONED;
        }
        let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
            panic_if_selected(function);
            work(&mut self.state)
        }));
        match outcome {
            Ok(Outcome::Buffer(buffer)) => {
                *out_buffer = Box::into_raw(buffer);
                RMD_OK
            }
            Ok(Outcome::Status(status)) => status,
            Ok(Outcome::Failure(status, message)) => {
                self.last_error.replace(message.into_bytes());
                status
            }
            Err(payload) => {
                self.poisoned.set(true);
                let message = panic_message(function, payload.as_ref());
                discard(payload);
                self.last_error.replace(message.into_bytes());
                RMD_PANIC
            }
        }
    }
}

impl State {
    fn append(&mut self, bytes: &[u8]) -> Outcome {
        if let Some(busy) = self.busy(Function::Append) {
            return busy;
        }
        if self.finished {
            return Outcome::Failure(
                RMD_INVALID,
                "rmd_append was called after rmd_finish. Start a new reply with rmd_reset."
                    .to_owned(),
            );
        }
        if bytes.is_empty() {
            return Outcome::Status(RMD_NO_CHANGE);
        }
        self.source.extend_from_slice(bytes);
        self.revision += 1;
        self.lend(PATCH)
    }

    fn finish(&mut self) -> Outcome {
        if let Some(busy) = self.busy(Function::Finish) {
            return busy;
        }
        if self.finished {
            return Outcome::Status(RMD_NO_CHANGE);
        }
        self.finished = true;
        self.revision += 1;
        self.lend(PATCH)
    }

    fn reset(&mut self, generation: u64, bytes: &[u8]) -> Outcome {
        if let Some(busy) = self.busy(Function::Reset) {
            return busy;
        }
        if generation <= self.generation {
            return Outcome::Failure(
                RMD_INVALID,
                format!(
                    "rmd_reset got generation {generation}, and the parser is at generation {}. \
                     Pass a newer generation.",
                    self.generation
                ),
            );
        }
        self.source = Vec::new();
        self.source.extend_from_slice(bytes);
        self.generation = generation;
        self.finished = false;
        self.revision += 1;
        self.snapshot_revision = None;
        self.lend(FULL_REPLACEMENT)
    }

    fn snapshot(&mut self) -> Outcome {
        if let Some(busy) = self.busy(Function::Snapshot) {
            return busy;
        }
        if self.snapshot_revision == Some(self.revision) {
            return Outcome::Failure(
                RMD_SNAPSHOT_SERVED,
                format!(
                    "rmd_snapshot already served revision {}. Show the reply as plain text.",
                    self.revision
                ),
            );
        }
        self.snapshot_revision = Some(self.revision);
        self.lend(FULL_REPLACEMENT)
    }

    fn export(&mut self, start: u32, end: u32, format: u32) -> Outcome {
        if let Some(busy) = self.busy(Function::Export) {
            return busy;
        }
        if format != RMD_EXPORT_PLAIN_TEXT && format != RMD_EXPORT_HTML {
            return Outcome::Failure(
                RMD_INVALID,
                format!(
                    "rmd_export got format {format}. Pass RMD_EXPORT_PLAIN_TEXT or RMD_EXPORT_HTML."
                ),
            );
        }
        let length = String::from_utf8_lossy(&self.source).encode_utf16().count();
        if start > end || usize::try_from(end).map_or(true, |end| end > length) {
            return Outcome::Failure(
                RMD_INVALID,
                format!(
                    "rmd_export got the UTF-16 range {start} to {end}, and the reply holds \
                     {length} UTF-16 units. Pass a range inside the reply."
                ),
            );
        }
        self.lend(EXPORT)
    }

    /// Returns the `RMD_BUSY` outcome while a buffer from this parser is out.
    fn busy(&self, function: Function) -> Option<Outcome> {
        self.buffer_out.load(Ordering::Acquire).then(|| {
            Outcome::Failure(
                RMD_BUSY,
                format!(
                    "{} was called while a buffer from this parser is still out. Release the \
                     buffer with rmd_buffer_release first.",
                    function.name()
                ),
            )
        })
    }

    /// Returns a buffer that holds `bytes` and keeps the parser busy until it is released.
    fn lend(&self, bytes: &[u8]) -> Outcome {
        self.buffer_out.store(true, Ordering::Release);
        Outcome::Buffer(Box::new(RmdBuffer {
            bytes: bytes.into(),
            _lease: Lease(Arc::clone(&self.buffer_out)),
        }))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Function {
    const fn name(self) -> &'static str {
        match self {
            Self::AbiVersion => "rmd_abi_version",
            Self::Create => "rmd_create",
            Self::Append => "rmd_append",
            Self::Finish => "rmd_finish",
            Self::Reset => "rmd_reset",
            Self::Snapshot => "rmd_snapshot",
            Self::Export => "rmd_export",
            Self::BufferBytes => "rmd_buffer_bytes",
            Self::BufferRelease => "rmd_buffer_release",
            Self::LastError => "rmd_last_error",
            Self::Free => "rmd_free",
        }
    }
}

/// Does nothing, in a build without the panic-injection feature.
#[cfg(not(feature = "panic-injection"))]
const fn panic_if_selected(_function: Function) {}

/// Returns the bytes an export got, or `None` for a null pointer with a nonzero length.
///
/// # Safety
///
/// `bytes` points to `len` readable bytes that stay unchanged during the call, unless `len` is 0.
unsafe fn input<'a>(bytes: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if bytes.is_null() {
        return None;
    }
    // SAFETY: The caller guarantees that `bytes` points to `len` readable bytes, and it is not
    // null.
    Some(unsafe { std::slice::from_raw_parts(bytes, len) })
}

/// Writes the empty value into an output and hands the output back for the call to fill in.
fn clear<T>(output: Option<&mut MaybeUninit<T>>, empty: T) -> Option<&mut T> {
    output.map(|output| output.write(empty))
}

/// Runs `body`, or returns `on_panic` if it panics.
fn guarded<T>(on_panic: T, body: impl FnOnce() -> T) -> T {
    match panic::catch_unwind(AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(payload) => {
            discard(payload);
            on_panic
        }
    }
}

/// Returns the message that `rmd_last_error` gives for a panic in `export`.
fn panic_message(function: Function, payload: &(dyn Any + Send)) -> String {
    let detail = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str));
    match detail {
        Some(detail) => format!("{} panicked: {detail}", function.name()),
        None => format!("{} panicked.", function.name()),
    }
}

/// Drops a caught panic payload, and leaks it if dropping it panics too.
fn discard(payload: Box<dyn Any + Send>) {
    if let Err(nested) = panic::catch_unwind(AssertUnwindSafe(move || drop(payload))) {
        mem::forget(nested);
    }
}
