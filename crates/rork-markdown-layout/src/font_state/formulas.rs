//! The formulas of a paragraph, and the boxes of closed formulas that a font state keeps for later
//! layouts.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::mem;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard};

use rork_markdown_math::{Formula, Mode};

use super::fonts::LayoutFonts;
use super::{Error, Host, lock};
use crate::math::{
    self, FormulaLayout, FormulaPiece, FormulaRow, FormulaSize, GlyphFont, MathFont, MathGlyph,
    MathRule, TextFonts,
};
use crate::shape::FontInstance;
use crate::typesetter::{self, StyleRun};

/// The most bytes that the boxes a font state keeps take, which hold about 300 formulas.
///
/// A streamed document lays out its last paragraph again with each update, so the cache has to hold
/// the formulas of the documents in progress. Those of the benchmark document with 150 formulas
/// take 92 KB. A cache of 1 MB made no layout at a new width faster.
const BOX_CACHE_LIMIT: usize = 1 << 18;

/// The bytes of UTF-8 of U+2066 and of U+2069, which open and close the isolate of a formula.
const ISOLATE_LENGTH: usize = 3;

/// A formula of a paragraph, which the layout reads from the paragraph's text and typesets.
///
/// A display formula that starts the text is the whole paragraph, without U+2066 and U+2069 around
/// it. One after other text, such as the marker of a list item, lies between them as an inline
/// formula does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParagraphFormula {
    /// The byte offsets of the formula in the paragraph's text.
    ///
    /// They hold the formula's U+2066, and its U+2069 once it has closed. An open formula and a
    /// display formula that is the whole paragraph end at the end of the text or before the
    /// separator that ends the paragraph there.
    pub range: Range<u32>,
    /// The formula's identity, which is the offset of its opening delimiter in the source text, in
    /// UTF-16 code units, and which its inline boxes in the display list keep.
    pub identity: u32,
    /// Whether the formula's closing delimiter has arrived.
    pub is_closed: bool,
    /// Whether the formula is a display formula rather than an inline one.
    pub is_display: bool,
    /// Whether the formula lays out as its source without the layout reading it.
    ///
    /// A host asks for it for an open formula that showed its source before, so that the formula
    /// never turns from its source into its box while its text arrives.
    pub shows_source: bool,
}

impl ParagraphFormula {
    /// Returns whether the formula is a display formula that is the whole paragraph rather than one
    /// between U+2066 and U+2069.
    pub(super) fn fills_paragraph(&self) -> bool {
        self.is_display && self.range.start == 0
    }

    /// Returns the content of the formula in `text`, without its U+2066 and U+2069.
    fn content<'t>(&self, text: &'t str) -> &'t str {
        let (start, end) = (self.range.start as usize, self.range.end as usize);
        if self.fills_paragraph() {
            return &text[start..end];
        }
        let closing = if self.is_closed { ISOLATE_LENGTH } else { 0 };
        &text[start + ISOLATE_LENGTH..end - closing]
    }

    /// Returns the mode that the formula typesets in.
    fn mode(&self) -> Mode {
        if self.is_display {
            Mode::Display
        } else {
            Mode::Inline
        }
    }

    /// Returns the formula's list of math items, or `None` when TeX cannot read it.
    fn parse(&self, content: &str) -> Option<Formula> {
        let parsed = if self.is_closed {
            Formula::parse(content, self.mode())
        } else {
            Formula::parse_open(content, self.mode())
        };
        parsed.ok()
    }
}

/// The formulas of a paragraph and what they typeset with.
#[derive(Clone, Copy, Debug)]
pub struct Formulas<'a> {
    /// The formulas, in the order of the text.
    pub list: &'a [ParagraphFormula],
    /// The index of the math font, a font with a `MATH` table, at the point size of display and
    /// text style.
    pub math_font: u16,
    /// The fonts that set the text of the formulas.
    pub text_fonts: TextFonts,
    /// The index of the text style that the formulas' glyphs take.
    pub style: u16,
    /// The index of the text style that the glyphs take which show source that cannot be typeset.
    pub error_style: u16,
    /// The index of the color role of the formulas' rules.
    pub rule_color: u16,
    /// The length of a point in the units of the font sizes, which is 1 when they count points.
    pub point_length: f64,
}

