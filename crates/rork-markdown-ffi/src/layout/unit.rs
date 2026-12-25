//! The exports that stack the paragraphs of a block and place what their text draws besides its
//! glyphs.
//!
//! A host lays out each paragraph of a block with `rmd_display_list_create` and tells the looks of
//! the whole text in one array of runs. `rmd_unit_layout_create` then gives the lines, the
//! backgrounds, the links, the strikethroughs and the underlines, the rules of the formulas and the
//! reach of the ink, all in the coordinates of the block.

use std::mem::{self, MaybeUninit};
use std::ptr;
use std::sync::{Arc, PoisonError};

use rork_markdown_layout::unit::{self, GlyphInk, Paragraph, Shape, TextRun, Unit, UnitLayout};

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
    /// The distance in points from the baseline up to the top of the shape that the host draws over
    /// the stretch.
    pub shape_ascent: f64,
    /// The height of that shape in points.
    pub shape_height: f64,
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
    /// Whether the text belongs to a formula, where a line break is a symbol.
    pub is_formula: bool,
    /// Whether the host draws a shape over the stretch, such as the bullet of a list item, which
    /// the lines around stay clear of.
    pub has_shape: bool,
    /// Whether the top of the shape moves to the nearest whole point of the unit.
    pub is_shape_aligned: bool,
}

