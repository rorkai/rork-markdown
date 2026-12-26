//! The exports that lay out a block of a reply.
//!
//! A host gives the text of a block with its fonts, its looks and the styles of its paragraphs to
//! `rmd_unit_layout_create`. The layout holds the display list of each paragraph, and in the
//! coordinates of the block the lines, the backgrounds, the links, the strikethroughs and the
//! underlines, the rules of the formulas and the reach of the ink.

use std::mem::{self, MaybeUninit};
use std::ops::Range;
use std::ptr;
use std::sync::{Arc, PoisonError};

use rork_markdown_layout::unit::{
    self, GlyphInk, Paragraph, TextRun, TextWidths, Unit, UnitLayout,
};
use rork_markdown_layout::unit_text::{StyledParagraphs, text_runs};

use super::unit_text::{ParagraphLayout, RmdUnit, TypesetParagraphs, UnitText};
use super::{CheckedLineGroups, RmdDisplayList, RmdFontState, outputs, values, write};
use crate::{Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RmdStatus};
use crate::{clear, guarded, panic_if_selected};

/// The index that stands for no background and for no link in an `RmdTextRun`.
pub const RMD_NO_INDEX: u32 = 0xFFFF_FFFF_u32;

/// A stretch of a unit's text in one look.
///
/// The host names colors and links by numbers of its own. Two stretches of text have one color
/// exactly when their numbers are equal.
#[derive(Debug)]
#[repr(C)]
pub struct RmdTextRun {
    /// The offset in UTF-16 code units where the stretch ends. It starts where the one before it
    /// ends.
    pub end: u32,
    /// The color of the text.
    pub color: u32,
    /// The color behind the text, or `RMD_NO_INDEX` without one.
    pub background: u32,
    /// The link that the text belongs to, or `RMD_NO_INDEX` outside links.
    pub link: u32,
    /// The index of the font that the text asks for, which fallback can replace.
    pub font: u16,
    /// Whether a line strikes the text through.
    pub is_struck: bool,
    /// Whether the text is underlined.
    pub is_underlined: bool,
}

/// Two edges or two heights in points. The start lies past the end when there is nothing between
/// them, as for the ink of a line without any.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdSpan {
    /// The left edge or the top.
    pub start: f64,
    /// The right edge or the bottom.
    pub end: f64,
}

/// A line of a unit, in points from the top left corner of the unit with y growing down.
#[derive(Debug)]
#[repr(C)]
pub struct RmdUnitLine {
    /// The top of the line's box.
    pub top: f64,
    /// The height of the line's box with the space below the line, apart from the spacing before the
    /// next paragraph.
    pub height: f64,
    /// The left edge of the line's text.
    pub left: f64,
    /// The width of the line's text, without the whitespace at its end.
    pub width: f64,
    /// The right edge of the line's text with the whitespace at its end.
    pub reach: f64,
    /// The baseline.
    pub baseline: f64,
    /// How far below its place in its display list the line lies.
    pub offset: f64,
    /// The heights of the ink of the line's glyphs.
    pub ink: RmdSpan,
    /// The heights that the backgrounds, the strikethroughs, the underlines and the shapes of the
    /// line span at 1, 2 and 3 pixels per point.
    pub painted: RmdSpan,
    /// The heights where a point finds the line. They are equal when the ink of other lines covers
    /// the line.
    pub held: RmdSpan,
    /// The left and right edges of the line's glyphs, formulas, strikethroughs and underlines.
    pub drawn: RmdSpan,
    /// The index of the line's paragraph.
    pub paragraph: u32,
    /// The index in the paragraph's display list of the line group that holds the line.
    pub line_group: u32,
    /// The index of the line in its line group.
    pub line: u32,
    /// How many line groups hold a part of the line. Each part after the first is the first line of
    /// the next line group.
    pub part_count: u32,
    /// The offset in UTF-16 code units of the line's first character.
    pub text_start: u32,
    /// Whether the line's paragraph runs from right to left.
    pub is_right_to_left: bool,
}

/// What a rectangle of a unit draws, as `docs/DisplayList.md` numbers it.
pub type RmdRectangleKind = u32;

