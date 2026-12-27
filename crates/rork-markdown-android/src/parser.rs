//! The functions behind the Kotlin class `CoreParser`.

use rork_markdown_core::Parser;

use crate::jni::{Environment, NativeMethod, RawEnvironment, Reference};
use crate::{Failure, borrow, call, free, give};

/// The parser of a `CoreParser`, or nothing once a call failed.
///
/// A call takes the parser out while it works and puts it back once Kotlin has the patch. A panic
/// can leave the document half changed, and a patch that Kotlin never gets leaves the two sides
/// apart. Either one therefore drops the parser, and every later call fails.
struct Slot(Option<Parser>);

impl Slot {
    /// Returns the patch of some work as an array for Kotlin, or null when there is none.
    fn work(
        &mut self,
        environment: &Environment,
        work: impl FnOnce(&mut Parser) -> Option<Vec<u8>>,
    ) -> Result<Reference, Failure> {
        let mut parser = self.0.take().ok_or_else(|| {
            Failure::IllegalState("An earlier call of the parser failed.".to_owned())
        })?;
        let patch = match work(&mut parser) {
            Some(patch) => environment.byte_array(&patch)?,
            None => Reference::default(),
        };
        self.0 = Some(parser);
        Ok(patch)
    }
}

/// Returns the functions that `CoreLibrary` declares for a parser.
pub fn functions() -> [NativeMethod; 5] {
    [
        NativeMethod::new(c"parserCreate", c"()J", create as *const _),
        NativeMethod::new(c"parserAppend", c"(J[BII)[B", append as *const _),
        NativeMethod::new(c"parserFinish", c"(J)[B", finish as *const _),
        NativeMethod::new(c"parserSnapshot", c"(J)[B", snapshot as *const _),
        NativeMethod::new(c"parserFree", c"(J)V", free_parser as *const _),
    ]
}

unsafe extern "system" fn create(environment: *mut RawEnvironment, _library: Reference) -> i64 {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe { call(environment, |_| Ok(give(Slot(Some(Parser::new()))))) }
}

unsafe extern "system" fn append(
    environment: *mut RawEnvironment,
    _library: Reference,
    parser: i64,
    bytes: Reference,
    offset: i32,
    length: i32,
) -> Reference {
    // SAFETY: The virtual machine passes the environment of the thread, and `CoreParser` a parser
    // that it has not freed and that no other call uses.
    unsafe {
        call(environment, |environment| {
            let bytes = environment.bytes(bytes, offset, length)?;
            borrow::<Slot>(parser).work(environment, |parser| parser.push(&bytes))
        })
    }
}

unsafe extern "system" fn finish(
    environment: *mut RawEnvironment,
    _library: Reference,
    parser: i64,
) -> Reference {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |environment| {
            borrow::<Slot>(parser).work(environment, Parser::finish)
        })
    }
}

unsafe extern "system" fn snapshot(
    environment: *mut RawEnvironment,
    _library: Reference,
    parser: i64,
) -> Reference {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |environment| {
            borrow::<Slot>(parser).work(environment, Parser::snapshot)
        })
    }
}

unsafe extern "system" fn free_parser(
    environment: *mut RawEnvironment,
    _library: Reference,
    parser: i64,
) {
    // SAFETY: As in `append`. `CoreParser` never uses the address again.
    unsafe {
        call(environment, |_| {
            free::<Slot>(parser);
            Ok(())
        });
    }
}
