//! The text layout of rork-markdown.
//!
//! The layout turns each paragraph of a document into a display list that a platform renderer
//! draws. The [`display_list`] module holds the format of a display list, which
//! `docs/DisplayList.md` specifies, with a reader that checks a line group and a writer that builds
//! one. The [`analysis`] module finds where the lines of a paragraph can break and the bidi level
//! and script of each character. The [`font`] module reads the tables of the fonts that the
//! platform chooses, and the [`shape`] module shapes text with them through HarfRust. The
//! [`fallback`] module gives text that a font cannot show a font that the platform picks. The
//! [`typesetter`] module puts these together, breaking a paragraph into lines at a width and
//! writing the lines as line groups. The [`geometry`] module finds where carets, selections and
//! ranges of text lie in those lines. The [`mod@block_text`] module builds the text of an element
//! with the attributes of a [`mod@style`]. The [`attributed_text`] module cuts the text of an
//! element into its paragraphs and gives each of them the form that the typesetter takes. The
//! [`mod@fragment`] module stacks the paragraphs and finds where their backgrounds, links,
//! strikethroughs and underlines lie. The [`mod@document`] module places the blocks of a whole
//! document while its text changes and is laid out. The [`mod@collection`] module places the
//! documents and the views of an app in a scrolling list. The [`end_follower`] module keeps a reader
//! at the end of a scrolling view while its content grows. The [`excerpt`] module writes the
//! selected part of some elements as Markdown or as HTML. The [`text_units`] module finds the
//! characters, the words and the paragraphs of a text. The [`table`] module sets the widths of a
//! table's columns from the measures of its cells. The [`mod@font_state`] module holds the fonts
//! and the answers of the platform that every layout shares, and lays out a paragraph, the text of
//! an element or a table row with them. The [`mod@element_layout`] module puts these together for
//! the elements of a document. The [`element_geometry`] module finds the carets and the selection
//! of a laid-out element. The [`mod@code_header`] module names the language of a code block and
//! measures the row above the code. The [`code_highlights`] module cuts the colors of a highlighter
//! to the lines of the code. The [`mod@images`] module finds the images in the text of an
//! element and sets the sizes of their boxes. The [`accessibility`] module finds where a screen
//! reader stops in a document and what it reads there. The [`link_address`] module shows where a
//! link goes. The [`focus`] module finds the link or the button that an arrow key goes to. The
//! [`math`] module typesets the formulas that the math crate reads, by TeX's rules and the math
//! font's `MATH` table.
//!
//! # Examples
//!
//! The layout writes a line group, and a renderer reads it in place.
//!
//! ```
//! use rork_markdown_layout::display_list::{Line, LineGroup, LineGroupContents};
//!
//! let mut contents = LineGroupContents::new();
//! contents.lines.push(Line { height: 20.0, baseline: 16.0, ..Line::default() });
//! let bytes = contents.to_bytes()?;
//! let group = LineGroup::new(&bytes)?;
//! assert_eq!(group.line_count(), 1);
//! assert_eq!(group.line(0).map(|line| line.height), Some(20.0));
//! # Ok::<(), rork_markdown_layout::display_list::Error>(())
//! ```

#![forbid(unsafe_code)]

pub mod accessibility;
pub mod analysis;
pub mod attributed_text;
pub mod block_text;
pub mod code_header;
pub mod code_highlights;
pub mod collection;
pub mod content;
pub mod display_list;
pub mod document;
pub mod element_geometry;
pub mod element_layout;
pub mod end_follower;
pub mod excerpt;
pub mod fallback;
pub mod focus;
pub mod font;
pub mod font_state;
pub mod fragment;
pub mod geometry;
pub mod images;
pub mod language;
pub mod link_address;
pub mod math;
pub mod script_sample;
pub mod shape;
pub mod style;
pub mod table;
pub mod text_units;
pub mod typesetter;