/// The rectangle is a background behind text.
pub const RMD_RECTANGLE_BACKGROUND: RmdRectangleKind = 1_u32;

/// The rectangle is a part of an underline.
pub const RMD_RECTANGLE_UNDERLINE: RmdRectangleKind = 2_u32;

/// The rectangle is a strikethrough.
pub const RMD_RECTANGLE_STRIKETHROUGH: RmdRectangleKind = 3_u32;

/// The rectangle is a rule of a formula, such as the line of a fraction.
pub const RMD_RECTANGLE_RULE: RmdRectangleKind = 4_u32;

/// A rectangle that a unit draws, in points from the top left corner of the unit.
#[derive(Debug)]
#[repr(C)]
pub struct RmdUnitRectangle {
    /// The left edge.
    pub x: f64,
    /// The top.
    pub y: f64,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
    /// For the bar of a radical, the baseline of the radical sign that it continues, and not a
    /// number for any other rectangle.
    ///
    /// A renderer that moves glyphs to whole pixels moves the bar as far as the sign, so that the
    /// two meet.
    pub sign_baseline: f64,
    /// The color, as `RmdTextRun` names it.
    pub color: u32,
    /// The index of the line.
    pub line: u32,
    /// What the rectangle draws.
    pub kind: RmdRectangleKind,
}

/// Where a stretch of text lies on a line, in points from the left edge of the unit.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdTextExtent {
    /// The left edge.
    pub left: f64,
    /// The right edge.
    pub right: f64,
    /// The number of the link, or the index of the shape.
    pub source: u32,
    /// The index of the line.
    pub line: u32,
}

/// What a unit layout holds, which `rmd_unit_layout_contents` gives. The pointers stay valid until
/// the layout is freed, and each is null when its count is 0.
#[derive(Debug)]
#[repr(C)]
pub struct RmdUnitContents {
    /// The lines from top to bottom.
    pub lines: *const RmdUnitLine,
    /// The number of `lines`.
    pub line_count: usize,
    /// The backgrounds of the text in the order of the lines.
    pub backgrounds: *const RmdUnitRectangle,
    /// The number of `backgrounds`.
    pub background_count: usize,
    /// The rules of the formulas in the order of the lines.
    pub formula_rules: *const RmdUnitRectangle,
    /// The number of `formula_rules`.
    pub formula_rule_count: usize,
    /// Where the links lie, link after link in the order of the text, and each of them line after
    /// line.
    pub links: *const RmdTextExtent,
    /// The number of `links`.
    pub link_count: usize,
    /// Where the shapes lie on the lines that hold their first characters, in the order of the
    /// text.
    pub shapes: *const RmdTextExtent,
    /// The number of `shapes`.
    pub shape_count: usize,
    /// The identities of the formulas that lay out as their source, in the order of the text. A
    /// host that finds an open formula here sets its `shows_source` in each later layout, as
    /// `rmd_display_list_formulas_shown_as_source` describes.
    pub source_formulas: *const u32,
    /// The number of `source_formulas`.
    pub source_formula_count: usize,
    /// The number of paragraphs, which `rmd_unit_layout_paragraph` gives.
    pub paragraph_count: usize,
    /// About how many bytes of memory the layout takes apart from its display lists.
    pub byte_count: usize,
    /// The height of the unit in whole points, which holds the box of every line.
    pub height: f64,
    /// The distance from the top of the unit to where the text after it starts.
    pub advance: f64,
    /// The heights of the ink that the units around stay clear of. They leave out what glyphs such
    /// as U+2502 draw past their line to join the lines around it.
    pub clear_ink: RmdSpan,
    /// The left and right edges of what the unit draws apart from its shapes. They and the
    /// members below leave out the lines that scroll on cards of their own.
    pub drawn: RmdSpan,
    /// How far the ink of a glyph reaches from the glyph's origin, to the left as a distance of at
    /// most 0 and to the right.
    pub glyph_reach: RmdSpan,
    /// The width of the widest ink of a glyph.
    pub glyph_width: f64,
    /// The width in whole points of the widest line with the white space at its end.
    ///
    /// This width and the two after it are what `rmd_table_column_widths` takes for a cell, and 0
    /// when the unit names no `measured_words`.
    pub text_width: f64,
    /// The width in whole points of the widest of the measured words.
    pub word_width: f64,
    /// The width in whole points of the widest piece of a formula, or 0 without formulas.
    pub piece_width: f64,
    /// Whether a line has a strikethrough or an underline.
    pub is_decorated: bool,
}

