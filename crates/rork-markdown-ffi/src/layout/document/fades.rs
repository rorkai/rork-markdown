//! The exports that tell a view how the content that a document gains fades in.

use std::cell::RefCell;
use std::mem::{self, MaybeUninit};
use std::ops::Range;
use std::ptr;
use std::sync::Arc;

use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::document::{
    DocumentLayout, FADE_DURATION, FadeArea, Fades, FadingLine, FadingLines, FadingTexts,
    FragmentId,
};
use rork_markdown_layout::element_layout::ElementLayouts;

use super::super::host::{Drawn, Fragment, Platform};
use super::places::are_heights;
use super::{RmdDocumentLayout, RmdFragmentId, State, write};
use crate::layout::{outputs, write as write_all};
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RMD_RECURSIVE_CALL, RmdStatus, clear,
    guarded, panic_if_selected,
};

/// The time in seconds that content takes to fade in.
pub const RMD_FADE_DURATION: f64 = 0.25_f64;

const _: () = assert!(RMD_FADE_DURATION.to_bits() == FADE_DURATION.to_bits());

/// What `rmd_fades_start` looks for.
pub type RmdFadingKind = u32;

/// A block, by its id.
pub const RMD_FADING_BLOCK: RmdFadingKind = 0_u32;

/// A formula, by the UTF-16 offset in the source where its record starts.
pub const RMD_FADING_FORMULA: RmdFadingKind = 1_u32;

/// An image, by the UTF-16 offset in the source where its record starts.
pub const RMD_FADING_IMAGE: RmdFadingKind = 2_u32;

/// How the content that a document gained fades in for one view.
///
/// Create one for each view with `rmd_fades_create` and free it with `rmd_fades_free`. One thread at
/// a time can use it, which is that of the document. The core has no clock. All times count in
/// seconds from one moment, which the view chooses.
#[derive(Debug, Default)]
pub struct RmdFades {
    fades: RefCell<Fades>,
}

/// What `rmd_fades_update` changed.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdFadesUpdate {
    /// When the last word has faded in, or negative infinity when nothing fades in.
    pub end: f64,
    /// Whether earlier content that still fades in shows at once now, because the document has
    /// another text.
    pub is_replaced: bool,
}

/// A part of a fragment that fades in, in points from the top left corner of the fragment.
///
/// It can reach far past the fragment on each side.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RmdFadeArea {
    /// The left edge.
    pub left: f64,
    /// The top.
    pub top: f64,
    /// The right edge.
    pub right: f64,
    /// The bottom.
    pub bottom: f64,
    /// When the part starts to fade in.
    pub start: f64,
}

impl From<&FadeArea> for RmdFadeArea {
    fn from(area: &FadeArea) -> Self {
        Self {
            left: area.frame.left,
            top: area.frame.top,
            right: area.frame.right,
            bottom: area.frame.bottom,
            start: area.start,
        }
    }
}

/// Creates the fades of a view that shows no document yet.
///
/// On `RMD_OK`, `*out_fades` holds fades that the caller owns and frees with `rmd_fades_free`. The
/// call returns `RMD_INVALID_ARGUMENT` when `out_fades` is null. Any other status than `RMD_OK` leaves
/// `*out_fades` null.
///
/// # Safety
///
/// `out_fades` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_fades_create(
    out_fades: Option<&mut MaybeUninit<*mut RmdFades>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_fades) = clear(out_fades, ptr::null_mut()) else {
            return RMD_INVALID_ARGUMENT;
        };
        panic_if_selected(Function::FadesCreate);
        *out_fades = Box::into_raw(Box::default());
        RMD_OK
    })
}

/// Frees the fades of a view and sets the caller's pointer to null.
///
/// A null `fades` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. During another call on the fades, such as from a callback of the document, the
/// call returns `RMD_RECURSIVE_CALL` and leaves the fades and the pointer as they are.
///
/// # Safety
///
/// `fades` is null or points to a null pointer or to fades from `rmd_fades_create` that no other
/// thread uses and nothing else frees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_fades_free(fades: Option<&mut *mut RmdFades>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = fades else {
            return RMD_INVALID_ARGUMENT;
        };
        // SAFETY: The caller guarantees that the pointer is null or from this library and that
        // nothing has freed the fades. A call that runs now has only a shared reference too.
        let fades = unsafe { slot.as_ref() };
        if fades.is_some_and(|fades| fades.fades.try_borrow_mut().is_err()) {
            return RMD_RECURSIVE_CALL;
        }
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that the pointer is from this library and that nothing
            // else frees the fades, and no call on them runs.
            let _freed = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::FadesFree);
        }
        RMD_OK
    })
}

