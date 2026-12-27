//! The formulas that the core typesets in a paragraph, and the boxes of closed formulas that a font
//! state keeps for later layouts.

use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;
use std::fmt;
use std::mem;
use std::sync::{Arc, Mutex, PoisonError};

use rork_markdown_layout::math::{
    FormulaLayout, FormulaPiece, FormulaRow, MathFont, MathGlyph, MathRule,
};
use rork_markdown_layout::math::{GlyphFont, TextFonts};
use rork_markdown_layout::shape::FontInstance;
use rork_markdown_layout::typesetter::StyleRun;
use rork_markdown_math::Mode;

/// The most bytes that the boxes a font state keeps take, which hold about 300 formulas.
///
/// A streamed document lays out its last paragraph again with each update, so the cache has to hold
/// the formulas of the documents in progress. Those of the benchmark document with 150 formulas
/// take 92 KB. A cache of 1 MB made no layout at a new width faster.
const BOX_CACHE_LIMIT: usize = 1 << 18;

/// The bytes of UTF-8 of U+2066 and of U+2069, which open and close the isolate of a formula.
const ISOLATE_LENGTH: usize = 3;

/// One formula of a paragraph, which the core reads from the paragraph's text and typesets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdFormula {
    /// The byte offset in the paragraph's UTF-8 text where the formula starts. That is the offset
    /// of its U+2066, or 0 for a display formula that is the whole paragraph.
    pub start: u32,
    /// The byte offset where the formula ends. That is the end of its U+2069 once it has closed. An
    /// open formula and a display formula that is the whole paragraph end at the end of the text or
    /// before the separator that ends the paragraph there.
    pub end: u32,
    /// The formula's identity, which is the offset of its opening delimiter in the source text, in
    /// UTF-16 code units, and which its inline boxes in the display list keep.
    pub identity: u32,
    /// Whether the formula's closing delimiter has arrived.
    pub closed: bool,
    /// Whether the formula is a display formula rather than an inline one.
    ///
    /// A display formula that starts the text is the whole paragraph, without U+2066 and U+2069.
    /// One after other text, such as the marker of a list item, lies between them as an inline
    /// formula does.
    pub display: bool,
    /// Whether the formula lays out as its source without the core reading it, which a host asks
    /// for an open formula that `rmd_display_list_formulas_shown_as_source` named earlier in its
    /// parser's generation, so that the formula never turns from its source into its box.
    pub shows_source: bool,
}

/// The fonts that set the text of a paragraph's formulas, such as that of `\text`, by the indices
/// that `rmd_font_state_add_font` gave them.
///
/// Each one is an instance at the paragraph's point size with the paragraph's features. A
/// character that the math font lacks sets in `regular`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct RmdTextFonts {
    /// The font of upright text, which `\text`, `\textrm` and `\mbox` take.
    pub regular: u16,
    /// The font of `\textbf`.
    pub bold: u16,
    /// The font of `\textit` and `\emph`.
    pub italic: u16,
    /// The font of `\textbf` inside `\textit`, and of `\textit` inside `\textbf`.
    pub bold_italic: u16,
    /// The font of `\textsf`.
    pub sans_serif: u16,
    /// The font of `\texttt`.
    pub monospace: u16,
}

/// Gives the index of a font of the same state at another point size, as
/// `CTFontCreateCopyWithAttributes` makes one.
///
/// `font` is the index of a font that a formula's glyphs take, which is the math font, a text
/// font or a font that fallback picked, and `point_size` is the size that the glyphs need, such
/// as that of a script. `out_font` points to a `uint16_t` of the core that it has set to 0. The
/// callback writes there the index of an instance of the same font at `point_size`, with the
/// same variations, features and matrix, and returns true, or returns false when it has none. It
/// may call `rmd_font_state_add_font` on the same state to add that instance, and the core holds
/// no lock of the state while it runs. `out_font` is valid only during the call.
pub type RmdSizedFontCallback = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        font: u16,
        point_size: f32,
        out_font: *mut u16,
    ) -> bool,
>;

