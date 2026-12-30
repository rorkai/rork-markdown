//! The fonts of an app, and the layout of text in them.
//!
//! A [`FontState`] holds the fonts that a platform adds, and the answers of the platform about
//! fallback fonts and line breaks. Every layout in these fonts shares it, on any thread. It lays
//! out a [paragraph](FontState::layout_paragraph), the text of an
//! [element](FontState::layout_element) with several paragraphs, or a
//! [table row](FontState::layout_row). A platform implements three traits for it.
//!
//! - [`FontFallback`] picks fonts for characters that the fonts of a text lack.
//! - [`BreakIterator`] finds line breaks inside scripts such as Thai.
//! - [`Host`] answers what a single layout asks.
//!
//! # Examples
//!
//! A state without fonts lays out an empty paragraph, which has no lines.
//!
//! ```
//! use rork_markdown_layout::font_state::{FontState, Host, ParagraphText};
//! use rork_markdown_layout::typesetter::ParagraphStyle;
//!
//! struct App;
//!
//! impl Host for App {
//!     fn sized_font(&self, _: u16, _: f32) -> Option<u16> {
//!         None
//!     }
//!
//!     fn splits_ligature(&self, _: u16, _: &[u16], _: usize) -> bool {
//!         false
//!     }
//! }
//!
//! let state = FontState::new();
//! let style = ParagraphStyle { width: 320.0, ..ParagraphStyle::default() };
//! let layout = state.layout_paragraph(&ParagraphText::default(), &style, &App)?;
//! assert_eq!(layout.line_group_count(), 0);
//! # Ok::<(), rork_markdown_layout::font_state::Error>(())
//! ```

mod display_list;
mod element;
mod fonts;
mod formulas;
mod paragraph;
mod row;
#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use self::display_list::{CheckedLineGroups, DisplayList};
pub use self::element::{ElementLayout, ElementText, FormulaFonts, ParagraphLayout, TextFormula};
pub use self::formulas::{Formulas, ParagraphFormula};
pub use self::paragraph::ParagraphText;
pub use self::row::{CellPlacement, MeasuredRow, RowPlacement};

use self::fonts::{LayoutFonts, SharedFallback};
use self::formulas::MathState;
use crate::analysis::{Analysis, BreakIterator};
use crate::block_text::{MarkerWidths, MeasuredLine};
use crate::display_list as line_group;
use crate::fallback::BaseCoverage;
use crate::fragment::GlyphInkCache;
use crate::script_sample::{SampledScript, ScriptSample};
use crate::shape::FontInstance;
use crate::style::{StyleFont, TextStyle};
use crate::typesetter::{self, ParagraphStyle, StyleRun, Typesetter};

/// The longest paragraph, in bytes of UTF-8, whose typesetter goes back to the pool.
///
/// A typesetter keeps buffers sized to the longest paragraph it has laid out, which took at most
/// 323 bytes for each byte of text in the cases measured, so one that laid out at most 1,024 bytes
/// keeps about 330 KB at most. Most paragraphs of the benchmark documents are shorter, and a longer
/// one lays out about 2% slower or less with a fresh typesetter.
const POOLED_TEXT_LIMIT: usize = 1024;

/// The most samples of scripts that a font state keeps, which is more than the scripts of a document
/// need in a few text sizes.
const SAMPLE_LIMIT: usize = 64;

/// The most typesetters that a font state's pool keeps.
///
/// A fresh typesetter costs a layout 1 to 5 µs, so a layout that finds the pool empty loses
/// little.
const POOL_LIMIT: usize = 4;

