//! The part of the Java Native Interface that the library uses.
//!
//! The virtual machine hands out tables of functions, and the [specification] gives each function
//! its place in them. The tables below name only the functions that the library calls and keep the
//! room of the others, so the library needs no dependency for them.
//!
//! [specification]: https://docs.oracle.com/en/java/javase/21/docs/specs/jni/functions.html

use std::ffi::{CStr, CString, c_char, c_void};
use std::mem::{MaybeUninit, offset_of};
use std::{ptr, slice};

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

impl Reference {
    /// Returns whether the reference names no object.
    pub fn is_null(self) -> bool {
        self.0.is_null()
    }
}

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
    after_throw_new: [Unused; 4],
    push_local_frame: unsafe extern "system" fn(*mut RawEnvironment, i32) -> i32,
    pop_local_frame: unsafe extern "system" fn(*mut RawEnvironment, Reference) -> Reference,
    new_global_reference: unsafe extern "system" fn(*mut RawEnvironment, Reference) -> Reference,
    delete_global_reference: unsafe extern "system" fn(*mut RawEnvironment, Reference),
    after_delete_global_reference: [Unused; 90],
    get_static_method: unsafe extern "system" fn(
        *mut RawEnvironment,
        Reference,
        *const c_char,
        *const c_char,
    ) -> *mut c_void,
    after_get_static_method: [Unused; 2],
    call_static_object_method: unsafe extern "system" fn(
        *mut RawEnvironment,
        Reference,
        *mut c_void,
        *const Argument,
    ) -> Reference,
    after_call_static_object_method: [Unused; 54],
    get_array_length: unsafe extern "system" fn(*mut RawEnvironment, Reference) -> i32,
    after_get_array_length: [Unused; 4],
    new_byte_array: unsafe extern "system" fn(*mut RawEnvironment, i32) -> Reference,
    after_new_byte_array: [Unused; 23],
    get_byte_array_region:
        unsafe extern "system" fn(*mut RawEnvironment, Reference, i32, i32, *mut u8),
    after_get_byte_array_region: [Unused; 2],
    get_int_array_region:
        unsafe extern "system" fn(*mut RawEnvironment, Reference, i32, i32, *mut i32),
    after_get_int_array_region: [Unused; 1],
    get_float_array_region:
        unsafe extern "system" fn(*mut RawEnvironment, Reference, i32, i32, *mut f32),
    after_get_float_array_region: [Unused; 2],
    set_byte_array_region:
        unsafe extern "system" fn(*mut RawEnvironment, Reference, i32, i32, *const u8),
    after_set_byte_array_region: [Unused; 6],
    register_natives:
        unsafe extern "system" fn(*mut RawEnvironment, Reference, *const NativeMethod, i32) -> i32,
    after_register_natives: [Unused; 12],
    exception_check: unsafe extern "system" fn(*mut RawEnvironment) -> u8,
    new_direct_byte_buffer:
        unsafe extern "system" fn(*mut RawEnvironment, *mut c_void, i64) -> Reference,
    get_direct_buffer_address:
        unsafe extern "system" fn(*mut RawEnvironment, Reference) -> *const c_void,
    get_direct_buffer_capacity: unsafe extern "system" fn(*mut RawEnvironment, Reference) -> i64,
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
    assert!(offset_of!(Functions, push_local_frame) == 19 * place);
    assert!(offset_of!(Functions, pop_local_frame) == 20 * place);
    assert!(offset_of!(Functions, new_global_reference) == 21 * place);
    assert!(offset_of!(Functions, delete_global_reference) == 22 * place);
    assert!(offset_of!(Functions, get_static_method) == 113 * place);
    assert!(offset_of!(Functions, call_static_object_method) == 116 * place);
    assert!(offset_of!(Functions, get_array_length) == 171 * place);
    assert!(offset_of!(Functions, new_byte_array) == 176 * place);
    assert!(offset_of!(Functions, get_byte_array_region) == 200 * place);
    assert!(offset_of!(Functions, get_int_array_region) == 203 * place);
    assert!(offset_of!(Functions, get_float_array_region) == 205 * place);
    assert!(offset_of!(Functions, set_byte_array_region) == 208 * place);
    assert!(offset_of!(Functions, register_natives) == 215 * place);
    assert!(offset_of!(Functions, exception_check) == 228 * place);
    assert!(offset_of!(Functions, new_direct_byte_buffer) == 229 * place);
    assert!(offset_of!(Functions, get_direct_buffer_address) == 230 * place);
    assert!(offset_of!(Functions, get_direct_buffer_capacity) == 231 * place);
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

