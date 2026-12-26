//! The exports that lay out paragraphs into display lists.
//!
//! A host creates one font state and adds a font to it for each font instance that its theme
//! uses, and it can give the state a fallback provider for text that those fonts cannot show.
//! Each paragraph then becomes a display list, whose line groups hold the bytes that
//! `docs/DisplayList.md` specifies. The font state can be shared by every thread, and a display
//! list never changes once it is created.
//!
//! A paragraph can hold formulas, which the core reads from its text and typesets with a math
//! font of the state. A formula that cannot be typeset, such as one past a limit of
//! `docs/Math.md` or one with a `\tag` on a row of a matrix, lays out its text as the rest of the
//! paragraph does, so its TeX shows. The display list names those formulas, so that the host
//! can keep a streaming formula as its source for the rest of the reply.

mod block_text;
pub(crate) mod formulas;
mod row;
pub(crate) mod unit;
mod unit_text;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{self, MaybeUninit};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rork_markdown_layout::analysis::{self, Analysis, BreakIterator};
use rork_markdown_layout::block_text::MarkerWidths;
use rork_markdown_layout::display_list::{self, LineGroupContents, WritingDirection};
use rork_markdown_layout::fallback::{FallbackCache, FallbackProvider};
use rork_markdown_layout::font::{Font, PathElement, TableData};
use rork_markdown_layout::geometry::{
    self as geometry, Affinity, Geometry, LineGroupExtent, LineGroups, Point, Position, Rect,
};
use rork_markdown_layout::math::{self, FormulaLayout, MathFont, TextFonts};
use rork_markdown_layout::shape::{FeatureSetting, FontInstance, FontMatrix, FontMetrics};
use rork_markdown_layout::typesetter::{
    self, DisplayFormula, InlineAttachment, InlineFormula, InlineObject, ParagraphStyle, StyleRun,
    TabAlignment, TabStop, Typesetter,
};
use rork_markdown_layout::unit::GlyphInkCache;
use rork_markdown_math::Formula;

pub use block_text::{
    RMD_FONT_TRAIT_BOLD, RMD_FONT_TRAIT_ITALIC, RMD_FONT_TRAIT_MONOSPACED_DIGITS,
    RMD_LINE_HEIGHT_EXACT, RMD_LINE_HEIGHT_LEADING, RMD_LINE_HEIGHT_MULTIPLE,
    RMD_LINE_HEIGHT_NATURAL, RMD_LIST_MARKER_CIRCLE, RMD_LIST_MARKER_COMPLETED_TASK,
    RMD_LIST_MARKER_DISC, RMD_LIST_MARKER_SQUARE, RMD_LIST_MARKER_TASK, RMD_MAXIMUM_TEXT_DEPTH,
    RmdBulletBoundsCallback, RmdCodeColor, RmdFontTraits, RmdFormulaDelimiters,
    RmdFormulaFontsCallback, RmdGlyphBounds, RmdImageSizeCallback, RmdLayoutStyle,
    RmdLayoutStyleValues, RmdLineHeightRule, RmdListItemStart, RmdListMarker, RmdListMarkerKind,
    RmdListStyle, RmdPadding, RmdQuote, RmdQuoteStyle, RmdQuotedText, RmdStyleFontCallback,
    RmdTextHeading, RmdTextLink, RmdTextRange, RmdTextStyle, RmdThematicBreak, RmdUnitText,
    RmdUnitTextContents, RmdUnitTextOptions, rmd_layout_style_create, rmd_layout_style_free,
    rmd_layout_unit_card_insets, rmd_unit_text_contents, rmd_unit_text_create, rmd_unit_text_free,
};
pub use formulas::{RmdFormula, RmdFormulas, RmdSizedFontCallback, RmdTextFonts};
pub use row::{
    RmdCellPlacement, RmdRowPlacement, RmdTableRow, rmd_table_row_create, rmd_table_row_free,
    rmd_table_row_widths, rmd_unit_layout_create_row,
};
pub(crate) use unit::pointer;
pub use unit::{
    RMD_NO_INDEX, RMD_RECTANGLE_BACKGROUND, RMD_RECTANGLE_RULE, RMD_RECTANGLE_STRIKETHROUGH,
    RMD_RECTANGLE_UNDERLINE, RmdRectangleKind, RmdSpan, RmdTextExtent, RmdTextRun, RmdUnitContents,
    RmdUnitLayout, RmdUnitLine, RmdUnitParagraph, RmdUnitRectangle, rmd_unit_layout_contents,
    rmd_unit_layout_create, rmd_unit_layout_decorations, rmd_unit_layout_free,
    rmd_unit_layout_paragraph,
};
pub use unit_text::{
    RMD_CELL_ALIGNMENT_CENTER, RMD_CELL_ALIGNMENT_LEFT, RMD_CELL_ALIGNMENT_RIGHT,
    RMD_CELL_ALIGNMENT_START, RmdCellAlignment, RmdCellText, RmdFormulaFonts,
    RmdSplitsLigatureCallback, RmdStyledParagraphs, RmdTextAttachment, RmdTextFormula,
    RmdTextShape, RmdUnit,
};

use formulas::{BoxKey, Formulas, MathState, Shown, Typeset};

use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_LAYOUT_FAILED, RMD_OK, RMD_PANIC, RmdStatus, clear,
    guarded, input, panic_if_selected,
};

/// The fonts that display lists are laid out with, and the scratch memory that laying out reuses.
///
/// Create one with `rmd_font_state_create` and destroy it with `rmd_font_state_free`. Every call
/// that takes a font state, except the free call, may run on any thread at the same time as
/// others. The host never reads its fields.
///
/// The scratch memory of a layout goes back to the state's pool only when the paragraph held at
/// most 1,024 bytes and the pool holds fewer than 4 sets. The pool therefore keeps at most 4 sets
/// sized for such paragraphs, which took about 1.3 MB together in the largest case measured. A
/// longer paragraph lays out with scratch memory that is freed before the call returns.
///
/// The state also keeps the box of each closed formula that it typeset, under its content, its
/// kind, its math font and its text fonts, and with a fallback provider under that provider and
/// the paragraph's language too. A later layout of the same formula takes the box without
/// typesetting it again. The boxes take at most 256 KiB, and the box used least recently goes
/// first. The bounds of up to 4,096 glyphs stay with the state too, for the next unit, and so do
/// the widths of the markers of lists.
#[derive(Debug)]
pub struct RmdFontState {
    fonts: Mutex<Arc<Vec<FontInstance>>>,
    typesetters: Mutex<Vec<Typesetter>>,
    fallback_provider: Mutex<Option<Arc<Provider>>>,
    break_iterator: Mutex<Option<Arc<HostBreakIterator>>>,
    math: MathState,
    glyph_ink: Mutex<GlyphInkCache>,
    marker_widths: Mutex<Arc<MarkerWidths>>,
}

/// The longest paragraph, in bytes of UTF-8, whose typesetter goes back to the pool.
///
/// A typesetter keeps buffers sized to the longest paragraph it has laid out, which took at most
/// 323 bytes for each byte of text in the cases measured, so one that laid out at most 1,024 bytes
/// keeps about 330 KB at most. Most paragraphs of the benchmark replies are shorter, and a longer
/// one lays out about 2% slower or less with a fresh typesetter.
const POOLED_TEXT_LIMIT: usize = 1024;

/// The most typesetters that a font state's pool keeps.
///
/// A fresh typesetter costs a layout 1 to 5 µs, so a layout that finds the pool empty loses
/// little.
const POOL_LIMIT: usize = 4;

/// The layout of one paragraph, as the line groups of its display list.
///
/// Create one with `rmd_display_list_create` and free it with `rmd_display_list_free`. One that
/// `rmd_unit_layout_paragraph` gives belongs to its unit layout. A display list owns its bytes,
/// never changes and stays valid after the font state that laid it out is freed. Every call that
/// takes a display list, except the free call, may run on any thread at the same time as others.
#[derive(Debug)]
pub struct RmdDisplayList {
    line_groups: Box<[LineGroup]>,
    text: Box<[u16]>,
    /// The style that laid the paragraph out, without its tab stops, minimum line height and
    /// language. The geometry queries read its width, direction and indents, and a unit its spacing.
    style: ParagraphStyle<'static>,
    formulas_shown_as_source: Box<[u32]>,
}

impl RmdDisplayList {
    /// Writes the line groups that `style` laid out from the UTF-16 `text`.
    fn new(
        line_groups: &[LineGroupContents],
        text: Box<[u16]>,
        style: &ParagraphStyle<'_>,
        formulas_shown_as_source: Box<[u32]>,
    ) -> Result<Self, RmdStatus> {
        let line_groups = line_groups
            .iter()
            .zip(geometry::extents(line_groups))
            .map(|(line_group, extent)| {
                line_group
                    .to_bytes()
                    .map(|bytes| LineGroup::new(&bytes, extent, &line_group.pen_positions))
            })
            .collect::<Result<_, _>>()
            .map_err(|_| RMD_LAYOUT_FAILED)?;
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
}

/// The bytes of one line group, kept in 4-byte words so that they start on a 4-byte boundary.
#[derive(Debug)]
struct LineGroup {
    words: Box<[u32]>,
    len: usize,
    extent: Option<LineGroupExtent>,
    pen_positions: Box<[f32]>,
}

impl LineGroup {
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
        // SAFETY: `new` keeps `len` bytes in whole words, so `words` holds at least `len` bytes.
        // A `u32` has no padding, so each of its bytes is an initialized `u8`, and `u8` needs no
        // alignment.
        unsafe { std::slice::from_raw_parts(self.words.as_ptr().cast(), self.len) }
    }
}

/// The line groups of a display list as one geometry query reads them.
///
/// Reading a line group checks all its bytes, and one query can read a line group many times, so
/// the query keeps the reader of each line group it has checked.
struct CheckedLineGroups<'a> {
    display_list: &'a RmdDisplayList,
    readers: RefCell<HashMap<usize, Option<display_list::LineGroup<'a>>>>,
}

impl<'a> CheckedLineGroups<'a> {
    fn new(display_list: &'a RmdDisplayList) -> Self {
        Self {
            display_list,
            readers: RefCell::new(HashMap::new()),
        }
    }

    /// Returns the geometry queries over the display list's line groups and text.
    fn geometry(&self) -> Geometry<'_, Self> {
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

    fn group(&self, index: usize) -> Option<display_list::LineGroup<'_>> {
        if let Some(reader) = self.readers.borrow().get(&index) {
            return *reader;
        }
        let reader = self
            .display_list
            .line_groups
            .get(index)
            .and_then(|group| display_list::LineGroup::new(group.bytes()).ok());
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

/// One font table that a font source gives the core.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFontTable {
    /// The table's first byte, or null when the font has no such table.
    pub bytes: *const u8,
    /// The table's length in bytes.
    pub len: usize,
    /// What keeps the bytes valid, such as the `CFData` that `CTFontCopyTable` returns. The core
    /// passes it to the source's `release_owner` once it no longer reads the bytes.
    pub owner: *mut c_void,
}

/// Gives the core the table that `tag` names, as `CTFontCopyTable` does.
///
/// `tag` is the table's four-character code as a big-endian integer, which is how
/// `CTFontTableTag` holds it, such as `0x636D6170` for `cmap`. `out_table` points to a table that
/// the core has set to null bytes, a length of 0 and a null owner, and the callback leaves it that
/// way when the font has no such table. Otherwise it writes the table, whose bytes must stay valid
/// and unchanged until the core passes `owner` to `release_owner`. When the owner or
/// `release_owner` is null, the core cannot release the table, and the bytes stay in use until the
/// core passes the context to `release_context`. When that callback or the context is null too,
/// they stay in use
/// until `rmd_font_state_free` returns, or until `rmd_font_state_add_font` returns when that call
/// fails. `out_table` is valid only during the call.
pub type RmdCopyTableCallback =
    Option<unsafe extern "C" fn(context: *mut c_void, tag: u32, out_table: *mut RmdFontTable)>;

/// What a step along an outline draws, as `CGPathElementType` names it.
pub type RmdPathElementKind = u32;

/// The step starts a contour at a point.
pub const RMD_PATH_ELEMENT_MOVE_TO_POINT: RmdPathElementKind = 0_u32;

/// The step draws a line to a point.
pub const RMD_PATH_ELEMENT_ADD_LINE_TO_POINT: RmdPathElementKind = 1_u32;

/// The step draws a quadratic curve with one control point.
pub const RMD_PATH_ELEMENT_ADD_QUAD_CURVE_TO_POINT: RmdPathElementKind = 2_u32;

/// The step draws a cubic curve with two control points.
pub const RMD_PATH_ELEMENT_ADD_CURVE_TO_POINT: RmdPathElementKind = 3_u32;

/// The step draws a line back to the start of the contour, and has no points.
pub const RMD_PATH_ELEMENT_CLOSE_SUBPATH: RmdPathElementKind = 4_u32;

/// A step along the outline of a glyph, from where the step before it ended.
///
/// The steps are those of a `CGPath`. Positions are in font units from the origin of the glyph, with
/// y growing up and without the font's matrix.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdPathElement {
    /// The x and the y of each point of the step in turn, of which a step with fewer points uses the
    /// first. A curve has its control points before its end. The core reads all six numbers, so
    /// those that the step does not use must be initialized too, for example to 0.
    pub points: [f32; 6],
    /// What the step draws.
    pub kind: RmdPathElementKind,
}

/// The outline of a glyph that a source gives the core.
#[derive(Debug)]
#[repr(C)]
pub struct RmdOutline {
    /// The steps of the outline, or null for a glyph without one.
    pub elements: *const RmdPathElement,
    /// The number of `elements`.
    pub count: usize,
    /// What keeps the steps valid. The core passes it to the source's `release_owner` once it has
    /// read them.
    pub owner: *mut c_void,
}

/// Gives the core the outline of a glyph, as `CTFontCreatePathForGlyph` does.
///
/// `out_outline` points to an outline that the core has set to null elements, a count of 0 and a
/// null owner, and the callback leaves it that way for a glyph without an outline. Otherwise the
/// elements must stay valid and unchanged until the core passes `owner` to `release_owner`. When it
/// cannot do that, they must stay so for as long as the bytes of a table that it cannot release.
/// `out_outline` is valid only during the call.
pub type RmdCopyOutlineCallback =
    Option<unsafe extern "C" fn(context: *mut c_void, glyph: u16, out_outline: *mut RmdOutline)>;