/// The paragraphs of a block and the looks of their text.
#[derive(Debug)]
#[repr(C)]
pub struct RmdUnit {
    /// The display lists of the paragraphs in the order of the text, each laid out with the
    /// separator that ends its paragraph.
    pub paragraphs: *const *const RmdDisplayList,
    /// The number of `paragraphs`.
    pub paragraph_count: usize,
    /// The runs, which cover the text of all paragraphs in order.
    pub runs: *const RmdTextRun,
    /// The number of `runs`.
    pub run_count: usize,
    /// Whether a part of a formula that is wider than its line scrolls on a card of its own, so
    /// that the ink of the unit leaves that line out.
    pub scrolls_formulas: bool,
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
#[derive(Debug)]
#[repr(C)]
pub struct RmdTextExtent {
    /// The left edge.
    pub left: f64,
    /// The right edge.
    pub right: f64,
    /// The number of the link, or the index of the run with the shape.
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
    /// Where the runs with a shape lie, in the order of the text.
    pub shapes: *const RmdTextExtent,
    /// The number of `shapes`.
    pub shape_count: usize,
    /// About how many bytes of memory the layout takes.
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
    /// The height of the tallest ink of a glyph.
    pub glyph_height: f64,
    /// The largest area of the ink of a glyph from a font without color glyphs.
    pub outline_area: f64,
    /// The largest area of the ink of a glyph from a font with color glyphs.
    pub color_area: f64,
    /// Whether a line draws the outline of a glyph from a font with color glyphs, such as the lone
    /// regional indicator of a flag that is still streaming in. It counts every line.
    pub has_outlines_of_color_fonts: bool,
    /// Whether a line has a strikethrough or an underline.
    pub is_decorated: bool,
}

/// The lines of a unit and what they draw.
///
/// Create one with `rmd_unit_layout_create` and free it with `rmd_unit_layout_free`. It never
/// changes and stays valid after the font state and the display lists that it came from are freed.
/// Every call that takes one, except the free call, may run on any thread at the same time as
/// others.
#[derive(Debug)]
pub struct RmdUnitLayout {
    lines: Box<[RmdUnitLine]>,
    backgrounds: Box<[RmdUnitRectangle]>,
    formula_rules: Box<[RmdUnitRectangle]>,
    links: Box<[RmdTextExtent]>,
    shapes: Box<[RmdTextExtent]>,
    /// What the layout crate gave, without the lists above.
    rest: UnitLayout,
}

/// Stacks the paragraphs of a unit and places what their text draws besides its glyphs.
///
/// The paragraphs share one text, in which each holds the separator that ends it, and the offsets of
/// the runs count from its start. A line keeps its paragraph's line spacing below it, the spacing
/// before a paragraph lies above its first line, and the spacing after it below its last line. A
/// line grows above its glyphs by whole points where its ink would reach into the ink of an earlier
/// paragraph, or where a background, a strikethrough, an underline or a shape on it would reach into
/// the ink of an earlier line, or its ink into those of one. The lines below it move down by as
/// much.
///
/// The caller owns the layout and releases it with `rmd_unit_layout_free`. It keeps no pointer to the
/// unit, the display lists or the state, so those can go before it. The state keeps the bounds of the
/// glyphs that it measures here for the next unit.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `state`, `unit` or `out_layout` is null, when an
/// array is null with a nonzero count, and when a paragraph is null. It returns the same when the
/// ends of the runs decrease or the last one is not the length of the text, when a run names a font
/// that the state does not hold, when a shape has a value that is not finite, and when the text has
/// more code units than a `uint32_t` counts. A panic leaves `*out_layout` null, and there is nothing
/// to free.
///
/// # Safety
///
/// `state` is null or a font state from `rmd_font_state_create` that is not being freed. `unit` is
/// null or points to a readable unit whose `paragraphs` points to `paragraph_count` readable
/// pointers unless `paragraph_count` is 0, and whose `runs` points to `run_count` readable runs
/// unless `run_count` is 0. Each of those pointers is null or holds a display list that
/// `rmd_display_list_create` laid out with `state` and that is not being freed. The unit and its
/// arrays stay unchanged until the call returns. `out_layout` is null or points to aligned storage
/// for a pointer, which may be uninitialized and which nothing else reads or writes until the call
/// returns.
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
        let paragraphs = unit.paragraphs.cast::<Option<&RmdDisplayList>>();
        // SAFETY: The caller guarantees that `paragraphs` points to `paragraph_count` readable
        // pointers unless `paragraph_count` is 0, and `values` checks the null pointer. Each of
        // them is null or points to a display list that is not being freed, and an optional
        // reference has the layout of a pointer that can be null.
        let paragraphs = unsafe { values(paragraphs, unit.paragraph_count) };
        // SAFETY: The caller guarantees that `runs` points to `run_count` readable runs unless
        // `run_count` is 0, and `values` checks the null pointer.
        let runs = unsafe { values(unit.runs, unit.run_count) };
        let (Some(paragraphs), Some(runs)) = (paragraphs, runs) else {
            return RMD_INVALID_ARGUMENT;
        };
        let paragraphs: Option<Vec<&RmdDisplayList>> = paragraphs.iter().copied().collect();
        let Some(paragraphs) = paragraphs else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::UnitLayoutCreate);
        match state.lay_out_unit(&paragraphs, runs, unit.scrolls_formulas) {
            Some(layout) => {
                *out_layout = Box::into_raw(Box::new(layout));
                RMD_OK
            }
            None => RMD_INVALID_ARGUMENT,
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
    /// Lays out a unit, or returns `None` when its runs do not fit its text or the state's fonts.
    ///
    /// The layout takes the bounds of the glyphs that the state keeps and gives them back, so two
    /// layouts at a time do not wait for each other, and the state keeps the larger set.
    fn lay_out_unit(
        &self,
        paragraphs: &[&RmdDisplayList],
        runs: &[RmdTextRun],
        scrolls_formulas: bool,
    ) -> Option<RmdUnitLayout> {
        let fonts = Arc::clone(&self.fonts.lock().unwrap_or_else(PoisonError::into_inner));
        let length = paragraphs.iter().try_fold(0_u32, |length, paragraph| {
            length.checked_add(u32::try_from(paragraph.text.len()).ok()?)
        })?;
        if runs.last().map_or(0, |run| run.end) != length
            || runs.windows(2).any(|pair| pair[1].end < pair[0].end)
            || runs.iter().any(|run| {
                usize::from(run.font) >= fonts.len()
                    || !run.shape_ascent.is_finite()
                    || !run.shape_height.is_finite()
            })
        {
            return None;
        }
        let runs: Vec<TextRun> = runs.iter().map(TextRun::from).collect();
        let line_groups: Vec<CheckedLineGroups<'_>> = paragraphs
            .iter()
            .map(|paragraph| CheckedLineGroups::new(paragraph))
            .collect();
        let paragraphs: Vec<Paragraph<'_, CheckedLineGroups<'_>>> = paragraphs
            .iter()
            .zip(&line_groups)
            .map(|(paragraph, line_groups)| Paragraph {
                line_groups,
                text: &paragraph.text,
                style: &paragraph.style,
            })
            .collect();
        let unit = Unit {
            paragraphs: &paragraphs,
            runs: &runs,
            fonts: &fonts,
            scrolls_formulas,
        };
        let mut cache = mem::take(
            &mut *self
                .glyph_ink
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let layout = unit::lay_out(&unit, &mut cache);
        let mut kept = self
            .glyph_ink
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if kept.len() < cache.len() {
            *kept = cache;
        }
        drop(kept);
        Some(RmdUnitLayout::new(layout))
    }
}

impl RmdUnitLayout {
    fn new(mut layout: UnitLayout) -> Self {
        Self {
            lines: mem::take(&mut layout.lines)
                .iter()
                .map(RmdUnitLine::from)
                .collect(),
            backgrounds: rectangles(&mem::take(&mut layout.backgrounds)),
            formula_rules: rectangles(&mem::take(&mut layout.formula_rules)),
            links: extents(&mem::take(&mut layout.links)),
            shapes: extents(&mem::take(&mut layout.shapes)),
            rest: layout,
        }
    }

    fn contents(&self) -> RmdUnitContents {
        let GlyphInk {
            drawn,
            left,
            right,
            width,
            height,
            outline_area,
            color_area,
            has_outlines_of_color_fonts,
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
            byte_count: size_of::<Self>()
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
            glyph_height: height,
            outline_area,
            color_area,
            has_outlines_of_color_fonts,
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
            byte_count: 0,
            height: 0.0,
            advance: 0.0,
            clear_ink: NOTHING,
            drawn: NOTHING,
            glyph_reach: NOTHING,
            glyph_width: 0.0,
            glyph_height: 0.0,
            outline_area: 0.0,
            color_area: 0.0,
            has_outlines_of_color_fonts: false,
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
            is_formula: run.is_formula,
            shape: run.has_shape.then_some(Shape {
                ascent: run.shape_ascent,
                height: run.shape_height,
                is_aligned: run.is_shape_aligned,
            }),
        }
    }
}