/// A static function of a Kotlin object, which every thread of the virtual machine can call.
pub struct StaticMethod {
    /// A global reference, which keeps the class and so the method.
    class: Reference,
    method: *mut c_void,
}

// SAFETY: JNI allows a global reference and the identifier of a method on every thread.
unsafe impl Send for StaticMethod {}
// SAFETY: As above, and nothing changes either of them.
unsafe impl Sync for StaticMethod {}

/// The bytes of a direct `ByteBuffer`, whose owner stays in memory until this value is dropped.
pub struct KeptBuffer {
    machine: *mut VirtualMachine,
    /// A global reference to the object that has the bytes.
    owner: Reference,
    start: *const u8,
    length: usize,
}

// SAFETY: JNI allows the virtual machine and a global reference on every thread, and nothing changes
// the bytes.
unsafe impl Send for KeptBuffer {}
// SAFETY: As above.
unsafe impl Sync for KeptBuffer {}

impl AsRef<[u8]> for KeptBuffer {
    fn as_ref(&self) -> &[u8] {
        // SAFETY: Whoever made this value guarantees that the owner has `length` bytes at this address
        // and that they do not change. The reference keeps the owner.
        unsafe { slice::from_raw_parts(self.start, self.length) }
    }
}

impl Drop for KeptBuffer {
    /// Lets go of the owner. On a thread that the virtual machine does not know, it stays.
    fn drop(&mut self) {
        // SAFETY: The virtual machine lives as long as the process, and nothing uses the reference
        // after this.
        unsafe {
            if let Some(environment) = Environment::of(self.machine) {
                (environment.functions().delete_global_reference)(environment.0, self.owner);
            }
        }
    }
}

/// An argument for a [`StaticMethod`], which JNI calls `jvalue`.
#[repr(C)]
#[derive(Clone, Copy)]
pub union Argument {
    object: Reference,
    int: i32,
    boolean: u8,
    /// The largest type that JNI passes, which gives the union its size.
    long: i64,
}

impl From<Reference> for Argument {
    fn from(object: Reference) -> Self {
        Self { object }
    }
}

impl From<i32> for Argument {
    fn from(int: i32) -> Self {
        Self { int }
    }
}

