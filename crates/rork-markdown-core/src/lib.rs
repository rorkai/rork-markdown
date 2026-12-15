//! The core of rork-markdown, which turns a streamed reply into patches for the platform.
//!
//! A [`Source`] decodes the UTF-8 chunks of a reply as they arrive and converts byte offsets into
//! the UTF-16 offsets that patches use. A [`Document`] holds the model of the reply, a list of
//! blocks whose records form trees. A [`Writer`] compares each new document with the one it last
//! described and writes a patch in the format that `docs/PatchFormat.md` specifies. A [`Parser`]
//! ties the three together, building the document from the source as the reply streams in.
//! The [`characters`] module answers what `CommonMark` asks of Unicode and the HTML Standard about
//! single characters.

#![forbid(unsafe_code)]

mod blocks;
pub mod characters;
mod definition;
mod document;
mod escape;
mod html;
mod inline;
mod leaf;
mod math;
mod memory;
mod model;
mod parser;
mod patch;
mod plan;
mod reference;
mod source;
mod writer;

pub use blocks::Blocks;
pub use document::{Block, Document, InvalidRecordKind, Record, RecordKind, Strings};
pub use parser::Parser;
pub use source::Source;
pub use writer::{RecordPosition, Writer};
