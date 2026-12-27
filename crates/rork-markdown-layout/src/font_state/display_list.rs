//! The display list of a paragraph that a font state laid out.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::display_list::{Error, LineGroup, LineGroupContents};
use crate::geometry::{self, Geometry, LineGroupExtent, LineGroups};
use crate::typesetter::ParagraphStyle;

/// The layout of one paragraph, as the line groups of its display list.
///
/// It owns its bytes, never changes and stays valid after the font state that laid it out is gone.
#[derive(Debug)]
pub struct DisplayList {
    line_groups: Box<[StoredLineGroup]>,
    text: Box<[u16]>,
    /// The style that laid the paragraph out, without its tab stops, minimum line height and
    /// language. The geometry queries read its width, direction and indents, and the layout of an
    /// element its spacing.
    style: ParagraphStyle<'static>,
    formulas_shown_as_source: Box<[u32]>,
}

impl DisplayList {
    /// Writes the line groups that `style` laid out from the UTF-16 `text`.
    pub(super) fn new(
        line_groups: &[LineGroupContents],
        text: Box<[u16]>,
        style: &ParagraphStyle<'_>,
        formulas_shown_as_source: Box<[u32]>,
    ) -> Result<Self, Error> {
        let line_groups = line_groups
            .iter()
            .zip(geometry::extents(line_groups))
            .map(|(line_group, extent)| {
                line_group
                    .to_bytes()
                    .map(|bytes| StoredLineGroup::new(&bytes, extent, &line_group.pen_positions))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            line_groups,
            text,
            style: ParagraphStyle {
                width: style.width,
                direction: style.direction,
                first_line_head_indent: style.first_line_head_indent,
                head_indent: style.head_indent,
                tail_indent: style.tail_indent,
                line_spacing: style.line_spacing,
                paragraph_spacing_before: style.paragraph_spacing_before,
                paragraph_spacing: style.paragraph_spacing,
                ..ParagraphStyle::default()
            },
            formulas_shown_as_source,
        })
    }

    /// Returns the number of line groups.
    #[must_use]
    pub fn line_group_count(&self) -> usize {
        self.line_groups.len()
    }

    /// Returns the bytes of the line group at an index, or `None` past the last one.
    ///
    /// They start at an address that divides by 4, so a renderer can read their values in place.
    #[must_use]
    pub fn line_group(&self, index: usize) -> Option<&[u8]> {
        self.line_groups.get(index).map(StoredLineGroup::bytes)
    }

    /// Returns the text that the lines show, in UTF-16.
    #[must_use]
    pub fn text(&self) -> &[u16] {
        &self.text
    }

    /// Returns the parts of the paragraph's style that finding a place in its lines takes.
    ///
    /// They are the width, the direction, the indents and the spacing. Everything else, such as the
    /// tab stops and the language, has the value of [`ParagraphStyle::default`].
    #[must_use]
    pub fn style(&self) -> &ParagraphStyle<'_> {
        &self.style
    }

    /// Returns the identities of the formulas that show their source, in the order of the text.
    #[must_use]
    pub fn formulas_shown_as_source(&self) -> &[u32] {
        &self.formulas_shown_as_source
    }
}

/// The bytes of one line group, kept in 4-byte words so that they start on a 4-byte boundary.
#[derive(Debug)]
struct StoredLineGroup {
    words: Box<[u32]>,
    len: usize,
    extent: Option<LineGroupExtent>,
    pen_positions: Box<[f32]>,
}

impl StoredLineGroup {
    fn new(bytes: &[u8], extent: Option<LineGroupExtent>, pen_positions: &[f32]) -> Self {
        let words = bytes
            .chunks(4)
            .map(|chunk| {
                let mut word = [0; 4];
                word[..chunk.len()].copy_from_slice(chunk);
                u32::from_ne_bytes(word)
            })
            .collect();
        Self {
            words,
            len: bytes.len(),
            extent,
            pen_positions: pen_positions.into(),
        }
    }

    fn bytes(&self) -> &[u8] {
        &bytemuck::cast_slice(&self.words)[..self.len]
    }
}

/// The line groups of a display list as one geometry query reads them.
///
/// Reading a line group checks all its bytes, and one query can read a line group many times, so
/// the query keeps the reader of each line group it has checked.
#[derive(Debug)]
pub struct CheckedLineGroups<'a> {
    display_list: &'a DisplayList,
    readers: RefCell<HashMap<usize, Option<LineGroup<'a>>>>,
}

impl<'a> CheckedLineGroups<'a> {
    /// Creates the line groups of a display list before any of them is read.
    #[must_use]
    pub fn new(display_list: &'a DisplayList) -> Self {
        Self {
            display_list,
            readers: RefCell::new(HashMap::new()),
        }
    }

    /// Returns the geometry queries over the display list's line groups and text.
    #[must_use]
    pub fn geometry(&self) -> Geometry<'_, Self> {
        Geometry::from_display_list(self, &self.display_list.text, &self.display_list.style)
    }
}

impl LineGroups for CheckedLineGroups<'_> {
    fn count(&self) -> usize {
        self.display_list.line_groups.len()
    }

    fn extent(&self, index: usize) -> Option<LineGroupExtent> {
        self.display_list.line_groups.get(index)?.extent.clone()
    }

    fn group(&self, index: usize) -> Option<LineGroup<'_>> {
        if let Some(reader) = self.readers.borrow().get(&index) {
            return *reader;
        }
        let reader = self
            .display_list
            .line_group(index)
            .and_then(|bytes| LineGroup::new(bytes).ok());
        self.readers.borrow_mut().insert(index, reader);
        reader
    }

    fn pen_positions(&self, index: usize) -> &[f32] {
        self.display_list
            .line_groups
            .get(index)
            .map_or(&[], |group| &group.pen_positions)
    }
}