/// Releases a pointer that the core no longer needs, such as a table's owner or a source's
/// context.
pub type RmdReleaseCallback = Option<unsafe extern "C" fn(pointer: *mut c_void)>;

/// Where a font's tables come from, which is usually a `CTFont` that `CTFontCopyTable` reads.
///
/// The core calls `copy_table` the first time it needs a table, which can be during any later
/// layout, on any thread and at the same time on several threads. It calls `release_owner` once
/// for each owner that it got, and `release_context` once after the last of them, both on
/// any thread. It never passes a null pointer to a release callback, so a null owner or context
/// is never released, and either release callback may be null when there is nothing to
/// release. The callbacks call no function of the core, because a layout inside `copy_table`
/// that needs the table being copied would wait for that same call to return.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFontSource {
    /// What the callbacks read the tables from, such as a retained `CTFont`.
    pub context: *mut c_void,
    /// Gives the core one table of the font.
    pub copy_table: RmdCopyTableCallback,
    /// Gives the core the outline of a glyph of a font that has no `glyf`, `CFF ` or `CFF2` table,
    /// such as PingFang, whose `hvgl` table the core does not read. The core calls it as
    /// `copy_table`, and for the glyphs of no other font. It may be null, and the glyphs of such a
    /// font then count as glyphs without ink.
    pub copy_outline: RmdCopyOutlineCallback,
    /// Releases the owner of a table that `copy_table` gave or of an outline that `copy_outline`
    /// gave.
    pub release_owner: RmdReleaseCallback,
    /// Releases `context`.
    pub release_context: RmdReleaseCallback,
}

/// The value of one variation axis of a font, such as its weight or its optical size.
#[derive(Debug)]
#[repr(C)]
pub struct RmdVariation {
    /// The axis's four-character code as a big-endian integer, such as `0x6F70737A` for `opsz`.
    pub tag: u32,
    /// The value on the axis, in the axis's own units, as `CTFontCopyVariation` reports it.
    pub value: f32,
}

/// The Unicode code points from `first` to `last`, both included. A range whose last code point
/// lies below its first holds none.
#[derive(Debug)]
#[repr(C)]
pub struct RmdCodePointRange {
    /// The first code point of the range.
    pub first: u32,
    /// The last code point of the range.
    pub last: u32,
}

/// The setting of one OpenType feature of a font, such as tabular figures.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFeature {
    /// The feature's four-character code as a big-endian integer, such as `0x746E756D` for
    /// `tnum`, which `kCTFontOpenTypeFeatureTag` holds as a string.
    pub tag: u32,
    /// The feature's value, which `kCTFontOpenTypeFeatureValue` holds. It is 0 for off and 1 for
    /// on. For a feature with alternates, such as `salt`, it is the number of the alternate, from
    /// 1 to 255.
    pub value: u32,
}

/// How far a font instance's lines reach above and below the baseline and the space the font asks
/// for below them, in points, for the font at its size and matrix, as UIKit's `ascender`,
/// `descender` and `leading` give them, with the values that place what the font's text draws
/// besides its glyphs.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFontMetrics {
    /// The distance from the baseline up to the top of the font's line, positive for most fonts.
    pub ascent: f64,
    /// The distance from the baseline down to the bottom of the font's line, positive for most
    /// fonts, which is the negated `descender` of UIKit.
    pub descent: f64,
    /// The space below the descent that the font asks for between its lines. A negative leading
    /// counts as 0.
    pub leading: f64,
    /// The distance from the baseline up to the top of the background of the font's text, as
    /// `CTFontGetAscent` gives it. It differs from `ascent` where UIKit makes the lines of a font
    /// taller, as it does for Helvetica.
    pub background_ascent: f64,
    /// The distance from the baseline down to the bottom of the background of the font's text, as
    /// `CTFontGetDescent` gives it.
    pub background_descent: f64,
    /// The height of the font's lowercase letters, or 0 when the font gives none.
    pub x_height: f64,
    /// The distance from the baseline up to the center of an underline, negative for most fonts, as
    /// `CTFontGetUnderlinePosition` gives it.
    pub underline_position: f64,
    /// The thickness of an underline, as `CTFontGetUnderlineThickness` gives it.
    pub underline_thickness: f64,
}

/// The matrix that transforms a font's glyphs, which is the a, b, c and d of the transform that
/// `CTFontGetMatrix` gives.
///
/// It maps a point (x, y) of a glyph to (a × x + c × y, b × x + d × y), as `CGAffineTransform`
/// does. The identity matrix has a and d at 1 and b and c at 0. The core lays out a matrix only
/// when its a is positive and its b is 0, which keeps the baseline level, as a synthetic oblique
/// does.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFontMatrix {
    /// The factor that x contributes to the new x.
    pub a: f32,
    /// The factor that x contributes to the new y.
    pub b: f32,
    /// The factor that y contributes to the new x, which slants the glyphs.
    pub c: f32,
    /// The factor that y contributes to the new y.
    pub d: f32,
}

/// Picks a font for one grapheme cluster, as `CTFontCreateForStringWithLanguage` does.
///
/// The font may show only the start of the cluster, such as a Chinese font that shows 中 but not
/// a combining acute accent after it, and the core works out from the font's tables how much it
/// covers. When no font covers the whole cluster, `cluster` can also hold a part of one, which is
/// one of its characters with the characters after it that draw nothing, such as a combining long
/// stroke overlay after an emoji.
/// `base_font` is the index of the run's font, which lacks a glyph for the cluster or draws it in
/// the wrong presentation, such as the keycap 1️⃣ in outline glyphs. `language` holds
/// the paragraph's language as `RmdParagraphStyle` gives it, and is null with a length of 0 when
/// the language is not known. `cluster` holds the cluster's UTF-8, which is never empty. Neither
/// ends with a null byte. `out_font` points to a `uint16_t` of the core that it has set to 0. The
/// callback writes the index of a font of the same state there and returns true, or returns false
/// when it has no font for the cluster. The core treats an index that the state does not hold as
/// no font. The language, the cluster and `out_font` are valid only during the call.
pub type RmdFallbackFontCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        base_font: u16,
        language: *const u8,
        language_len: usize,
        cluster: *const u8,
        cluster_len: usize,
        out_font: *mut u16,
    ) -> bool,
>;

/// Gives one font of a base font's cascade list, the fonts that Core Text falls back through.
///
/// On iOS the list starts with the fonts of the base font's `kCTFontCascadeListAttribute` and goes
/// on with those of `CTFontCopyDefaultCascadeListForLanguages`, which leaves the attribute out.
///
/// `base_font` and `language` are as in `RmdFallbackFontCallback`, and `position` counts the
/// fonts of the list from 0. `out_font` points to a `uint16_t` of the core that it has set to 0.
/// The callback writes the index of the font at that position, which belongs to the same state,
/// and returns true, or returns false when the list holds fewer fonts. The core passes over a
/// position whose index the state does not hold, and asks about the next one. The language and
/// `out_font` are valid only during the call.
pub type RmdCascadeFontCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        base_font: u16,
        language: *const u8,
        language_len: usize,
        position: usize,
        out_font: *mut u16,
    ) -> bool,
>;

/// Picks fonts for text that the fonts of a paragraph's runs cannot show, which is usually a
/// wrapper around Core Text's font fallback.
///
/// The core calls `fallback_font` and `cascade_font` during `rmd_display_list_create`,
/// `rmd_unit_layout_create`, `rmd_table_row_create` and `rmd_unit_layout_create_row`, and for the
/// width of a list's marker during `rmd_unit_text_create` and `rmd_layout_unit_card_insets`, on the
/// thread that runs that call. Layouts on several threads can call them at the same time, so each
/// one must be safe to call while either runs on another thread. A callback may call
/// `rmd_font_state_add_font` on the same state, such as to add the font it picked and give that
/// font's index, and the core holds no lock of the state while a callback runs. Either callback may
/// be null when the provider has nothing to give that way.
///
/// The core calls `release_context` exactly once, after the last call of either callback has
/// returned. It runs on whichever thread ends the last use of the provider, which is the thread
/// that replaces or clears it with `rmd_font_state_set_fallback_provider`, frees the state, or
/// finishes the last layout that used it. It may run inside `rmd_font_state_free`, so it calls no
/// function of the core on the state. The core never passes it a null context, so a null context
/// is never released, and `release_context` may be null when there is nothing to release.
///
/// The core asks `fallback_font` about a grapheme cluster that the font of its run cannot show.
/// It does not ask when the cluster keeps the fallback font of the cluster before it. That needs
/// the cluster to hold no variation selector and the run font to have no glyph for its first
/// character. It also needs the cluster before it to have the same run font, to not end with a
/// variation selector and to have taken a fallback font that covers this cluster too. It also
/// asks about a cluster whose glyphs, once shaped, hold the missing glyph or do not fit the
/// cluster's presentation.
///
/// For a cluster with a variation selector other than U+FE0E and U+FE0F after its first character,
/// such as 辻 followed by U+E0100, which the run font does not cover with each of its selectors, the
/// core first asks `cascade_font` for the fonts of the list from position 0 until one covers the
/// cluster with each such selector, the callback returns false or it has asked about 256 positions.
/// A font covers such a selector when the `character_set` that `rmd_font_state_add_font` limited it
/// to holds the selector. A font added with no ranges covers it when it has a glyph for the
/// selector or a record for it among its variation sequences. The core asks `fallback_font` only
/// when no font does and the run font does not cover the cluster apart from those selectors. When
/// the font that `fallback_font` gives cannot show the whole cluster and is not a last-resort font,
/// the core asks `cascade_font` again from position 0 until a font can show it, within the same
/// bounds. For a cluster with U+FE0F after its first character, it passes over the fonts without
/// color glyphs in that list.
/// When no font shows the whole cluster, each of its characters takes a font by itself. The core
/// then asks both callbacks in the same way about each character that neither the font of the
/// character before it nor the run font can show.
///
/// The core keeps the font that it settles on for each run font, language and cluster text of at
/// most 64 bytes for as long as the state holds the provider. It therefore asks about each such
/// cluster once, unless layouts on several threads look the same one up at about the same time. It
/// asks about a longer cluster each time a layout needs its font. `docs/TextEngine.md` describes
/// the rules.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFallbackProvider {
    /// What the callbacks pick fonts with, such as a retained object of the host.
    pub context: *mut c_void,
    /// Picks a font for one grapheme cluster.
    pub fallback_font: RmdFallbackFontCallback,
    /// Gives one font of a base font's cascade list.
    pub cascade_font: RmdCascadeFontCallback,
    /// Releases `context`.
    pub release_context: RmdReleaseCallback,
}

/// Finds where a line can start inside text of the scripts that are written without spaces between
/// words, such as Thai, Lao, Khmer and Burmese.
///
/// `text` holds the `text_len` UTF-16 code units of one paragraph, which has at least one character
/// of such a script, which UAX #14 gives the class SA, and can hold text of other scripts too.
/// Other characters stand in for the source of an inline formula. It is not null-terminated.
/// `out_breaks` points to `text_len` bytes of the core that it has set to 0, one for each code
/// unit. The callback writes a value other than 0 for each code unit where a line can start. The
/// core reads the breaks between two characters of the class SA and those right before and after a
/// quotation mark. It finds every other break itself and passes over a break inside a grapheme
/// cluster. The callback always finds the same breaks in the same text. The text and `out_breaks`
/// are valid only during the call.
pub type RmdLineBreaksCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        text: *const u16,
        text_len: usize,
        out_breaks: *mut u8,
    ),
>;

/// Finds line breaks that take a dictionary, which the core does not carry, usually with the
/// platform's own break iterator, such as `CFStringTokenizer` on iOS.
///
/// The core calls `line_breaks` during `rmd_display_list_create`, `rmd_unit_layout_create`,
/// `rmd_table_row_create` and `rmd_unit_layout_create_row`, on the thread that runs that call, each
/// time it lays out a paragraph that has a character of such a script. Layouts on several threads
/// can call it at the same time, so it must be safe to call while it runs on another thread. It
/// calls no function of the core on the state. It may be null, and the core then breaks such text
/// only where UAX #14 lets it without a dictionary, such as after a space.
///
/// The core calls `release_context` exactly once, after the last call of `line_breaks` has
/// returned. It runs on whichever thread ends the last use of the iterator, which is the thread
/// that replaces or clears it with `rmd_font_state_set_break_iterator`, frees the state, or
/// finishes the last layout that used it. It may run inside `rmd_font_state_free`, so it calls no
/// function of the core on the state. The core never passes it a null context, so a null context
/// is never released, and `release_context` may be null when there is nothing to release.
#[derive(Debug)]
#[repr(C)]
pub struct RmdBreakIterator {
    /// What the callback finds breaks with, such as a retained object of the host.
    pub context: *mut c_void,
    /// Finds where a line can start inside a text.
    pub line_breaks: RmdLineBreaksCallback,
    /// Releases `context`.
    pub release_context: RmdReleaseCallback,
}

/// The direction that a paragraph's lines take, which `NSWritingDirection` also names.
pub type RmdWritingDirection = u32;

/// Left to right, as in Latin text.
pub const RMD_WRITING_DIRECTION_LEFT_TO_RIGHT: RmdWritingDirection = 0_u32;

/// Right to left, as in Arabic and Hebrew text.
pub const RMD_WRITING_DIRECTION_RIGHT_TO_LEFT: RmdWritingDirection = 1_u32;

/// The direction of each paragraph's first strong character, as UAX #9 finds it.
pub const RMD_WRITING_DIRECTION_NATURAL: RmdWritingDirection = 2_u32;

/// How the text after a tab lines up at its tab stop, which `NSTextAlignment` also names.
pub type RmdTabAlignment = u32;

/// The text after the tab starts at the stop in a left-to-right paragraph. In a right-to-left
/// paragraph it ends at the stop when it fits between the tab and the stop with room to spare,
/// and starts at the stop otherwise, as in TextKit 2.
pub const RMD_TAB_ALIGNMENT_LEFT: RmdTabAlignment = 0_u32;

