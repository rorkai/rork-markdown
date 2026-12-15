//! The text layout of rork-markdown.
//!
//! The layout turns each paragraph of a reply into a display list that a platform renderer draws.
//! The [`display_list`] module holds the format of a display list, which `docs/DisplayList.md`
//! specifies, with a reader that checks a line group and a writer that builds one.

#![forbid(unsafe_code)]

pub mod display_list;
