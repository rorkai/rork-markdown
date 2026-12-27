//! The exports that lay out a block of a document.
//!
//! A host gives the text of a block with its fonts, its attributes and the styles of its paragraphs
//! to `rmd_layout_fragment_create`. The fragment holds the display list of each paragraph, and in
//! the coordinates of the block the lines, the backgrounds, the links, the strikethroughs and the
//! underlines, the rules of the formulas and the reach of the ink.

use std::mem::{self, MaybeUninit};
use std::ops::Range;
use std::ptr;
use std::sync::{Arc, PoisonError};

use rork_markdown_layout::attributed_text::text_runs;
use rork_markdown_layout::fragment::{
    self, GlyphInk, LayoutFragment, LayoutInput, Paragraph, TextRun, TextWidths,
};

use super::attributed_text::{AttributedText, ParagraphLayout, RmdLayoutInput};
use super::{CheckedLineGroups, RmdDisplayList, RmdFontState, outputs, write};
use crate::{Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RMD_UNSUPPORTED, RmdStatus};
use crate::{clear, guarded, panic_if_selected};

/// The index that stands for no background and for no link in an `RmdTextRun`.
pub const RMD_NO_INDEX: u32 = 0xFFFF_FFFF_u32;

/// A stretch of a fragment's text with the same attributes.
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

/// A line of a fragment, in points from the top left corner of the fragment with y growing down.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFragmentLine {
    /// The top of the line's box.
    pub top: f64,
    /// The height of the line's box with the space below the line, apart from the spacing before
    /// the next paragraph.
    pub height: f64,
    /// The left edge of the line's text.
    pub left: f64,
    /// The width of the line's text, without the whitespace at its end.
    pub width: f64,
    /// The right edge of the line's text with the whitespace at its end.
    pub reach: f64,
    /// The baseline.
    pub baseline: f64,
    /// How far to the right of its place in its display list the line lies, which is 0 except in a
    /// table row.
    pub x_offset: f64,
    /// How far below its place in its display list the line lies.
    pub y_offset: f64,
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

/// What a rectangle of a fragment draws, as `docs/DisplayList.md` numbers it.
pub type RmdRectangleKind = u32;

/// The rectangle is a background behind text.
pub const RMD_RECTANGLE_BACKGROUND: RmdRectangleKind = 1_u32;

/// The rectangle is a part of an underline.
pub const RMD_RECTANGLE_UNDERLINE: RmdRectangleKind = 2_u32;

/// The rectangle is a strikethrough.
pub const RMD_RECTANGLE_STRIKETHROUGH: RmdRectangleKind = 3_u32;

/// The rectangle is a rule of a formula, such as the line of a fraction.
pub const RMD_RECTANGLE_RULE: RmdRectangleKind = 4_u32;

/// A rectangle that a fragment draws, in points from the top left corner of the fragment.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFragmentRectangle {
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

/// Where a stretch of text lies on a line, in points from the left edge of the fragment.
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

/// What a layout fragment holds, which `rmd_layout_fragment_contents` gives. The pointers stay
/// valid until the fragment is freed, and each is null when its count is 0.
#[derive(Debug)]
#[repr(C)]
pub struct RmdLayoutFragmentContents {
    /// The lines in the order of the text, which is from top to bottom except in a table row.
    pub lines: *const RmdFragmentLine,
    /// The number of `lines`.
    pub line_count: usize,
    /// The backgrounds of the text in the order of the lines.
    pub backgrounds: *const RmdFragmentRectangle,
    /// The number of `backgrounds`.
    pub background_count: usize,
    /// The rules of the formulas in the order of the lines.
    pub formula_rules: *const RmdFragmentRectangle,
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
    /// The number of paragraphs, which `rmd_layout_fragment_paragraph` gives.
    pub paragraph_count: usize,
    /// About how many bytes of memory the fragment takes apart from its display lists.
    pub byte_count: usize,
    /// The height of the fragment in whole points, which holds the box of every line.
    pub height: f64,
    /// The distance from the top of the fragment to where the text after it starts.
    pub advance: f64,
    /// The heights of the ink that the fragments around stay clear of. They leave out what glyphs
    /// such as U+2502 draw past their line to join the lines around it.
    pub clear_ink: RmdSpan,
    /// The left and right edges of what the fragment draws apart from its shapes. They and the
    /// members below leave out the lines that scroll on cards of their own.
    pub drawn: RmdSpan,
    /// How far the ink of a glyph reaches from the glyph's origin, to the left as a distance of at
    /// most 0 and to the right.
    pub glyph_reach: RmdSpan,
    /// The width of the widest ink of a glyph.
    pub glyph_width: f64,
    /// Whether a line has a strikethrough or an underline.
    pub is_decorated: bool,
}