/// The text after the tab starts at the stop in the paragraph's direction.
pub const RMD_TAB_ALIGNMENT_NATURAL: RmdTabAlignment = 1_u32;

/// A tab stop, as an `NSTextTab` sets one.
#[derive(Debug)]
#[repr(C)]
pub struct RmdTabStop {
    /// The stop's location in points. The stop lies at this location less the distance from the
    /// left edge of the width to the left edge of the line's box, measured from the start of the
    /// line in the paragraph's direction, as in TextKit 2. In a left-to-right paragraph it so lies
    /// at its location from the left edge of the width. In a right-to-left paragraph whose box
    /// starts 20 points from the left edge of the width, a stop at 30 lies 10 points from the start
    /// of the line, which is its right edge.
    pub location: f64,
    /// How the text after a tab lines up at the stop.
    pub alignment: RmdTabAlignment,
}

/// How the lines of a paragraph fill its width and stack, as an `NSParagraphStyle` sets them.
#[derive(Debug)]
#[repr(C)]
pub struct RmdParagraphStyle {
    /// The width in points that lines break to fit, or infinity for none. Lines then wrap only
    /// where a positive tail indent ends their box, and otherwise end only where a line must end,
    /// such as after a line feed, or before a tab that the line cannot place, such as one past the
    /// last tab stop. A width past `FLT_MAX`, such as `DBL_MAX`, lays out as infinity, because the
    /// display list cannot place a line that reaches it.
    pub width: f64,
    /// The direction of every paragraph of the text.
    pub direction: RmdWritingDirection,
    /// The distance in points from the start edge of the width to the start of the first line of
    /// each paragraph, where a negative distance counts as 0. The start edge is the right edge
    /// when `direction` is right to left and the left edge otherwise, also for a paragraph whose
    /// text runs right to left, as in TextKit 2. A paragraph starts the text and follows each
    /// line feed, carriage return and U+2029.
    pub first_line_head_indent: f64,
    /// The distance in points from the start edge of the width to the start of every line other
    /// than the first of a paragraph, where a negative distance counts as 0.
    pub head_indent: f64,
    /// Where each line ends, in points. A positive value is the distance from the start edge of
    /// the width, and any other value is the distance back from the opposite edge, so -10 ends
    /// each line 10 points before it. Lines break to fit before that edge. When the indents leave
    /// no room, a line ends at the far edge of the width, as in TextKit 2. When the head indent
    /// also reaches past the width, the line instead spans the width that follows it, unless
    /// `direction` is right to left. A tab can move text past the edge too.
    pub tail_indent: f64,
    /// The tab stops. A tab moves to the first of them in this order that lies past the text before
    /// it by at least a thousandth of a point, as in TextKit 2, which does not sort them. When
    /// `default_tab_interval` is more than 0, the last of them only has to lie past the text by
    /// more than `FLT_EPSILON` points. A host that wants TextKit's default stops sets 12 stops that
    /// align left every 28 points from 28 to 336. A line places at most 256 tabs and breaks before
    /// the next, which TextKit 2 does not do.
    pub tab_stops: *const RmdTabStop,
    /// The number of `tab_stops`.
    pub tab_stop_count: usize,
    /// The distance in points between the tab stops that follow the last of `tab_stops`, which
    /// align as `RMD_TAB_ALIGNMENT_NATURAL` does, or 0 for no more stops, so that a line breaks
    /// before a tab past the last stop. A tab that starts a line with no stop past it stays on
    /// that line instead and advances by 0, where TextKit 2 lays out none of the text from it on.
    /// When it is more than 0, a tab takes these stops, and the last of `tab_stops` too, when they
    /// lie past the text before it by more than `FLT_EPSILON` points, as in TextKit 2.
    pub default_tab_interval: f64,
    /// The least height of a line box, in points. The empty line after a last paragraph that
    /// holds nothing but a line end of one Unicode scalar, which a carriage return and line feed
    /// pair is not, ignores it, as in TextKit 2.
    pub minimum_line_height: f64,
    /// The space in points between the bottom of one line box and the top of the next. The line
    /// box of a paragraph that holds nothing but a line end of one Unicode scalar, which a
    /// carriage return and line feed pair is not, holds the space before it at its bottom
    /// instead, and the empty line after such a last paragraph ignores it and can overlap the line
    /// before it, as in TextKit 2.
    pub line_spacing: f64,
    /// The space in points above the first line, which `rmd_unit_layout_create` adds between two
    /// paragraphs. `rmd_display_list_create` does not add it, because it lays out one text alone.
    pub paragraph_spacing_before: f64,
    /// The space in points below the last line, which `rmd_unit_layout_create` adds between two
    /// paragraphs. `rmd_display_list_create` does not add it either.
    pub paragraph_spacing: f64,
    /// The paragraph's language as a BCP 47 tag in UTF-8, such as `en` or `zh-Hans`, without a
    /// null byte at the end. It is null with a length of 0 when the language is not known.
    ///
    /// The core gives it to the fallback provider and keeps the provider's answers for each
    /// language apart. This version of the core does not shape the text with it, and a later
    /// version does.
    pub language: *const u8,
    /// The length of `language` in bytes.
    pub language_len: usize,
}

impl RmdParagraphStyle {
    /// Returns a style without a language, whose tab stops are `tab_stops`.
    fn new(style: &ParagraphStyle<'_>, tab_stops: &[RmdTabStop]) -> Self {
        Self {
            width: style.width,
            direction: style
                .direction
                .map_or(RMD_WRITING_DIRECTION_NATURAL, writing_direction),
            first_line_head_indent: style.first_line_head_indent,
            head_indent: style.head_indent,
            tail_indent: style.tail_indent,
            tab_stops: unit::pointer(tab_stops),
            tab_stop_count: tab_stops.len(),
            default_tab_interval: style.default_tab_interval,
            minimum_line_height: style.minimum_line_height,
            line_spacing: style.line_spacing,
            paragraph_spacing_before: style.paragraph_spacing_before,
            paragraph_spacing: style.paragraph_spacing,
            language: ptr::null(),
            language_len: 0,
        }
    }

    /// Returns the tab stops, or `None` when the pointer is null with a nonzero count or a stop
    /// has an unknown alignment.
    ///
    /// # Safety
    ///
    /// `tab_stops` points to `tab_stop_count` readable stops unless `tab_stop_count` is 0.
    unsafe fn checked_tab_stops(&self) -> Option<Vec<TabStop>> {
        // SAFETY: The caller guarantees what `values` asks for.
        let stops = unsafe { values(self.tab_stops, self.tab_stop_count) }?;
        stops
            .iter()
            .map(|stop| {
                let alignment = match stop.alignment {
                    RMD_TAB_ALIGNMENT_LEFT => TabAlignment::Left,
                    RMD_TAB_ALIGNMENT_NATURAL => TabAlignment::Natural,
                    _ => return None,
                };
                Some(TabStop {
                    location: stop.location,
                    alignment,
                })
            })
            .collect()
    }

    /// Returns the style with the stops that [`Self::checked_tab_stops`] gave, or `None` when the
    /// direction is unknown or the language is not UTF-8.
    ///
    /// # Safety
    ///
    /// `language` points to `language_len` readable bytes unless `language_len` is 0, and they stay
    /// unchanged as long as the style is in use.
    unsafe fn checked<'a>(&'a self, tab_stops: &'a [TabStop]) -> Option<ParagraphStyle<'a>> {
        // SAFETY: The caller guarantees what `input` asks for.
        let language = unsafe { input(self.language, self.language_len) }?;
        let language = std::str::from_utf8(language).ok()?;
        Some(ParagraphStyle {
            width: self.width,
            direction: match self.direction {
                RMD_WRITING_DIRECTION_LEFT_TO_RIGHT => Some(WritingDirection::LeftToRight),
                RMD_WRITING_DIRECTION_RIGHT_TO_LEFT => Some(WritingDirection::RightToLeft),
                RMD_WRITING_DIRECTION_NATURAL => None,
                _ => return None,
            },
            first_line_head_indent: self.first_line_head_indent,
            head_indent: self.head_indent,
            tail_indent: self.tail_indent,
            tab_stops,
            default_tab_interval: self.default_tab_interval,
            minimum_line_height: self.minimum_line_height,
            line_spacing: self.line_spacing,
            paragraph_spacing_before: self.paragraph_spacing_before,
            paragraph_spacing: self.paragraph_spacing,
            language: Some(language).filter(|language| !language.is_empty()),
        })
    }
}

/// A stretch of a paragraph's text that takes one font and one text style.
#[derive(Debug)]
#[repr(C)]
pub struct RmdStyleRun {
    /// The byte offset in the paragraph's UTF-8 text where the run starts.
    pub start: u32,
    /// The byte offset where the run ends, which is the start of the next run.
    pub end: u32,
    /// The index that `rmd_font_state_add_font` gave the run's font.
    pub font: u16,
    /// The index of the run's text style in the host's theme, which the display list keeps.
    pub style: u16,
}

/// A box that takes the place of a U+FFFC in a paragraph's text, where the host shows a picture or
/// another view of its own, as `NSTextAttachment` does in TextKit.
///
/// The box sits on the baseline and follows the order of the text around it. A line can break
/// before it and after it where UAX #14 lets a line break around U+FFFC, and each line grows to the
/// height and depth of its boxes, rounded up to whole points. A box wider than its line takes a
/// line of its own and reaches past the end of that line, so a host keeps its boxes as narrow as
/// the lines.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdAttachment {
    /// The byte offset of the attachment's U+FFFC in the paragraph's UTF-8 text.
    pub start: u32,
    /// The attachment's identity, which its piece in the display list keeps, so that the host can
    /// tell which of its views belongs there.
    pub identity: u32,
    /// The width of the box in points, at least 0.
    pub width: f32,
    /// The height of the box above the baseline in points.
    pub height: f32,
    /// The depth of the box below the baseline in points, which can be negative but not below the
    /// negative of the height.
    pub depth: f32,
}

impl From<&RmdAttachment> for InlineAttachment {
    fn from(attachment: &RmdAttachment) -> Self {
        Self {
            offset: attachment.start,
            identity: attachment.identity,
            width: attachment.width,
            height: attachment.height,
            depth: attachment.depth,
        }
    }
}

/// Which of the two caret positions of an offset a text position means, as TextKit's
/// `NSTextSelection.Affinity` names them.
///
/// An offset has two caret positions at a boundary between two directions and at the end of a
/// line that wraps.
pub type RmdAffinity = u32;

/// The caret lies at the start edge of the text after the offset.
pub const RMD_AFFINITY_DOWNSTREAM: RmdAffinity = 0_u32;

/// The caret lies at the end edge of the text before the offset.
pub const RMD_AFFINITY_UPSTREAM: RmdAffinity = 1_u32;

/// A caret position in a paragraph's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdTextPosition {
    /// The offset in UTF-16 code units from the start of the paragraph's text.
    pub offset: u32,
    /// Which of the offset's caret positions the position means, one of the `RMD_AFFINITY`
    /// values.
    pub affinity: RmdAffinity,
}

/// A point in a paragraph's coordinates, in points from its top left corner, with y growing down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdPoint {
    /// The distance from the paragraph's left edge.
    pub x: f32,
    /// The distance from the paragraph's top.
    pub y: f32,
}

/// A rectangle in a paragraph's coordinates, in points from its top left corner, with y growing
/// down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdRect {
    /// The distance of the left edge from the paragraph's left edge.
    pub x: f32,
    /// The distance of the top from the paragraph's top.
    pub y: f32,
    /// The width, which is never negative in a rectangle that a query returns.
    pub width: f32,
    /// The height, which is never negative in a rectangle that a query returns.
    pub height: f32,
}

/// The part of a selection on one line whose text runs in one direction, as a
/// `UITextSelectionRect` describes it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdSelectionRect {
    /// The area that the part covers.
    pub rect: RmdRect,
    /// The direction of the part's text, `RMD_WRITING_DIRECTION_LEFT_TO_RIGHT` or
    /// `RMD_WRITING_DIRECTION_RIGHT_TO_LEFT`.
    pub direction: RmdWritingDirection,
    /// Whether the part holds the start of the selected text.
    pub contains_start: bool,
    /// Whether the part holds the end of the selected text.
    pub contains_end: bool,
}

/// A grapheme cluster of a line, with the edges where its text starts and ends, in points from the
/// paragraph's left edge.
///
/// The text of a right-to-left cluster starts at its right edge. A negative advance can put the
/// end edge before the start edge in the cluster's direction.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct RmdGraphemeEdges {
    /// The offset where the part of the cluster's text on the line starts, in UTF-16 code units
    /// from the start of the paragraph's text.
    pub text_start: u32,
    /// The offset where that text ends, which exceeds `text_start`.
    pub text_end: u32,
    /// The x of the edge where the text starts.
    pub start_x: f32,
    /// The x of the edge where the text ends.
    pub end_x: f32,
    /// The direction of the text, `RMD_WRITING_DIRECTION_LEFT_TO_RIGHT` or
    /// `RMD_WRITING_DIRECTION_RIGHT_TO_LEFT`.
    pub direction: RmdWritingDirection,
}

/// Creates an empty font state.
///
/// On `RMD_OK`, `*out_state` holds a font state that the caller owns and destroys with
/// `rmd_font_state_free`. A null `out_state` returns `RMD_INVALID_ARGUMENT`. A panic leaves
/// `*out_state` null, and there is nothing to free.
///
/// # Safety
///
/// `out_state` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_font_state_create(
    out_state: Option<&mut MaybeUninit<*mut RmdFontState>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_state) = clear(out_state, ptr::null_mut()) else {
            return RMD_INVALID_ARGUMENT;
        };
        let state = Box::new(RmdFontState {
            fonts: Mutex::new(Arc::new(Vec::new())),
            typesetters: Mutex::new(Vec::new()),
            fallback_provider: Mutex::new(None),
            break_iterator: Mutex::new(None),
            math: MathState::new(),
            glyph_ink: Mutex::default(),
            marker_widths: Mutex::default(),
        });
        panic_if_selected(Function::FontStateCreate);
        *out_state = Box::into_raw(state);
        RMD_OK
    })
}

