//! The text that shows where a link goes, for the menu of the link.

use rork_markdown_layout::link_address;

use crate::call;
use crate::jni::{NativeMethod, RawEnvironment, Reference};

/// Returns the function that `CoreLibrary` declares for the address of a link.
pub fn functions() -> [NativeMethod; 1] {
    [NativeMethod::new(
        c"shownAddress",
        c"([B)[B",
        shown_address as *const _,
    )]
}

unsafe extern "system" fn shown_address(
    environment: *mut RawEnvironment,
    _library: Reference,
    address: Reference,
) -> Reference {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe {
        call(environment, |environment| {
            let address = environment.all_bytes(address)?;
            let shown = link_address::shown_address(&String::from_utf8_lossy(&address));
            environment.byte_array(shown.as_bytes())
        })
    }
}
