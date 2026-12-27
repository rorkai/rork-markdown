//! The fonts that a layout takes from a font state, with or without the platform's font fallback.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rork_markdown_math::Formula;

use super::{FontFallback, FontState};
use crate::fallback::{BaseCoverage, FallbackCache, FallbackProvider};
use crate::math::{self, FormulaLayout, MathFont, TextFonts};
use crate::shape::FontInstance;

/// The number of the next fallback that a font state takes, from 1, since 0 stands for none.
static NEXT_FALLBACK: AtomicU64 = AtomicU64::new(1);

/// The platform's fallback with the fonts that layouts settled on from its answers.
///
/// The state holds it in an [`Arc`], so a layout that clones the `Arc` can go on with it after the
/// state takes another one.
pub(super) struct SharedFallback {
    fonts: Arc<dyn FontFallback>,
    answers: FallbackCache,
    /// The number that tells this fallback apart from every other of the process, which the boxes
    /// of the formulas that layouts with it typeset are kept under.
    id: u64,
}

impl SharedFallback {
    pub(super) fn new(fonts: Arc<dyn FontFallback>) -> Self {
        Self {
            fonts,
            answers: FallbackCache::new(),
            id: NEXT_FALLBACK.fetch_add(1, Ordering::Relaxed),
        }
    }
}

/// The fonts of one layout with the platform's fallback.
///
/// The fallback can add fonts to the state, so the layout takes the state's fonts again after each
/// answer, and it holds no lock and no reference into the state while the platform looks for one.
pub(super) struct FallbackFonts<'a> {
    state: &'a FontState,
    fallback: &'a SharedFallback,
    fonts: Arc<Vec<FontInstance>>,
}

impl<'a> FallbackFonts<'a> {
    /// Returns the fonts that every layout with this fallback settled on.
    pub(super) fn answers(&self) -> &'a FallbackCache {
        &self.fallback.answers
    }
}

impl FallbackProvider for FallbackFonts<'_> {
    fn fonts(&self) -> &[FontInstance] {
        &self.fonts
    }

    fn refresh_fonts(&mut self) {
        self.fonts = self.state.fonts();
    }

    fn fallback_font(&mut self, base: u16, language: Option<&str>, cluster: &str) -> Option<u16> {
        let font = self.fallback.fonts.fallback_font(base, language, cluster);
        self.refresh_fonts();
        font
    }

    fn cascade_font(&mut self, base: u16, language: Option<&str>, position: usize) -> Option<u16> {
        let font = self.fallback.fonts.cascade_font(base, language, position);
        self.refresh_fonts();
        font
    }

    fn keeps_fallback_font(&self, cluster: &str, coverage: BaseCoverage) -> bool {
        self.fallback.fonts.keeps_fallback_font(cluster, coverage)
    }
}

/// The fonts of one layout, with or without the platform's fallback.
pub(super) enum LayoutFonts<'a> {
    /// The state's fonts, which only the sizes that formulas ask for can add to.
    Fixed {
        state: &'a FontState,
        fonts: Arc<Vec<FontInstance>>,
    },
    /// The state's fonts and the fallback for text that they cannot show.
    Fallback(FallbackFonts<'a>),
}

impl<'a> LayoutFonts<'a> {
    pub(super) fn new(state: &'a FontState, fallback: Option<&'a SharedFallback>) -> Self {
        let fonts = state.fonts();
        match fallback {
            Some(fallback) => Self::Fallback(FallbackFonts {
                state,
                fallback,
                fonts,
            }),
            None => Self::Fixed { state, fonts },
        }
    }

    /// Returns the state's fonts as the layout last took them.
    pub(super) fn fonts(&self) -> &Arc<Vec<FontInstance>> {
        match self {
            Self::Fixed { fonts, .. } => fonts,
            Self::Fallback(fallback) => &fallback.fonts,
        }
    }

    /// Takes the state's fonts again, after a call of the platform that may have added some, and
    /// returns them.
    pub(super) fn refreshed(&mut self) -> Arc<Vec<FontInstance>> {
        match self {
            Self::Fixed { state, fonts } => *fonts = state.fonts(),
            Self::Fallback(fallback) => fallback.refresh_fonts(),
        }
        Arc::clone(self.fonts())
    }

    /// Returns the number of the layout's fallback, or 0 without one.
    pub(super) fn fallback(&self) -> u64 {
        match self {
            Self::Fixed { .. } => 0,
            Self::Fallback(fallback) => fallback.fallback.id,
        }
    }

    /// Typesets `formula` in `math_font` at `point_size`, with its text in `language` in the fonts
    /// that `text` names and, with a fallback, in the fonts that the platform picks.
    pub(super) fn typeset(
        &mut self,
        math_font: &MathFont,
        formula: &Formula,
        point_size: f32,
        text: TextFonts,
        language: Option<&str>,
    ) -> Result<FormulaLayout, math::Error> {
        match self {
            Self::Fixed { fonts, .. } => {
                math_font.layout(formula, point_size, fonts, text, language)
            }
            Self::Fallback(fallback) => {
                let answers = fallback.answers();
                math_font
                    .layout_with_fallback(formula, point_size, fallback, answers, text, language)
            }
        }
    }
}