impl From<bool> for Argument {
    fn from(boolean: bool) -> Self {
        Self {
            boolean: boolean.into(),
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

    /// Finds a static function of a class, or returns `None` after the virtual machine threw,
    /// because the class or the function does not exist.
    ///
    /// Only the thread that loads the library finds the classes of the app this way.
    pub fn static_method(
        &self,
        class: &CStr,
        name: &CStr,
        signature: &CStr,
    ) -> Option<StaticMethod> {
        // SAFETY: The strings end with a zero, and neither the class nor the reference to it is
        // null when the next function gets it.
        unsafe {
            let class = (self.functions().find_class)(self.0, class.as_ptr());
            if class.is_null() {
                return None;
            }
            let class = (self.functions().new_global_reference)(self.0, class);
            if class.is_null() {
                return None;
            }
            let find = self.functions().get_static_method;
            let method = find(self.0, class, name.as_ptr(), signature.as_ptr());
            (!method.is_null()).then_some(StaticMethod { class, method })
        }
    }

    /// Calls a static function that returns an object, and fails when it throws.
    ///
    /// # Safety
    ///
    /// The arguments have the number and the types of the function's signature.
    pub unsafe fn call(
        &self,
        method: &StaticMethod,
        arguments: &[Argument],
    ) -> Result<Reference, Failure> {
        // SAFETY: The method belongs to the class, and the caller guarantees the arguments.
        let result = unsafe {
            let call = self.functions().call_static_object_method;
            call(self.0, method.class, method.method, arguments.as_ptr())
        };
        self.check()?;
        Ok(result)
    }

    /// Runs `body` and drops the local references that it created, so that a long call from Kotlin
    /// does not collect them.
    pub fn frame<T>(&self, body: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
        const REFERENCES: i32 = 8;
        // SAFETY: Both functions take the environment of the calling thread. The second one may run
        // while an exception waits, and ends the frame that the first one started.
        unsafe {
            if (self.functions().push_local_frame)(self.0, REFERENCES) != JNI_OK {
                return Err(Failure::Thrown);
            }
            let result = body();
            (self.functions().pop_local_frame)(self.0, Reference::default());
            result
        }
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
    pub fn all_bytes(&self, array: Reference) -> Result<Vec<u8>, Failure> {
        // SAFETY: Kotlin declares the parameter as an array that is not null.
        let length = unsafe { (self.functions().get_array_length)(self.0, array) };
        self.bytes(array, 0, length)
    }

    /// Keeps the bytes of a direct `ByteBuffer`, or returns `None` for any other buffer, for `null`
    /// and when the virtual machine has no room for the reference.
    ///
    /// # Safety
    ///
    /// `machine` is the virtual machine of this environment. The bytes stay in memory for as long as
    /// `owner` does, which can be the buffer itself, and nothing changes them any more.
    pub unsafe fn keep_buffer(
        &self,
        machine: *mut VirtualMachine,
        owner: Reference,
        buffer: Reference,
    ) -> Option<KeptBuffer> {
        if buffer.is_null() {
            return None;
        }
        // SAFETY: The caller passes a buffer. A direct one gives its address and its length.
        unsafe {
            let start = (self.functions().get_direct_buffer_address)(self.0, buffer);
            let capacity = (self.functions().get_direct_buffer_capacity)(self.0, buffer);
            let length = usize::try_from(capacity).ok()?;
            if start.is_null() {
                return None;
            }
            let owner = (self.functions().new_global_reference)(self.0, owner);
            (!owner.is_null()).then_some(KeptBuffer {
                machine,
                owner,
                start: start.cast(),
                length,
            })
        }
    }

    /// Returns the bytes of a direct `ByteBuffer` for changes, or `None` for any other buffer.
    ///
    /// # Safety
    ///
    /// Nothing else reads or changes the bytes for as long as the caller uses them, and the buffer
    /// stays until then.
    pub unsafe fn changeable_buffer(&self, buffer: Reference) -> Option<&'static mut [u8]> {
        // SAFETY: The caller passes a buffer. A direct one gives its address and its length, and the
        // caller guarantees that nothing else uses the bytes.
        unsafe {
            let address = (self.functions().get_direct_buffer_address)(self.0, buffer);
            let capacity = (self.functions().get_direct_buffer_capacity)(self.0, buffer);
            let length = usize::try_from(capacity).ok()?;
            (!address.is_null())
                .then(|| slice::from_raw_parts_mut(address.cast_mut().cast(), length))
        }
    }

    /// Returns a direct `ByteBuffer` of bytes that only Kotlin uses from now on, or fails after the
    /// virtual machine threw an `OutOfMemoryError`.
    pub fn direct_buffer(&self, bytes: &'static mut [u8]) -> Result<Reference, Failure> {
        let length = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
        // SAFETY: The bytes stay in memory until the process ends, and nothing else borrows them.
        let buffer = unsafe {
            let create = self.functions().new_direct_byte_buffer;
            create(self.0, bytes.as_mut_ptr().cast(), length)
        };
        self.check()?;
        Ok(buffer)
    }

    /// Copies a whole array of integers.
    pub fn integers(&self, array: Reference) -> Result<Vec<i32>, Failure> {
        // SAFETY: Kotlin declares the array as one of integers that is not null, and `integers` has
        // room for as many as it holds.
        let integers = unsafe {
            let length = (self.functions().get_array_length)(self.0, array);
            let mut integers = vec![0; usize::try_from(length).unwrap_or(0)];
            let copy = self.functions().get_int_array_region;
            copy(self.0, array, 0, length, integers.as_mut_ptr());
            integers
        };
        self.check()?;
        Ok(integers)
    }

    /// Copies a whole array of floating-point numbers.
    pub fn floats(&self, array: Reference) -> Result<Vec<f32>, Failure> {
        // SAFETY: Kotlin declares the array as one of floating-point numbers that is not null, and
        // `floats` has room for as many as it holds.
        let floats = unsafe {
            let length = (self.functions().get_array_length)(self.0, array);
            let mut floats = vec![0.0; usize::try_from(length).unwrap_or(0)];
            let copy = self.functions().get_float_array_region;
            copy(self.0, array, 0, length, floats.as_mut_ptr());
            floats
        };
        self.check()?;
        Ok(floats)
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