/// A paragraph of a unit layout, or several that share one display list, which
/// `rmd_unit_layout_paragraph` gives.
#[derive(Debug)]
#[repr(C)]
pub struct RmdUnitParagraph {
    /// The display list, which belongs to the layout and stays valid until the layout is freed. The
    /// caller does not free it.
    pub display_list: *const RmdDisplayList,
    /// The offset in UTF-16 code units where the paragraph starts in the text of the unit.
    pub text_start: u32,
    /// The number of code units of the paragraph with the separator that ends it.
    pub text_length: u32,
}

/// The paragraphs and the lines of a unit and what they draw.
///
/// Create one with `rmd_unit_layout_create` and free it with `rmd_unit_layout_free`. It never
/// changes and stays valid after the font state that it came from is freed. Every call that takes
/// one, except the free call, may run on any thread at the same time as others.
#[derive(Debug)]
pub struct RmdUnitLayout {
    paragraphs: Box<[ParagraphLayout]>,
    formulas_shown_as_source: Box<[u32]>,
    lines: Box<[RmdUnitLine]>,
    backgrounds: Box<[RmdUnitRectangle]>,
    formula_rules: Box<[RmdUnitRectangle]>,
    links: Box<[RmdTextExtent]>,
    shapes: Box<[RmdTextExtent]>,
    /// The widths of the text for the column of a table, or zeros when the unit measures nothing.
    widths: TextWidths,
    /// What the layout crate gave, without the lists above.
    rest: UnitLayout,
}

