use super::{
    Error, HEADER_LENGTH, InlineBox, Line, LineGroup, LineGroupContents, MAGIC, MAJOR_VERSION,
    MINOR_VERSION, RectangleKind, Run, WritingDirection,
};

impl LineGroupContents {
    /// Writes the line group in the format that `docs/DisplayList.md` specifies.
    ///
    /// The writer computes the header's top and bottom from the lines, the rectangles and the
    /// strokes. It writes 0 into every reserved byte, into the first vertical offset of a run that
    /// has none and into the color role of a task box. It writes [`RectangleKind::Other`] with a
    /// byte from 1 to 6 as the kind that the byte names.
    ///
    /// Each run holds only color glyphs or only outline glyphs, as
    /// [`Run::has_color_glyphs`](super::Run::has_color_glyphs) describes. The writer cannot check
    /// that, because it needs the font.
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
        let stroke_count = count(self.strokes.len())?;
        let inline_box_count = count(self.inline_boxes.len())?;
        let length = HEADER_LENGTH
            + self.lines.len() * super::LINE_LENGTH
            + self.runs.len() * super::RUN_LENGTH
            + self.glyphs.len() * super::GLYPH_LENGTH
            + self.vertical_offsets.len() * super::VERTICAL_OFFSET_LENGTH
            + self.rectangles.len() * super::RECTANGLE_LENGTH
            + self.strokes.len() * super::STROKE_LENGTH
            + self.inline_boxes.len() * super::INLINE_BOX_LENGTH;
        let mut bytes = Vec::with_capacity(length);
        let (top, bottom) = self.extent();
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&MAJOR_VERSION.to_le_bytes());
        bytes.extend_from_slice(&MINOR_VERSION.to_le_bytes());
        bytes.extend_from_slice(&count(HEADER_LENGTH)?.to_le_bytes());
        bytes.extend_from_slice(&count(length)?.to_le_bytes());
        write_integers(
            &mut bytes,
            [
                line_count,
                run_count,
                glyph_count,
                vertical_offset_count,
                rectangle_count,
                stroke_count,
                inline_box_count,
                self.flags(),
            ],
        );
        write_floats(&mut bytes, [top, bottom]);
        for line in &self.lines {
            write_line(&mut bytes, line);
        }
        for run in &self.runs {
            write_run(&mut bytes, run);
        }
        for glyph in &self.glyphs {
            bytes.extend_from_slice(&glyph.id.to_le_bytes());
            bytes.extend_from_slice(&glyph.cluster.to_le_bytes());
            bytes.extend_from_slice(&glyph.x.to_le_bytes());
        }
        write_floats(&mut bytes, self.vertical_offsets.iter().copied());
        for rectangle in &self.rectangles {
            let kind = u8::from(rectangle.kind);
            let is_task_box = matches!(
                RectangleKind::from(kind),
                RectangleKind::UncheckedTaskBox | RectangleKind::CheckedTaskBox
            );
            let color = if is_task_box { 0 } else { rectangle.color };
            bytes.push(kind);
            bytes.push(0);
            bytes.extend_from_slice(&color.to_le_bytes());
            write_floats(
                &mut bytes,
                [rectangle.x, rectangle.y, rectangle.width, rectangle.height],
            );
        }
        for stroke in &self.strokes {
            bytes.extend_from_slice(&stroke.color.to_le_bytes());
            bytes.extend_from_slice(&[0; 2]);
            write_floats(
                &mut bytes,
                [
                    stroke.start_x,
                    stroke.start_y,
                    stroke.end_x,
                    stroke.end_y,
                    stroke.thickness,
                ],
            );
        }
        for inline_box in &self.inline_boxes {
            write_inline_box(&mut bytes, inline_box);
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
        let strokes = self.strokes.iter().map(|stroke| {
            let half = stroke.thickness / 2.0;
            (
                stroke.start_y.min(stroke.end_y) - half,
                stroke.start_y.max(stroke.end_y) + half,
            )
        });
        lines
            .chain(rectangles)
            .chain(strokes)
            .reduce(|(top, bottom), (line_top, line_bottom)| {
                (top.min(line_top), bottom.max(line_bottom))
            })
            .unwrap_or((0.0, 0.0))
    }
}

fn write_line(bytes: &mut Vec<u8>, line: &Line) {
    write_floats(
        bytes,
        [
            line.top,
            line.height,
            line.baseline,
            line.ink_top,
            line.ink_bottom,
            line.left,
            line.right,
        ],
    );
    write_integers(
        bytes,
        [
            line.text_start,
            line.text_length,
            line.first_run,
            line.run_count,
            line.first_inline_box,
            line.inline_box_count,
        ],
    );
    bytes.push(match line.direction {
        WritingDirection::LeftToRight => 0,
        WritingDirection::RightToLeft => 1,
    });
    bytes.extend_from_slice(&[0; 3]);
    write_floats(bytes, [line.clear_ink_top, line.clear_ink_bottom]);
}

fn write_run(bytes: &mut Vec<u8>, run: &Run) {
    bytes.extend_from_slice(&run.font.to_le_bytes());
    bytes.extend_from_slice(&run.style.to_le_bytes());
    bytes.push(run.bidi_level);
    bytes.push(
        u8::from(run.has_vertical_offsets)
            | u8::from(run.has_color_glyphs) << 1
            | u8::from(run.hangs) << 2,
    );
    bytes.extend_from_slice(&run.text_length.to_le_bytes());
    write_floats(bytes, [run.x, run.advance]);
    let first_vertical_offset = if run.has_vertical_offsets {
        run.first_vertical_offset
    } else {
        0
    };
    write_integers(
        bytes,
        [
            run.text_start,
            run.first_glyph,
            run.glyph_count,
            first_vertical_offset,
        ],
    );
}

fn write_inline_box(bytes: &mut Vec<u8>, inline_box: &InlineBox) {
    write_integers(
        bytes,
        [
            inline_box.object_id,
            inline_box.object_text_start,
            inline_box.object_text_length,
            inline_box.text_start,
            inline_box.text_length,
        ],
    );
    write_floats(
        bytes,
        [
            inline_box.left,
            inline_box.right,
            inline_box.height,
            inline_box.depth,
        ],
    );
    write_integers(
        bytes,
        [
            inline_box.first_run,
            inline_box.run_count,
            inline_box.first_rectangle,
            inline_box.rectangle_count,
            inline_box.first_stroke,
            inline_box.stroke_count,
        ],
    );
    bytes.push(u8::from(inline_box.scrolls) | u8::from(inline_box.is_attachment) << 1);
    bytes.push(inline_box.bidi_level);
    bytes.extend_from_slice(&[0; 2]);
}

fn write_floats(bytes: &mut Vec<u8>, values: impl IntoIterator<Item = f32>) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn write_integers(bytes: &mut Vec<u8>, values: impl IntoIterator<Item = u32>) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn count(value: usize) -> Result<u32, Error> {
    u32::try_from(value).map_err(|_| Error::Length)
}