/// The platform's choices of fonts for text that the fonts of its runs cannot show.
///
/// A layout asks for them on its own thread, and layouts on several threads can ask at the same
/// time. The methods that give a font can [add](FontState::add_font) it to the state first, which
/// holds no lock while they run. They give the same font for the same arguments for as long as the
/// state has them, because it keeps their answers. The [`fallback`](crate::fallback) module
/// describes when a layout asks which one.
///
/// These methods get the paragraph's language as a BCP 47 tag, such as `"ja"`, or `None` when it is
/// not known.
pub trait FontFallback: Send + Sync {
    /// Returns the index of the font that the platform picks for `cluster` when the font at `base`
    /// cannot show it, or `None` when the platform has no font for it.
    ///
    /// The font may show only the start of the cluster.
    fn fallback_font(&self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16>;

    /// Returns the index of the font at `position`, counting from 0, of the font list that the
    /// platform falls back through from the font at `base`, or `None` past its end.
    fn cascade_font(&self, base: u16, language: Option<&str>, position: usize) -> Option<u16>;

    /// Returns whether `cluster` keeps the fallback font of the grapheme cluster directly before
    /// it, whose run has the same font. `coverage` says how that font covers `cluster`.
    ///
    /// The answer `true` is not enough on its own. The cluster keeps the font only when the
    /// conditions hold that the documentation of
    /// [`FallbackProvider`](crate::fallback::FallbackProvider::keeps_fallback_font) names for this
    /// method. Otherwise it takes the font that it takes after any other cluster. The layout asks
    /// each time, so the answer has to be quick.
    ///
    /// The default is the rule of iOS, which the [`fallback`](crate::fallback) module describes.
    fn keeps_fallback_font(&self, _cluster: &str, coverage: BaseCoverage) -> bool {
        coverage == BaseCoverage::Missing
    }
}

/// What a layout asks the platform about the fonts of its text.
///
/// The state holds no lock during a call.
pub trait Host {
    /// Returns the index of the font at `font` in another point size, or `None` without one.
    ///
    /// A formula needs it for a part such as a script, and shows its source without it. The font
    /// has the same variations, features and matrix. The host can [add](FontState::add_font) it to
    /// the state first. The state keeps each font that it gets, so later layouts do not ask for it
    /// again.
    fn sized_font(&self, font: u16, point_size: f32) -> Option<u16>;

    /// Returns whether the platform's own text engine starts a glyph where the attributes of the
    /// text change, as Core Text does where it splits a ligature.
    ///
    /// The layout asks for a glyph of the font at `font` whose characters differ in an attribute
    /// such as the color. `text` holds the glyph's characters and the letters around them, up to a
    /// space, the end of a line or 16 code units on each side, because the form of an Arabic
    /// ligature can depend on those letters. `offset` is where the attributes change in it. The
    /// letters on both sides lay out apart when the platform splits the glyph, and otherwise the
    /// glyph stays whole with the attributes of its first character.
    fn splits_ligature(&self, font: u16, text: &[u16], offset: usize) -> bool;
}

/// Why a font state cannot lay out a text.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// Something in the text names a font that the state does not hold or an offset that does not
    /// exist, or lies in the text in another way than its type asks.
    InvalidText,
    /// The places of a table row do not fit its cells, or one of them is not finite.
    InvalidPlacement,
    /// The typesetter refuses a paragraph, also for a position in its lines that is not finite.
    Typesetter(typesetter::Error),
    /// The finished lines of a paragraph do not fit the format of a display list.
    DisplayList(line_group::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidText => formatter.write_str("the parts of the text do not lie in it"),
            Self::InvalidPlacement => formatter.write_str("the places do not fit the table row"),
            Self::Typesetter(error) => error.fmt(formatter),
            Self::DisplayList(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for Error {}

impl From<typesetter::Error> for Error {
    fn from(error: typesetter::Error) -> Self {
        Self::Typesetter(error)
    }
}

impl From<line_group::Error> for Error {
    fn from(error: line_group::Error) -> Self {
        Self::DisplayList(error)
    }
}

/// The fonts that text is laid out in, and the memory that layouts share.
///
/// Every method can run on any thread at the same time as others.
///
/// The scratch memory of a layout goes back to the state's pool only when the paragraph held at
/// most 1,024 bytes and the pool holds fewer than 4 sets. The pool therefore keeps at most 4 sets
/// sized for such paragraphs, which took about 1.3 MB together in the largest case measured. A
/// longer paragraph lays out with scratch memory that is freed before the layout returns.
///
/// The state also keeps the box of each closed formula that it typeset. A later layout of the same
/// formula takes the box without typesetting it again if the formula has the same fonts and the
/// same fallback, and its paragraph the same language and the same length of a point. The boxes
/// take at most 256 KiB, and the box used least recently goes first. A larger box is not kept. The
/// bounds of up to 4,096 glyphs stay with the state too, for the next element, and so do the widths
/// of the markers of lists.
#[derive(Default)]
pub struct FontState {
    fonts: Mutex<Arc<Vec<FontInstance>>>,
    typesetters: Mutex<Vec<Typesetter>>,
    fallback: Mutex<Option<Arc<SharedFallback>>>,
    break_iterator: Mutex<Option<Arc<dyn BreakIterator>>>,
    math: MathState,
    glyph_ink: Mutex<GlyphInkCache>,
    marker_widths: Mutex<Arc<MarkerWidths>>,
    samples: Mutex<Samples>,
}

impl fmt::Debug for FontState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FontState")
            .field("fonts", &self.fonts().len())
            .field("math", &self.math)
            .finish_non_exhaustive()
    }
}

/// The samples of scripts by the font and the line height of their text.
///
/// No call holds their lock while it measures, because a frame would then wait for the fonts of a
/// job.
#[derive(Default)]
struct Samples {
    known: Vec<(SampleKey, Arc<ScriptSample>)>,
    /// The number of times that a new fallback or break iterator cleared the samples, so that a call
    /// that measured with an earlier one adds nothing.
    clear_count: usize,
}

impl Samples {
    fn clear(&mut self) {
        self.known.clear();
        self.clear_count += 1;
    }
}

/// A script, the place of a font in its state, and the bits of the line height and line spacing.
type SampleKey = (SampledScript, u16, [u64; 2]);

/// Locks what a state holds, also after a layout panicked while it held the lock.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FontState {
    /// Creates a state without any font.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a font and returns its index, or `None` when the state already holds 65,536 fonts.
    ///
    /// A font keeps its index for as long as the state lives. A layout can load a table of the font
    /// while it holds a lock of the state, so a function that gives the tables, as in
    /// [`Font::from_tables`](crate::font::Font::from_tables), does not use the state.
    pub fn add_font(&self, font: FontInstance) -> Option<u16> {
        let mut fonts = lock(&self.fonts);
        let index = u16::try_from(fonts.len()).ok()?;
        Arc::make_mut(&mut fonts).push(font);
        Some(index)
    }