/// Adds a font instance to a font state and gives it the next index, starting from 0.
///
/// The instance is the font that `source` reads, at `point_size` points and at the values in
/// `variations` on its variation axes. Every other axis keeps its default. `features` sets the
/// font's OpenType features, a later setting of a tag replaces an earlier one, and every other
/// feature keeps the value that shaping gives it by default. `matrix` transforms the font's
/// glyphs. On `RMD_OK`, `*out_index` holds the index that style runs and the display list's runs
/// name the instance by. The state keeps the instance until it is freed.
///
/// `tracking` is the tracking in font units that the platform applies to the instance. Shaping
/// adds it to each advance that the font gives a glyph, when that advance is not zero, before the
/// font's positioning, as Core Text does. The core takes no tracking from the font's `trak` table,
/// because Core Text tracks only its hidden system fonts by that table (iOS 27.2 simulator,
/// 2026-12-20). A platform that tracks no font passes 0. Where a formula scales the instance for
/// its scripts, the scaled instance takes what the `trak` table gives at its size when `tracking`
/// is what the table gives at `point_size`, and keeps `tracking` otherwise.
///
/// `character_set` points to `character_set_count` ranges of the code points that the platform
/// limits the font to, as Core Text limits a font whose descriptor holds a character set to the
/// characters that `CTFontCopyCharacterSet` reports. Fallback then takes a character outside them
/// from another font, although the font's character map gives it a glyph, while shaping still
/// reads the map. The ranges can come in any order and overlap. A count of 0 leaves the character
/// map alone to decide, so an empty set is one range that holds no code point.
///
/// `enlarges_small_emoji` tells that the platform enlarges the small emoji of this instance. Core
/// Text enlarges those of the installed Apple Color Emoji faces, and on the iOS 27.2 simulator
/// those of a face that it creates from their data, but on macOS 27.0.1 not those of a face that
/// it creates from the same file (2026-12-18), so the platform measures the instance it passes.
/// The core then lays out the font's glyphs at the size that Core Text draws them at, adds the
/// tracking of the font's `trak` table to each advance that is not zero and rounds the advance to
/// a whole point, as the layout crate's `FontInstance` describes. The platform passes a `tracking`
/// of 0 for such an instance, because that table's tracking is the one that Core Text applies to
/// it and the core adds it already.
///
/// `metrics` points to the ascent, descent and leading that the platform gives the instance. A line
/// holds the largest ascent of its fonts above the baseline and the largest sum of a descent and a
/// leading below it. A negative leading counts as 0, and so does a largest ascent, descent or sum
/// below 0. A line box takes the metrics of an instance as they are, as TextKit 2 does on the iOS
/// 26.5 and 27.2 simulators (2026-12-20). TextKit 2 there ignores a negative leading only under a
/// minimum line height of the font's `lineHeight`, and without one it moves the lines after the
/// first up by it. A null `metrics` takes the values from the font's `hhea`
/// table instead, or from its `OS/2` table or its glyphs' bounds, with the ascent and the descent
/// rounded to whole points, as TextKit 2 rounds them on macOS 27.0.1 (2026-12-17). Those values
/// leave out what a platform adds to a font, such as the leading of a Dynamic Type text style,
/// which UIKit gives the system font's body style at the default size as 1.71 points on the iOS
/// 27.2 simulator (2026-12-19).
///
/// Shaping applies the features after its own defaults. As Core Text does in horizontal text, it
/// ignores `falt` and most features for vertical text only, such as `vert`. As Core Text does,
/// the matrix scales advances and offsets along the baseline by a, and what positioning features
/// such as `kern` and `palt` add to them by a + c. A mark keeps its distance from its base's origin
/// scaled by a + c, and an offset across the baseline scales by d. Each glyph's ink maps through
/// the matrix as `CTFontDrawGlyphs` draws the glyph, which leaves a bitmap as it is. The ascent,
/// descent and line gap from the font's tables scale by the magnitude of d, but the core takes
/// `metrics` as they are. Core Text places the glyphs of
/// a slanted font elsewhere in some fonts, such as Helvetica Neue and Noto Nastaliq Urdu, which
/// the documentation of the layout crate's `FontMatrix` describes.
///
/// The call takes ownership of `source->context` as soon as it begins, whatever status it returns,
/// and the core calls `source->release_context` once it no longer needs the context. When the call
/// fails, that happens before it returns. The call borrows each pointer it takes only while it
/// runs. It returns `RMD_INVALID_ARGUMENT` when `state`, `source`, `source->copy_table` or
/// `out_index` is null, when `variations`, `features` or `character_set` is null with a count
/// that is not 0, when a feature's value is above 255, when `matrix` has a value that is not
/// finite, an a that is not positive or a b that is not 0, when a value of `metrics` is not finite,
/// when the source gives no `cmap` table
/// or one whose list of subtables is cut short, and when the state already holds 65,536 fonts. A
/// point size that is negative or not finite fails each layout that uses the font with
/// `RMD_LAYOUT_FAILED`. A panic leaves `*out_index` at 0, and the core still releases the context
/// once it no longer needs it.
///
/// # Safety
///
/// `state` is null or a font state from `rmd_font_state_create` that is not being freed.
/// `source` is null or points to a source whose callbacks keep the promises that
/// `RmdFontSource` and `RmdCopyTableCallback` describe. `variations` points to
/// `variation_count` readable values unless `variation_count` is 0, and `features` points to
/// `feature_count` readable values unless `feature_count` is 0. The source, the variations and
/// the features stay unchanged until the call returns, also while the source's callbacks run.
/// `character_set` is null or points to `character_set_count` readable values unless
/// `character_set_count` is 0, and they stay unchanged until the call returns. `metrics` is null
/// or points to readable metrics, which stay unchanged until the call returns. `out_index` is null
/// or points to aligned storage for a `uint16_t`, which may be uninitialized and which nothing
/// else reads or writes until the call returns, the source's callbacks included.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_font_state_add_font(
    state: Option<&RmdFontState>,
    source: Option<&RmdFontSource>,
    point_size: f32,
    tracking: i32,
    variations: *const RmdVariation,
    variation_count: usize,
    features: *const RmdFeature,
    feature_count: usize,
    matrix: RmdFontMatrix,
    character_set: *const RmdCodePointRange,
    character_set_count: usize,
    enlarges_small_emoji: bool,
    metrics: Option<&RmdFontMetrics>,
    out_index: Option<&mut MaybeUninit<u16>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_index = clear(out_index, 0);
        // SAFETY: The caller guarantees that the source's callbacks keep the promises that
        // `RmdFontSource` describes, and the call owns its context from here on.
        let source = source.map(|source| unsafe { Source::adopt(source) });
        let (Some(state), Some(Some(source)), Some(out_index)) = (state, source, out_index) else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `variations` points to `variation_count` readable
        // values unless `variation_count` is 0, and `values` checks the null pointer.
        let variations = unsafe { values(variations, variation_count) };
        // SAFETY: The caller guarantees that `features` points to `feature_count` readable values
        // unless `feature_count` is 0, and `values` checks the null pointer.
        let features = unsafe { values(features, feature_count) };
        // SAFETY: The caller guarantees that `character_set` points to `character_set_count`
        // readable values unless `character_set_count` is 0, and `values` checks the null
        // pointer.
        let character_set = unsafe { values(character_set, character_set_count) };
        let matrix = FontMatrix {
            a: matrix.a,
            b: matrix.b,
            c: matrix.c,
            d: matrix.d,
        };
        let features: Option<Vec<FeatureSetting>> = features.and_then(|features| {
            features
                .iter()
                .map(|feature| {
                    let value = u8::try_from(feature.value).ok()?;
                    Some(FeatureSetting {
                        tag: feature.tag.to_be_bytes(),
                        value,
                    })
                })
                .collect()
        });
        let metrics = metrics.map(|metrics| FontMetrics {
            ascent: metrics.ascent,
            descent: metrics.descent,
            leading: metrics.leading,
            background_ascent: metrics.background_ascent,
            background_descent: metrics.background_descent,
            x_height: metrics.x_height,
            underline_position: metrics.underline_position,
            underline_thickness: metrics.underline_thickness,
        });
        let finite = metrics.is_none_or(FontMetrics::is_finite);
        let (Some(variations), Some(features), Some(character_set), true, true) = (
            variations,
            features,
            character_set,
            matrix.is_supported(),
            finite,
        ) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::FontStateAddFont);
        let source = Arc::new(source);
        let outlines = Arc::clone(&source);
        let Ok(font) = Font::from_tables(move |tag| source.copy(tag)) else {
            return RMD_INVALID_ARGUMENT;
        };
        let axes: Vec<([u8; 4], f32)> = variations
            .iter()
            .map(|variation| (variation.tag.to_be_bytes(), variation.value))
            .collect();
        let mut font = font
            .with_platform_outlines(move |glyph| outlines.outline(glyph))
            .with_variation(&axes);
        if !character_set.is_empty() {
            let ranges: Vec<_> = character_set
                .iter()
                .map(|range| range.first..=range.last)
                .collect();
            font = font.with_character_set(&ranges);
        }
        let instance = FontInstance {
            font,
            point_size,
            tracking,
            features,
            matrix,
            enlarges_small_emoji,
            metrics,
        };
        let mut fonts = state.fonts.lock().unwrap_or_else(PoisonError::into_inner);
        let Ok(index) = u16::try_from(fonts.len()) else {
            return RMD_INVALID_ARGUMENT;
        };
        Arc::make_mut(&mut fonts).push(instance);
        *out_index = index;
        RMD_OK
    })
}

/// Gives a font state the provider that picks fonts for text that the fonts of a paragraph's runs
/// cannot show, in place of any earlier provider. A null `provider` leaves the state without one.
///
/// The call takes ownership of `provider->context` as soon as it begins, whatever status it
/// returns, and the core calls `provider->release_context` once it no longer needs the context.
/// When the call fails, that happens before it returns. The earlier provider's context is released
/// once no layout uses it any longer, which is during the call when no layout is running. The
/// fonts that the earlier provider picked stay in the state, but layouts no longer use its
/// answers, and the state drops the boxes of the formulas that it typeset. The call borrows
/// `state` and `provider` only while it runs. It returns
/// `RMD_INVALID_ARGUMENT` when `state` is null. A panic leaves the earlier provider in place, and
/// the core still releases the new context once it no longer needs it.
///
/// # Safety
///
/// `state` is null or a font state from `rmd_font_state_create` that is not being freed.
/// `provider` is null or points to a provider whose callbacks keep the promises that
/// `RmdFallbackProvider`, `RmdFallbackFontCallback` and `RmdCascadeFontCallback` describe, and
/// which stays unchanged until the call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_font_state_set_fallback_provider(
    state: Option<&RmdFontState>,
    provider: Option<&RmdFallbackProvider>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        // SAFETY: The caller guarantees that the provider's callbacks keep the promises that
        // `RmdFallbackProvider` describes, and the call owns its context from here on.
        let provider = provider.map(|provider| unsafe { Provider::adopt(provider) });
        let Some(state) = state else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::FontStateSetFallbackProvider);
        let earlier = mem::replace(
            &mut *state
                .fallback_provider
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
            provider.map(Arc::new),
        );
        state
            .math
            .boxes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        *state
            .marker_widths
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Arc::default();
        drop(earlier);
        RMD_OK
    })
}

/// Gives a font state the iterator that finds line breaks inside text such as Thai, in place of any
/// earlier iterator. A null `iterator` leaves the state without one.
///
/// The call takes ownership of `iterator->context` as soon as it begins, whatever status it
/// returns, and the core calls `iterator->release_context` once it no longer needs the context.
/// When the call fails, that happens before it returns. The earlier iterator's context is released
/// once no layout uses it any longer, which is during the call when no layout is running. The call
/// borrows `state` and `iterator` only while it runs. It returns `RMD_INVALID_ARGUMENT` when
/// `state` is null. A panic leaves the earlier iterator in place, and the core still releases the
/// new context once it no longer needs it.
///
/// # Safety
///
/// `state` is null or a font state from `rmd_font_state_create` that is not being freed.
/// `iterator` is null or points to an iterator whose callback keeps the promises that
/// `RmdBreakIterator` and `RmdLineBreaksCallback` describe, and which stays unchanged until the
/// call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_font_state_set_break_iterator(
    state: Option<&RmdFontState>,
    iterator: Option<&RmdBreakIterator>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        // SAFETY: The caller guarantees that the iterator's callback keeps the promises that
        // `RmdBreakIterator` describes, and the call owns its context from here on.
        let iterator = iterator.map(|iterator| unsafe { HostBreakIterator::adopt(iterator) });
        let Some(state) = state else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::FontStateSetBreakIterator);
        let earlier = mem::replace(
            &mut *state
                .break_iterator
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
            iterator.map(Arc::new),
        );
        drop(earlier);
        RMD_OK
    })
}

/// Destroys a font state and sets the caller's pointer to null.
///
/// The call takes ownership of the font state that `*state` holds, and the pointer is invalid once
/// the call begins, whatever status it returns. The core releases each font's tables and context
/// through its source's callbacks during the call, and the contexts of the fallback provider and
/// the break iterator through their `release_context`. Display lists that the state laid out stay
/// valid until they are freed.
///
/// If `state` itself is null, the call returns `RMD_INVALID_ARGUMENT`. If it points to a null
/// pointer, the call does nothing and returns `RMD_OK`, so freeing again through the same cleared
/// pointer is safe. If freeing the state panics, the call returns `RMD_PANIC` and the rest of the
/// state leaks.
///
/// # Safety
///
/// `state` is null or points to a pointer that is null or holds a font state from
/// `rmd_font_state_create` that no other thread is using and nothing else frees. Nothing else
/// reads or writes that pointer until the call returns, the release callbacks included.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_font_state_free(state: Option<&mut *mut RmdFontState>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = state else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library,
            // that nothing else frees it and that no other thread uses it. The caller's pointer
            // is already null.
            let state = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::FontStateFree);
            drop(state);
        }
        RMD_OK
    })
}