/// Finds the content that a document gained since the last call, and schedules its fade.
///
/// The view calls it after each change of the document and before it draws the change. `start` and
/// `end` are the heights in the document that the view draws, and `now` is the time. The first call
/// for a document only notes where its text ends, unless the document is still empty. Content that
/// arrives outside the heights does not fade in. Without any heights, the view shows nothing of the
/// document, and all of its text counts as shown once it comes back.
///
/// The call returns `RMD_INVALID_ARGUMENT` for a null argument and for a height or a time that is
/// not a number, `RMD_RECURSIVE_CALL` while a call on the document or the fades runs, and
/// `RMD_POISONED` when an earlier call on the document panicked. With any other status than `RMD_OK`,
/// nothing fades in.
///
/// # Safety
///
/// `fades` is null or fades from `rmd_fades_create`, and `document` is null or a layout from
/// `rmd_document_layout_create`. No other thread uses either of them. `out_update` is null or points
/// to aligned storage for an update, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_fades_update(
    fades: Option<&RmdFades>,
    document: Option<&RmdDocumentLayout>,
    start: f64,
    end: f64,
    now: f64,
    out_update: Option<&mut MaybeUninit<RmdFadesUpdate>>,
) -> RmdStatus {
    let nothing = RmdFadesUpdate {
        end: f64::NEG_INFINITY,
        is_replaced: false,
    };
    let is_valid = are_heights(start, end) && !now.is_nan();
    let fades = fades.filter(|_| is_valid);
    ask(
        Function::FadesUpdate,
        fades,
        document,
        out_update,
        nothing,
        |fades, state| {
            let mut texts = Texts::new(state);
            let is_replaced = fades.update(&state.layout, start..end, &mut texts, now);
            RmdFadesUpdate {
                end: fades.end().unwrap_or(f64::NEG_INFINITY),
                is_replaced,
            }
        },
    )
}

/// Shows everything that still fades in, and forgets what the view has shown.
///
/// A view calls it when it stops showing its document. The call returns `RMD_INVALID_ARGUMENT` when
/// `fades` is null and `RMD_RECURSIVE_CALL` while another call on the fades runs.
///
/// # Safety
///
/// `fades` is null or fades from `rmd_fades_create` that no other thread uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_fades_forget(fades: Option<&RmdFades>) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(fades) = fades else {
            return RMD_INVALID_ARGUMENT;
        };
        let Ok(mut fades) = fades.fades.try_borrow_mut() else {
            return RMD_RECURSIVE_CALL;
        };
        panic_if_selected(Function::FadesForget);
        fades.forget();
        RMD_OK
    })
}

/// Gives when a card, a view of the host, the background of a block, a formula with a card of its own
/// or an image starts to fade in.
///
/// `*out_start` is negative infinity when it shows at once, and with any other status than `RMD_OK`.
/// `id` names it as `kind` tells. The call returns the same statuses as `rmd_fades_update`, and
/// `RMD_INVALID_ARGUMENT` for a kind that the core does not know.
///
/// # Safety
///
/// As for `rmd_fades_update`. `out_start` is null or points to aligned storage for a number, which may
/// be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_fades_start(
    fades: Option<&RmdFades>,
    document: Option<&RmdDocumentLayout>,
    kind: RmdFadingKind,
    id: u64,
    now: f64,
    out_start: Option<&mut MaybeUninit<f64>>,
) -> RmdStatus {
    let is_valid = kind <= RMD_FADING_IMAGE && !now.is_nan();
    let fades = fades.filter(|_| is_valid);
    ask(
        Function::FadesStart,
        fades,
        document,
        out_start,
        f64::NEG_INFINITY,
        |fades, state| {
            let offset = u32::try_from(id).unwrap_or(u32::MAX);
            let start = match kind {
                RMD_FADING_BLOCK => fades.start_of_block(&state.layout, id, now),
                RMD_FADING_FORMULA => fades.start_of_formula(offset, now),
                _ => fades.start_of_image(offset, now),
            };
            start.unwrap_or(f64::NEG_INFINITY)
        },
    )
}

