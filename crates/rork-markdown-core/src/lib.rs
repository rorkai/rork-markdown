//! The core of rork-markdown, which turns a streamed reply into patches for the platform.
//!
//! A [`Source`] decodes the UTF-8 chunks of a reply as they arrive and converts byte offsets into
//! the UTF-16 offsets that patches use.
//!
//! The parser and the patch writer are not part of the crate yet.

#![forbid(unsafe_code)]

mod source;

pub use source::Source;
