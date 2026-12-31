//! How the content that a document gains fades in for one view.
//!
//! [`Fades`] decides what is new and when it starts to fade in. The view has the clock and draws the
//! fade.

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::document::{
    BlockPlace, FadeArea, Fades, FadingLines, FadingTexts, FragmentId, LaidOutText,
};

use super::selection::{KeptTexts, SelectedTexts};
use super::{Document, count, with_document};
use crate::drawing::whole;
use crate::jni::{NativeMethod, RawEnvironment, Reference};
use crate::{borrow, call, free, give};

/// The start of what shows already.
const SHOWS_ALREADY: f64 = f64::NEG_INFINITY;

/// What one view of a document has shown, with the lines that the last call needed.
#[derive(Default)]
struct ViewFades {
    fades: Fades,
    kept: KeptTexts,
}

/// Returns the functions that `CoreLibrary` declares for the fades of a view.
pub fn functions() -> [NativeMethod; 5] {
    [
        NativeMethod::new(c"fadesCreate", c"()J", create as *const _),
        NativeMethod::new(c"fadesForget", c"(J)V", forget as *const _),
        NativeMethod::new(c"fadesFree", c"(J)V", free_fades as *const _),
        NativeMethod::new(c"documentFades", c"(JJIID)[B", fades as *const _),
        NativeMethod::new(c"documentForgetFades", c"(J)V", forget_layouts as *const _),
    ]
}

impl FadingTexts for SelectedTexts<'_> {
    fn text(&mut self, element: FragmentId) -> Option<Arc<BlockText>> {
        LaidOutText::text(self, element)
    }

    fn lines(&mut self, element: FragmentId) -> Option<Arc<dyn FadingLines>> {
        let lines = self.recent(element).or_else(|| self.laid_out(element))?;
        Some(lines)
    }
}

impl Document {
    /// Finds what the document gained since the last call for a view, and returns what fades in now
    /// in the heights that the view draws. Without anything, there are no bytes.
    ///
    /// The document keeps the lines of its next layouts from then on. It lets go of them in a call
    /// that finds nothing, so a view also calls it once everything has faded in. Only
    /// [`forget_layouts`] ends it.
    ///
    /// Every number has its highest byte first and 32 bits, unless the list gives other bits. A time
    /// is a floating-point number of 64 bits in seconds, on the clock of `now`. It is negative
    /// infinity for what shows already.
    ///
    /// - First comes the time at which everything has faded in.
    /// - Then come the number of the cards of tables and code, of the views of the app and of the boxes
    ///   behind headings and formulas that fade in and these numbers for each of them.
    ///   1. The id of the block in 64 bits.
    ///   2. The top and the bottom of all that the card draws and of the rules beside it.
    ///   3. The time at which it starts.
    /// - Then come the number of the drawings that fade in and these numbers for each of them. What
    ///   lies on a card also fades in with the card.
    ///   1. The serial number of the fragment in 64 bits, and the index of the line that holds the
    ///      wide formula or -1 for the text, as in [`places`](Self::places).
    ///   2. The time at which everything outside its areas starts.
    ///   3. The number of its areas, then for each one the left, top, right and bottom edges from the
    ///      top left corner of the fragment, and the time at which it starts.
    /// - Then come the number of the images that fade in and these numbers for each of them.
    ///   1. The id of the block in 64 bits and the offset of the image in the source text.
    ///   2. The time at which it starts.
    fn fades(&mut self, view: &mut ViewFades, heights: Range<f64>, now: f64) -> Vec<u8> {
        let Some(shown) = &mut self.shown else {
            return Vec::new();
        };
        let ViewFades { fades, kept } = view;
        let layout = &shown.layout;
        let sizes = shown.elements.sizes();
        let has_card = |place: &BlockPlace| {
            place.is_in_view || place.card.is_some() || sizes.box_behind(place).is_some()
        };
        let blocks = layout.blocks_around(heights.clone(), 1);
        let blocks: Vec<_> = blocks.map(|place| (has_card(&place), place)).collect();
        kept.start_frame();
        let mut texts = SelectedTexts::new(layout, &mut shown.elements, kept);
        fades.update(layout, heights.clone(), &mut texts, now);
        let Some(end) = fades.end().filter(|end| *end > now) else {
            *kept = KeptTexts::default();
            shown.elements.keep_recent();
            return Vec::new();
        };
        let mut cards = List::default();
        let mut above = 0.0;
        for (has_card, place) in blocks {
            let top = place.top - place.top_padding;
            let bottom = place.top + place.height + place.bottom_padding;
            let start = has_card.then(|| fades.start_of_block(layout, place.id, now));
            if let Some(start) = start.flatten() {
                let card = cards.add();
                card.extend(place.id.to_be_bytes());
                card.extend(whole(top.min(above)).to_be_bytes());
                card.extend(whole(bottom).to_be_bytes());
                card.extend(start.to_be_bytes());
            }
            above = bottom;
        }
        let mut drawings = List::default();
        let mut images = List::default();
        for place in layout.fragments_drawing_in(heights.clone()) {
            let Some(fragment) = &place.fragment.value else {
                continue;
            };
            let found = fades.areas(layout, place.id, &heights, &mut texts, now);
            let mut add = |line: i32, rest: f64, areas: &[FadeArea]| {
                let drawing = drawings.add();
                drawing.extend(place.serial.to_be_bytes());
                drawing.extend(line.to_be_bytes());
                drawing.extend(rest.to_be_bytes());
                drawing.extend(count(areas.len()).to_be_bytes());
                for area in areas {
                    let frame = area.frame;
                    for edge in [frame.left, frame.top, frame.right, frame.bottom] {
                        drawing.extend(whole(edge).to_be_bytes());
                    }
                    drawing.extend(area.start.to_be_bytes());
                }
            };
            if found.rest.is_some() || !found.areas.is_empty() {
                add(-1, found.rest.unwrap_or(SHOWS_ALREADY), &found.areas);
            }
            for formula in &fragment.formulas {
                if let Some(start) = fades.start_of_formula(formula.part.formula, now) {
                    add(count(formula.line), start, &[]);
                }
            }
            for image in &fragment.images {
                let offset = image.image.offset;
                if let Some(start) = fades.start_of_image(offset, now) {
                    let image = images.add();
                    image.extend(place.id.block.to_be_bytes());
                    image.extend(offset.to_be_bytes());
                    image.extend(start.to_be_bytes());
                }
            }
        }
        let mut bytes = end.to_be_bytes().to_vec();
        for list in [cards, drawings, images] {
            bytes.extend(count(list.length).to_be_bytes());
            bytes.extend(list.bytes);
        }
        bytes
    }
}