/// A paragraph of a layout fragment, or several that share one display list, which
/// `rmd_layout_fragment_paragraph` gives.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFragmentParagraph {
    /// The display list, which belongs to the fragment and stays valid until the fragment is freed.
    /// The caller does not free it.
    pub display_list: *const RmdDisplayList,
    /// The offset in UTF-16 code units where the paragraph starts in the text of the fragment.
    pub text_start: u32,
    /// The number of code units of the paragraph with the separator that ends it.
    pub text_length: u32,
}

/// The paragraphs and the lines of a fragment and what they draw.
///
/// Create one with `rmd_layout_fragment_create`, or with `rmd_layout_fragment_create_row` for a
/// table row, and free it with `rmd_layout_fragment_free`. It never changes and stays valid after
/// the font state that it came from is freed. Every call that takes one, except the free call, may
/// run on any thread at the same time as others.
#[derive(Debug)]
pub struct RmdLayoutFragment {
    paragraphs: Box<[ParagraphLayout]>,
    formulas_shown_as_source: Box<[u32]>,
    lines: Box<[RmdFragmentLine]>,
    backgrounds: Box<[RmdFragmentRectangle]>,
    formula_rules: Box<[RmdFragmentRectangle]>,
    links: Box<[RmdTextExtent]>,
    shapes: Box<[RmdTextExtent]>,
    /// What the layout crate gave, without the lists above.
    rest: LayoutFragment,
}