/// The formulas of a paragraph and what they typeset with.
#[derive(Debug)]
#[repr(C)]
pub struct RmdFormulas {
    /// The formulas, in the order of the text.
    pub formulas: *const RmdFormula,
    /// The number of `formulas`.
    pub formula_count: usize,
    /// The index of the math font, a font with a `MATH` table, at the point size of display and
    /// text style.
    pub math_font: u16,
    /// The fonts that set the text of the formulas.
    pub text_fonts: RmdTextFonts,
    /// The index of the `math` text style in the host's theme, which the formulas' glyphs take.
    pub style: u16,
    /// The index of the `mathError` text style, which the glyphs that show source which could not
    /// be typeset take.
    pub error_style: u16,
    /// The index of the color role of the formulas' rules in the host's theme.
    pub rule_color: u16,
    /// What `sized_font` gives fonts with, such as an object of the host. The caller keeps it
    /// valid until `rmd_display_list_create` returns, and the core never retains or releases it.
    pub context: *mut c_void,
    /// Gives a font at another point size, or is null when the host has none to give.
    pub sized_font: RmdSizedFontCallback,
}

/// The formulas of one layout, checked against the paragraph's text and runs.
pub(super) struct Formulas<'a> {
    pub(super) list: &'a [RmdFormula],
    pub(super) math_font: u16,
    pub(super) text_fonts: TextFonts,
    pub(super) style: u16,
    pub(super) error_style: u16,
    pub(super) rule_color: u16,
    context: *mut c_void,
    sized_font: RmdSizedFontCallback,
}

impl<'a> Formulas<'a> {
    /// Returns the formulas of `input` when each lies inside `text` as its kind asks, they come
    /// in order without overlapping, and a display formula that starts the text is the paragraph's
    /// only formula and spans all of its text but the separator that ends it.
    pub(super) fn new(input: &RmdFormulas, list: &'a [RmdFormula], text: &str) -> Option<Self> {
        let mut end = 0;
        for formula in list {
            let range = usize::try_from(formula.start).ok()?..usize::try_from(formula.end).ok()?;
            let source = text.get(range.clone())?;
            let ends_text = matches!(&text[range.end..], "" | "\n" | "\r" | "\r\n" | "\u{2029}");
            let valid = range.start >= end
                && if Self::fills_paragraph(formula) {
                    list.len() == 1 && ends_text
                } else {
                    source.starts_with('\u{2066}')
                        && if formula.closed {
                            source.len() >= 2 * ISOLATE_LENGTH && source.ends_with('\u{2069}')
                        } else {
                            ends_text
                        }
                };
            if !valid {
                return None;
            }
            end = range.end;
        }
        let fonts = input.text_fonts;
        Some(Self {
            list,
            math_font: input.math_font,
            text_fonts: TextFonts {
                regular: fonts.regular,
                bold: fonts.bold,
                italic: fonts.italic,
                bold_italic: fonts.bold_italic,
                sans_serif: fonts.sans_serif,
                monospace: fonts.monospace,
            },
            style: input.style,
            error_style: input.error_style,
            rule_color: input.rule_color,
            context: input.context,
            sized_font: input.sized_font,
        })
    }

    /// Returns whether each of `formulas` lies inside one of `runs` unless it is empty.
    ///
    /// Both come in order, and the layout checks the runs.
    pub(super) fn lie_inside_runs(formulas: &[RmdFormula], runs: &[StyleRun]) -> bool {
        let mut runs = runs.iter().peekable();
        formulas.iter().all(|formula| {
            while runs.next_if(|run| run.range.end < formula.end).is_some() {}
            formula.start == formula.end
                || runs
                    .peek()
                    .is_some_and(|run| run.range.start <= formula.start)
        })
    }

    /// Returns whether each font that the formulas name is one of `count` fonts.
    pub(super) fn names_fonts_among(&self, count: usize) -> bool {
        let fonts = self.text_fonts;
        [
            self.math_font,
            fonts.regular,
            fonts.bold,
            fonts.italic,
            fonts.bold_italic,
            fonts.sans_serif,
            fonts.monospace,
        ]
        .into_iter()
        .all(|font| usize::from(font) < count)
    }

    /// Returns whether `formula` is a display formula that is the whole paragraph rather than one
    /// between U+2066 and U+2069.
    pub(super) fn fills_paragraph(formula: &RmdFormula) -> bool {
        formula.display && formula.start == 0
    }

