//! The library that the Android package loads to call the core from Kotlin.
//!
//! Its only export is `JNI_OnLoad`, which registers the functions of its modules with the Kotlin
//! object `com.rork.markdown.core.CoreLibrary` while the virtual machine loads the library. A name
//! or a signature that the two sides spell differently therefore fails when the library loads, and
//! not at the first call.
//!
//! Rust passes each object to Kotlin as a `long` that holds its address. Kotlin frees it once, and
//! never calls the core with an address that it has freed.

#[cfg(not(panic = "unwind"))]
compile_error!("A panic becomes an exception only when panics unwind.");

#[cfg(target_os = "android")]
mod callbacks;
#[cfg(target_os = "android")]
mod card;
#[cfg(target_os = "android")]
mod code_header;
#[cfg(target_os = "android")]
mod document;
#[cfg(target_os = "android")]
mod drawing;
#[cfg(target_os = "android")]
mod elements;
#[cfg(target_os = "android")]
mod end_follower;
#[cfg(target_os = "android")]
mod font_file;
#[cfg(target_os = "android")]
mod font_state;
#[cfg(target_os = "android")]
mod formula;
#[cfg(target_os = "android")]
mod glyph_font;
#[cfg(target_os = "android")]
mod images;
#[cfg_attr(
    not(target_os = "android"),
    expect(dead_code, reason = "only the fonts of Android need all of it")
)]
mod jni;
#[cfg(target_os = "android")]
mod job;
#[cfg(target_os = "android")]
mod link_address;
#[cfg(target_os = "android")]
mod ndk;
mod parser;
#[cfg(target_os = "android")]
mod style;
#[cfg(target_os = "android")]
mod system_font;
#[cfg(target_os = "android")]
mod table;

use std::any::Any;
use std::ffi::{CStr, c_void};
use std::mem;
use std::panic::{self, AssertUnwindSafe};
use std::ptr;

use jni::{Environment, JNI_ERR, JNI_VERSION_1_6, RawEnvironment, VirtualMachine};

/// The Kotlin object that declares the functions of the library.
const CORE_LIBRARY: &CStr = c"com/rork/markdown/core/CoreLibrary";

/// Registers the functions of the library, and returns the version of JNI that it needs.
///
/// The virtual machine calls it once, on the thread that loads the library. It returns `JNI_ERR`,
/// which fails the load, when Kotlin declares the functions differently.
///
/// # Safety
///
/// `machine` is the virtual machine that loads the library, on a thread that is attached to it.
#[unsafe(no_mangle)]
unsafe extern "system" fn JNI_OnLoad(machine: *mut VirtualMachine, _reserved: *mut c_void) -> i32 {
    panic::catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: The caller guarantees that `machine` is valid and that the thread is attached.
        let environment = unsafe { Environment::of(machine) }?;
        environment.register(CORE_LIBRARY, &parser::functions())?;
        #[cfg(target_os = "android")]
        {
            environment.register(CORE_LIBRARY, &system_font::functions())?;
            environment.register(CORE_LIBRARY, &font_state::functions())?;
            environment.register(CORE_LIBRARY, &glyph_font::functions())?;
            environment.register(CORE_LIBRARY, &document::functions())?;
            environment.register(CORE_LIBRARY, &document::accessibility::functions())?;
            environment.register(CORE_LIBRARY, &document::code::functions())?;
            environment.register(CORE_LIBRARY, &document::fades::functions())?;
            environment.register(CORE_LIBRARY, &document::highlights::functions())?;
            environment.register(CORE_LIBRARY, &document::views::functions())?;
            environment.register(CORE_LIBRARY, &document::images::functions())?;
            environment.register(CORE_LIBRARY, &document::keyboard::functions())?;
            environment.register(CORE_LIBRARY, &document::selection::functions())?;
            environment.register(CORE_LIBRARY, &job::functions())?;
            environment.register(CORE_LIBRARY, &link_address::functions())?;
            environment.register(CORE_LIBRARY, &end_follower::functions())?;
            environment.register(CORE_LIBRARY, &table::functions())?;
            // SAFETY: The environment belongs to `machine`.
            unsafe { callbacks::Callbacks::register(machine, &environment) }?;
        }
        Some(JNI_VERSION_1_6)
    }))
    .unwrap_or_else(|payload| {
        discard(payload);
        None
    })
    .unwrap_or(JNI_ERR)
}

