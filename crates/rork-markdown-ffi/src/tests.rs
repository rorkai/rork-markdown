//! Tests that call the exports the way a C host does, through raw pointers, so that `make miri`
//! can check the unsafe code behind each export.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

use super::*;

mod accessibility;
mod layout;
mod reply;
mod table;

/// Keeps the tests from running at the same time.
///
/// With the panic-injection feature, every export reads the environment and one test changes it,
/// so no other test may run then.
static EXCLUSIVE: Mutex<()> = Mutex::new(());

fn exclusive() -> MutexGuard<'static, ()> {
    EXCLUSIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A parser from `rmd_parser_create`, which is freed when the host is dropped.
struct Host {
    parser: *mut RmdParser,
}

impl Host {
    fn new() -> Self {
        Self::with_flags(0)
    }

    fn with_flags(flags: u32) -> Self {
        let mut parser = MaybeUninit::new(ptr::dangling_mut());
        // SAFETY: `parser` is aligned storage for a pointer.
        let status = unsafe { rmd_parser_create(flags, Some(&mut parser)) };
        assert_eq!(status, RMD_OK);
        Self {
            // SAFETY: `rmd_parser_create` writes its output before anything else.
            parser: unsafe { parser.assume_init() },
        }
    }

    fn parser(&mut self) -> Option<&mut RmdParser> {
        // SAFETY: The pointer is null or came from `rmd_parser_create`, and only `drop` frees it.
        unsafe { self.parser.as_mut() }
    }

    fn append(&mut self, bytes: &[u8]) -> (RmdStatus, *mut RmdBuffer) {
        let parser = self.parser();
        // SAFETY: `bytes` holds `bytes.len()` readable bytes.
        output(|buffer| unsafe { rmd_parser_append(parser, bytes.as_ptr(), bytes.len(), buffer) })
    }

    fn finish(&mut self) -> (RmdStatus, *mut RmdBuffer) {
        let parser = self.parser();
        // SAFETY: The parser is valid, and `output` passes aligned storage.
        output(|buffer| unsafe { rmd_parser_finish(parser, buffer) })
    }

    fn reset(&mut self, generation: u64, bytes: &[u8]) -> (RmdStatus, *mut RmdBuffer) {
        let parser = self.parser();
        // SAFETY: `bytes` holds `bytes.len()` readable bytes.
        output(|buffer| unsafe {
            rmd_parser_reset(parser, generation, bytes.as_ptr(), bytes.len(), buffer)
        })
    }

    fn snapshot(&mut self) -> (RmdStatus, *mut RmdBuffer) {
        let parser = self.parser();
        // SAFETY: The parser is valid, and `output` passes aligned storage.
        output(|buffer| unsafe { rmd_parser_snapshot(parser, buffer) })
    }

    /// Returns the message of the parser's last failure, read with an exact capacity.
    fn last_error(&mut self) -> String {
        let mut message = vec![0; self.error_len(ptr::null_mut(), 0)];
        let len = self.error_len(message.as_mut_ptr(), message.len());
        assert_eq!(len, message.len());
        String::from_utf8(message).unwrap()
    }

    fn error_len(&mut self, array: *mut u8, capacity: usize) -> usize {
        let parser = self.parser().map(|parser| &*parser);
        let mut len = MaybeUninit::new(usize::MAX);
        // SAFETY: `array` holds `capacity` writable bytes unless `capacity` is 0.
        let status = unsafe { rmd_parser_last_error(parser, array, capacity, Some(&mut len)) };
        assert_eq!(status, RMD_OK);
        // SAFETY: `rmd_parser_last_error` writes `out_len` before anything else.
        unsafe { len.assume_init() }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: The pointer is null or came from `rmd_parser_create`, and nothing else frees it.
        let status = unsafe { rmd_parser_free(Some(&mut self.parser)) };
        if !thread::panicking() {
            assert_eq!(status, RMD_OK);
            assert!(self.parser.is_null());
        }
    }
}

/// Calls an export with a buffer output that holds a stale pointer, and returns the status and the
/// pointer that the export left in the output.
fn output(
    call: impl FnOnce(Option<&mut MaybeUninit<*mut RmdBuffer>>) -> RmdStatus,
) -> (RmdStatus, *mut RmdBuffer) {
    let mut buffer = MaybeUninit::new(ptr::dangling_mut());
    let status = call(Some(&mut buffer));
    // SAFETY: Every export writes its outputs before anything else.
    (status, unsafe { buffer.assume_init() })
}