    /// Returns the content of `formula` in `text`, without its U+2066 and U+2069.
    pub(super) fn content<'t>(formula: &RmdFormula, text: &'t str) -> &'t str {
        let (start, end) = (formula.start as usize, formula.end as usize);
        if Self::fills_paragraph(formula) {
            return &text[start..end];
        }
        let closing = if formula.closed { ISOLATE_LENGTH } else { 0 };
        &text[start + ISOLATE_LENGTH..end - closing]
    }

    /// Returns the mode that `formula` typesets in.
    pub(super) fn mode(formula: &RmdFormula) -> Mode {
        if formula.display {
            Mode::Display
        } else {
            Mode::Inline
        }
    }

    /// Asks the host for the index of `font` at `point_size`, or returns `None` when it gives
    /// none.
    pub(super) fn sized_font(&self, font: u16, point_size: f32) -> Option<u16> {
        let callback = self.sized_font?;
        let mut out = 0;
        // SAFETY: `rmd_display_list_create` requires the callback to keep the promises of
        // `RmdSizedFontCallback` with its context during the call, and `out` is a `u16` set to 0
        // that stays valid until the call returns. No lock of the state is held.
        let found = unsafe { callback(self.context, font, point_size, &raw mut out) };
        found.then_some(out)
    }
}

/// A formula's box with the index of the font instance that draws each of its glyphs.
#[derive(Debug)]
pub(crate) struct Typeset {
    pub(super) layout: FormulaLayout,
    pub(super) glyph_fonts: Vec<u16>,
}

/// What a closed formula is cached under, as `docs/Math.md` keys its box.
///
/// The math font's index stands for the math font and the point size, and the text fonts'
/// indices for the fonts and features of its text. A box whose text or missing characters took
/// fonts from a fallback provider holds that provider's picks, so the key names the provider, or
/// 0 for none, and the paragraph's language, which the provider picks by.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct BoxKey {
    pub(crate) content: String,
    pub(crate) display: bool,
    pub(crate) math_font: u16,
    pub(crate) text_fonts: TextFonts,
    pub(crate) provider: u64,
    pub(crate) language: Option<String>,
}

/// What a closed formula lays out as.
#[derive(Clone, Debug)]
pub(crate) enum FormulaContent {
    /// The formula's box.
    Typeset(Arc<Typeset>),
    /// The formula's text, because it cannot be typeset.
    Source,
}

/// One formula that a [`BoxCache`] keeps, with the time it was last used and the bytes it takes.
struct Entry {
    shown: FormulaContent,
    used: u64,
    bytes: usize,
}

/// The boxes of closed formulas, which drop the box that was used least recently first once
/// they take more than their limit of bytes.
pub(crate) struct BoxCache {
    entries: HashMap<Arc<BoxKey>, Entry>,
    order: BTreeMap<u64, Arc<BoxKey>>,
    clock: u64,
    bytes: usize,
    limit: usize,
}

/// Prints none of the cached formulas, so that text from an earlier document never reaches a log.
impl fmt::Debug for BoxCache {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BoxCache")
            .field("entries", &self.entries.len())
            .field("bytes", &self.bytes)
            .field("limit", &self.limit)
            .finish_non_exhaustive()
    }
}

impl BoxCache {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: BTreeMap::new(),
            clock: 0,
            bytes: 0,
            limit,
        }
    }

    /// Returns what the formula kept under `key` lays out as, and marks it as the one used most
    /// recently.
    pub(crate) fn get(&mut self, key: &BoxKey) -> Option<FormulaContent> {
        self.clock += 1;
        let entry = self.entries.get_mut(key)?;
        let shared = self.order.remove(&entry.used)?;
        entry.used = self.clock;
        self.order.insert(self.clock, shared);
        Some(entry.shown.clone())
    }

    /// Keeps what the formula under `key` lays out as, and drops the formulas used least recently
    /// until the cache fits its limit. A formula larger than the limit is not kept.
    pub(crate) fn insert(&mut self, key: BoxKey, shown: FormulaContent) {
        let bytes = Self::cost(&key, &shown);
        if bytes > self.limit {
            return;
        }
        self.clock += 1;
        let key = Arc::new(key);
        let entry = Entry {
            shown,
            used: self.clock,
            bytes,
        };
        if let Some(earlier) = self.entries.remove(&key) {
            self.order.remove(&earlier.used);
            self.bytes -= earlier.bytes;
        }
        self.entries.insert(Arc::clone(&key), entry);
        self.order.insert(self.clock, key);
        self.bytes += bytes;
        while self.bytes > self.limit {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some(dropped) = self.entries.remove(&oldest) {
                self.bytes -= dropped.bytes;
            }
        }
    }

    /// Drops every box.
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
    }

    /// Returns about how many bytes a formula under `key` takes in the cache, counting the
    /// capacity of each buffer and the counts of each `Arc`.
    fn cost(key: &BoxKey, shown: &FormulaContent) -> usize {
        let counts = 2 * mem::size_of::<usize>();
        let kept = mem::size_of::<Entry>()
            + counts
            + mem::size_of::<BoxKey>()
            + 2 * mem::size_of::<Arc<BoxKey>>()
            + mem::size_of::<u64>()
            + key.content.capacity()
            + key.language.as_ref().map_or(0, String::capacity);
        kept + match shown {
            FormulaContent::Typeset(typeset) => {
                let layout = &typeset.layout;
                counts
                    + mem::size_of::<Typeset>()
                    + layout.glyphs.capacity() * mem::size_of::<MathGlyph>()
                    + layout.rules.capacity() * mem::size_of::<MathRule>()
                    + layout.pieces.capacity() * mem::size_of::<FormulaPiece>()
                    + layout.rows.capacity() * mem::size_of::<FormulaRow>()
                    + typeset.glyph_fonts.capacity() * mem::size_of::<u16>()
            }
            FormulaContent::Source => 0,
        }
    }

    /// Returns how many boxes the cache keeps and how many bytes they take.
    #[cfg(test)]
    pub(crate) fn usage(&self) -> (usize, usize) {
        (self.entries.len(), self.bytes)
    }
}

