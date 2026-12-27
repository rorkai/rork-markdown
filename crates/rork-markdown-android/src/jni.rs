//! The part of the Java Native Interface that the library uses.
//!
//! The virtual machine hands out tables of functions, and the [specification] gives each function
//! its place in them. The tables below name only the functions that the library calls and keep the
//! room of the others, so the library needs no dependency for them.
//!
//! [specification]: https://docs.oracle.com/en/java/javase/21/docs/specs/jni/functions.html

use std::ffi::{CStr, CString, c_char, c_void};
use std::mem::{MaybeUninit, offset_of};
use std::ptr;

use crate::Failure;

/// The version of JNI that every Android version supports.
pub const JNI_VERSION_1_6: i32 = 0x0001_0006;

/// The result of a function that failed.
pub const JNI_ERR: i32 = -1;

/// The result of a function that succeeded.
const JNI_OK: i32 = 0;

/// What the virtual machine passes to every function as `JNIEnv`.
pub type RawEnvironment = *const Functions;

/// What the virtual machine passes to `JNI_OnLoad` as `JavaVM`.
pub type VirtualMachine = *const MachineFunctions;

/// The room of a function that the library does not call.
type Unused = *const c_void;

/// A local reference to an object, which is valid until the call from Kotlin returns, or null.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Reference(*mut c_void);

impl Default for Reference {
    fn default() -> Self {
        Self(ptr::null_mut())
    }
}

/// The functions of an environment.
#[repr(C)]
pub struct Functions {
    before_find_class: [Unused; 6],
    find_class: unsafe extern "system" fn(*mut RawEnvironment, *const c_char) -> Reference,
    after_find_class: [Unused; 7],
    throw_new: unsafe extern "system" fn(*mut RawEnvironment, Reference, *const c_char) -> i32,
    after_throw_new: [Unused; 156],
    get_array_length: unsafe extern "system" fn(*mut RawEnvironment, Reference) -> i32,
    after_get_array_length: [Unused; 4],
    new_byte_array: unsafe extern "system" fn(*mut RawEnvironment, i32) -> Reference,
    after_new_byte_array: [Unused; 23],
    get_byte_array_region:
        unsafe extern "system" fn(*mut RawEnvironment, Reference, i32, i32, *mut u8),
    after_get_byte_array_region: [Unused; 7],
    set_byte_array_region:
        unsafe extern "system" fn(*mut RawEnvironment, Reference, i32, i32, *const u8),
    after_set_byte_array_region: [Unused; 6],
    register_natives:
        unsafe extern "system" fn(*mut RawEnvironment, Reference, *const NativeMethod, i32) -> i32,
    after_register_natives: [Unused; 12],
    exception_check: unsafe extern "system" fn(*mut RawEnvironment) -> u8,
}

/// The functions of a virtual machine.
#[repr(C)]
pub struct MachineFunctions {
    before_get_environment: [Unused; 6],
    get_environment:
        unsafe extern "system" fn(*mut VirtualMachine, *mut *mut RawEnvironment, i32) -> i32,
}

const _: () = {
    let place = size_of::<Unused>();
    assert!(offset_of!(Functions, find_class) == 6 * place);
    assert!(offset_of!(Functions, throw_new) == 14 * place);
    assert!(offset_of!(Functions, get_array_length) == 171 * place);
    assert!(offset_of!(Functions, new_byte_array) == 176 * place);
    assert!(offset_of!(Functions, get_byte_array_region) == 200 * place);
    assert!(offset_of!(Functions, set_byte_array_region) == 208 * place);
    assert!(offset_of!(Functions, register_natives) == 215 * place);
    assert!(offset_of!(Functions, exception_check) == 228 * place);
    assert!(offset_of!(MachineFunctions, get_environment) == 6 * place);
};

/// A function that Kotlin declares as `external`, with the Rust function behind it.
#[repr(C)]
pub struct NativeMethod {
    name: *const c_char,
    signature: *const c_char,
    function: *const c_void,
}

impl NativeMethod {
    /// Names a function as Kotlin declares it, with the signature that the virtual machine gives
    /// its parameters and its result, such as `(J[B)V`.
    pub const fn new(
        name: &'static CStr,
        signature: &'static CStr,
        function: *const c_void,
    ) -> Self {
        Self {
            name: name.as_ptr(),
            signature: signature.as_ptr(),
            function,
        }
    }
}

/// The environment of the thread that a call from Kotlin runs on.
///
/// It is valid only during that call and on that thread, so it borrows nothing that outlives them
/// and is neither `Send` nor `Sync`.
pub struct Environment(*mut RawEnvironment);

impl Environment {
    /// Wraps the environment that the virtual machine passed to a function.
    ///
    /// # Safety
    ///
    /// `environment` belongs to the calling thread, and the value does not outlive the call.
    pub unsafe fn new(environment: *mut RawEnvironment) -> Self {
        Self(environment)
    }