/// Lays out the text of an input.
///
/// The core lays out each paragraph as `rmd_display_list_create` does, with the fonts of the runs.
/// Paragraphs of one style whose direction is set and that have no space between them, such as the
/// lines of code, can share a display list. A paragraph whose first line turns out to run from
/// right to left while its direction is `RMD_WRITING_DIRECTION_NATURAL` has its indents and tab
/// stops mirrored to the other side, apart from `left_padding` and `right_padding`. A font can join
/// letters with different attributes in one glyph, and `splits_ligature` tells whether the core
/// shapes them apart. A link that holds the first character of a glyph and ends inside it covers
/// the rest of the glyph too, up to the next link. A vertical tab lays out as a space, and so does
/// each tab after the 256th of a paragraph.
///
/// The core then stacks the paragraphs and places what their text draws besides its glyphs. A line
/// keeps its paragraph's line spacing below it, the spacing before a paragraph lies above its first
/// line, and the spacing after it below its last line. A line grows above its glyphs by whole
/// points where its ink would reach into the ink of an earlier paragraph, or where a background, a
/// strikethrough, an underline or a shape on it would reach into the ink of an earlier line, or its
/// ink into those of one. The lines below it move down by as much.
///
/// The caller owns the fragment and releases it with `rmd_layout_fragment_free`. It keeps no
/// pointer to the input or the state, so those can go before it. The state keeps the bounds of the
/// glyphs that it measures here for the next fragment. The call can run the callbacks that
/// `rmd_display_list_create` runs.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `state`, `input` or `out_fragment` is null, when an
/// array is null with a nonzero count, and when the text is not valid UTF-16 or has more code units
/// than a `uint32_t` counts. It returns the same when the ends of the runs or of the styles
/// decrease or the last one is not the length of the text, when something names a font that the
/// state does not hold or fonts that `formula_fonts` lacks, and when a shape is empty or has a
/// value that is not finite. The formulas, the attachments and the shapes also have to come in
/// order inside the text, and each formula inside one paragraph. No run, formula or shape may end
/// or start inside a surrogate pair. The call otherwise fails as `rmd_display_list_create` does for
/// the text of a paragraph. An input with `cells` gives `RMD_UNSUPPORTED`, because
/// `rmd_layout_fragment_create_row` lays it out. A panic leaves `*out_fragment` null, and there is
/// nothing to free.
///
/// # Safety
///
/// `state` is null or a font state from `rmd_font_state_create` that is not being freed. `input` is
/// null or points to a readable input whose arrays point to as many readable values as their counts
/// tell, unless the count is 0. The style of each of `styled_paragraphs` keeps the promises that
/// `rmd_display_list_create` asks of its style. The callbacks of the input keep the promises of
/// `RmdSizedFontCallback` and `RmdSplitsLigatureCallback` with its `context`. The input and all
/// that it points to stay unchanged until the call returns, also while callbacks run.
/// `out_fragment` is null or points to aligned storage for a pointer, which may be uninitialized
/// and which nothing else reads or writes until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_fragment_create(
    state: Option<&RmdFontState>,
    input: Option<&RmdLayoutInput>,
    out_fragment: Option<&mut MaybeUninit<*mut RmdLayoutFragment>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_fragment = clear(out_fragment, ptr::null_mut());
        let (Some(state), Some(input), Some(out_fragment)) = (state, input, out_fragment) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees what `read` asks for until the call returns.
        let fragment = unsafe {
            input.read(|attributed_text| {
                if !attributed_text.cells.is_empty() {
                    return Err(RMD_UNSUPPORTED);
                }
                panic_if_selected(Function::LayoutFragmentCreate);
                state.check(attributed_text)?;
                Ok(RmdLayoutFragment::new(state.layout_text(attributed_text)?))
            })
        };
        match fragment {
            Ok(fragment) => {
                *out_fragment = Box::into_raw(Box::new(fragment));
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Gives what a layout fragment holds.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `fragment` or `out_contents` is null. A panic
/// leaves `*out_contents` without lines.
///
/// # Safety
///
/// `fragment` is null or a layout fragment of this library that is not being freed, and nothing
/// reads the pointers of `*out_contents` once it is. `out_contents` is null or points to aligned
/// storage for the contents, which may be uninitialized and which nothing else reads or writes
/// during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_fragment_contents(
    fragment: Option<&RmdLayoutFragment>,
    out_contents: Option<&mut MaybeUninit<RmdLayoutFragmentContents>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_contents = clear(out_contents, RmdLayoutFragmentContents::empty());
        let (Some(fragment), Some(out_contents)) = (fragment, out_contents) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::LayoutFragmentContents);
        *out_contents = fragment.contents();
        RMD_OK
    })
}

/// Gives a paragraph of a layout fragment by its index.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `fragment` or `out_paragraph` is null and when the
/// fragment has no such paragraph. That and a panic leave the display list of `*out_paragraph`
/// null.
///
/// # Safety
///
/// `fragment` is null or a layout fragment of this library that is not being freed, and nothing
/// uses the display list of `*out_paragraph` once it is. `out_paragraph` is null or points to
/// aligned storage for the paragraph, which may be uninitialized and which nothing else reads or
/// writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_fragment_paragraph(
    fragment: Option<&RmdLayoutFragment>,
    index: usize,
    out_paragraph: Option<&mut MaybeUninit<RmdFragmentParagraph>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let nothing = RmdFragmentParagraph {
            display_list: ptr::null(),
            text_start: 0,
            text_length: 0,
        };
        let out_paragraph = clear(out_paragraph, nothing);
        let paragraph = fragment.and_then(|fragment| fragment.paragraphs.get(index));
        let (Some(paragraph), Some(out_paragraph)) = (paragraph, out_paragraph) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::LayoutFragmentParagraph);
        *out_paragraph = RmdFragmentParagraph {
            display_list: Arc::as_ptr(&paragraph.display_list),
            text_start: paragraph.range.start,
            text_length: paragraph.range.end - paragraph.range.start,
        };
        RMD_OK
    })
}