/// What a font state keeps for typesetting formulas.
pub(super) struct MathState {
    /// The `MATH` table of each font that a layout named as the math font, or `None` for a font
    /// without one.
    pub(super) math_fonts: Mutex<HashMap<u16, Option<Arc<MathFont>>>>,
    /// The index of each font at each other point size that a formula's glyphs took, by the
    /// font's index and the bits of the size.
    pub(super) sized_fonts: Mutex<HashMap<(u16, u32), u16>>,
    /// The boxes of closed formulas.
    pub(super) boxes: Mutex<BoxCache>,
}

impl MathState {
    pub(super) fn new() -> Self {
        Self {
            math_fonts: Mutex::new(HashMap::new()),
            sized_fonts: Mutex::new(HashMap::new()),
            boxes: Mutex::new(BoxCache::new(BOX_CACHE_LIMIT)),
        }
    }

    /// Returns the math font that `font` is, reading its `MATH` table the first time, or `None`
    /// when it has none.
    pub(super) fn math_font(&self, index: u16, font: &FontInstance) -> Option<Arc<MathFont>> {
        let mut fonts = self
            .math_fonts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        fonts
            .entry(index)
            .or_insert_with(|| MathFont::try_from(font.font.clone()).ok().map(Arc::new))
            .clone()
    }

    /// Returns the index of the instance that draws each glyph of `layout`, asking `formulas`
    /// for each font at a point size that the state has not seen, or `None` when the host gives
    /// no such font. `fonts` gives the state's fonts again after each answer.
    pub(super) fn glyph_fonts(
        &self,
        layout: &FormulaLayout,
        formulas: &Formulas<'_>,
        fonts: &mut dyn FnMut() -> Arc<Vec<FontInstance>>,
    ) -> Option<Vec<u16>> {
        let mut instances = fonts();
        let mut indices = Vec::with_capacity(layout.glyphs.len());
        for glyph in &layout.glyphs {
            let base = match glyph.font {
                GlyphFont::Math => formulas.math_font,
                GlyphFont::Text(font) => font,
            };
            if instances.get(usize::from(base))?.point_size.to_bits() == glyph.point_size.to_bits()
            {
                indices.push(base);
                continue;
            }
            let key = (base, glyph.point_size.to_bits());
            let known = self
                .sized_fonts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&key)
                .copied();
            let index = if let Some(index) = known {
                index
            } else {
                let index = formulas.sized_font(base, glyph.point_size);
                instances = fonts();
                let index = index.filter(|&index| {
                    instances.get(usize::from(index)).is_some_and(|instance| {
                        instance.point_size.to_bits() == glyph.point_size.to_bits()
                    })
                })?;
                self.sized_fonts
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(key, index);
                index
            };
            indices.push(index);
        }
        Some(indices)
    }
}

impl fmt::Debug for MathState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let math_fonts = self
            .math_fonts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        formatter
            .debug_struct("MathState")
            .field("math_fonts", &math_fonts)
            .field("sized_fonts", &self.sized_fonts)
            .field("boxes", &self.boxes)
            .finish()
    }
}