/// Finds where the grapheme clusters of a text end, in UTF-16 code units.
///
/// `text` holds UTF-8 text. Its clusters are the extended grapheme clusters of UAX #29, except that
/// a U+FFFC, which can stand for an attachment, is always a cluster of its own.
/// `rmd_display_list_create` finds them in text without inline formulas, so that call moves the end
/// of a style run inside one of these clusters to where the cluster ends, counted in UTF-8 bytes. A
/// host that ends its style runs, moves a caret or extends a selection by cluster uses them to
/// agree with the core. Each end is an offset in UTF-16 code units from the start of the text, and
/// they come in increasing order, so the last is the length of the text. Empty text has no
/// clusters.
///
/// The call writes at most `capacity` ends to `out_ends` and sets `*out_count` to the number of
/// clusters, which can exceed `capacity`. A caller whose array was too small calls again with a
/// larger one. `out_ends` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `out_count` is null, when `text` is null with a
/// nonzero length or `out_ends` is null with a nonzero capacity, and when the text is not UTF-8 or
/// holds 2^32 or more UTF-16 code units. It reads `text` only while it runs, and it may run on any
/// thread. A panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `text` points to `len` readable bytes unless `len` is 0, which stay unchanged during the call.
/// `out_ends` points to `capacity` writable `uint32_t` values unless `capacity` is 0, and they may
/// be uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap, and nothing else reads or writes them during the
/// call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_grapheme_cluster_ends(
    text: *const u8,
    len: usize,
    out_ends: *mut u32,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_ends` points to `capacity` writable values that
        // nothing else uses during the call, unless `capacity` is 0, and `outputs` checks the null
        // pointer.
        let out_ends = unsafe { outputs(out_ends, capacity) };
        // SAFETY: The caller guarantees that `text` points to `len` readable bytes unless `len` is
        // 0, and `input` checks the null pointer.
        let text = unsafe { input(text, len) }.and_then(|text| std::str::from_utf8(text).ok());
        let (Some(text), Some(out_ends), Some(out_count)) = (text, out_ends, out_count) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::GraphemeClusterEnds);
        let mut start = 0;
        let mut utf16_end = 0;
        let ends: Result<Vec<u32>, _> = analysis::grapheme_cluster_ends(text)
            .map(|end| {
                utf16_end += text[start..end].encode_utf16().count();
                start = end;
                u32::try_from(utf16_end)
            })
            .collect();
        let Ok(ends) = ends else {
            return RMD_INVALID_ARGUMENT;
        };
        *out_count = write(ends.into_iter(), out_ends);
        RMD_OK
    })
}

/// Lays out a paragraph and returns its display list.
///
/// `text` holds the paragraph's UTF-8 text, and `runs` give each part of it a font from `state`
/// and a text style. The runs cover the text in order without gaps. A run that ends inside a
/// grapheme cluster ends where the cluster ends instead, so the cluster takes the font and the
/// style of its first character, and a run that this leaves without text drops out, as
/// `rmd_grapheme_cluster_ends` describes. `style` sets the width and how the lines stack. The display list's line
/// groups hold the lines from the top, in version 1.0 of the format that `docs/DisplayList.md`
/// specifies, and empty text gives a display list without line groups.
///
/// `formulas` is null for a paragraph without formulas. Otherwise it lists the paragraph's
/// formulas, which the core reads from the text and typesets in the math font that it names, at
/// that font's point size. An inline formula lies in the text as U+2066, its content and, once it
/// closes, U+2069, so that it is one left-to-right isolate. A display formula that starts the text
/// is the whole paragraph, whose text is its content without isolates. One after other text, such
/// as the marker of a list item, lies between U+2066 and U+2069 as an inline formula does. It
/// typesets in display style as one piece on the line of that text, or on the next line when it is
/// wider than the room there. The runs give the content the font whose metrics its lines hold. A
/// formula that typesets lays out as its pieces, which the display list names by the formula's
/// identity. Its glyphs take the `math` text style, the glyphs that show source which could not be
/// typeset take the `mathError` one, and its rules take the color role that `formulas` names. A
/// formula that cannot be typeset lays out its text as the rest of the paragraph does, so its TeX
/// shows in the style of its runs. That holds for a formula past a limit of `docs/Math.md`, one
/// that holds something that the core does not typeset, such as a `\tag` on a row of a matrix, and
/// one whose glyphs need a font at a point size that `sized_font` does not give. It also holds for
/// a display formula with a `\tag` after other text. A formula whose `shows_source` is set lays out
/// as its text too, without the core parsing it, looking up its box or typesetting it.
/// `rmd_display_list_formulas_shown_as_source` names the formulas that show their TeX.
///
/// `attachments` gives the box of each attachment, in the order of the text. Each one lies at a
/// U+FFFC of the text outside the formulas, and the display list holds its box as a piece with the
/// attachment's identity. A U+FFFC that no attachment names lays out as any other character.
///
/// On `RMD_OK`, `*out_display_list` holds a display list that the caller owns and frees with
/// `rmd_display_list_free`. The call borrows `state`, `text`, `runs`, `formulas`, `attachments` and
/// `style` only while it runs, and it keeps no pointer to them. The same holds for the formulas
/// that `formulas` points to and the tab stops that `style` points to, which the caller owns. It
/// may call the state's fallback provider, the `sized_font` of `formulas`, and the sources of the
/// fonts that the runs and the formulas name or that the callbacks give. Text that a formula sets
/// at a size other than its font's, as in a script or where the math font lacks a character, can
/// also make it ask the source of each font in the state for its `trak` table, once for each font
/// while the state lives, to find the tracking of that font at that size. The display list's glyph
/// runs name the fonts that their text took, which `RmdFallbackProvider` describes. The core keeps
/// the font that `sized_font` gives for each font and point size for as long as the state lives, so
/// once it has an answer it does not ask about that font and size again, unless layouts on several
/// threads ask at about the same time. It asks again after `sized_font` returns false, so a later
/// call can give the font.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `state`, `style` or `out_display_list` is null,
/// when `text`, `runs` or `attachments` is null with a nonzero count, and when the text is not
/// UTF-8 or is 4 GiB or longer. It returns the same when the runs leave a gap, end inside a
/// character or name a font that the state does not hold, and when the style's direction is not one
/// of the `RMD_WRITING_DIRECTION` values or its width is negative or not a number. It returns the
/// same unless each indent and the location of each tab stop are finite, and unless the default tab
/// interval, the minimum line height and the line spacing are finite and at least 0. Each tab stop
/// also has to align as one of the `RMD_TAB_ALIGNMENT` values, the tab stops and the language can
/// be null only with a count or length of 0, and the language has to be UTF-8. It returns the same
/// when the formulas are null with a nonzero count, come out of order, overlap or lie across two
/// runs, and when an inline formula or a display formula after other text does not start with
/// U+2066 or ends without U+2069 once closed. It returns the same when a display formula that
/// starts the text is not the only formula, and when that formula or an open one leaves out text
/// after it other than the separator that ends the paragraph. It also returns it when the
/// attachments come out of order, one lies inside a formula or not at a U+FFFC, or a box has a size
/// that is not finite, a negative width or a depth below the negative of its height, and when
/// `formulas` names a font that the state does not hold or a math font without a `MATH` table. The
/// call returns `RMD_LAYOUT_FAILED` when a font cannot shape the text, or when a point size or a
/// value of the style puts a glyph or a line at a position that is not finite, which a point size
/// that is negative or not finite always does. A panic leaves `*out_display_list` null, and there
/// is nothing to free.
///
/// # Safety
///
/// `state` is null or a font state from `rmd_font_state_create` that is not being freed. `text`
/// points to `len` readable bytes unless `len` is 0, and `runs` points to `run_count` readable runs
/// unless `run_count` is 0. `attachments` points to `attachment_count` readable attachments unless
/// `attachment_count` is 0. `formulas` is null or points to readable formulas whose `formulas`
/// points to `formula_count` readable values unless `formula_count` is 0, and whose `sized_font`
/// keeps the promises of `RmdSizedFontCallback` with its `context` until the call returns. It may
/// run on any thread that lays out and at the same time on several threads. `style` is null or
/// points to a readable style whose `tab_stops` points to `tab_stop_count` readable stops unless
/// `tab_stop_count` is 0, and whose `language` points to `language_len` readable bytes unless
/// `language_len` is 0. The text, the runs, the formulas, the attachments, the style, its tab stops
/// and its language stay unchanged until the call returns, also while the callbacks of a font
/// source, of the fallback provider or of the formulas run. `out_display_list` is null or points to
/// aligned storage for a pointer, which may be uninitialized and which nothing else reads or writes
/// until the call returns, the callbacks included.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_create(
    state: Option<&RmdFontState>,
    text: *const u8,
    len: usize,
    runs: *const RmdStyleRun,
    run_count: usize,
    formulas: Option<&RmdFormulas>,
    attachments: *const RmdAttachment,
    attachment_count: usize,
    style: Option<&RmdParagraphStyle>,
    out_display_list: Option<&mut MaybeUninit<*mut RmdDisplayList>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_display_list = clear(out_display_list, ptr::null_mut());
        let (Some(state), Some(style), Some(out_display_list)) = (state, style, out_display_list)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that `text` points to `len` readable bytes unless `len`
        // is 0, and `input` checks the null pointer.
        let text = unsafe { input(text, len) }.and_then(|text| std::str::from_utf8(text).ok());
        // SAFETY: The caller guarantees that `runs` points to `run_count` readable runs unless
        // `run_count` is 0, and `values` checks the null pointer.
        let runs = unsafe { values(runs, run_count) };
        // SAFETY: The caller guarantees that `attachments` points to `attachment_count` readable
        // attachments unless `attachment_count` is 0, and `values` checks the null pointer.
        let attachments = unsafe { values(attachments, attachment_count) };
        // SAFETY: The caller guarantees that the style's `tab_stops` points to `tab_stop_count`
        // readable stops unless `tab_stop_count` is 0.
        let tab_stops = unsafe { style.checked_tab_stops() };
        let style = tab_stops.as_ref().and_then(|tab_stops| {
            // SAFETY: The caller guarantees that the style's `language` points to `language_len`
            // readable bytes unless `language_len` is 0.
            unsafe { style.checked(tab_stops) }
        });
        let (Some(text), Some(runs), Some(attachments), Some(style)) =
            (text, runs, attachments, style)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let runs: Vec<StyleRun> = runs
            .iter()
            .map(|run| StyleRun {
                range: run.start..run.end,
                font: run.font,
                style: run.style,
            })
            .collect();
        let formulas = match formulas {
            Some(input) => {
                // SAFETY: The caller guarantees that `formulas` points to `formula_count`
                // readable values unless `formula_count` is 0, and `values` checks the null
                // pointer.
                let list = unsafe { values(input.formulas, input.formula_count) };
                let checked = list
                    .filter(|list| Formulas::lie_inside_runs(list, &runs))
                    .and_then(|list| Formulas::new(input, list, text));
                let Some(checked) = checked else {
                    return RMD_INVALID_ARGUMENT;
                };
                Some(checked)
            }
            None => None,
        };
        panic_if_selected(Function::DisplayListCreate);
        match state.lay_out(text, &runs, (formulas.as_ref(), attachments), &style) {
            Ok(display_list) => {
                *out_display_list = Box::into_raw(Box::new(display_list));
                RMD_OK
            }
            Err(status) => status,
        }
    })
}

/// Returns how many line groups a display list holds.
///
/// The call borrows `display_list` only while it runs. A panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `display_list` is null or a display list from the core that is not being freed. `out_count` is
/// null or points to aligned storage for a `size_t`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_line_group_count(
    display_list: Option<&RmdDisplayList>,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        let (Some(display_list), Some(out_count)) = (display_list, out_count) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::DisplayListLineGroupCount);
        *out_count = display_list.line_groups.len();
        RMD_OK
    })
}

/// Returns a pointer to the bytes of one line group of a display list and their count.
///
/// `index` counts the line groups from the top, from 0. An index that is not less than the count
/// that `rmd_display_list_line_group_count` gives returns `RMD_INVALID_ARGUMENT`. `*out_bytes`
/// points into the display list, which still owns the bytes, so the caller never frees that
/// pointer. The bytes stay valid and unchanged until the display list is freed, and they start on
/// a 4-byte boundary, as the format asks of a reader that binds its arrays in place. The call
/// borrows `display_list` only while it runs. A panic leaves both outputs empty.
///
/// # Safety
///
/// `display_list` is null or a display list from the core that is not being freed. `out_bytes` and
/// `out_len` are null or point to aligned storage for their types, which may be uninitialized. The
/// two outputs do not overlap, and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_line_group_bytes(
    display_list: Option<&RmdDisplayList>,
    index: usize,
    out_bytes: Option<&mut MaybeUninit<*const u8>>,
    out_len: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_bytes = clear(out_bytes, ptr::null());
        let out_len = clear(out_len, 0);
        let (Some(display_list), Some(out_bytes), Some(out_len)) =
            (display_list, out_bytes, out_len)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let Some(line_group) = display_list.line_groups.get(index) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::DisplayListLineGroupBytes);
        *out_bytes = line_group.words.as_ptr().cast();
        *out_len = line_group.len;
        RMD_OK
    })
}

/// Finds the text position whose caret lies nearest a point.
///
/// The point's height picks a line, the one whose band holds it, or the first or last line when the
/// point lies above or below them all. A line's band reaches from the top of its box to the top of
/// the next line, or to the bottom of its box for the last line. The caret on that line nearest the
/// point's x wins. When several lie as near, the smallest offset wins, and of one offset's two
/// positions the downstream one does. At the end of a line that wraps, the position is upstream,
/// because only that position puts its caret on the line. No position falls inside a formula, and a
/// point over a formula gives the nearer of the formula's outer edges that its line holds, or the
/// formula's start when the line holds neither. A display list without lines gives offset 0,
/// downstream.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `display_list` or `out_position` is null, and
/// when a coordinate of the point is not a number. It borrows `display_list` only while it runs.
/// A panic leaves `*out_position` at offset 0, downstream.
///
/// # Safety
///
/// `display_list` is null or a display list from the core that is not being freed. `out_position`
/// is null or points to aligned storage for a text position, which may be uninitialized and which
/// nothing else reads or writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_closest_position(
    display_list: Option<&RmdDisplayList>,
    point: RmdPoint,
    out_position: Option<&mut MaybeUninit<RmdTextPosition>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_position = clear(out_position, RmdTextPosition::default());
        let (Some(display_list), Some(out_position)) = (display_list, out_position) else {
            return RMD_INVALID_ARGUMENT;
        };
        if point.x.is_nan() || point.y.is_nan() {
            return RMD_INVALID_ARGUMENT;
        }
        panic_if_selected(Function::DisplayListClosestPosition);
        let point = Point {
            x: point.x,
            y: point.y,
        };
        if let Some(position) = CheckedLineGroups::new(display_list)
            .geometry()
            .closest_position(point)
        {
            *out_position = RmdTextPosition {
                offset: position.offset,
                affinity: match position.affinity {
                    Affinity::Downstream => RMD_AFFINITY_DOWNSTREAM,
                    Affinity::Upstream => RMD_AFFINITY_UPSTREAM,
                },
            };
        }
        RMD_OK
    })
}

/// Returns the caret of a text position, a rectangle 0 points wide that crosses its line's band
/// and ink.
///
/// An offset inside a formula means the start of the formula. An offset inside a grapheme cluster
/// means the start of the cluster, or the start of the line when a line starts inside the cluster
/// at or before the offset. An offset past the end of the text means its end. The offset after a
/// character that ends a line, such as a line feed, has its caret only at the start of the next
/// line, whatever its affinity. Whitespace that hangs at the end of a left-to-right line, and a tab
/// that ends the line's content and that no other content follows in visual order, have their
/// carets no further right than the end of the line's box, where the tail indent puts it, or than
/// the width when a head indent puts the box past it. That limit never moves a caret back past the
/// right edge of the line's content or of a formula on it. A display list without lines gives a
/// rectangle of zeros.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `display_list` or `out_rect` is null, and when
/// the position's affinity is not one of the `RMD_AFFINITY` values. It borrows `display_list`
/// only while it runs. A panic leaves `*out_rect` at zeros.
///
/// # Safety
///
/// `display_list` is null or a display list from the core that is not being freed. `out_rect` is
/// null or points to aligned storage for a rectangle, which may be uninitialized and which nothing
/// else reads or writes during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_caret_rect(
    display_list: Option<&RmdDisplayList>,
    position: RmdTextPosition,
    out_rect: Option<&mut MaybeUninit<RmdRect>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_rect = clear(out_rect, RmdRect::default());
        let (Some(display_list), Some(out_rect)) = (display_list, out_rect) else {
            return RMD_INVALID_ARGUMENT;
        };
        let affinity = match position.affinity {
            RMD_AFFINITY_DOWNSTREAM => Affinity::Downstream,
            RMD_AFFINITY_UPSTREAM => Affinity::Upstream,
            _ => return RMD_INVALID_ARGUMENT,
        };
        panic_if_selected(Function::DisplayListCaretRect);
        let position = Position {
            offset: position.offset,
            affinity,
        };
        if let Some(rect) = CheckedLineGroups::new(display_list)
            .geometry()
            .caret_rect(position)
        {
            *out_rect = RmdRect::from(rect);
        }
        RMD_OK
    })
}

/// Finds the rectangles that a selection of the text from `start` to `end` covers.
///
/// `start` and `end` are offsets in UTF-16 code units, and an offset past the end of the text means
/// its end. An end inside a grapheme cluster moves to the cluster's start, or to the line's start
/// when a line starts inside the cluster at or before the end, and a selection that holds part of a
/// formula holds all of it. Each rectangle covers the selected grapheme clusters of one line that
/// lie side by side, run in one direction and follow one another in the text, across the line's
/// band. A grapheme cluster that a negative advance puts inside the rectangle before it, or whose
/// end edge it puts before its start edge, takes a rectangle of its own. The rectangles come line
/// by line in the order of the text, and from left to right on each line. Only the lines whose
/// bands meet `visible` and the lines that hold the start and the end give rectangles, so a
/// selection of a long paragraph costs no more than the lines near `visible`. When the selection
/// goes on past the end of a line, or holds the character that ends it, such as a line feed, it
/// runs on to the width that the paragraph was laid out at, or to the left edge on a right-to-left
/// line, unless that width is infinite. It does so in the rectangle at the line's end, or in a
/// rectangle of its own when text that it leaves out or text in the other direction lies at the
/// line's end. On a left-to-right line, a selection that goes on past the line's end, or holds a
/// line feed, a carriage return or U+2029 there, runs on from the caret of the whitespace at the
/// line's end, also across that whitespace where it reaches past the line's box, but not across
/// other text that it leaves out. Unless that width is infinite, a selection that started on an
/// earlier line also covers the line's indent, from the line's start back to the left edge, or on
/// to that width on a right-to-left line. It does so in the rectangle at the line's start, or in a
/// rectangle of its own when text that it leaves out, text in the other direction or text that a
/// negative advance reverses lies at the line's start. An empty selection gives no rectangles.
///
/// The call writes up to `capacity` rectangles to `out_rects` and sets `*out_count` to the number
/// of rectangles that the selection has, which can exceed `capacity`. A caller whose array was
/// too small calls again with a larger one. `out_rects` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `display_list` or `out_count` is null, when
/// `out_rects` is null with a nonzero capacity, when `start` exceeds `end`, and when a value of
/// `visible` is not a number. It borrows `display_list` only while it runs. A panic leaves
/// `*out_count` at 0.
///
/// # Safety
///
/// `display_list` is null or a display list from the core that is not being freed. `out_rects`
/// points to `capacity` writable selection rectangles unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap, and nothing else reads or writes them during the
/// call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_selection_rects(
    display_list: Option<&RmdDisplayList>,
    start: u32,
    end: u32,
    visible: RmdRect,
    out_rects: *mut RmdSelectionRect,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_rects` points to `capacity` writable values
        // that nothing else uses during the call, unless `capacity` is 0, and `outputs` checks
        // the null pointer.
        let out_rects = unsafe { outputs(out_rects, capacity) };
        let (Some(display_list), Some(out_rects), Some(out_count)) =
            (display_list, out_rects, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let Some(visible) = visible_area(visible).filter(|_| start <= end) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::DisplayListSelectionRects);
        let mut rects = Vec::new();
        CheckedLineGroups::new(display_list)
            .geometry()
            .selection_rects(start..end, visible, &mut rects);
        let rects = rects.into_iter().map(|part| RmdSelectionRect {
            rect: RmdRect::from(part.rect),
            direction: writing_direction(part.direction),
            contains_start: part.contains_start,
            contains_end: part.contains_end,
        });
        *out_count = write(rects, out_rects);
        RMD_OK
    })
}