    /// Returns the fonts, each at its index.
    #[must_use]
    pub fn fonts(&self) -> Arc<Vec<FontInstance>> {
        Arc::clone(&lock(&self.fonts))
    }

    /// Sets the platform's font fallback, or removes it with `None`.
    ///
    /// A layout that runs meanwhile can go on with the earlier one or change to the new one for the
    /// rest of its text. The earlier one goes away with the last layout that uses it. The fonts
    /// that it added stay in the state. Later layouts no longer use its answers, and the state
    /// drops the boxes of the formulas and the widths of the markers that it kept.
    pub fn set_fallback(&self, fallback: Option<Arc<dyn FontFallback>>) {
        let fallback = fallback.map(|fallback| Arc::new(SharedFallback::new(fallback)));
        let earlier = std::mem::replace(&mut *lock(&self.fallback), fallback);
        self.math.clear_boxes();
        *lock(&self.marker_widths) = Arc::default();
        lock(&self.samples).clear();
        drop(earlier);
    }

    /// Sets what finds line breaks inside text such as Thai, or removes it with `None`.
    ///
    /// A layout that runs meanwhile can go on with the earlier one or change to the new one for the
    /// rest of its text. The earlier one goes away with the last layout that uses it.
    pub fn set_break_iterator(&self, break_iterator: Option<Arc<dyn BreakIterator>>) {
        let earlier = std::mem::replace(&mut *lock(&self.break_iterator), break_iterator);
        lock(&self.samples).clear();
        drop(earlier);
    }

    /// Returns the widths of markers with the fallback that the state has.
    ///
    /// A new fallback comes with a set of its own, which the state holds only after it holds the
    /// fallback. A call that measures with the earlier one therefore never writes into the new set.
    #[must_use]
    pub fn marker_widths(&self) -> Arc<MarkerWidths> {
        Arc::clone(&lock(&self.marker_widths))
    }