impl Formulas<'_> {
    /// Returns whether each formula lies inside `text` as its kind asks, they come in order without
    /// overlapping, and a display formula that starts the text is the paragraph's only formula and
    /// spans all of its text but the separator that ends it.
    pub(super) fn lie_in(&self, text: &str) -> bool {
        let mut end = 0;
        self.list.iter().all(|formula| {
            let range = formula.range.start as usize..formula.range.end as usize;
            let Some(source) = text.get(range.clone()) else {
                return false;
            };
            let ends_text = matches!(&text[range.end..], "" | "\n" | "\r" | "\r\n" | "\u{2029}");
            let follows = range.start >= end;
            end = range.end;
            follows
                && if formula.fills_paragraph() {
                    self.list.len() == 1 && ends_text
                } else {
                    source.starts_with('\u{2066}')
                        && if formula.is_closed {
                            source.len() >= 2 * ISOLATE_LENGTH && source.ends_with('\u{2069}')
                        } else {
                            ends_text
                        }
                }
        })
    }

    /// Returns whether each formula lies inside one of `runs` unless it is empty.
    ///
    /// Both come in order, and the layout checks the runs.
    pub(super) fn lie_inside_runs(&self, runs: &[StyleRun]) -> bool {
        let mut runs = runs.iter().peekable();
        self.list.iter().all(|formula| {
            let range = &formula.range;
            while runs.next_if(|run| run.range.end < range.end).is_some() {}
            range.start == range.end
                || runs
                    .peek()
                    .is_some_and(|run| run.range.start <= range.start)
        })
    }

    /// Returns whether each font that the formulas name is one of `count` fonts.
    pub(super) fn name_fonts_among(&self, count: usize) -> bool {
        names_fonts_among(self.math_font, self.text_fonts, count)
    }
}

/// Returns whether a math font and the fonts beside it are among `count` fonts.
pub(super) fn names_fonts_among(math_font: u16, text: TextFonts, count: usize) -> bool {
    [
        math_font,
        text.regular,
        text.bold,
        text.italic,
        text.bold_italic,
        text.sans_serif,
        text.monospace,
    ]
    .into_iter()
    .all(|font| usize::from(font) < count)
}

/// A formula's box with the index of the font instance that draws each of its glyphs.
#[derive(Debug)]
pub(super) struct TypesetFormula {
    pub(super) layout: FormulaLayout,
    pub(super) glyph_fonts: Vec<u16>,
}

/// What a closed formula is cached under, as `docs/Math.md` keys its box.
///
/// The math font's index stands for the math font and the point size, and the text fonts'
/// indices for the fonts, features and languages of its text. A box whose text or missing
/// characters took fonts from a fallback holds that fallback's picks, so the key names the
/// fallback, or 0 for none. The key names the paragraph's language, because the platform picks
/// fonts by it and the formula's text takes the letter forms of it. Two styles can share a font and
/// differ in the length of a point, so the key holds its bits.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct BoxKey {
    pub(super) content: String,
    pub(super) is_display: bool,
    pub(super) math_font: u16,
    pub(super) text_fonts: TextFonts,
    pub(super) fallback: u64,
    pub(super) language: Option<String>,
    pub(super) point_length: u64,
}

/// What a closed formula lays out as.
#[derive(Clone, Debug)]
pub(super) enum FormulaContent {
    /// The formula's box.
    Typeset(Arc<TypesetFormula>),
    /// The formula's text, because it cannot be typeset.
    Source,
}

/// One formula that a [`BoxCache`] keeps, with the time it was last used and the bytes it takes.
struct Entry {
    content: FormulaContent,
    used: u64,
    bytes: usize,
}