/// Finds one rectangle for each line that the text from `start` to `end` reaches.
///
/// `start` and `end` are offsets in UTF-16 code units, and an offset past the end of the text means
/// its end. An end inside a grapheme cluster moves to the cluster's start, or to the line's start
/// when a line starts inside the cluster at or before the end, and text that holds part of a
/// formula holds all of it. A rectangle spans the text's grapheme clusters on its line from the
/// leftmost to the rightmost and crosses the line's band and ink, so it can frame a link or an
/// accessibility element. Only the lines whose bands meet `visible` give rectangles, in the order
/// of the text. Empty text gives no rectangles.
///
/// The call writes up to `capacity` rectangles to `out_rects` and sets `*out_count` to the number
/// of rectangles that the text has, which can exceed `capacity`. A caller whose array was too
/// small calls again with a larger one. `out_rects` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `display_list` or `out_count` is null, when
/// `out_rects` is null with a nonzero capacity, when `start` exceeds `end`, and when a value of
/// `visible` is not a number. It borrows `display_list` only while it runs. A panic leaves
/// `*out_count` at 0.
///
/// # Safety
///
/// `display_list` is null or a display list from the core that is not being freed. `out_rects`
/// points to `capacity` writable rectangles unless `capacity` is 0, and they may be uninitialized.
/// `out_count` is null or points to aligned storage for a `size_t`, which may be uninitialized. The
/// outputs do not overlap, and nothing else reads or writes them during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_line_rects(
    display_list: Option<&RmdDisplayList>,
    start: u32,
    end: u32,
    visible: RmdRect,
    out_rects: *mut RmdRect,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_rects` points to `capacity` writable values
        // that nothing else uses during the call, unless `capacity` is 0, and `outputs` checks
        // the null pointer.
        let out_rects = unsafe { outputs(out_rects, capacity) };
        let (Some(display_list), Some(out_rects), Some(out_count)) =
            (display_list, out_rects, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let Some(visible) = visible_area(visible).filter(|_| start <= end) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::DisplayListLineRects);
        let mut rects = Vec::new();
        CheckedLineGroups::new(display_list)
            .geometry()
            .line_rects(start..end, visible, &mut rects);
        *out_count = write(rects.into_iter().map(RmdRect::from), out_rects);
        RMD_OK
    })
}

/// Finds where every grapheme cluster of a line starts and ends, in the order of the text.
///
/// `line` is the index of the line in the line group at the index `line_group`. A line that
/// continues across line groups gives the clusters of all its parts, whichever of them the indices
/// name. The rectangles that `rmd_display_list_selection_rects` gives for a range on the line lie
/// at these edges when the range leaves out the character that ends the line. So one call tells
/// what every link, background and strikethrough on the line covers, where a selection for each
/// would walk the line each time. A piece of a formula counts as one cluster, and so does the part
/// of a cluster after a line start inside it.
///
/// The call writes up to `capacity` clusters to `out_edges` and sets `*out_count` to the number of
/// clusters that the line has, which can exceed `capacity`. That number is at most the line's
/// length in UTF-16 code units. A caller whose array was too small calls again with a larger one.
/// `out_edges` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `display_list` or `out_count` is null, when
/// `out_edges` is null with a nonzero capacity, and when the display list has no such line. It
/// borrows `display_list` only while it runs. A panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `display_list` is null or a display list from the core that is not being freed. `out_edges`
/// points to `capacity` writable `RmdGraphemeEdges` values unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap, and nothing else reads or writes them during the
/// call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_grapheme_edges(
    display_list: Option<&RmdDisplayList>,
    line_group: usize,
    line: usize,
    out_edges: *mut RmdGraphemeEdges,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_edges` points to `capacity` writable values
        // that nothing else uses during the call, unless `capacity` is 0, and `outputs` checks
        // the null pointer.
        let out_edges = unsafe { outputs(out_edges, capacity) };
        let (Some(display_list), Some(out_edges), Some(out_count)) =
            (display_list, out_edges, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        let groups = CheckedLineGroups::new(display_list);
        if groups
            .group(line_group)
            .is_none_or(|group| line >= group.line_count())
        {
            return RMD_INVALID_ARGUMENT;
        }
        panic_if_selected(Function::DisplayListGraphemeEdges);
        let mut edges = Vec::new();
        groups
            .geometry()
            .grapheme_edges(line_group, line, &mut edges);
        let edges = edges.into_iter().map(|cluster| RmdGraphemeEdges {
            text_start: cluster.text.start,
            text_end: cluster.text.end,
            start_x: cluster.start,
            end_x: cluster.end,
            direction: writing_direction(cluster.direction),
        });
        *out_count = write(edges, out_edges);
        RMD_OK
    })
}

/// Returns the identities of the formulas that a display list lays out as their source, in the
/// order of the text.
///
/// A formula shows its source when the core cannot typeset it or its `shows_source` is set, as
/// `rmd_display_list_create` describes. A formula that has opened with no content yet typesets, so
/// it is never named for being empty. `docs/Math.md` asks that a formula past a limit while it
/// streams stay as its source for the rest of its parser's generation, so a host that finds an
/// open formula here sets `shows_source` on it in each later layout of that generation.
///
/// The call writes at most `capacity` identities to `out_identities` and sets `*out_count` to the
/// number of formulas that show their source, which can exceed `capacity`. A caller whose array
/// was too small calls again with a larger one. `out_identities` may be null when `capacity` is 0.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `display_list` or `out_count` is null, and when
/// `out_identities` is null with a nonzero capacity. It borrows `display_list` only while it runs.
/// A panic leaves `*out_count` at 0.
///
/// # Safety
///
/// `display_list` is null or a display list from the core that is not being freed. `out_identities`
/// points to `capacity` writable `uint32_t` values unless `capacity` is 0, and they may be
/// uninitialized. `out_count` is null or points to aligned storage for a `size_t`, which may be
/// uninitialized. The outputs do not overlap, and nothing else reads or writes them during the
/// call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_formulas_shown_as_source(
    display_list: Option<&RmdDisplayList>,
    out_identities: *mut u32,
    capacity: usize,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_count = clear(out_count, 0);
        // SAFETY: The caller guarantees that `out_identities` points to `capacity` writable values
        // that nothing else uses during the call, unless `capacity` is 0, and `outputs` checks
        // the null pointer.
        let out_identities = unsafe { outputs(out_identities, capacity) };
        let (Some(display_list), Some(out_identities), Some(out_count)) =
            (display_list, out_identities, out_count)
        else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::DisplayListFormulasShownAsSource);
        let identities = display_list.formulas_shown_as_source.iter().copied();
        *out_count = write(identities, out_identities);
        RMD_OK
    })
}

/// Frees a display list and sets the caller's pointer to null.
///
/// The call takes ownership of the display list that `*display_list` holds, and the pointer is
/// invalid once the call begins, whatever status it returns.
///
/// If `display_list` itself is null, the call returns `RMD_INVALID_ARGUMENT`. If it points to a
/// null pointer, the call does nothing and returns `RMD_OK`, so freeing again through the same
/// cleared pointer is safe. If freeing the display list panics, the call returns `RMD_PANIC` and
/// the rest of it leaks.
///
/// # Safety
///
/// `display_list` is null or points to a pointer that is null or holds a display list from
/// `rmd_display_list_create`. No other thread is using that display list, nothing else frees it,
/// and no pointer from `rmd_display_list_line_group_bytes` is read once the call begins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_display_list_free(
    display_list: Option<&mut *mut RmdDisplayList>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = display_list else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that `raw` came from `Box::into_raw` in this library,
            // that nothing else frees it and that nothing still reads its bytes. The caller's
            // pointer is already null.
            let display_list = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::DisplayListFree);
            drop(display_list);
        }
        RMD_OK
    })
}

impl From<Rect> for RmdRect {
    fn from(rect: Rect) -> Self {
        Self {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        }
    }
}

/// Returns the direction of text as the C ABI gives it.
const fn writing_direction(direction: WritingDirection) -> RmdWritingDirection {
    match direction {
        WritingDirection::LeftToRight => RMD_WRITING_DIRECTION_LEFT_TO_RIGHT,
        WritingDirection::RightToLeft => RMD_WRITING_DIRECTION_RIGHT_TO_LEFT,
    }
}

