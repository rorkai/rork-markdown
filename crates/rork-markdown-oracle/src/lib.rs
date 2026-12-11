//! The reference decoder and consumer of the patch format that `Docs/PatchFormat.md` defines.
//!
//! The crate builds the fixtures in `fixtures/patches` and replays them. Each fixture case is a
//! folder with an `input.txt` that lists its steps, the patches those steps deliver as `1.bin`,
//! `2.bin` and so on, and an `expected.txt` with the transcript that replaying the steps prints.
//! A decoder in another language passes when it replays every case into the same transcript.
//!
//! Only tests and the `fixtures` binary use the crate. A parser never links it.

#![forbid(unsafe_code)]

mod builder;
mod consumer;
mod decode;
mod failure;
mod fixtures;
mod format;
mod text;

pub use fixtures::{FixtureFile, fixture_files, replay};