    /// Returns the environment of the calling thread, or `None` when the virtual machine has none.
    ///
    /// # Safety
    ///
    /// `machine` is a valid virtual machine, and the value does not outlive the call.
    pub unsafe fn of(machine: *mut VirtualMachine) -> Option<Self> {
        let mut environment = MaybeUninit::uninit();
        // SAFETY: The caller guarantees that `machine` is valid. The function writes the
        // environment whenever it returns `JNI_OK`.
        unsafe {
            let get = (**machine).get_environment;
            let status = get(machine, environment.as_mut_ptr(), JNI_VERSION_1_6);
            (status == JNI_OK).then(|| Self(environment.assume_init()))
        }
    }

    fn functions(&self) -> &Functions {
        // SAFETY: The type holds an environment of the calling thread, whose table stays valid as
        // long as the thread is attached.
        unsafe { &**self.0 }
    }

    /// Registers the functions of a class, or returns `None` after the virtual machine threw,
    /// because the class or one of the functions does not exist.
    pub fn register(&self, class: &CStr, methods: &[NativeMethod]) -> Option<()> {
        let count = i32::try_from(methods.len()).ok()?;
        // SAFETY: The name ends with a zero, and `methods` holds `count` values whose names and
        // signatures do too. The class is not null when the second function gets it.
        let status = unsafe {
            let class = (self.functions().find_class)(self.0, class.as_ptr());
            if class.0.is_null() {
                return None;
            }
            (self.functions().register_natives)(self.0, class, methods.as_ptr(), count)
        };
        (status == JNI_OK).then_some(())
    }

    /// Copies a part of a byte array.
    ///
    /// The virtual machine throws an `ArrayIndexOutOfBoundsException` when the array has no such
    /// part.
    pub fn bytes(&self, array: Reference, offset: i32, length: i32) -> Result<Vec<u8>, Failure> {
        let count = usize::try_from(length)
            .map_err(|_| Failure::IllegalArgument(format!("The length {length} is negative.")))?;
        let mut bytes = vec![0; count];
        // SAFETY: Kotlin declares the parameter as an array of bytes that is not null, and `bytes`
        // has room for `length` of them. The function checks the part against the array.
        unsafe {
            let copy = self.functions().get_byte_array_region;
            copy(self.0, array, offset, length, bytes.as_mut_ptr());
        }
        self.check()?;
        Ok(bytes)
    }

    /// Copies a whole byte array.
    #[cfg_attr(
        not(target_os = "android"),
        expect(dead_code, reason = "only the fonts of Android need it")
    )]
    pub fn all_bytes(&self, array: Reference) -> Result<Vec<u8>, Failure> {
        // SAFETY: Kotlin declares the parameter as an array that is not null.
        let length = unsafe { (self.functions().get_array_length)(self.0, array) };
        self.bytes(array, 0, length)
    }

    /// Returns a new byte array for Kotlin, or fails after the virtual machine threw an
    /// `OutOfMemoryError`.
    pub fn byte_array(&self, bytes: &[u8]) -> Result<Reference, Failure> {
        let length = i32::try_from(bytes.len())
            .map_err(|_| Failure::IllegalState("The result is longer than an array.".to_owned()))?;
        // SAFETY: The array is not null and has `length` bytes when the second function gets it.
        unsafe {
            let array = (self.functions().new_byte_array)(self.0, length);
            if array.0.is_null() {
                return Err(Failure::Thrown);
            }
            (self.functions().set_byte_array_region)(self.0, array, 0, length, bytes.as_ptr());
            Ok(array)
        }
    }

    /// Throws an exception of a class that every virtual machine has.
    ///
    /// The virtual machine reads the message in a form of UTF-8 of its own, which writes a zero and
    /// every character past U+FFFF in another way, so U+FFFD takes their place.
    pub fn throw(&self, class: &CStr, message: &str) {
        let message: String = message
            .chars()
            .map(|character| match character {
                '\0' | '\u{10000}'.. => char::REPLACEMENT_CHARACTER,
                _ => character,
            })
            .collect();
        let message = CString::new(message).unwrap_or_default();
        // SAFETY: Both strings end with a zero, and the class is not null when the second function
        // gets it. A class that is missing leaves an exception of its own.
        unsafe {
            let class = (self.functions().find_class)(self.0, class.as_ptr());
            if !class.0.is_null() {
                (self.functions().throw_new)(self.0, class, message.as_ptr());
            }
        }
    }

    /// Fails when the last function threw.
    fn check(&self) -> Result<(), Failure> {
        // SAFETY: The function takes only the environment and may run while an exception waits.
        if unsafe { (self.functions().exception_check)(self.0) } == 0 {
            Ok(())
        } else {
            Err(Failure::Thrown)
        }
    }
}