    /// Returns how the sentence of a script lays out in a style of text in `font`, or `None` when the
    /// typesetter refuses it.
    ///
    /// The state lays the sentence out once and keeps the result for every document. It keeps at most
    /// 64 results, and starts again with none when it needs another one. The first call for a script
    /// can load the font that the platform falls back to, so a frame calls this only for a script
    /// whose text it just laid out.
    #[must_use]
    pub fn script_sample(
        &self,
        script: SampledScript,
        text: &TextStyle,
        font: &StyleFont,
    ) -> Option<Arc<ScriptSample>> {
        let mut style = ParagraphStyle {
            width: text.point_size * ScriptSample::WIDTH,
            ..ParagraphStyle::default()
        };
        text.set_line_height(font, &mut style);
        let heights = [style.minimum_line_height, style.line_spacing].map(f64::to_bits);
        let key: SampleKey = (script, font.index(), heights);
        let samples = lock(&self.samples);
        if let Some((_, sample)) = samples.known.iter().find(|(known, _)| *known == key) {
            return Some(Arc::clone(sample));
        }
        let clear_count = samples.clear_count;
        drop(samples);
        let sample = Arc::new(self.measure_sample(script, font.index(), &style)?);
        let mut samples = lock(&self.samples);
        if samples.clear_count == clear_count {
            if samples.known.len() >= SAMPLE_LIMIT {
                samples.known.clear();
            }
            samples.known.push((key, Arc::clone(&sample)));
        }
        Some(sample)
    }

    fn measure_sample(
        &self,
        script: SampledScript,
        font: u16,
        style: &ParagraphStyle<'_>,
    ) -> Option<ScriptSample> {
        let mut breaks = Vec::new();
        let lines = self.lines_in_font(script.sentence(), font, style, &mut |analysis| {
            let places = analysis.break_opportunities().iter();
            breaks.extend(places.map(|place| place.offset as usize));
        })?;
        ScriptSample::new(script, &lines, &breaks, style.line_spacing)
    }

    /// Lays out a text on one line in the font at `font`, or returns `None` when the typesetter
    /// refuses it.
    ///
    /// The text has neither a tab nor a character that ends a line, such as a line feed.
    #[must_use]
    pub fn measure(&self, text: &str, font: u16) -> Option<MeasuredLine> {
        let style = ParagraphStyle {
            width: f64::INFINITY,
            ..ParagraphStyle::default()
        };
        let lines = self.lines_in_font(text, font, &style, &mut |_| ())?;
        Some(MeasuredLine::new(&lines, text.encode_utf16().count()))
    }

    /// Lays out a text whose characters all have the font at `font`, and calls `read` with the
    /// analysis of the text.
    fn lines_in_font(
        &self,
        text: &str,
        font: u16,
        style: &ParagraphStyle<'_>,
        read: &mut dyn FnMut(&Analysis),
    ) -> Option<Vec<line_group::LineGroupContents>> {
        let runs = [StyleRun {
            range: 0..u32::try_from(text.len()).ok()?,
            font,
            style: 0,
        }];
        let paragraph = ParagraphText {
            text,
            runs: &runs,
            ..ParagraphText::default()
        };
        let fallback = self.fallback();
        let mut fonts = self.layout_fonts(fallback.as_deref());
        let lines = self.line_groups_reading(&mut fonts, &paragraph, &[], style, read);
        lines.ok()
    }

    /// Returns the fallback for a layout.
    fn fallback(&self) -> Option<Arc<SharedFallback>> {
        lock(&self.fallback).clone()
    }

    /// Returns the state's fonts for a layout with `fallback`.
    fn layout_fonts<'a>(&'a self, fallback: Option<&'a SharedFallback>) -> LayoutFonts<'a> {
        LayoutFonts::new(self, fallback)
    }

    /// Returns a typesetter of the pool, or a new one when the pool is empty, with the state's
    /// break iterator.
    fn typesetter(&self) -> Typesetter {
        let mut typesetter = lock(&self.typesetters).pop().unwrap_or_default();
        typesetter.set_break_iterator(lock(&self.break_iterator).clone());
        typesetter
    }

    /// Puts a typesetter that laid out `len` bytes back in the pool, or drops it, outside the
    /// lock, when the paragraph was longer than [`POOLED_TEXT_LIMIT`] or the pool is full. Each
    /// glyph and rule of a formula counts as a byte, since the typesetter stages each as it
    /// stages the glyphs of text. A typesetter in the pool holds no break iterator, so that the
    /// state alone decides when the iterator goes away.
    fn give_back(&self, mut typesetter: Typesetter, len: usize) {
        if len > POOLED_TEXT_LIMIT {
            return;
        }
        typesetter.set_break_iterator(None);
        let mut pool = lock(&self.typesetters);
        if pool.len() < POOL_LIMIT {
            pool.push(typesetter);
            return;
        }
        drop(pool);
    }
}