/// Lays out the text of a unit.
///
/// The core lays out each paragraph as `rmd_display_list_create` does, with the fonts of the runs.
/// Paragraphs of one style whose direction is set and that have no space between them, such as the
/// lines of code, can share a display list. A paragraph whose first line turns out to run from
/// right to left while its direction is `RMD_WRITING_DIRECTION_NATURAL` has its indents and tab
/// stops mirrored to the other side, apart from `left_padding` and `right_padding`. A font can join
/// letters of different looks in one glyph, and `splits_ligature` tells whether the core shapes
/// them apart. A link that holds the first character of a glyph and ends inside it covers the rest
/// of the glyph too, up to the next link. A vertical tab lays out as a space, and so does each tab
/// after the 256th of a paragraph.
///
/// The core then stacks the paragraphs and places what their text draws besides its glyphs. A line
/// keeps its paragraph's line spacing below it, the spacing before a paragraph lies above its first
/// line, and the spacing after it below its last line. A line grows above its glyphs by whole
/// points where its ink would reach into the ink of an earlier paragraph, or where a background, a
/// strikethrough, an underline or a shape on it would reach into the ink of an earlier line, or its
/// ink into those of one. The lines below it move down by as much.
///
/// The caller owns the layout and releases it with `rmd_unit_layout_free`. It keeps no pointer to
/// the unit or the state, so those can go before it. The state keeps the bounds of the glyphs that
/// it measures here for the next unit. The call can run the callbacks that
/// `rmd_display_list_create` runs.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `state`, `unit` or `out_layout` is null, when an
/// array is null with a nonzero count, and when the text is not valid UTF-16 or has more code units
/// than a `uint32_t` counts. It returns the same when the ends of the runs or of the styles
/// decrease or the last one is not the length of the text, when something names a font that the
/// state does not hold or fonts that `formula_fonts` lacks, and when a shape is empty or has a
/// value that is not finite. The formulas, the attachments and the shapes also have to come in
/// order inside the text, and each formula inside one paragraph. No run, formula or shape may end
/// or start inside a surrogate pair. The call otherwise fails as `rmd_display_list_create` does for
/// the text of a paragraph. A panic leaves `*out_layout` null, and there is nothing to free.
///
/// # Safety
///
/// `state` is null or a font state from `rmd_font_state_create` that is not being freed. `unit` is
/// null or points to a readable unit whose arrays point to as many readable values as their counts
/// tell, unless the count is 0. The style of each of `styled_paragraphs` keeps the promises that
/// `rmd_display_list_create` asks of its style. The callbacks of the unit keep the promises of
/// `RmdSizedFontCallback` and `RmdSplitsLigatureCallback` with its `context`. The unit and all that
/// it points to stay unchanged until the call returns, also while callbacks run. `out_layout` is
/// null or points to aligned storage for a pointer, which may be uninitialized and which nothing
/// else reads or writes until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_unit_layout_create(
    state: Option<&RmdFontState>,
    unit: Option<&RmdUnit>,
    out_layout: Option<&mut MaybeUninit<*mut RmdUnitLayout>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_layout = clear(out_layout, ptr::null_mut());
        let (Some(state), Some(unit), Some(out_layout)) = (state, unit, out_layout) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `styled_paragraphs` points to
        // `styled_paragraph_count` readable values unless that is 0, and `values` checks the null
        // pointer.
        let paragraphs = unsafe { values(unit.styled_paragraphs, unit.styled_paragraph_count) };
        // SAFETY: The caller guarantees that the tab stops of each style are readable.
        let tab_stops = paragraphs.and_then(|paragraphs| unsafe {
            paragraphs
                .iter()
                .map(|paragraphs| paragraphs.style.checked_tab_stops())
                .collect::<Option<Vec<_>>>()
        });
        let (Some(paragraphs), Some(tab_stops)) = (paragraphs, tab_stops) else {
            return RMD_INVALID_ARGUMENT;
        };
        let styles = paragraphs
            .iter()
            .zip(&tab_stops)
            .map(|(paragraphs, tab_stops)| {
                Some(StyledParagraphs {
                    end: paragraphs.end,
                    // SAFETY: The caller guarantees that the language of each style is readable
                    // until the call returns.
                    style: unsafe { paragraphs.style.checked(tab_stops) }?,
                })
            })
            .collect();
        // SAFETY: The caller guarantees that the arrays of the unit are readable until the call
        // returns.
        let Some(unit) = (unsafe { UnitText::new(unit, styles) }) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::UnitLayoutCreate);
        match state.lay_out_unit(&unit) {
            Ok(layout) => {
                *out_layout = Box::into_raw(Box::new(layout));
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Gives what a unit layout holds.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_contents` is null. A panic leaves
/// `*out_contents` without lines.
///
/// # Safety
///
/// `layout` is null or a unit layout from `rmd_unit_layout_create` that is not being freed, and
/// nothing reads the pointers of `*out_contents` once it is. `out_contents` is null or points to
/// aligned storage for the contents, which may be uninitialized and which nothing else reads or
/// writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_unit_layout_contents(
    layout: Option<&RmdUnitLayout>,
    out_contents: Option<&mut MaybeUninit<RmdUnitContents>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_contents = clear(out_contents, RmdUnitContents::empty());
        let (Some(layout), Some(out_contents)) = (layout, out_contents) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::UnitLayoutContents);
        *out_contents = layout.contents();
        RMD_OK
    })
}

/// Gives a paragraph of a unit layout by its index.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_paragraph` is null and when the
/// layout has no such paragraph. That and a panic leave the display list of `*out_paragraph` null.
///
/// # Safety
///
/// `layout` is null or a unit layout from `rmd_unit_layout_create` that is not being freed, and
/// nothing uses the display list of `*out_paragraph` once it is. `out_paragraph` is null or points
/// to aligned storage for the paragraph, which may be uninitialized and which nothing else reads or
/// writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_unit_layout_paragraph(
    layout: Option<&RmdUnitLayout>,
    index: usize,
    out_paragraph: Option<&mut MaybeUninit<RmdUnitParagraph>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let nothing = RmdUnitParagraph {
            display_list: ptr::null(),
            text_start: 0,
            text_length: 0,
        };
        let out_paragraph = clear(out_paragraph, nothing);
        let paragraph = layout.and_then(|layout| layout.paragraphs.get(index));
        let (Some(paragraph), Some(out_paragraph)) = (paragraph, out_paragraph) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::UnitLayoutParagraph);
        *out_paragraph = RmdUnitParagraph {
            display_list: &raw const paragraph.display_list,
            text_start: paragraph.range.start,
            text_length: paragraph.range.end - paragraph.range.start,
        };
        RMD_OK
    })
}