/// Returns the area that a rectangle query looks at, or `None` when a value is not a number.
fn visible_area(rect: RmdRect) -> Option<Rect> {
    let values = [rect.x, rect.y, rect.width, rect.height];
    if values.iter().any(|value| value.is_nan()) {
        return None;
    }
    Some(Rect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    })
}

/// Writes values into an export's output array until either runs out, and returns how many
/// values there were.
pub(crate) fn write<T>(
    values: impl ExactSizeIterator<Item = T>,
    out: &mut [MaybeUninit<T>],
) -> usize {
    let count = values.len();
    for (slot, value) in out.iter_mut().zip(values) {
        slot.write(value);
    }
    count
}

impl RmdFontState {
    /// Lays out a paragraph, typesetting its formulas first.
    fn lay_out(
        &self,
        text: &str,
        runs: &[StyleRun],
        (formulas, attachments): (Option<&Formulas<'_>>, &[RmdAttachment]),
        style: &ParagraphStyle,
    ) -> Result<RmdDisplayList, RmdStatus> {
        let provider = self.provider();
        let mut fonts = self.layout_fonts(provider.as_deref());
        let count = fonts.fonts().len();
        if formulas.is_some_and(|formulas| !formulas.names_fonts_among(count))
            || runs.iter().any(|run| usize::from(run.font) >= count)
        {
            return Err(RMD_INVALID_ARGUMENT);
        }
        let typeset = match formulas {
            Some(formulas) => self.typeset(text, formulas, &mut fonts, style.language)?,
            None => Vec::new(),
        };
        let shown_as_source = formulas.map_or(&[][..], |formulas| formulas.list).iter();
        let shown_as_source = shown_as_source
            .zip(&typeset)
            .filter(|(_, typeset)| typeset.is_none())
            .map(|(formula, _)| formula);
        let paragraph = ParagraphText {
            text,
            runs,
            formulas: formulas.map(|formulas| (formulas, typeset.as_slice())),
            attachments,
        };
        let line_groups = self.line_groups(&mut fonts, &paragraph, style)?;
        RmdDisplayList::new(
            &line_groups,
            text.encode_utf16().collect(),
            style,
            shown_as_source.map(|formula| formula.identity).collect(),
        )
    }

    /// Returns the provider that picks fonts for a layout, or `None` when it has nothing to give.
    fn provider(&self) -> Option<Arc<Provider>> {
        self.fallback_provider
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|provider| provider.fallback_font.is_some() || provider.cascade_font.is_some())
    }

    /// Returns the widths of markers that the fallback provider of the state gives.
    ///
    /// A new provider comes with a set of its own, which the state holds only after it holds the
    /// provider. A call that measures with the earlier one therefore never writes into the new set.
    fn marker_widths(&self) -> Arc<MarkerWidths> {
        let widths = self.marker_widths.lock();
        Arc::clone(&widths.unwrap_or_else(PoisonError::into_inner))
    }

    /// Returns the state's fonts for a layout that falls back through `provider`.
    fn layout_fonts<'a>(&'a self, provider: Option<&'a Provider>) -> LayoutFonts<'a> {
        let fonts = Arc::clone(&self.fonts.lock().unwrap_or_else(PoisonError::into_inner));
        match provider {
            Some(provider) => LayoutFonts::Provider(ProviderFonts {
                state: self,
                provider,
                fonts,
            }),
            None => LayoutFonts::Fixed { state: self, fonts },
        }
    }

    /// Lays out the lines of a paragraph with a typesetter from the pool, which goes back to the
    /// pool when the layout ends without a panic and [`Self::give_back`] keeps it.
    fn line_groups(
        &self,
        fonts: &mut LayoutFonts<'_>,
        paragraph: &ParagraphText<'_>,
        style: &ParagraphStyle,
    ) -> Result<Vec<LineGroupContents>, RmdStatus> {
        let (line_groups, ()) = self.line_groups_reading(fonts, paragraph, style, |_| ())?;
        Ok(line_groups)
    }

    /// Lays out a paragraph as [`Self::line_groups`] does, and also returns what `read` finds in
    /// the analysis of its text.
    fn line_groups_reading<T>(
        &self,
        fonts: &mut LayoutFonts<'_>,
        paragraph: &ParagraphText<'_>,
        style: &ParagraphStyle,
        read: impl FnOnce(&Analysis) -> T,
    ) -> Result<(Vec<LineGroupContents>, T), RmdStatus> {
        let mut typesetter = self.typesetter();
        let mut contents = Vec::new();
        let laid_out = fonts
            .lay_out(&mut typesetter, paragraph, style, &mut contents)
            .map(|()| read(typesetter.analysis()));
        let math_items: usize = paragraph
            .formulas
            .map_or(&[][..], |(_, typeset)| typeset)
            .iter()
            .flatten()
            .map(|typeset| typeset.layout.glyphs.len() + typeset.layout.rules.len())
            .sum();
        self.give_back(typesetter, paragraph.text.len() + math_items);
        match laid_out {
            Ok(found) => Ok((contents, found)),
            Err(
                typesetter::Error::TextTooLong
                | typesetter::Error::InvalidRuns
                | typesetter::Error::InvalidStyle
                | typesetter::Error::InvalidFormulas
                | typesetter::Error::InvalidAttachments,
            ) => Err(RMD_INVALID_ARGUMENT),
            Err(_) => Err(RMD_LAYOUT_FAILED),
        }
    }

    /// Typesets each of `formulas` in `text`, or takes its box from the cache once it has closed,
    /// and returns its box with the fonts of its glyphs, or `None` for a formula that shows as its
    /// source.
    ///
    /// A display formula after other text shows as its source when it has a tag, because amsmath
    /// places a tag at the edge of a line that the formula has to itself.
    fn typeset(
        &self,
        text: &str,
        formulas: &Formulas<'_>,
        fonts: &mut LayoutFonts<'_>,
        language: Option<&str>,
    ) -> Result<Vec<Option<Arc<Typeset>>>, RmdStatus> {
        let instance = &fonts.fonts()[usize::from(formulas.math_font)];
        let point_size = instance.point_size;
        let math_font = self
            .math
            .math_font(formulas.math_font, instance)
            .ok_or(RMD_INVALID_ARGUMENT)?;
        let provider = fonts.provider();
        let mut typeset = Vec::with_capacity(formulas.list.len());
        for formula in formulas.list {
            if formula.shows_source {
                typeset.push(None);
                continue;
            }
            let content = Formulas::content(formula, text);
            let key = formula.closed.then(|| BoxKey {
                content: content.to_owned(),
                display: formula.display,
                math_font: formulas.math_font,
                text_fonts: formulas.text_fonts,
                provider,
                language: language.filter(|_| provider != 0).map(str::to_owned),
            });
            let cached = key.as_ref().and_then(|key| {
                self.math
                    .boxes
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(key)
            });
            if let Some(cached) = cached {
                typeset.push(match cached {
                    Shown::Typeset(typeset) => Some(typeset),
                    Shown::Source => None,
                });
                continue;
            }
            let mode = Formulas::mode(formula);
            let parsed = if formula.closed {
                Formula::parse(content, mode)
            } else {
                Formula::parse_open(content, mode)
            };
            let laid_out = match parsed.map(|parsed| {
                fonts.typeset(
                    &math_font,
                    &parsed,
                    point_size,
                    formulas.text_fonts,
                    language,
                )
            }) {
                Ok(Ok(layout)) => Some(layout),
                Ok(Err(
                    math::Error::InvalidPointSize
                    | math::Error::Text(typesetter::Error::InvalidPointSize),
                )) => return Err(RMD_LAYOUT_FAILED),
                Ok(Err(_)) | Err(_) => None,
            };
            let boxed = match laid_out {
                Some(mut layout) => {
                    if key.is_some() {
                        layout.glyphs.shrink_to_fit();
                        layout.rules.shrink_to_fit();
                        layout.pieces.shrink_to_fit();
                        layout.rows.shrink_to_fit();
                    }
                    let mut refreshed = || fonts.refreshed();
                    let Some(glyph_fonts) =
                        self.math.glyph_fonts(&layout, formulas, &mut refreshed)
                    else {
                        typeset.push(None);
                        continue;
                    };
                    Some(Arc::new(Typeset {
                        layout,
                        glyph_fonts,
                    }))
                }
                None => None,
            };
            if let Some(key) = key {
                let shown = boxed.clone().map_or(Shown::Source, Shown::Typeset);
                self.math
                    .boxes
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(key, shown);
            }
            typeset.push(boxed);
        }
        for (formula, boxed) in formulas.list.iter().zip(&mut typeset) {
            if !Formulas::fills_paragraph(formula) {
                boxed.take_if(|boxed| !boxed.layout.rows.is_empty());
            }
        }
        Ok(typeset)
    }

    /// Returns a typesetter of the pool, or a new one when the pool is empty, with the state's
    /// break iterator, or without one when the iterator has no callback.
    fn typesetter(&self) -> Typesetter {
        let mut typesetter = self
            .typesetters
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop()
            .unwrap_or_default();
        let break_iterator = self
            .break_iterator
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .filter(|iterator| iterator.line_breaks.is_some());
        typesetter.set_break_iterator(break_iterator.map(|iterator| iterator as _));
        typesetter
    }

    /// Puts a typesetter that laid out `len` bytes back in the pool, or drops it, outside the
    /// lock, when the paragraph was longer than [`POOLED_TEXT_LIMIT`] or the pool is full. Each
    /// glyph and rule of a formula counts as a byte, since the typesetter stages each as it
    /// stages the glyphs of text. A typesetter in the pool holds no break iterator, so that the
    /// state alone decides when the iterator's context is released.
    pub(crate) fn give_back(&self, mut typesetter: Typesetter, len: usize) {
        if len > POOLED_TEXT_LIMIT {
            return;
        }
        typesetter.set_break_iterator(None);
        let mut pool = self
            .typesetters
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if pool.len() < POOL_LIMIT {
            pool.push(typesetter);
            return;
        }
        drop(pool);
    }