/// The boxes of closed formulas, which drop the box that was used least recently first once
/// they take more than their limit of bytes.
pub(super) struct BoxCache {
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
    pub(super) fn new(limit: usize) -> Self {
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
    pub(super) fn get(&mut self, key: &BoxKey) -> Option<FormulaContent> {
        self.clock += 1;
        let entry = self.entries.get_mut(key)?;
        let shared = self.order.remove(&entry.used)?;
        entry.used = self.clock;
        self.order.insert(self.clock, shared);
        Some(entry.content.clone())
    }

    /// Keeps what the formula under `key` lays out as, and drops the formulas used least recently
    /// until the cache fits its limit. A formula larger than the limit is not kept.
    pub(super) fn insert(&mut self, key: BoxKey, content: FormulaContent) {
        let bytes = Self::cost(&key, &content);
        if bytes > self.limit {
            return;
        }
        self.clock += 1;
        let key = Arc::new(key);
        let entry = Entry {
            content,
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
    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.bytes = 0;
    }

    /// Returns about how many bytes a formula under `key` takes in the cache, counting the
    /// capacity of each buffer and the counts of each `Arc`.
    fn cost(key: &BoxKey, content: &FormulaContent) -> usize {
        let counts = 2 * mem::size_of::<usize>();
        let kept = mem::size_of::<Entry>()
            + counts
            + mem::size_of::<BoxKey>()
            + 2 * mem::size_of::<Arc<BoxKey>>()
            + mem::size_of::<u64>()
            + key.content.capacity()
            + key.language.as_ref().map_or(0, String::capacity);
        kept + match content {
            FormulaContent::Typeset(typeset) => {
                let layout = &typeset.layout;
                counts
                    + mem::size_of::<TypesetFormula>()
                    + layout.glyphs.capacity() * mem::size_of::<MathGlyph>()
                    + layout.rules.capacity() * mem::size_of::<MathRule>()
                    + layout.pieces.capacity() * mem::size_of::<FormulaPiece>()
                    + layout.rows.capacity() * mem::size_of::<FormulaRow>()
                    + typeset.glyph_fonts.capacity() * mem::size_of::<u16>()
            }
            FormulaContent::Source => 0,
        }
    }

    /// Returns how many formulas the cache keeps and the bytes that they take.
    #[cfg(test)]
    pub(super) fn usage(&self) -> (usize, usize) {
        (self.entries.len(), self.bytes)
    }
}

/// What a font state keeps for typesetting formulas.
pub(super) struct MathState {
    /// The `MATH` table of each font that a layout named as the math font, or `None` for a font
    /// without one.
    math_fonts: Mutex<HashMap<u16, Option<Arc<MathFont>>>>,
    /// The index of each font at each other point size that a formula's glyphs took, by the
    /// font's index and the bits of the size.
    sized_fonts: Mutex<HashMap<(u16, u32), u16>>,
    boxes: Mutex<BoxCache>,
}

impl Default for MathState {
    fn default() -> Self {
        Self {
            math_fonts: Mutex::default(),
            sized_fonts: Mutex::default(),
            boxes: Mutex::new(BoxCache::new(BOX_CACHE_LIMIT)),
        }
    }
}

impl MathState {
    /// Drops the boxes of closed formulas.
    pub(super) fn clear_boxes(&self) {
        self.boxes().clear();
    }

    fn boxes(&self) -> MutexGuard<'_, BoxCache> {
        lock(&self.boxes)
    }

    /// Typesets each of `formulas` in `text`, or takes its box from the cache once it has closed,
    /// and returns its box with the fonts of its glyphs, or `None` for a formula that shows as its
    /// source.
    ///
    /// A display formula after other text shows as its source when it has a tag, because amsmath
    /// places a tag at the edge of a line that the formula has to itself.
    pub(super) fn typeset(
        &self,
        text: &str,
        formulas: &Formulas<'_>,
        fonts: &mut LayoutFonts<'_>,
        language: Option<&str>,
        host: &dyn Host,
    ) -> Result<Vec<Option<Arc<TypesetFormula>>>, Error> {
        let instance = &fonts.fonts()[usize::from(formulas.math_font)];
        let size = FormulaSize {
            point_size: instance.point_size,
            point_length: formulas.point_length,
        };
        let math_font = self
            .math_font(formulas.math_font, instance)
            .ok_or(Error::InvalidText)?;
        let fallback = fonts.fallback();
        let mut typeset = Vec::with_capacity(formulas.list.len());
        for formula in formulas.list {
            if formula.shows_source {
                typeset.push(None);
                continue;
            }
            let content = formula.content(text);
            let key = formula.is_closed.then(|| BoxKey {
                content: content.to_owned(),
                is_display: formula.is_display,
                math_font: formulas.math_font,
                text_fonts: formulas.text_fonts,
                fallback,
                language: language.map(str::to_owned),
                point_length: formulas.point_length.to_bits(),
            });
            if let Some(kept) = key.as_ref().and_then(|key| self.boxes().get(key)) {
                typeset.push(match kept {
                    FormulaContent::Typeset(typeset) => Some(typeset),
                    FormulaContent::Source => None,
                });
                continue;
            }
            let layout = formula.parse(content).map(|parsed| {
                let text = formulas.text_fonts;
                fonts.typeset(&math_font, &parsed, size, text, language)
            });
            let boxed = match layout {
                Some(Ok(mut layout)) => {
                    if key.is_some() {
                        layout.glyphs.shrink_to_fit();
                        layout.rules.shrink_to_fit();
                        layout.pieces.shrink_to_fit();
                        layout.rows.shrink_to_fit();
                    }
                    let Some(glyph_fonts) = self.glyph_fonts(&layout, formulas, fonts, host) else {
                        typeset.push(None);
                        continue;
                    };
                    Some(Arc::new(TypesetFormula {
                        layout,
                        glyph_fonts,
                    }))
                }
                Some(Err(
                    math::Error::InvalidPointSize
                    | math::Error::Text(typesetter::Error::InvalidPointSize),
                )) => return Err(Error::Typesetter(typesetter::Error::InvalidPointSize)),
                Some(Err(_)) | None => None,
            };
            if let Some(key) = key {
                let content = boxed
                    .clone()
                    .map_or(FormulaContent::Source, FormulaContent::Typeset);
                self.boxes().insert(key, content);
            }
            typeset.push(boxed);
        }
        for (formula, boxed) in formulas.list.iter().zip(&mut typeset) {
            if !formula.fills_paragraph() {
                boxed.take_if(|boxed| !boxed.layout.rows.is_empty());
            }
        }
        Ok(typeset)
    }

    /// Returns the math font that `font` is, reading its `MATH` table the first time, or `None`
    /// when it has none.
    fn math_font(&self, index: u16, font: &FontInstance) -> Option<Arc<MathFont>> {
        lock(&self.math_fonts)
            .entry(index)
            .or_insert_with(|| MathFont::try_from(font.font.clone()).ok().map(Arc::new))
            .clone()
    }

    /// Returns the index of the instance that draws each glyph of `layout`, asking `host` for each
    /// font at a point size that the state has not seen, or `None` when the host gives no such
    /// font.
    fn glyph_fonts(
        &self,
        layout: &FormulaLayout,
        formulas: &Formulas<'_>,
        fonts: &mut LayoutFonts<'_>,
        host: &dyn Host,
    ) -> Option<Vec<u16>> {
        let mut instances = fonts.refreshed();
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
            let known = lock(&self.sized_fonts).get(&key).copied();
            let index = if let Some(index) = known {
                index
            } else {
                let index = host.sized_font(base, glyph.point_size);
                instances = fonts.refreshed();
                let index = index.filter(|&index| {
                    instances.get(usize::from(index)).is_some_and(|instance| {
                        instance.point_size.to_bits() == glyph.point_size.to_bits()
                    })
                })?;
                lock(&self.sized_fonts).insert(key, index);
                index
            };
            indices.push(index);
        }
        Some(indices)
    }
}

impl fmt::Debug for MathState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MathState")
            .field("math_fonts", &lock(&self.math_fonts).len())
            .field("sized_fonts", &self.sized_fonts)
            .field("boxes", &self.boxes)
            .finish()
    }
}
