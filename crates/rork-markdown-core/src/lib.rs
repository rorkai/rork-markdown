//! The core of rork-markdown, which turns a streamed reply into patches for the platform.
//!
//! A [`Source`] decodes the UTF-8 chunks of a reply as they arrive and converts byte offsets into
//! the UTF-16 offsets that patches use. A [`Document`] holds the model of the reply, a list of
//! blocks whose records form trees. A [`Writer`] compares each new document with the one it last
//! described and writes a patch in the format that `docs/PatchFormat.md` specifies.
//!
//! The parser that builds documents from the source is not part of the crate yet.

#![forbid(unsafe_code)]

mod document;
mod patch;
mod plan;
mod source;
mod writer;

pub use document::{Block, Document, Kind, Record, Strings};
pub use source::Source;
pub use writer::{Position, Writer};
