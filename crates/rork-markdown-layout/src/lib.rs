//! The text layout of rork-markdown.
//!
//! The layout turns each paragraph of a reply into a display list that a platform renderer draws.
//! The [`display_list`] module holds the format of a display list, which `docs/DisplayList.md`
//! specifies, with a reader that checks a line group and a writer that builds one.
//! The [`analysis`] module finds where the lines of a paragraph can break and the bidi level and
//! script of each character. The [`font`] module reads the tables of the fonts that the platform
//! chooses, and the [`shape`] module shapes text with them through HarfRust. The [`fallback`]
//! module gives text that a font cannot show a font that the platform picks. The [`typesetter`]
//! module puts these together, breaking a paragraph into lines at a width and writing the lines as
//! line groups. The [`geometry`] module finds where carets, selections and ranges of text lie in
//! those lines.
//! The [`table`] module sets the widths of a table's columns from the measures of its cells.
//! The [`math`] module typesets the formulas that the math crate reads, by TeX's rules and the
//! math font's `MATH` table.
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

pub mod analysis;
pub mod display_list;
pub mod fallback;
pub mod font;
pub mod geometry;
pub mod math;
pub mod shape;
pub mod table;
pub mod typesetter;

/// Gives back the room that `items` has past a sixteenth more than its length, once it has grown
/// to an eighth more, so that a list that grows by a little at each layout copies itself about
/// twice each time it grows by a sixteenth.
pub(crate) fn shrink_to_length<T>(items: &mut Vec<T>) {
    if items.capacity() > items.len() + items.len() / 8 {
        items.shrink_to(items.len() + items.len() / 16);
    }
}

/// Returns the bytes that `items` takes, room past its length included.
#[cfg(test)]
pub(crate) fn held<T>(items: &Vec<T>) -> usize {
    items.capacity() * size_of::<T>()
}