/// Places the strikethroughs and the underlines of some lines of a fragment at a scale.
///
/// They come in the order of the lines, with the strikethroughs of a line before its underlines.
/// They lie on whole pixels from the baseline, except an underline that joins fonts whose
/// underlines differ in thickness. Its top and bottom can lie on half pixels. An underline breaks
/// around the ink of the glyphs that cross it. The work grows with the `line_count` lines from
/// `first_line` on, not with the fragment, and lines past the last one of the fragment have none.
///
/// The call writes up to `capacity` rectangles to `out_rectangles` and sets `*out_count` to the
/// number of rectangles, which can exceed `capacity`. A caller whose array was too small calls
/// again with a larger one. `out_rectangles` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `fragment` or `out_count` is null, when
/// `out_rectangles` is null with a nonzero capacity, and when `scale` is not finite and positive. A
/// panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `fragment` is null or a layout fragment of this library that is not being freed.
/// `out_rectangles` points to `capacity` writable rectangles unless `capacity` is 0, and they may
/// be uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap, and nothing else reads or writes them during the
/// call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_fragment_decorations(
    fragment: Option<&RmdLayoutFragment>,
    first_line: usize,
    line_count: usize,
    scale: f64,
    out_rectangles: *mut RmdFragmentRectangle,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_rectangles` points to `capacity` writable values
        // that nothing else uses during the call, unless `capacity` is 0, and `outputs` checks the
        // null pointer.
        let out_rectangles = unsafe { outputs(out_rectangles, capacity) };
        let (Some(fragment), Some(out_rectangles), Some(out_count)) =
            (fragment, out_rectangles, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        if !scale.is_finite() || scale <= 0.0 {
            return RMD_INVALID_ARGUMENT;
        }
        panic_if_selected(Function::LayoutFragmentDecorations);
        let lines = first_line..first_line.saturating_add(line_count);
        let rectangles = fragment.rest.decorations(lines, scale);
        *out_count = write(
            rectangles.iter().map(RmdFragmentRectangle::from),
            out_rectangles,
        );
        RMD_OK
    })
}

/// Frees a layout fragment and sets the caller's pointer to null.
///
/// The call takes ownership of the fragment that `*fragment` holds, and the pointer is invalid once
/// the call begins, whatever status it returns.
///
/// If `fragment` itself is null, the call returns `RMD_INVALID_ARGUMENT`. If it points to a null
/// pointer, the call does nothing and returns `RMD_OK`, so freeing again through the same cleared
/// pointer is safe. If freeing the fragment panics, the call returns `RMD_PANIC` and the rest of it
/// leaks.
///
/// # Safety
///
/// `fragment` is null or points to a pointer that is null or holds a layout fragment of this
/// library. No other thread is using that fragment, nothing else frees it, and no pointer from
/// `rmd_layout_fragment_contents` is read once the call begins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_layout_fragment_free(
    fragment: Option<&mut *mut RmdLayoutFragment>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = fragment else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library,
            // that nothing else frees it and that nothing still reads what it holds. The caller's
            // pointer is already null.
            let fragment = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::LayoutFragmentFree);
            drop(fragment);
        }
        RMD_OK
    })
}

/// The text of a fragment or of a table cell after its layout.
#[derive(Debug, Default)]
pub(super) struct TextLayout {
    pub(super) paragraphs: Vec<ParagraphLayout>,
    pub(super) formulas_shown_as_source: Vec<u32>,
    pub(super) fragment: LayoutFragment,
    /// The widths of the text for the column of a table, or zeros when the text measures no words.
    pub(super) widths: TextWidths,
    /// The indices of the runs under each shape.
    pub(super) shape_runs: Vec<Range<u32>>,
}

/// Returns the line groups of some paragraphs.
pub(super) fn line_groups(paragraphs: &[ParagraphLayout]) -> Vec<CheckedLineGroups<'_>> {
    paragraphs
        .iter()
        .map(|paragraph| CheckedLineGroups::new(&paragraph.display_list))
        .collect()
}

/// Returns some paragraphs as the layout crate takes them, with their line groups.
pub(super) fn paragraphs<'a>(
    paragraphs: &'a [ParagraphLayout],
    line_groups: &'a [CheckedLineGroups<'a>],
) -> Vec<Paragraph<'a, CheckedLineGroups<'a>>> {
    paragraphs
        .iter()
        .zip(line_groups)
        .map(|(paragraph, line_groups)| Paragraph {
            line_groups,
            text: &paragraph.display_list.text,
            style: &paragraph.display_list.style,
        })
        .collect()
}

impl RmdFontState {
    /// Lays out the text of an input or of a table cell that [`Self::check`] accepts.
    ///
    /// The layout takes the bounds of the glyphs that the state keeps and gives them back, so two
    /// layouts at a time do not wait for each other, and the state keeps the larger set.
    pub(super) fn layout_text(
        &self,
        attributed_text: &AttributedText<'_>,
    ) -> Result<TextLayout, RmdStatus> {
        let formulas: Vec<Range<u32>> = attributed_text
            .formulas
            .iter()
            .map(|formula| formula.start..formula.end)
            .collect();
        let typeset = self.layout_paragraphs(attributed_text, &formulas)?;
        let (runs, shape_runs) = text_runs(
            &attributed_text.runs,
            &typeset.fonts,
            &formulas,
            &attributed_text.shapes,
            &typeset.split_glyphs,
        );
        let fonts = Arc::clone(&self.fonts.lock().unwrap_or_else(PoisonError::into_inner));
        let line_groups = line_groups(&typeset.paragraphs);
        let paragraphs = paragraphs(&typeset.paragraphs, &line_groups);
        let measured_words = attributed_text.measured_words;
        let input = LayoutInput {
            paragraphs: &paragraphs,
            runs: &runs,
            fonts: &fonts,
            scrolls_formulas: attributed_text.scrolls_formulas,
        };
        let mut cache = mem::take(
            &mut *self
                .glyph_ink
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let fragment = fragment::layout(&input, &mut cache);
        let widths = measured_words
            .map(|measured| TextWidths::measure(&input, &fragment.lines, &typeset.words, measured));
        let mut kept = self
            .glyph_ink
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if kept.len() < cache.len() {
            *kept = cache;
        }
        drop(kept);
        Ok(TextLayout {
            paragraphs: typeset.paragraphs,
            formulas_shown_as_source: typeset.formulas_shown_as_source,
            fragment,
            widths: widths.unwrap_or_default(),
            shape_runs,
        })
    }
}

impl RmdLayoutFragment {
    /// Keeps what a fragment laid out as.
    pub(super) fn new(text: TextLayout) -> Self {
        let mut fragment = text.fragment;
        let shapes = extents(&mem::take(&mut fragment.shapes));
        Self {
            paragraphs: text.paragraphs.into(),
            formulas_shown_as_source: text.formulas_shown_as_source.into(),
            lines: mem::take(&mut fragment.lines)
                .iter()
                .map(RmdFragmentLine::from)
                .collect(),
            backgrounds: rectangles(&mem::take(&mut fragment.backgrounds)),
            formula_rules: rectangles(&mem::take(&mut fragment.formula_rules)),
            links: extents(&mem::take(&mut fragment.links)),
            shapes: (0..)
                .zip(&text.shape_runs)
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
            rest: fragment,
        }
    }

    fn contents(&self) -> RmdLayoutFragmentContents {
        let GlyphInk {
            drawn,
            left,
            right,
            width,
        } = self.rest.glyph_ink;
        RmdLayoutFragmentContents {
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
            is_decorated: self.rest.is_decorated(),
        }
    }
}

impl RmdLayoutFragmentContents {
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

fn rectangles(rectangles: &[fragment::Rectangle]) -> Box<[RmdFragmentRectangle]> {
    rectangles.iter().map(RmdFragmentRectangle::from).collect()
}

fn extents(extents: &[fragment::TextExtent]) -> Box<[RmdTextExtent]> {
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

/// Returns an index as the C ABI holds it. A fragment has fewer lines than code units, which fit.
pub(super) fn narrow(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

impl From<Option<(f64, f64)>> for RmdSpan {
    fn from(span: Option<(f64, f64)>) -> Self {
        let (start, end) = span.unwrap_or((f64::INFINITY, f64::NEG_INFINITY));
        Self { start, end }
    }
}

impl From<&fragment::Line> for RmdFragmentLine {
    fn from(line: &fragment::Line) -> Self {
        Self {
            top: line.top,
            height: line.height,
            left: line.left,
            width: line.width,
            reach: line.reach,
            baseline: line.baseline,
            x_offset: line.x_offset,
            y_offset: line.y_offset,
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

impl From<&fragment::Rectangle> for RmdFragmentRectangle {
    fn from(rectangle: &fragment::Rectangle) -> Self {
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
