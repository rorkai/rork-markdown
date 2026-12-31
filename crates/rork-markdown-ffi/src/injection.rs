//! Panics inside the export that the `RMD_INJECT_PANIC` environment variable names.
//!
//! A host test sets the variable to an export's name, such as `rmd_parser_append`, right before a call
//! and removes it right after. The export reads the variable on every call, so it panics on each
//! call while the variable names it. The module exists only with the `panic-injection` feature.

#[cfg(test)]
use std::cell::Cell;

use crate::Function;

/// The variable that names an export.
#[cfg(not(test))]
const VARIABLE: &str = "RMD_INJECT_PANIC";

#[cfg(test)]
thread_local! {
    /// The export that panics on this thread.
    ///
    /// The tests of the crate run at the same time in one process, so the variable would also make
    /// the calls of other tests panic.
    pub(crate) static SELECTED: Cell<Option<Function>> = const { Cell::new(None) };
}

/// Panics if the host selected `function`.
#[expect(
    clippy::panic,
    clippy::manual_assert,
    reason = "The panic-injection feature exists to panic inside an export on request."
)]
pub(crate) fn panic_if_selected(function: Function) {
    if is_selected(function) {
        panic!("The host selected {}", function.name());
    }
}

#[cfg(not(test))]
fn is_selected(function: Function) -> bool {
    std::env::var_os(VARIABLE).is_some_and(|value| value == function.name())
}

#[cfg(test)]
fn is_selected(function: Function) -> bool {
    SELECTED
        .get()
        .is_some_and(|selected| selected.name() == function.name())
}