/// Returns the status that an export gives for the patch that the core parser returned.
fn status_of(patch: Option<&Vec<u8>>) -> RmdStatus {
    if patch.is_some() {
        RMD_OK
    } else {
        RMD_NO_CHANGE
    }
}

/// Returns a copy of a buffer's bytes and frees it, or `None` for a null buffer.
fn take(mut buffer: *mut RmdBuffer) -> Option<Vec<u8>> {
    if buffer.is_null() {
        return None;
    }
    let mut bytes = MaybeUninit::new(ptr::dangling());
    let mut len = MaybeUninit::new(usize::MAX);
    // SAFETY: The buffer came from an export and has not been freed.
    let status = unsafe { rmd_buffer_bytes(buffer.as_ref(), Some(&mut bytes), Some(&mut len)) };
    assert_eq!(status, RMD_OK);
    // SAFETY: `rmd_buffer_bytes` set both outputs to the buffer's bytes, which stay valid until
    // `rmd_buffer_free` below.
    let shown = unsafe { std::slice::from_raw_parts(bytes.assume_init(), len.assume_init()) };
    let copy = shown.to_vec();
    // SAFETY: The buffer came from an export, and nothing reads its bytes any more.
    assert_eq!(unsafe { rmd_buffer_free(Some(&mut buffer)) }, RMD_OK);
    assert!(buffer.is_null());
    Some(copy)
}