/// The bytes of some things for Kotlin, which reads their number first.
#[derive(Default)]
struct List {
    length: usize,
    bytes: Vec<u8>,
}

impl List {
    /// Returns where the bytes of one more thing go.
    fn add(&mut self) -> &mut Vec<u8> {
        self.length += 1;
        &mut self.bytes
    }
}

unsafe extern "system" fn create(environment: *mut RawEnvironment, _library: Reference) -> i64 {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe { call(environment, |_| Ok(give(ViewFades::default()))) }
}

/// Forgets what a view has shown, so that nothing fades in when it shows the document again.
unsafe extern "system" fn forget(
    environment: *mut RawEnvironment,
    _library: Reference,
    fades: i64,
) {
    // SAFETY: The virtual machine passes the environment of the thread, and `CoreFades` fades that it
    // has not freed and that no other call uses.
    unsafe {
        call(environment, |_| {
            *borrow::<ViewFades>(fades) = ViewFades::default();
            Ok(())
        });
    }
}

unsafe extern "system" fn free_fades(
    environment: *mut RawEnvironment,
    _library: Reference,
    fades: i64,
) {
    // SAFETY: As in `forget`. `CoreFades` never uses the address again.
    unsafe {
        call(environment, |_| {
            free::<ViewFades>(fades);
            Ok(())
        });
    }
}

/// Returns what fades in, as [`Document::fades`] describes it.
unsafe extern "system" fn fades(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    fades: i64,
    top: i32,
    bottom: i32,
    now: f64,
) -> Reference {
    // SAFETY: As in `forget`, and `CoreDocument` passes a document that it has not freed and that no
    // other call uses.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                let heights = f64::from(top)..f64::from(bottom);
                environment.byte_array(&document.fades(borrow(fades), heights, now))
            })
        })
    }
}

/// Lets go of the lines that a document keeps for the fades, and keeps none of its next layouts.
unsafe extern "system" fn forget_layouts(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `fades`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                if let Some(shown) = &mut document.shown {
                    shown.elements.forget_recent();
                }
                Ok(())
            })
        });
    }
}
