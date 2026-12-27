//! A second Rust library for the link check in `ios/Checks/LinkCheck`.
//!
//! It stands in for any other Rust library an app links. It ships as a plain static library, so
//! its copy of the Rust standard library and runtime keeps its global symbols. The core's
//! prelinked xcframework has to link and run next to it.

use std::panic;

/// Sends `value` through an unwind and catches it again, then returns what came back.
///
/// The payload is `value` formatted as text, so one call allocates, unwinds and catches inside
/// this library's own runtime. It returns `value` when all of that works and 0 when the payload
/// is lost. It never prints, because the unwind does not run the panic hook.
#[unsafe(no_mangle)]
pub extern "C" fn neighbor_round_trip(value: u32) -> u32 {
    match panic::catch_unwind(|| -> u32 { panic::resume_unwind(Box::new(value.to_string())) }) {
        Ok(_) => 0,
        Err(payload) => payload
            .downcast::<String>()
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(0),
    }
}
