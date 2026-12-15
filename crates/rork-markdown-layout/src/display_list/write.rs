use super::{
    Error, HEADER_LENGTH, LineGroup, LineGroupContents, MAGIC, MAJOR_VERSION, MINOR_VERSION,
    WritingDirection,
};

impl LineGroupContents {
    /// Writes the line group in the format that `docs/DisplayList.md` specifies.
    ///
    /// The writer computes the header's top and bottom from the lines and the rectangles, and it
    /// writes 0 into every reserved byte and into the first vertical offset of a run that has
    /// none. It writes [`RectangleKind::Other`](super::RectangleKind::Other) with a byte from 1
    /// to 4 as the kind that the byte names.
    ///
    /// Each run holds only color glyphs or only outline glyphs, as
    /// [`Run::has_color_glyphs`](super::Run::has_color_glyphs) describes. The writer cannot check
    /// that, because it needs the font.
    ///
    /// # Examples
    ///
    /// ```
    /// use rork_markdown_layout::display_list::{Glyph, Line, LineGroup, LineGroupContents, Run};
    ///
    /// let contents = LineGroupContents {
    ///     lines: vec![Line {
    ///         height: 20.0,
    ///         baseline: 16.0,
    ///         ink_top: 2.0,
    ///         ink_bottom: 19.0,
    ///         right: 15.0,
    ///         text_length: 2,
    ///         run_count: 1,
    ///         ..Line::default()
    ///     }],
    ///     runs: vec![Run {
    ///         text_length: 2,
    ///         advance: 15.0,
    ///         glyph_count: 2,
    ///         ..Run::default()
    ///     }],
    ///     glyphs: vec![
    ///         Glyph { id: 43, cluster: 0, x: 0.0 },
    ///         Glyph { id: 44, cluster: 1, x: 7.5 },
    ///     ],
    ///     ..LineGroupContents::default()
    /// };
    /// let bytes = contents.to_bytes()?;
    /// let group = LineGroup::new(&bytes)?;
    /// assert_eq!((group.top(), group.bottom()), (0.0, 20.0));
    /// assert_eq!(group.to_contents(), contents);
    /// # Ok::<(), rork_markdown_layout::display_list::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the first check of the format that the written bytes fail, so the bytes that it
    /// returns always read back.
    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        let line_count = count(self.lines.len())?;
        let run_count = count(self.runs.len())?;
        let glyph_count = count(self.glyphs.len())?;
        let vertical_offset_count = count(self.vertical_offsets.len())?;
        let rectangle_count = count(self.rectangles.len())?;
        let length = HEADER_LENGTH
            + self.lines.len() * super::LINE_LENGTH
            + self.runs.len() * super::RUN_LENGTH
            + self.glyphs.len() * super::GLYPH_LENGTH
            + self.vertical_offsets.len() * super::VERTICAL_OFFSET_LENGTH
            + self.rectangles.len() * super::RECTANGLE_LENGTH;
        let mut bytes = Vec::with_capacity(length);
        let (top, bottom) = self.extent();
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&MAJOR_VERSION.to_le_bytes());
        bytes.extend_from_slice(&MINOR_VERSION.to_le_bytes());
        bytes.extend_from_slice(&count(HEADER_LENGTH)?.to_le_bytes());
        bytes.extend_from_slice(&count(length)?.to_le_bytes());
        for value in [
            line_count,
            run_count,
            glyph_count,
            vertical_offset_count,
            rectangle_count,
            self.flags(),
        ] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&top.to_le_bytes());
        bytes.extend_from_slice(&bottom.to_le_bytes());
        for line in &self.lines {
            for value in [
                line.top,
                line.height,
                line.baseline,
                line.ink_top,
                line.ink_bottom,
                line.left,
                line.right,
            ] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in [
                line.text_start,
                line.text_length,
                line.first_run,
                line.run_count,
            ] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.push(match line.direction {
                WritingDirection::LeftToRight => 0,
                WritingDirection::RightToLeft => 1,
            });
            bytes.extend_from_slice(&[0; 3]);
        }
        for run in &self.runs {
            bytes.extend_from_slice(&run.font.to_le_bytes());
            bytes.extend_from_slice(&run.style.to_le_bytes());
            bytes.push(run.bidi_level);
            bytes.push(u8::from(run.has_vertical_offsets) | u8::from(run.has_color_glyphs) << 1);
            bytes.extend_from_slice(&run.text_length.to_le_bytes());
            bytes.extend_from_slice(&run.x.to_le_bytes());
            bytes.extend_from_slice(&run.advance.to_le_bytes());
            bytes.extend_from_slice(&run.text_start.to_le_bytes());
            bytes.extend_from_slice(&run.first_glyph.to_le_bytes());
            bytes.extend_from_slice(&run.glyph_count.to_le_bytes());
            let first_vertical_offset = if run.has_vertical_offsets {
                run.first_vertical_offset
            } else {
                0
            };
            bytes.extend_from_slice(&first_vertical_offset.to_le_bytes());
        }
        for glyph in &self.glyphs {
            bytes.extend_from_slice(&glyph.id.to_le_bytes());
            bytes.extend_from_slice(&glyph.cluster.to_le_bytes());
            bytes.extend_from_slice(&glyph.x.to_le_bytes());
        }
        for offset in &self.vertical_offsets {
            bytes.extend_from_slice(&offset.to_le_bytes());
        }
        for rectangle in &self.rectangles {
            bytes.push(u8::from(rectangle.kind));
            bytes.push(0);
            bytes.extend_from_slice(&rectangle.color.to_le_bytes());
            for value in [rectangle.x, rectangle.y, rectangle.width, rectangle.height] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        LineGroup::new(&bytes)?;
        Ok(bytes)
    }

    fn flags(&self) -> u32 {
        u32::from(self.continues_from_previous) | u32::from(self.continues_into_next) << 1
    }

    fn extent(&self) -> (f32, f32) {
        let lines = self.lines.iter().map(|line| {
            (
                line.top.min(line.ink_top),
                (line.top + line.height).max(line.ink_bottom),
            )
        });
        let rectangles = self
            .rectangles
            .iter()
            .map(|rectangle| (rectangle.y, rectangle.y + rectangle.height));
        lines
            .chain(rectangles)
            .reduce(|(top, bottom), (line_top, line_bottom)| {
                (top.min(line_top), bottom.max(line_bottom))
            })
            .unwrap_or((0.0, 0.0))
    }
}

fn count(value: usize) -> Result<u32, Error> {
    u32::try_from(value).map_err(|_| Error::Length)
}
