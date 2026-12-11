//! Panics inside the export that the `RMD_INJECT_PANIC` environment variable names.
//!
//! A host test sets the variable to an export's name, such as `rmd_append`, right before a call
//! and removes it right after. The export reads the variable on every call, so it panics on each
//! call while the variable names it. The module exists only with the `panic-injection` feature.

use crate::Function;

/// The environment variable that names the export to panic in.
const VARIABLE: &str = "RMD_INJECT_PANIC";

/// Panics if `RMD_INJECT_PANIC` holds the name of `function`.
#[expect(
    clippy::panic,
    clippy::manual_assert,
    reason = "The panic-injection feature exists to panic inside an export on request."
)]
pub(crate) fn panic_if_selected(function: Function) {
    if std::env::var_os(VARIABLE).is_some_and(|value| value == function.name()) {
        panic!("{VARIABLE} selected {}", function.name());
    }
}