#[test]
fn the_exports_return_the_patches_of_the_core_parser() {
    let _exclusive = exclusive();
    let mut host = Host::new();
    let mut core = Parser::new();
    let chunks: [&[u8]; 6] = [
        b"# Ti",
        b"tle\r",
        b"\n\n> caf\xC3",
        b"\xA9 \xFF\n",
        b"",
        b"- item\n",
    ];
    for chunk in chunks {
        let (status, buffer) = host.append(chunk);
        let patch = core.push(chunk);
        assert_eq!((status, take(buffer)), (status_of(patch.as_ref()), patch));
    }
    let (status, buffer) = host.snapshot();
    assert_eq!((status, take(buffer)), (RMD_OK, core.snapshot()));
    let (status, buffer) = host.snapshot();
    assert_eq!((status, buffer), (RMD_SNAPSHOT_SERVED, ptr::null_mut()));
    assert!(
        host.last_error()
            .starts_with("rmd_parser_snapshot already served revision")
    );
    let (status, buffer) = host.finish();
    let patch = core.finish();
    assert_eq!((status, take(buffer)), (status_of(patch.as_ref()), patch));
    let (status, buffer) = host.append(b"late");
    assert_eq!((status, buffer), (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    let (status, buffer) = host.reset(1, b"text");
    assert_eq!((status, buffer), (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    let (status, buffer) = host.reset(2, b"> text\n");
    assert_eq!(
        (status, take(buffer)),
        (RMD_OK, core.reset(2, b"> text\n").ok())
    );
    let (status, buffer) = host.append(b"\nmore\n\n");
    assert_eq!((status, take(buffer)), (RMD_OK, core.push(b"\nmore\n\n")));
}

#[test]
fn each_math_option_turns_on_its_delimiter_and_an_unknown_bit_is_unsupported() {
    let _exclusive = exclusive();
    let reply = b"$x$ and \\(y\\)\n\n$$\nz\n$$\n\n\\[w\\]\n\n```math\nv\n```\n";
    let options = [
        (0, MathDelimiters::default()),
        (RMD_PARSER_MATH_DOLLAR, MathDelimiters::DOLLAR),
        (RMD_PARSER_MATH_DOUBLE_DOLLAR, MathDelimiters::DOUBLE_DOLLAR),
        (RMD_PARSER_MATH_PARENTHESES, MathDelimiters::PARENTHESES),
        (RMD_PARSER_MATH_BRACKETS, MathDelimiters::BRACKETS),
        (RMD_PARSER_MATH_FENCE, MathDelimiters::FENCE),
        (RMD_PARSER_MATH_ALL, MathDelimiters::ALL),
    ];
    for (flags, math) in options {
        let mut host = Host::with_flags(flags);
        let mut core = Parser::with_math(math);
        let (status, buffer) = host.append(reply);
        let patch = core.push(reply);
        assert_eq!((status, take(buffer)), (status_of(patch.as_ref()), patch));
        let (status, buffer) = host.reset(2, reply);
        assert_eq!((status, take(buffer)), (RMD_OK, core.reset(2, reply).ok()));
    }
    let mut parser = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: `parser` is aligned storage for a pointer.
    let status = unsafe { rmd_parser_create(RMD_PARSER_MATH_ALL + 1, Some(&mut parser)) };
    // SAFETY: `rmd_parser_create` writes its output before anything else.
    let created = unsafe { parser.assume_init() };
    assert_eq!((status, created), (RMD_UNSUPPORTED, ptr::null_mut()));
}

#[test]
fn a_buffer_keeps_its_parser_busy_and_outlives_it() {
    let _exclusive = exclusive();
    let mut host = Host::new();
    let (status, first) = host.append(b"one\n\n");
    assert_eq!(status, RMD_OK);
    assert_eq!(host.append(b"two\n\n"), (RMD_BUSY, ptr::null_mut()));
    assert_eq!(host.snapshot(), (RMD_BUSY, ptr::null_mut()));
    assert!(
        host.last_error()
            .starts_with("rmd_parser_snapshot was called while a buffer")
    );
    assert_eq!(take(first), Parser::new().push(b"one\n\n"));
    let (status, second) = host.append(b"two\n\n");
    assert_eq!(status, RMD_OK);
    drop(host);
    let mut core = Parser::new();
    let _ = core.push(b"one\n\n");
    assert_eq!(take(second), core.push(b"two\n\n"));
}

#[test]
fn both_free_functions_clear_the_pointer_and_accept_a_cleared_one() {
    let _exclusive = exclusive();
    let mut buffer: *mut RmdBuffer = ptr::null_mut();
    let mut parser: *mut RmdParser = ptr::null_mut();
    // SAFETY: Each slot is null or holds a null pointer.
    unsafe {
        assert_eq!(rmd_buffer_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_parser_free(None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_buffer_free(Some(&mut buffer)), RMD_OK);
        assert_eq!(rmd_parser_free(Some(&mut parser)), RMD_OK);
    }
    let mut host = Host::new();
    let (_, mut buffer) = host.append(b"text\n\n");
    let mut parser = mem::replace(&mut host.parser, ptr::null_mut());
    // SAFETY: Both pointers came from exports, and each call clears the pointer before the second
    // call on it.
    unsafe {
        assert_eq!(rmd_buffer_free(Some(&mut buffer)), RMD_OK);
        assert!(buffer.is_null());
        assert_eq!(rmd_buffer_free(Some(&mut buffer)), RMD_OK);
        assert_eq!(rmd_parser_free(Some(&mut parser)), RMD_OK);
        assert!(parser.is_null());
        assert_eq!(rmd_parser_free(Some(&mut parser)), RMD_OK);
    }
}

#[test]
fn last_error_writes_the_message_only_when_all_of_it_fits() {
    let _exclusive = exclusive();
    let mut host = Host::new();
    assert_eq!(host.error_len(ptr::null_mut(), 0), 0);
    assert_eq!(host.reset(1, b""), (RMD_INVALID_ARGUMENT, ptr::null_mut()));
    let expected = host.last_error();
    let mut array = vec![b'-'; expected.len() + 1];
    for capacity in [0, expected.len() - 1, expected.len(), expected.len() + 1] {
        array.fill(b'-');
        assert_eq!(host.error_len(array.as_mut_ptr(), capacity), expected.len());
        let written = array.starts_with(expected.as_bytes());
        assert_eq!(written, capacity >= expected.len(), "capacity {capacity}");
        assert_eq!(array[expected.len()], b'-');
    }
    let mut len = MaybeUninit::new(usize::MAX);
    let parser = host.parser().map(|parser| &*parser);
    // SAFETY: The call checks the null array before it writes anything but `out_len`.
    let status = unsafe { rmd_parser_last_error(parser, ptr::null_mut(), 1, Some(&mut len)) };
    // SAFETY: `rmd_parser_last_error` writes `out_len` before anything else.
    let len = unsafe { len.assume_init() };
    assert_eq!((status, len), (RMD_INVALID_ARGUMENT, 0));
}

#[test]
fn a_null_argument_returns_invalid_and_empties_the_outputs() {
    let _exclusive = exclusive();
    let mut host = Host::new();
    // SAFETY: Each call gets null where it may check for null, and valid pointers elsewhere.
    unsafe {
        assert_eq!(rmd_parser_create(0, None), RMD_INVALID_ARGUMENT);
        assert_eq!(
            output(|buffer| rmd_parser_append(None, ptr::null(), 0, buffer)),
            (RMD_INVALID_ARGUMENT, ptr::null_mut())
        );
        assert_eq!(
            rmd_parser_append(host.parser(), ptr::null(), 0, None),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(
            output(|buffer| rmd_parser_append(host.parser(), ptr::null(), 1, buffer)),
            (RMD_INVALID_ARGUMENT, ptr::null_mut())
        );
        assert_eq!(
            output(|buffer| rmd_parser_reset(host.parser(), 2, ptr::null(), 1, buffer)),
            (RMD_INVALID_ARGUMENT, ptr::null_mut())
        );
        assert_eq!(
            output(|buffer| rmd_parser_append(host.parser(), ptr::null(), 0, buffer)),
            (RMD_NO_CHANGE, ptr::null_mut())
        );
        assert_eq!(
            output(|buffer| rmd_parser_finish(None, buffer)),
            (RMD_INVALID_ARGUMENT, ptr::null_mut())
        );
        assert_eq!(
            output(|buffer| rmd_parser_snapshot(None, buffer)),
            (RMD_INVALID_ARGUMENT, ptr::null_mut())
        );
        assert_eq!(
            output(|buffer| rmd_parser_export(None, 0, 0, RMD_EXPORT_PLAIN_TEXT, buffer)),
            (RMD_INVALID_ARGUMENT, ptr::null_mut())
        );
        let mut bytes = MaybeUninit::new(ptr::dangling());
        let mut len = MaybeUninit::new(usize::MAX);
        assert_eq!(
            rmd_buffer_bytes(None, Some(&mut bytes), Some(&mut len)),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!((bytes.assume_init(), len.assume_init()), (ptr::null(), 0));
        let mut len = MaybeUninit::new(usize::MAX);
        assert_eq!(
            rmd_parser_last_error(None, ptr::null_mut(), 0, Some(&mut len)),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(len.assume_init(), 0);
    }
}

#[test]
fn a_panic_in_an_export_body_returns_the_fallback() {
    let _exclusive = exclusive();
    assert_eq!(
        guarded(RMD_PANIC, || -> RmdStatus { panic!("body panicked") }),
        RMD_PANIC
    );
}

#[test]
#[cfg_attr(
    miri,
    ignore = "The test leaks a panic payload on purpose, and Miri reports every leak as an error."
)]
fn a_payload_that_panics_when_dropped_does_not_escape() {
    struct PanicsOnDrop;

    impl Drop for PanicsOnDrop {
        fn drop(&mut self) {
            panic!("dropping the payload panicked");
        }
    }

    let _exclusive = exclusive();
    let status = guarded(RMD_PANIC, || -> RmdStatus {
        panic::panic_any(PanicsOnDrop)
    });
    assert_eq!(status, RMD_PANIC);
}

/// Makes the export that `function` names panic during `call`.
#[cfg(feature = "panic-injection")]
fn inject<T>(function: Function, call: impl FnOnce() -> T) -> T {
    // SAFETY: Every test holds `EXCLUSIVE`, so no other thread reads the environment meanwhile.
    unsafe { std::env::set_var("RMD_INJECT_PANIC", function.name()) };
    let result = call();
    // SAFETY: As above.
    unsafe { std::env::remove_var("RMD_INJECT_PANIC") };
    result
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_poisons_the_parser_and_frees_what_it_interrupts() {
    let _exclusive = exclusive();
    for function in [
        Function::Append,
        Function::Finish,
        Function::Reset,
        Function::Snapshot,
        Function::Export,
    ] {
        let mut host = Host::new();
        let outcome = inject(function, || match function {
            Function::Append => host.append(b"text\n\n"),
            Function::Finish => host.finish(),
            Function::Reset => host.reset(2, b"text\n\n"),
            Function::Snapshot => host.snapshot(),
            _ => {
                let parser = host.parser();
                // SAFETY: The parser is valid, and `output` passes aligned storage.
                output(|buffer| unsafe { rmd_parser_export(parser, 0, 0, RMD_EXPORT_HTML, buffer) })
            }
        });
        assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
        assert_eq!(host.append(b"more"), (RMD_POISONED, ptr::null_mut()));
        let message = host.last_error();
        assert!(
            message.starts_with(&format!("{} panicked", function.name())),
            "{message}"
        );
    }

    let mut parser = MaybeUninit::new(ptr::dangling_mut());
    // SAFETY: `parser` is aligned storage for a pointer.
    let status = inject(Function::Create, || unsafe {
        rmd_parser_create(0, Some(&mut parser))
    });
    // SAFETY: `rmd_parser_create` writes its output before anything else.
    let created = unsafe { parser.assume_init() };
    assert_eq!((status, created), (RMD_PANIC, ptr::null_mut()));
    assert_eq!(inject(Function::AbiVersion, || rmd_abi_version()), 0);
    let mut counts = MaybeUninit::new(RmdTextCounts {
        half_ems: 1,
        lines: 1,
        paragraphs: 1,
    });
    // SAFETY: The text is readable, and `counts` is aligned storage for the counts.
    let status = inject(Function::TextCounts, || unsafe {
        rmd_text_counts(b"text".as_ptr(), 4, Some(&mut counts))
    });
    // SAFETY: `rmd_text_counts` writes its output before anything else.
    let counts = unsafe { counts.assume_init() };
    assert_eq!((status, counts), (RMD_PANIC, RmdTextCounts::default()));
    let mut height = MaybeUninit::new(1.0_f64);
    // SAFETY: `height` is aligned storage for the height.
    let status = inject(Function::EstimatedHeight, || unsafe {
        rmd_estimated_height(
            RmdTextMetrics::default(),
            counts,
            370.0,
            0.0,
            Some(&mut height),
        )
    });
    // SAFETY: `rmd_estimated_height` writes its output before anything else.
    let height = unsafe { height.assume_init() };
    assert_eq!((status, height.to_bits()), (RMD_PANIC, 0));

    let mut host = Host::new();
    let (_, buffer) = host.append(b"text\n\n");
    let mut bytes = MaybeUninit::new(ptr::dangling());
    let mut len = MaybeUninit::new(usize::MAX);
    // SAFETY: The buffer came from `rmd_parser_append` and has not been freed.
    let status = inject(Function::BufferBytes, || unsafe {
        rmd_buffer_bytes(buffer.as_ref(), Some(&mut bytes), Some(&mut len))
    });
    // SAFETY: `rmd_buffer_bytes` writes its outputs before anything else.
    let outputs = unsafe { (bytes.assume_init(), len.assume_init()) };
    assert_eq!((status, outputs), (RMD_PANIC, (ptr::null(), 0)));
    let mut freed = buffer;
    // SAFETY: The buffer came from `rmd_parser_append`, and nothing reads its bytes any more.
    let status = inject(Function::BufferFree, || unsafe {
        rmd_buffer_free(Some(&mut freed))
    });
    assert_eq!((status, freed), (RMD_PANIC, ptr::null_mut()));
    assert_eq!(host.append(b""), (RMD_NO_CHANGE, ptr::null_mut()));

    let mut len = MaybeUninit::new(usize::MAX);
    let parser = host.parser().map(|parser| &*parser);
    // SAFETY: A capacity of 0 lets the array be null.
    let status = inject(Function::LastError, || unsafe {
        rmd_parser_last_error(parser, ptr::null_mut(), 0, Some(&mut len))
    });
    // SAFETY: `rmd_parser_last_error` writes `out_len` before anything else.
    assert_eq!((status, unsafe { len.assume_init() }), (RMD_PANIC, 0));
    assert_eq!(host.append(b"more"), (RMD_POISONED, ptr::null_mut()));

    let mut parser = mem::replace(&mut host.parser, ptr::null_mut());
    // SAFETY: The parser came from `rmd_parser_create`, and nothing else frees it.
    let status = inject(Function::Free, || unsafe {
        rmd_parser_free(Some(&mut parser))
    });
    assert_eq!((status, parser), (RMD_PANIC, ptr::null_mut()));
}