/// Gives the parts of a fragment that fade in.
///
/// A fragment that is new fades in with its first word, except for the words that start later.
/// `*out_rest` is when everything outside the parts starts to fade in, or negative infinity when it
/// shows. What starts together with the card of the fragment fades in with the card, so it gives no
/// part. The parts lie on the lines between `start` and `end`, which are heights in the document.
///
/// The call writes up to `capacity` parts to `out_areas` and sets `*out_count` to the number of parts,
/// which can exceed `capacity`. A caller whose array was too small calls again with a larger one.
/// `out_areas` may be null when `capacity` is 0. The call returns the same statuses as
/// `rmd_fades_update`, and `RMD_INVALID_ARGUMENT` when `out_areas` is null with a nonzero capacity. With
/// any other status than `RMD_OK`, the whole fragment shows.
///
/// # Safety
///
/// As for `rmd_fades_update`. `out_areas` points to `capacity` writable, aligned parts that nothing
/// else uses during the call, unless `capacity` is 0. `out_rest` and `out_count` are null or point to
/// aligned storage for a number, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_fades_areas(
    fades: Option<&RmdFades>,
    document: Option<&RmdDocumentLayout>,
    fragment: RmdFragmentId,
    start: f64,
    end: f64,
    now: f64,
    out_areas: *mut RmdFadeArea,
    capacity: usize,
    out_rest: Option<&mut MaybeUninit<f64>>,
    out_count: Option<&mut MaybeUninit<usize>>,
) -> RmdStatus {
    // SAFETY: The caller guarantees that `out_areas` points to `capacity` writable values that nothing
    // else uses during the call, unless `capacity` is 0.
    let out_areas = unsafe { outputs(out_areas, capacity) };
    let out_rest = clear(out_rest, f64::NEG_INFINITY);
    let is_valid = are_heights(start, end) && !now.is_nan();
    let (Some(out_areas), Some(out_rest), true) = (out_areas, out_rest, is_valid) else {
        clear(out_count, 0);
        return RMD_INVALID_ARGUMENT;
    };
    ask(
        Function::FadesAreas,
        fades,
        document,
        out_count,
        0,
        |fades, state| {
            let mut texts = Texts::new(state);
            let found = fades.areas(
                &state.layout,
                fragment.into(),
                &(start..end),
                &mut texts,
                now,
            );
            *out_rest = found.rest.unwrap_or(f64::NEG_INFINITY);
            write_all(found.areas.iter().map(RmdFadeArea::from), out_areas)
        },
    )
}

/// Asks the fades about a document and writes the answer, or `empty` when the call fails.
fn ask<T: Copy>(
    function: Function,
    fades: Option<&RmdFades>,
    document: Option<&RmdDocumentLayout>,
    out: Option<&mut MaybeUninit<T>>,
    empty: T,
    work: impl FnOnce(&mut Fades, &State) -> T,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out = clear(out, empty);
        let (Some(fades), Some(document), Some(out)) = (fades, document, out) else {
            return RMD_INVALID_ARGUMENT;
        };
        let Ok(mut fades) = fades.fades.try_borrow_mut() else {
            return RMD_RECURSIVE_CALL;
        };
        let answer = document.ask(function, |state| work(&mut fades, state));
        if answer.is_err() {
            fades.forget();
        }
        write(answer, out)
    })
}

/// The texts of a document that new words fade into, with the lines that the host shows.
struct Texts<'a> {
    layout: &'a DocumentLayout<Fragment>,
    platform: Platform<'a>,
}

impl<'a> Texts<'a> {
    fn new(state: &'a State) -> Self {
        Self {
            layout: &state.layout,
            platform: state.platform(),
        }
    }

    fn drawn(&self, id: FragmentId) -> Option<&Arc<Drawn>> {
        let fragment = self.layout.fragment(id)?.fragment;
        Some(fragment.value.as_ref()?.drawn())
    }
}

impl FadingTexts for Texts<'_> {
    fn text(&mut self, id: FragmentId) -> Option<Arc<BlockText>> {
        let drawn = Arc::clone(self.drawn(id)?);
        let element = self.layout.element(id)?;
        let style = self.layout.style_of_block(&self.layout.block(id.block)?);
        let width = self.layout.width();
        let mut layouts = ElementLayouts::new(&mut self.platform);
        let text = layouts.text_at(id, element, style, width, drawn.simplification)?;
        (text.text.len() == drawn.text_length).then(|| Arc::new(text))
    }

    fn lines(&mut self, id: FragmentId) -> Option<Arc<dyn FadingLines>> {
        let drawn = Arc::clone(self.drawn(id)?);
        Some(drawn)
    }
}

impl FadingLines for Drawn {
    fn count(&self) -> usize {
        self.lines.len()
    }

    fn line(&self, index: usize) -> FadingLine {
        let line = &self.lines[index];
        let (top, bottom) = if line.held.start < line.held.end {
            (line.held.start, line.held.end)
        } else {
            (line.top, line.top + line.height)
        };
        FadingLine {
            text_start: line.text_start,
            top,
            bottom,
        }
    }

    fn clusters(&self, index: usize) -> Vec<(Range<u32>, Range<f64>)> {
        let line = &self.lines[index];
        let Some(paragraph) = self.paragraphs.get(line.paragraph as usize) else {
            return Vec::new();
        };
        let start = paragraph.text_start;
        let clusters = paragraph.clusters(line.line_group as usize, line.line as usize);
        clusters
            .into_iter()
            .map(|cluster| {
                let left = f64::from(cluster.start.min(cluster.end)) + line.x_offset;
                let right = f64::from(cluster.start.max(cluster.end)) + line.x_offset;
                let text = start + cluster.text.start..start + cluster.text.end;
                (text, left..right)
            })
            .collect()
    }
}
