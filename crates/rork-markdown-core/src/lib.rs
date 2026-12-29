//! The core of rork-markdown, which turns streamed Markdown into patches for the platform.
//!
//! A [`Source`] decodes the UTF-8 chunks of a document as they arrive and converts byte offsets
//! into the UTF-16 offsets that patches use. A [`Document`] holds the model of the text, a list of
//! blocks whose records form trees. A [`Writer`] compares each new document with the one it last
//! described and writes a patch in the format that `docs/PatchFormat.md` specifies. A [`Parser`]
//! ties the three together, building the document from the source as the text streams in.
//!
//! # Example
//!
//! ```
//! use rork_markdown_core::{Parser, RecordKind};
//!
//! let mut parser = Parser::new();
//! let mut patches = Vec::new();
//! for chunk in ["# Hel", "lo\n\nA *streamed*", " reply."] {
//!     patches.extend(parser.push(chunk.as_bytes()));
//! }
//! patches.extend(parser.finish());
//! assert!(!patches.is_empty());
//!
//! let kinds: Vec<RecordKind> = parser
//!     .document()
//!     .blocks
//!     .iter()
//!     .map(|block| block.records[0].kind)
//!     .collect();
//! assert_eq!(kinds, [RecordKind::Heading, RecordKind::Paragraph]);
//! ```

#![forbid(unsafe_code)]

mod blocks;
mod characters;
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
mod tasks;
mod text_counts;
mod writer;

pub use blocks::Blocks;
pub use document::{Block, Document, InvalidRecordKind, Record, RecordKind, Strings};
pub use math::MathDelimiters;
pub use parser::{DocumentChange, Parser, ResetError};
pub use source::Source;
pub use tasks::{is_task_unchanged, only_checks_tasks};
pub use text_counts::{TextCounts, TextMetrics};
pub use writer::{RecordPosition, Writer};