/// Places the strikethroughs and the underlines of some lines of a unit at a scale.
///
/// They come in the order of the lines, with the strikethroughs of a line before its underlines.
/// They lie on whole pixels from the baseline, except an underline that joins fonts whose
/// underlines differ in thickness. Its top and bottom can lie on half pixels. An underline breaks
/// around the ink of the glyphs that cross it. The work grows with the `line_count` lines from
/// `first_line` on, not with the unit, and lines past the last one of the unit have none.
///
/// The call writes up to `capacity` rectangles to `out_rectangles` and sets `*out_count` to the
/// number of rectangles, which can exceed `capacity`. A caller whose array was too small calls again
/// with a larger one. `out_rectangles` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `layout` or `out_count` is null, when
/// `out_rectangles` is null with a nonzero capacity, and when `scale` is not finite and positive. A
/// panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `layout` is null or a unit layout from `rmd_unit_layout_create` that is not being freed.
/// `out_rectangles` points to `capacity` writable rectangles unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap, and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_unit_layout_decorations(
    layout: Option<&RmdUnitLayout>,
    first_line: usize,
    line_count: usize,
    scale: f64,
    out_rectangles: *mut RmdUnitRectangle,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_rectangles` points to `capacity` writable values
        // that nothing else uses during the call, unless `capacity` is 0, and `outputs` checks the
        // null pointer.
        let out_rectangles = unsafe { outputs(out_rectangles, capacity) };
        let (Some(layout), Some(out_rectangles), Some(out_count)) =
            (layout, out_rectangles, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        if !scale.is_finite() || scale <= 0.0 {
            return RMD_INVALID_ARGUMENT;
        }
        panic_if_selected(Function::UnitLayoutDecorations);
        let lines = first_line..first_line.saturating_add(line_count);
        let rectangles = layout.rest.decorations(lines, scale);
        *out_count = write(
            rectangles.iter().map(RmdUnitRectangle::from),
            out_rectangles,
        );
        RMD_OK
    })
}

/// Frees a unit layout and sets the caller's pointer to null.
///
/// The call takes ownership of the layout that `*layout` holds, and the pointer is invalid once the
/// call begins, whatever status it returns.
///
/// If `layout` itself is null, the call returns `RMD_INVALID_ARGUMENT`. If it points to a null
/// pointer, the call does nothing and returns `RMD_OK`, so freeing again through the same cleared
/// pointer is safe. If freeing the layout panics, the call returns `RMD_PANIC` and the rest of it
/// leaks.
///
/// # Safety
///
/// `layout` is null or points to a pointer that is null or holds a unit layout from
/// `rmd_unit_layout_create`. No other thread is using that layout, nothing else frees it, and no
/// pointer from `rmd_unit_layout_contents` is read once the call begins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_unit_layout_free(
    layout: Option<&mut *mut RmdUnitLayout>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = layout else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library,
            // that nothing else frees it and that nothing still reads what it holds. The caller's
            // pointer is already null.
            let layout = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::UnitLayoutFree);
            drop(layout);
        }
        RMD_OK
    })
}

impl RmdFontState {
    /// Lays out a unit.
    ///
    /// The layout takes the bounds of the glyphs that the state keeps and gives them back, so two
    /// layouts at a time do not wait for each other, and the state keeps the larger set.
    fn lay_out_unit(&self, unit: &UnitText<'_>) -> Result<RmdUnitLayout, RmdStatus> {
        let formulas: Vec<Range<u32>> = unit
            .formulas
            .iter()
            .map(|formula| formula.start..formula.end)
            .collect();
        let typeset = self.lay_out_paragraphs(unit, &formulas)?;
        let (runs, shape_runs) = text_runs(
            &unit.runs,
            &typeset.fonts,
            &formulas,
            &unit.shapes,
            &typeset.split_glyphs,
        );
        let fonts = Arc::clone(&self.fonts.lock().unwrap_or_else(PoisonError::into_inner));
        let line_groups: Vec<CheckedLineGroups<'_>> = typeset
            .paragraphs
            .iter()
            .map(|paragraph| CheckedLineGroups::new(&paragraph.display_list))
            .collect();
        let paragraphs: Vec<Paragraph<'_, CheckedLineGroups<'_>>> = typeset
            .paragraphs
            .iter()
            .zip(&line_groups)
            .map(|(paragraph, line_groups)| Paragraph {
                line_groups,
                text: &paragraph.display_list.text,
                style: &paragraph.display_list.style,
            })
            .collect();
        let measured_words = unit.measured_words;
        let unit = Unit {
            paragraphs: &paragraphs,
            runs: &runs,
            fonts: &fonts,
            scrolls_formulas: unit.scrolls_formulas,
        };
        let mut cache = mem::take(
            &mut *self
                .glyph_ink
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let layout = unit::lay_out(&unit, &mut cache);
        let widths = measured_words
            .map(|measured| TextWidths::measure(&unit, &layout.lines, &typeset.words, measured));
        let mut kept = self
            .glyph_ink
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if kept.len() < cache.len() {
            *kept = cache;
        }
        drop(kept);
        let widths = widths.unwrap_or_default();
        Ok(RmdUnitLayout::new(typeset, layout, widths, &shape_runs))
    }
}

impl RmdUnitLayout {
    /// Keeps what a unit laid out as. `shape_runs` gives the indices of the runs under each shape.
    fn new(
        typeset: TypesetParagraphs,
        mut layout: UnitLayout,
        widths: TextWidths,
        shape_runs: &[Range<u32>],
    ) -> Self {
        let shapes = extents(&mem::take(&mut layout.shapes));
        Self {
            paragraphs: typeset.paragraphs.into(),
            formulas_shown_as_source: typeset.formulas_shown_as_source.into(),
            lines: mem::take(&mut layout.lines)
                .iter()
                .map(RmdUnitLine::from)
                .collect(),
            backgrounds: rectangles(&mem::take(&mut layout.backgrounds)),
            formula_rules: rectangles(&mem::take(&mut layout.formula_rules)),
            links: extents(&mem::take(&mut layout.links)),
            shapes: (0..)
                .zip(shape_runs)
                .filter_map(|(source, runs)| {
                    let first = shapes.partition_point(|extent| extent.source < runs.start);
                    let mut parts = shapes[first..]
                        .iter()
                        .take_while(|extent| extent.source < runs.end);
                    let first = RmdTextExtent {
                        source,
                        ..*parts.next()?
                    };
                    let on_its_line = parts.filter(|part| part.line == first.line);
                    Some(on_its_line.fold(first, |whole, part| RmdTextExtent {
                        left: whole.left.min(part.left),
                        right: whole.right.max(part.right),
                        ..whole
                    }))
                })
                .collect(),
            widths,
            rest: layout,
        }
    }

    fn contents(&self) -> RmdUnitContents {
        let GlyphInk {
            drawn,
            left,
            right,
            width,
        } = self.rest.glyph_ink;
        RmdUnitContents {
            lines: pointer(&self.lines),
            line_count: self.lines.len(),
            backgrounds: pointer(&self.backgrounds),
            background_count: self.backgrounds.len(),
            formula_rules: pointer(&self.formula_rules),
            formula_rule_count: self.formula_rules.len(),
            links: pointer(&self.links),
            link_count: self.links.len(),
            shapes: pointer(&self.shapes),
            shape_count: self.shapes.len(),
            source_formulas: pointer(&self.formulas_shown_as_source),
            source_formula_count: self.formulas_shown_as_source.len(),
            paragraph_count: self.paragraphs.len(),
            byte_count: size_of::<Self>()
                + size_of_val(&*self.formulas_shown_as_source)
                + size_of_val(&*self.lines)
                + size_of_val(&*self.backgrounds)
                + size_of_val(&*self.formula_rules)
                + size_of_val(&*self.links)
                + size_of_val(&*self.shapes)
                + self.rest.byte_count(),
            height: self.rest.height,
            advance: self.rest.advance,
            clear_ink: RmdSpan::from(self.rest.clear_ink),
            drawn: RmdSpan::from(drawn),
            glyph_reach: RmdSpan {
                start: left,
                end: right,
            },
            glyph_width: width,
            text_width: self.widths.text,
            word_width: self.widths.word,
            piece_width: self.widths.piece,
            is_decorated: self.rest.is_decorated(),
        }
    }
}

impl RmdUnitContents {
    const fn empty() -> Self {
        const NOTHING: RmdSpan = RmdSpan {
            start: f64::INFINITY,
            end: f64::NEG_INFINITY,
        };
        Self {
            lines: ptr::null(),
            line_count: 0,
            backgrounds: ptr::null(),
            background_count: 0,
            formula_rules: ptr::null(),
            formula_rule_count: 0,
            links: ptr::null(),
            link_count: 0,
            shapes: ptr::null(),
            shape_count: 0,
            source_formulas: ptr::null(),
            source_formula_count: 0,
            paragraph_count: 0,
            byte_count: 0,
            height: 0.0,
            advance: 0.0,
            clear_ink: NOTHING,
            drawn: NOTHING,
            glyph_reach: NOTHING,
            glyph_width: 0.0,
            text_width: 0.0,
            word_width: 0.0,
            piece_width: 0.0,
            is_decorated: false,
        }
    }
}

/// Returns a pointer to the first of some values, or null without any.
pub(crate) fn pointer<T>(values: &[T]) -> *const T {
    if values.is_empty() {
        ptr::null()
    } else {
        values.as_ptr()
    }
}

fn rectangles(rectangles: &[unit::Rectangle]) -> Box<[RmdUnitRectangle]> {
    rectangles.iter().map(RmdUnitRectangle::from).collect()
}

fn extents(extents: &[unit::TextExtent]) -> Box<[RmdTextExtent]> {
    extents
        .iter()
        .map(|extent| RmdTextExtent {
            left: extent.left,
            right: extent.right,
            source: extent.source,
            line: narrow(extent.line),
        })
        .collect()
}

/// Returns an index as the C ABI holds it. A unit has fewer lines than code units, which fit.
fn narrow(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

impl From<Option<(f64, f64)>> for RmdSpan {
    fn from(span: Option<(f64, f64)>) -> Self {
        let (start, end) = span.unwrap_or((f64::INFINITY, f64::NEG_INFINITY));
        Self { start, end }
    }
}

impl From<&unit::Line> for RmdUnitLine {
    fn from(line: &unit::Line) -> Self {
        Self {
            top: line.top,
            height: line.height,
            left: line.left,
            width: line.width,
            reach: line.reach,
            baseline: line.baseline,
            offset: line.offset,
            ink: RmdSpan::from(line.ink),
            painted: RmdSpan::from(line.painted),
            held: RmdSpan::from(Some(line.held)),
            drawn: RmdSpan::from(line.drawn),
            paragraph: narrow(line.paragraph),
            line_group: narrow(line.line_group),
            line: narrow(line.line),
            part_count: narrow(line.part_count),
            text_start: line.text_start,
            is_right_to_left: line.is_right_to_left,
        }
    }
}

impl From<&unit::Rectangle> for RmdUnitRectangle {
    fn from(rectangle: &unit::Rectangle) -> Self {
        Self {
            x: rectangle.x,
            y: rectangle.y,
            width: rectangle.width,
            height: rectangle.height,
            sign_baseline: rectangle.sign_baseline.unwrap_or(f64::NAN),
            color: rectangle.color,
            line: narrow(rectangle.line),
            kind: u8::from(rectangle.kind).into(),
        }
    }
}

impl From<&RmdTextRun> for TextRun {
    fn from(run: &RmdTextRun) -> Self {
        let index = |index: u32| (index != RMD_NO_INDEX).then_some(index);
        Self {
            end: run.end,
            font: run.font,
            color: run.color,
            background: index(run.background),
            link: index(run.link),
            is_struck: run.is_struck,
            is_underlined: run.is_underlined,
            is_formula: false,
            shape: None,
        }
    }
}
