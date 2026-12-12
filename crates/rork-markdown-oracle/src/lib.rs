//! The reference decoder and consumer of the patch format that `docs/PatchFormat.md` defines.
//!
//! The crate builds the fixtures in `fixtures/patches` and replays them. Each fixture case is a
//! folder with an `input.txt` that lists its steps, the patches those steps deliver as `1.bin`,
//! `2.bin` and so on, and an `expected.txt` with the transcript that replaying the steps prints.
//! A decoder in another language passes when it replays every case into the same transcript.
//!
//! Tests of a patch writer use the [`Consumer`] to apply what the writer writes and compare the
//! result with the model the writer described. Only tests and the `fixtures` binary use the
//! crate. A parser never links it.

#![forbid(unsafe_code)]

mod builder;
mod consumer;
mod decode;
mod failure;
mod fixtures;
mod format;
mod text;

pub use consumer::{Consumer, Delivery, Outcome};
pub use decode::{Ancestor, Diagnostic, Operation, Record};
pub use failure::Failure;
pub use fixtures::{FixtureFile, fixture_files, replay};

/// Decodes a patch and returns its operations.
///
/// # Errors
///
/// Returns the first check of the header, the sections or the operations that the patch fails.
/// The checks that compare the patch with a consumer's model do not run.
pub fn operations(patch: &[u8]) -> Result<Vec<Operation>, Failure> {
    let header = decode::header(patch)?;
    Ok(decode::body(patch, header)?.operations)
}