    /// Returns how many typesetters the pool holds.
    #[cfg(test)]
    pub(crate) fn pooled(&self) -> usize {
        self.typesetters
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

/// A host's font source, which owns its context.
struct Source {
    context: *mut c_void,
    copy_table: unsafe extern "C" fn(context: *mut c_void, tag: u32, out_table: *mut RmdFontTable),
    copy_outline: RmdCopyOutlineCallback,
    release_owner: RmdReleaseCallback,
    release_context: RmdReleaseCallback,
}

// SAFETY: `rmd_font_state_add_font` requires a source's callbacks to work from any thread and at
// the same time on several threads, and its context to stay valid until `release_context`.
unsafe impl Send for Source {}

// SAFETY: As above. The core never writes through the context, it only passes it to the callbacks.
unsafe impl Sync for Source {}

impl Source {
    /// Takes ownership of a source's context, and returns `None`, having released the context,
    /// when the source has no `copy_table`.
    ///
    /// # Safety
    ///
    /// The source's callbacks keep the promises that `RmdFontSource` describes, and nothing else
    /// releases its context.
    unsafe fn adopt(source: &RmdFontSource) -> Option<Self> {
        let Some(copy_table) = source.copy_table else {
            // SAFETY: The caller hands the context over, and nothing else releases it.
            unsafe { Self::release(source.release_context, source.context) };
            return None;
        };
        Some(Self {
            context: source.context,
            copy_table,
            copy_outline: source.copy_outline,
            release_owner: source.release_owner,
            release_context: source.release_context,
        })
    }

    /// Returns the table that `tag` names, or `None` when the font has none.
    fn copy(self: &Arc<Self>, tag: [u8; 4]) -> Option<TableData> {
        let mut table = RmdFontTable {
            bytes: ptr::null(),
            len: 0,
            owner: ptr::null_mut(),
        };
        // SAFETY: The context is valid until `release_context`, which runs only once the source is
        // dropped, and `table` is valid storage for the call.
        unsafe { (self.copy_table)(self.context, u32::from_be_bytes(tag), &raw mut table) };
        let table = Table {
            bytes: table.bytes,
            len: table.len,
            owner: table.owner,
            source: Arc::clone(self),
        };
        (!table.bytes.is_null()).then(|| TableData::from_owner(table))
    }

    /// Returns the outline of a glyph, or `None` when the source gives none, or one with a kind of
    /// step that this core does not know or a position that is not finite.
    fn outline(&self, glyph: u16) -> Option<Vec<PathElement>> {
        let mut outline = RmdOutline {
            elements: ptr::null(),
            count: 0,
            owner: ptr::null_mut(),
        };
        // SAFETY: The context is valid until `release_context`, which runs only once the source is
        // dropped, and `outline` is valid storage for the call.
        unsafe { (self.copy_outline?)(self.context, glyph, &raw mut outline) };
        // SAFETY: The callback gives `count` readable elements that stay valid until the release
        // below, unless `count` is 0, and `values` checks the null pointer.
        let elements = unsafe { values(outline.elements, outline.count) };
        let elements = elements
            .filter(|elements| !elements.is_empty())
            .and_then(|elements| elements.iter().map(RmdPathElement::checked).collect());
        // SAFETY: The callback hands over the owner, whose elements nothing reads any more.
        unsafe { Self::release(self.release_owner, outline.owner) };
        elements
    }

    /// Releases `pointer` through `release` unless either is null.
    ///
    /// # Safety
    ///
    /// `pointer` is null or something that `release` releases, which nothing else releases.
    unsafe fn release(release: RmdReleaseCallback, pointer: *mut c_void) {
        if let Some(release) = release.filter(|_| !pointer.is_null()) {
            // SAFETY: The caller hands `pointer` over, and nothing else releases it.
            unsafe { release(pointer) };
        }
    }
}

impl RmdPathElement {
    fn checked(&self) -> Option<PathElement> {
        let [x0, y0, x1, y1, x2, y2] = self.points;
        let (element, used) = match self.kind {
            RMD_PATH_ELEMENT_MOVE_TO_POINT => (PathElement::MoveTo(x0, y0), 2),
            RMD_PATH_ELEMENT_ADD_LINE_TO_POINT => (PathElement::LineTo(x0, y0), 2),
            RMD_PATH_ELEMENT_ADD_QUAD_CURVE_TO_POINT => {
                (PathElement::QuadTo((x0, y0), (x1, y1)), 4)
            }
            RMD_PATH_ELEMENT_ADD_CURVE_TO_POINT => {
                (PathElement::CurveTo((x0, y0), (x1, y1), (x2, y2)), 6)
            }
            RMD_PATH_ELEMENT_CLOSE_SUBPATH => (PathElement::Close, 0),
            _ => return None,
        };
        self.points[..used]
            .iter()
            .all(|value| value.is_finite())
            .then_some(element)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: The source owns its context, and this is the only place that releases it.
        unsafe { Self::release(self.release_context, self.context) };
    }
}

/// A host's fallback provider, which owns its context and releases it when it is dropped, with
/// the fonts that layouts settled on from its answers.
///
/// The state holds it in an [`Arc`], so a layout that clones the `Arc` keeps the context alive
/// after the state replaces the provider, and the context is released after the last clone goes.
#[derive(Debug)]
struct Provider {
    context: *mut c_void,
    fallback_font: RmdFallbackFontCallback,
    cascade_font: RmdCascadeFontCallback,
    release_context: RmdReleaseCallback,
    answers: FallbackCache,
    /// The number that tells this provider apart from every other of the process, which the
    /// boxes of the formulas that layouts with it typeset are kept under.
    id: u64,
}

/// The number of the next provider that a font state adopts, from 1, since 0 stands for no
/// provider.
static NEXT_PROVIDER: AtomicU64 = AtomicU64::new(1);

// SAFETY: `rmd_font_state_set_fallback_provider` requires the provider's callbacks to work from
// any thread and at the same time on several threads, and its context to stay valid until
// `release_context`.
unsafe impl Send for Provider {}

// SAFETY: As above. The core never writes through the context, it only passes it to the callbacks.
unsafe impl Sync for Provider {}

impl Provider {
    /// Takes ownership of a provider's context.
    ///
    /// # Safety
    ///
    /// The provider's callbacks keep the promises that `RmdFallbackProvider` describes, and
    /// nothing else releases its context.
    unsafe fn adopt(provider: &RmdFallbackProvider) -> Self {
        Self {
            context: provider.context,
            fallback_font: provider.fallback_font,
            cascade_font: provider.cascade_font,
            release_context: provider.release_context,
            answers: FallbackCache::new(),
            id: NEXT_PROVIDER.fetch_add(1, Ordering::Relaxed),
        }
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        // SAFETY: The provider owns its context, and this is the only place that releases it.
        unsafe { Source::release(self.release_context, self.context) };
    }
}

/// A host's break iterator, which owns its context and releases it when it is dropped.
///
/// The state holds it in an [`Arc`], and a layout clones the `Arc` for as long as it runs, so the
/// context is released once the state has replaced the iterator and no layout uses it.
#[derive(Debug)]
struct HostBreakIterator {
    context: *mut c_void,
    line_breaks: RmdLineBreaksCallback,
    release_context: RmdReleaseCallback,
}

// SAFETY: `rmd_font_state_set_break_iterator` requires the iterator's callback to work from any
// thread and at the same time on several threads, and its context to stay valid until
// `release_context`.
unsafe impl Send for HostBreakIterator {}

// SAFETY: As above. The core never writes through the context, it only passes it to the callback.
unsafe impl Sync for HostBreakIterator {}

impl HostBreakIterator {
    /// Takes ownership of a break iterator's context.
    ///
    /// # Safety
    ///
    /// The iterator's callback keeps the promises that `RmdBreakIterator` describes, and nothing
    /// else releases its context.
    unsafe fn adopt(iterator: &RmdBreakIterator) -> Self {
        Self {
            context: iterator.context,
            line_breaks: iterator.line_breaks,
            release_context: iterator.release_context,
        }
    }
}

impl BreakIterator for HostBreakIterator {
    fn line_breaks(&self, text: &str, breaks: &mut Vec<usize>) {
        let Some(callback) = self.line_breaks else {
            return;
        };
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut starts = vec![0_u8; units.len()];
        // SAFETY: `rmd_font_state_set_break_iterator` requires the callback to keep the promises
        // of `RmdLineBreaksCallback`, and the context stays valid while the iterator lives. The
        // text is readable and `starts` writable for the length given until the call returns.
        unsafe {
            callback(
                self.context,
                units.as_ptr(),
                units.len(),
                starts.as_mut_ptr(),
            );
        }
        let mut unit = 0;
        for (offset, character) in text.char_indices() {
            if starts.get(unit).is_some_and(|&starts| starts != 0) {
                breaks.push(offset);
            }
            unit += character.len_utf16();
        }
    }
}

impl Drop for HostBreakIterator {
    fn drop(&mut self) {
        // SAFETY: The iterator owns its context, and this is the only place that releases it.
        unsafe { Source::release(self.release_context, self.context) };
    }
}

/// The fonts of one layout with a host's fallback provider.
///
/// The provider's callbacks can add fonts to the state, so the layout takes the state's fonts
/// again after each call, and it holds no lock and no reference into the state while one runs.
struct ProviderFonts<'a> {
    state: &'a RmdFontState,
    provider: &'a Provider,
    fonts: Arc<Vec<FontInstance>>,
}

impl ProviderFonts<'_> {
    /// Returns the font that a callback wrote to `font` when it returned true, after taking the
    /// state's fonts again.
    fn answer(&mut self, found: bool, font: u16) -> Option<u16> {
        self.refresh_fonts();
        found.then_some(font)
    }
}

impl FallbackProvider for ProviderFonts<'_> {
    fn fonts(&self) -> &[FontInstance] {
        &self.fonts
    }

    fn refresh_fonts(&mut self) {
        self.fonts = Arc::clone(
            &self
                .state
                .fonts
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    fn fallback_font(&mut self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16> {
        let callback = self.provider.fallback_font?;
        let (language, language_len) = language.map_or((ptr::null(), 0), |language| {
            (language.as_ptr(), language.len())
        });
        let mut font = 0;
        // SAFETY: `rmd_font_state_set_fallback_provider` requires the callback to keep the
        // promises of `RmdFallbackFontCallback`, and the context stays valid while the provider
        // lives. The language and the cluster are readable UTF-8 of the lengths given, and `font`
        // is a `u16` set to 0, all valid until the call returns. No lock of the state is held.
        let found = unsafe {
            callback(
                self.provider.context,
                base,
                language,
                language_len,
                cluster.as_ptr(),
                cluster.len(),
                &raw mut font,
            )
        };
        self.answer(found, font)
    }

    fn cascade_font(&mut self, base: u16, language: Option<&str>, position: usize) -> Option<u16> {
        let callback = self.provider.cascade_font?;
        let (language, language_len) = language.map_or((ptr::null(), 0), |language| {
            (language.as_ptr(), language.len())
        });
        let mut font = 0;
        // SAFETY: As in `fallback_font`, for the promises of `RmdCascadeFontCallback`.
        let found = unsafe {
            callback(
                self.provider.context,
                base,
                language,
                language_len,
                position,
                &raw mut font,
            )
        };
        self.answer(found, font)
    }
}

/// The fonts of one layout, with or without a host's fallback provider.
enum LayoutFonts<'a> {
    /// The state's fonts, which only the `sized_font` of the formulas can add to.
    Fixed {
        state: &'a RmdFontState,
        fonts: Arc<Vec<FontInstance>>,
    },
    /// The state's fonts and the provider that picks fonts for text they cannot show.
    Provider(ProviderFonts<'a>),
}

impl LayoutFonts<'_> {
    /// Returns the state's fonts as the layout last took them.
    fn fonts(&self) -> &Arc<Vec<FontInstance>> {
        match self {
            Self::Fixed { fonts, .. } => fonts,
            Self::Provider(provider) => &provider.fonts,
        }
    }

    /// Takes the state's fonts again, after a callback that may have added some, and returns
    /// them.
    fn refreshed(&mut self) -> Arc<Vec<FontInstance>> {
        match self {
            Self::Fixed { state, fonts } => {
                *fonts = Arc::clone(&state.fonts.lock().unwrap_or_else(PoisonError::into_inner));
            }
            Self::Provider(provider) => provider.refresh_fonts(),
        }
        Arc::clone(self.fonts())
    }

    /// Returns the number of the layout's provider, or 0 without one.
    fn provider(&self) -> u64 {
        match self {
            Self::Fixed { .. } => 0,
            Self::Provider(provider) => provider.provider.id,
        }
    }

    /// Typesets `formula` in `math_font` at `point_size`, with its text in the fonts that `text`
    /// names and, with a provider, in the fonts that the provider picks by `language`.
    fn typeset(
        &mut self,
        math_font: &MathFont,
        formula: &Formula,
        point_size: f32,
        text: TextFonts,
        language: Option<&str>,
    ) -> Result<FormulaLayout, math::Error> {
        match self {
            Self::Fixed { fonts, .. } => math_font.lay_out(formula, point_size, fonts, text),
            Self::Provider(provider) => {
                let answers = &provider.provider.answers;
                math_font
                    .lay_out_with_fallback(formula, point_size, provider, answers, text, language)
            }
        }
    }

    /// Lays out a paragraph into `contents`.
    fn lay_out(
        &mut self,
        typesetter: &mut Typesetter,
        paragraph: &ParagraphText<'_>,
        style: &ParagraphStyle,
        contents: &mut Vec<LineGroupContents>,
    ) -> Result<(), typesetter::Error> {
        let ParagraphText {
            text,
            runs,
            formulas,
            attachments,
        } = *paragraph;
        let fonts = self.refreshed();
        let mut objects = Vec::with_capacity(attachments.len());
        let mut attachments = attachments.iter().peekable();
        if let Some((formulas, typeset)) = formulas {
            for (formula, typeset) in formulas.list.iter().zip(typeset) {
                while let Some(attachment) =
                    attachments.next_if(|attachment| attachment.start < formula.start)
                {
                    objects.push(InlineObject::Attachment(attachment.into()));
                }
                let fills_paragraph = Formulas::fills_paragraph(formula);
                if attachments
                    .peek()
                    .is_some_and(|attachment| fills_paragraph || attachment.start < formula.end)
                {
                    return Err(typesetter::Error::InvalidAttachments);
                }
                let Some(typeset) = typeset else {
                    continue;
                };
                if fills_paragraph {
                    let display = DisplayFormula {
                        range: formula.start..formula.end,
                        closed: formula.closed,
                        identity: formula.identity,
                        layout: &typeset.layout,
                        glyph_fonts: &typeset.glyph_fonts,
                        style: formulas.style,
                        error_style: formulas.error_style,
                        rule_color: formulas.rule_color,
                    };
                    return typesetter
                        .lay_out_display(text, runs, &display, &fonts, style, contents);
                }
                objects.push(InlineObject::Formula(InlineFormula {
                    range: formula.start..formula.end,
                    closed: formula.closed,
                    identity: formula.identity,
                    layout: &typeset.layout,
                    glyph_fonts: &typeset.glyph_fonts,
                    style: formulas.style,
                    error_style: formulas.error_style,
                    rule_color: formulas.rule_color,
                }));
            }
        }
        objects.extend(attachments.map(|attachment| InlineObject::Attachment(attachment.into())));
        match self {
            Self::Fixed { .. } => typesetter.lay_out(text, runs, &objects, &fonts, style, contents),
            Self::Provider(provider) => {
                let answers = &provider.provider.answers;
                typesetter
                    .lay_out_with_fallback(text, runs, &objects, provider, answers, style, contents)
            }
        }
    }
}

/// The text of a paragraph with what the typesetter places in it.
struct ParagraphText<'a> {
    text: &'a str,
    runs: &'a [StyleRun],
    /// The formulas with their boxes. A formula without a box lays out as its text.
    formulas: Option<(&'a Formulas<'a>, &'a [Option<Arc<Typeset>>])>,
    attachments: &'a [RmdAttachment],
}

/// A table that a host's source gave, which holds its source so that the context outlives it.
struct Table {
    bytes: *const u8,
    len: usize,
    owner: *mut c_void,
    source: Arc<Source>,
}

// SAFETY: The source's callbacks work from any thread, and the bytes stay valid and unchanged
// until the owner is released, which only `drop` does.
unsafe impl Send for Table {}

// SAFETY: As above. The core only reads the bytes.
unsafe impl Sync for Table {}

impl AsRef<[u8]> for Table {
    fn as_ref(&self) -> &[u8] {
        if self.bytes.is_null() || self.len == 0 {
            return &[];
        }
        // SAFETY: The source promised `len` readable bytes that stay unchanged until the owner is
        // released in `drop`.
        unsafe { std::slice::from_raw_parts(self.bytes, self.len) }
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        // SAFETY: The table owns `owner`, even when the source gave no bytes, and this is the
        // only place that releases it. The source, and with it the context, lives until after
        // this call.
        unsafe { Source::release(self.source.release_owner, self.owner) };
    }
}

/// Returns the values an export got, or `None` for a null pointer with a nonzero count.
///
/// # Safety
///
/// `values` points to `count` readable values that stay unchanged during the call, unless `count`
/// is 0.
pub(crate) unsafe fn values<'a, T>(values: *const T, count: usize) -> Option<&'a [T]> {
    if count == 0 {
        return Some(&[]);
    }
    if values.is_null() {
        return None;
    }
    // SAFETY: The caller guarantees that `values` points to `count` readable values, and it is
    // not null.
    Some(unsafe { std::slice::from_raw_parts(values, count) })
}

/// Returns the array that an export writes up to `capacity` values to, or `None` for a null
/// pointer with a nonzero capacity.
///
/// # Safety
///
/// `values` points to `capacity` writable values, which may be uninitialized and which nothing
/// else reads or writes during the call, unless `capacity` is 0.
pub(crate) unsafe fn outputs<'a, T>(
    values: *mut T,
    capacity: usize,
) -> Option<&'a mut [MaybeUninit<T>]> {
    if capacity == 0 {
        return Some(&mut []);
    }
    if values.is_null() {
        return None;
    }
    // SAFETY: The caller guarantees that `values` points to `capacity` writable values that
    // nothing else uses during the call, and it is not null. `MaybeUninit<T>` has the layout of
    // `T`.
    Some(unsafe { std::slice::from_raw_parts_mut(values.cast(), capacity) })
}