/// Runs the body of a function that Kotlin calls, and throws when it fails.
///
/// A panic must not leave Rust, so it becomes an `IllegalStateException` with the message of the
/// panic. A panic whose payload is a [`Failure`] throws what that says instead. A failed call returns
/// the default of its type, which Kotlin never reads, because the exception comes first.
///
/// # Safety
///
/// `environment` is the one that the virtual machine passed to the function.
unsafe fn call<T: Default>(
    environment: *mut RawEnvironment,
    body: impl FnOnce(&Environment) -> Result<T, Failure>,
) -> T {
    // SAFETY: The caller guarantees that the environment belongs to the calling thread.
    let environment = unsafe { Environment::new(environment) };
    let result = panic::catch_unwind(AssertUnwindSafe(|| body(&environment)));
    let failure = match result {
        Ok(Ok(value)) => return value,
        Ok(Err(failure)) => failure,
        Err(payload) => match payload.downcast::<Failure>() {
            Ok(failure) => *failure,
            Err(payload) => Failure::IllegalState(message(payload)),
        },
    };
    match failure {
        Failure::Thrown => {}
        Failure::IllegalArgument(message) => {
            environment.throw(c"java/lang/IllegalArgumentException", &message);
        }
        Failure::IllegalState(message) => {
            environment.throw(c"java/lang/IllegalStateException", &message);
        }
    }
    T::default()
}

/// Why a call from Kotlin failed.
enum Failure {
    /// A function of the virtual machine failed and has already thrown.
    Thrown,
    /// An argument has a value that the core rejects.
    IllegalArgument(String),
    /// The object cannot do the work any more.
    IllegalState(String),
}

/// Returns the message of a panic.
fn message(payload: Box<dyn Any + Send>) -> String {
    let message = payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "The core stopped on an internal error.".to_owned());
    discard(payload);
    message
}

/// Drops the payload of a panic, and leaks it when that panics as well.
fn discard(payload: Box<dyn Any + Send>) {
    if let Err(nested) = panic::catch_unwind(AssertUnwindSafe(move || drop(payload))) {
        mem::forget(nested);
    }
}

/// Gives an object to Kotlin, as the address that [`borrow`] and [`free`] take.
///
/// Another thread can free it, because the garbage collector of Kotlin does so.
fn give<T: Send>(value: T) -> i64 {
    let address = Box::into_raw(Box::new(value)).expose_provenance();
    (address as u64).cast_signed()
}

/// Borrows an object that Kotlin holds.
///
/// # Safety
///
/// `address` came from [`give`] with the same type, and nothing has freed it. No other call uses the
/// object until the borrow ends.
unsafe fn borrow<'a, T>(address: i64) -> &'a mut T {
    // SAFETY: The caller guarantees that the address is that of a live `T` that nothing else uses.
    unsafe { &mut *pointer(address) }
}

/// Borrows an object that Kotlin holds and that several calls may use at the same time.
///
/// # Safety
///
/// `address` came from [`give`] with the same type, and nothing frees it until the borrow ends.
#[cfg(target_os = "android")]
unsafe fn share<'a, T: Sync>(address: i64) -> &'a T {
    // SAFETY: The caller guarantees that the address is that of a live `T`.
    unsafe { &*pointer(address) }
}

/// Frees an object that Kotlin held.
///
/// # Safety
///
/// `address` came from [`give`] with the same type, and nothing has freed it or still uses it.
unsafe fn free<T>(address: i64) {
    // SAFETY: The caller guarantees that `Box::into_raw` gave the address and that it is freed once.
    drop(unsafe { Box::<T>::from_raw(pointer(address)) });
}

/// Returns the pointer that an address from [`give`] holds.
fn pointer<T>(address: i64) -> *mut T {
    let address = usize::try_from(address.cast_unsigned());
    address.map_or(ptr::null_mut(), ptr::with_exposed_provenance_mut)
}
