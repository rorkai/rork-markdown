//! The exports that decide whether a reader follows the end of a scroll view, and move them there.

use std::cell::{Cell, RefCell};
use std::mem::{self, MaybeUninit};
use std::panic::{self, AssertUnwindSafe};
use std::ptr;

use rork_markdown_layout::end_follower::{EndDistance, EndFollower, ScrollEvent, Units};

use super::document::write;
use crate::{
    Function, RMD_INVALID_ARGUMENT, RMD_OK, RMD_PANIC, RMD_POISONED, RMD_RECURSIVE_CALL, RmdStatus,
    clear, discard, guarded, panic_if_selected,
};

/// Decides whether the reader of one scroll view follows the end of its content, and how the content
/// moves there.
///
/// The host tells it what happens in the scroll view with `rmd_end_follower_handle`, and asks it in
/// each frame with `rmd_end_follower_step` how far to scroll. It knows no offset and no views, only
/// the distance to the end, so it works for each kind of scroll view. Create one with
/// `rmd_end_follower_create` and free it with `rmd_end_follower_free`. Its calls may run on any
/// thread, but only one at a time.
#[derive(Debug)]
pub struct RmdEndFollower {
    follower: RefCell<EndFollower>,
    is_poisoned: Cell<bool>,
}

/// How far the end of the content is below what a scroll view shows.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RmdEndDistance {
    /// The height in points from the lower edge of the part that no bar covers down to the end, or 0
    /// when the content ends in that part.
    pub height: f64,
    /// How much of that height the scroll view can scroll in this frame, which is less while a row below
    /// opens.
    pub reachable_height: f64,
    /// Whether that height is final, which it is not while it holds estimates or while more content
    /// without a layout lies below it.
    pub is_exact: bool,
}

/// Something that happens in a scroll view.
pub type RmdScrollEvent = u8;

/// A finger came down on the scroll view.
pub const RMD_SCROLL_EVENT_TOUCHED: RmdScrollEvent = 0_u8;

/// The last finger lifted.
pub const RMD_SCROLL_EVENT_LET_GO: RmdScrollEvent = 1_u8;

/// The reader or the app scrolled by a distance. A scroll that the follower asked for does not count.
pub const RMD_SCROLL_EVENT_SCROLLED: RmdScrollEvent = 2_u8;

/// The scroll view moved on by itself by a distance, as after a drag or in a scroll that the app
/// animates.
pub const RMD_SCROLL_EVENT_FLUNG: RmdScrollEvent = 3_u8;

/// A text grew, or a new row shows a text that is still open.
pub const RMD_SCROLL_EVENT_TEXT_GREW: RmdScrollEvent = 4_u8;

/// A text that had grown is finished.
pub const RMD_SCROLL_EVENT_TEXT_FINISHED: RmdScrollEvent = 5_u8;

/// The reader selected text. A line that a screen reader reads counts as selected.
pub const RMD_SCROLL_EVENT_TEXT_SELECTED: RmdScrollEvent = 6_u8;

/// No text is selected anymore.
pub const RMD_SCROLL_EVENT_SELECTION_ENDED: RmdScrollEvent = 7_u8;

/// Another document took the place of the one that the reader saw.
pub const RMD_SCROLL_EVENT_DOCUMENT_REPLACED: RmdScrollEvent = 8_u8;

/// The scroll view got another size, or its rows took new heights for it.
pub const RMD_SCROLL_EVENT_RESIZED: RmdScrollEvent = 9_u8;

/// The reader opened a row that stays in place, and what it shows takes the end off the screen.
pub const RMD_SCROLL_EVENT_ROW_OPENED: RmdScrollEvent = 10_u8;
/// The app scrolls to the end for the reader, who follows it from then on, also if they selected text
/// before. The content glides there, but from far away only over the last two screens.
pub const RMD_SCROLL_EVENT_SENT_TO_END: RmdScrollEvent = 11_u8;

/// Creates a follower for a scroll view that nobody has seen yet.
///
/// All lengths of the follower are in points. `pixel` is the shortest length by which the scroll view
/// can scroll, such as a third of a point on a screen with a scale of 3.
///
/// On `RMD_OK`, `*out_follower` holds a follower that the caller owns and frees with
/// `rmd_end_follower_free`. The call returns `RMD_INVALID_ARGUMENT` when `out_follower` is null and
/// when `pixel` is not a finite number larger than 0. Any other status than `RMD_OK` leaves
/// `*out_follower` null.
///
/// # Safety
///
/// `out_follower` is null or points to aligned storage for a pointer, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_create(
    pixel: f64,
    out_follower: Option<&mut MaybeUninit<*mut RmdEndFollower>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(out_follower) = clear(out_follower, ptr::null_mut()) else {
            return RMD_INVALID_ARGUMENT;
        };
        if !pixel.is_finite() || pixel <= 0.0 {
            return RMD_INVALID_ARGUMENT;
        }
        panic_if_selected(Function::EndFollowerCreate);
        *out_follower = Box::into_raw(Box::new(RmdEndFollower {
            follower: RefCell::new(EndFollower::new(Units { point: 1.0, pixel })),
            is_poisoned: Cell::new(false),
        }));
        RMD_OK
    })
}

/// Frees a follower and sets the caller's pointer to null.
///
/// A null `follower` returns `RMD_INVALID_ARGUMENT`, and a pointer to a null pointer does nothing and
/// returns `RMD_OK`. If freeing it panics, the call returns `RMD_PANIC` and the pointer is null
/// anyway.
///
/// # Safety
///
/// `follower` is null or points to a null pointer or to a follower from `rmd_end_follower_create`
/// that no other thread uses and nothing else frees.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_free(
    follower: Option<&mut *mut RmdEndFollower>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(slot) = follower else {
            return RMD_INVALID_ARGUMENT;
        };
        let raw = mem::replace(slot, ptr::null_mut());
        if !raw.is_null() {
            // SAFETY: The caller guarantees that the pointer is from this library and that nothing
            // else uses or frees the follower.
            let _freed = unsafe { Box::from_raw(raw) };
            panic_if_selected(Function::EndFollowerFree);
        }
        RMD_OK
    })
}

/// Sets whether the content glides to the end, which a new follower does, or goes there at once for a
/// reader who turned animations off.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `follower` is null and `RMD_POISONED` after a panic.
///
/// # Safety
///
/// `follower` is null or a follower from `rmd_end_follower_create` that no other thread uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_set_glides(
    follower: Option<&RmdEndFollower>,
    glides: bool,
) -> RmdStatus {
    record(Function::EndFollowerSetGlides, follower, |follower| {
        follower.set_glides(glides);
    })
}

/// Notes what happened in the scroll view.
///
/// The host reports the events of a frame before it calls `rmd_end_follower_step`, and asks for a
/// frame if `rmd_end_follower_needs_frame` gives true afterwards. `distance` counts only for the two
/// events with one. It is positive for a scroll down.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `follower` is null, when `event` is not an
/// `RmdScrollEvent` and when `distance` is not a finite number. It returns `RMD_POISONED` after a
/// panic.
///
/// # Safety
///
/// As for `rmd_end_follower_set_glides`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_handle(
    follower: Option<&RmdEndFollower>,
    event: RmdScrollEvent,
    distance: f64,
) -> RmdStatus {
    let Some(event) = event_of(event, distance) else {
        return RMD_INVALID_ARGUMENT;
    };
    record(Function::EndFollowerHandle, follower, |follower| {
        follower.handle(event);
    })
}

/// Takes the reader to the end in the next step, as when the app opens a list there.
///
/// The call returns the same statuses as `rmd_end_follower_set_glides`.
///
/// # Safety
///
/// As for `rmd_end_follower_set_glides`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_return_to_end(
    follower: Option<&RmdEndFollower>,
) -> RmdStatus {
    record(
        Function::EndFollowerReturnToEnd,
        follower,
        EndFollower::return_to_end,
    )
}

/// Gives how far the host scrolls down in this frame, which is a whole number of pixels.
///
/// The host calls it in every frame that it draws, after it laid out the content, and scrolls before
/// the frame shows. `end` is the distance to the end in this frame, `height` is the height of the part
/// that no bar covers, and `seconds` is the time since the frame of the call before. The distance can
/// be more than is left to an end that is not exact, and the host then scrolls as far as its content
/// goes.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `follower` or `out_distance` is null and when a number
/// is not finite, and `RMD_POISONED` after a panic. Any other status than `RMD_OK` leaves
/// `*out_distance` at 0.
///
/// # Safety
///
/// `follower` is as for `rmd_end_follower_set_glides`. `out_distance` is null or points to aligned
/// storage for a `double`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_step(
    follower: Option<&RmdEndFollower>,
    end: RmdEndDistance,
    height: f64,
    seconds: f64,
    out_distance: Option<&mut MaybeUninit<f64>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_distance = clear(out_distance, 0.0);
        let (Some(follower), Some(out_distance)) = (follower, out_distance) else {
            return RMD_INVALID_ARGUMENT;
        };
        if ![end.height, end.reachable_height, height, seconds]
            .iter()
            .all(|number| number.is_finite())
        {
            return RMD_INVALID_ARGUMENT;
        }
        let end = EndDistance {
            height: end.height,
            reachable_height: end.reachable_height,
            is_exact: end.is_exact,
        };
        write(
            follower.run(Function::EndFollowerStep, |follower| {
                follower.step(end, height, seconds)
            }),
            out_distance,
        )
    })
}

/// Gives how far the host scrolls in this frame on the way to an item that the app scrolls to, which is
/// a whole number of pixels.
///
/// The content moves as it does to the end. It glides over the last two screens, and goes there at once
/// from farther away or for a reader who turned animations off. The host reports the start with
/// `RMD_SCROLL_EVENT_ROW_OPENED`, and calls this in each frame before `rmd_end_follower_step` until it is
/// there. After a touch or another scroll, the next call starts from rest.
///
/// `distance` is how far down the item is in this frame, or a negative distance up, and so is
/// `*out_distance`. `height` and `seconds` are those of `rmd_end_follower_step`.
///
/// The call returns the same statuses as `rmd_end_follower_step`. Any other status than `RMD_OK` leaves
/// `*out_distance` at 0.
///
/// # Safety
///
/// As for `rmd_end_follower_step`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_step_to_item(
    follower: Option<&RmdEndFollower>,
    distance: f64,
    height: f64,
    seconds: f64,
    out_distance: Option<&mut MaybeUninit<f64>>,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_distance = clear(out_distance, 0.0);
        let (Some(follower), Some(out_distance)) = (follower, out_distance) else {
            return RMD_INVALID_ARGUMENT;
        };
        if ![distance, height, seconds]
            .iter()
            .all(|number| number.is_finite())
        {
            return RMD_INVALID_ARGUMENT;
        }
        write(
            follower.run(Function::EndFollowerStepToItem, |follower| {
                follower.step_to_item(distance, height, seconds)
            }),
            out_distance,
        )
    })
}

/// Gives whether the reader follows the end, so that they are there again in a view of another size.
///
/// The call returns `RMD_INVALID_ARGUMENT` when `follower` or `out_follows_end` is null and
/// `RMD_POISONED` after a panic. Any other status than `RMD_OK` leaves `*out_follows_end` false.
///
/// # Safety
///
/// `follower` is as for `rmd_end_follower_set_glides`. `out_follows_end` is null or points to storage
/// for a `bool`, which may be uninitialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_follows_end(
    follower: Option<&RmdEndFollower>,
    out_follows_end: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    read(
        Function::EndFollowerFollowsEnd,
        follower,
        out_follows_end,
        EndFollower::follows_end,
    )
}

/// Gives whether other content than text moves the reader with the end too, because a text still grows
/// or has grown since the last touch.
///
/// The call returns the same statuses as `rmd_end_follower_follows_end`, and leaves
/// `*out_follows_other_content` false in the same cases.
///
/// # Safety
///
/// As for `rmd_end_follower_follows_end`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_follows_other_content(
    follower: Option<&RmdEndFollower>,
    out_follows_other_content: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    read(
        Function::EndFollowerFollowsOtherContent,
        follower,
        out_follows_other_content,
        EndFollower::follows_other_content,
    )
}

/// Gives whether the reader stays at the end while rows take other heights in the same frame, as after
/// a step to an end that was not exact.
///
/// The host then scrolls to the new end once more before it draws the frame. The call returns the same
/// statuses as `rmd_end_follower_follows_end`, and leaves `*out_stays_at_end` false in the same cases.
///
/// # Safety
///
/// As for `rmd_end_follower_follows_end`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_stays_at_end(
    follower: Option<&RmdEndFollower>,
    out_stays_at_end: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    read(
        Function::EndFollowerStaysAtEnd,
        follower,
        out_stays_at_end,
        EndFollower::stays_at_end,
    )
}

/// Gives whether the host has to draw another frame, because the content still moves or a text grew
/// since the latest step.
///
/// The call returns the same statuses as `rmd_end_follower_follows_end`, and leaves
/// `*out_needs_frame` false in the same cases.
///
/// # Safety
///
/// As for `rmd_end_follower_follows_end`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rmd_end_follower_needs_frame(
    follower: Option<&RmdEndFollower>,
    out_needs_frame: Option<&mut MaybeUninit<bool>>,
) -> RmdStatus {
    read(
        Function::EndFollowerNeedsFrame,
        follower,
        out_needs_frame,
        EndFollower::needs_frame,
    )
}

fn event_of(event: RmdScrollEvent, distance: f64) -> Option<ScrollEvent> {
    Some(match event {
        RMD_SCROLL_EVENT_TOUCHED => ScrollEvent::Touched,
        RMD_SCROLL_EVENT_LET_GO => ScrollEvent::LetGo,
        RMD_SCROLL_EVENT_SCROLLED if distance.is_finite() => ScrollEvent::Scrolled(distance),
        RMD_SCROLL_EVENT_FLUNG if distance.is_finite() => ScrollEvent::Flung(distance),
        RMD_SCROLL_EVENT_TEXT_GREW => ScrollEvent::TextGrew,
        RMD_SCROLL_EVENT_TEXT_FINISHED => ScrollEvent::TextFinished,
        RMD_SCROLL_EVENT_TEXT_SELECTED => ScrollEvent::TextSelected(true),
        RMD_SCROLL_EVENT_SELECTION_ENDED => ScrollEvent::TextSelected(false),
        RMD_SCROLL_EVENT_DOCUMENT_REPLACED => ScrollEvent::DocumentReplaced,
        RMD_SCROLL_EVENT_RESIZED => ScrollEvent::Resized,
        RMD_SCROLL_EVENT_ROW_OPENED => ScrollEvent::RowOpened,
        RMD_SCROLL_EVENT_SENT_TO_END => ScrollEvent::SentToEnd,
        _ => return None,
    })
}

impl RmdEndFollower {
    /// Runs work on the follower, unless a call runs or an earlier one panicked.
    ///
    /// The follower is poisoned if the work panics.
    fn run<T>(
        &self,
        function: Function,
        work: impl FnOnce(&mut EndFollower) -> T,
    ) -> Result<T, RmdStatus> {
        if self.is_poisoned.get() {
            return Err(RMD_POISONED);
        }
        let Ok(mut follower) = self.follower.try_borrow_mut() else {
            return Err(RMD_RECURSIVE_CALL);
        };
        let result = panic::catch_unwind(AssertUnwindSafe(|| {
            panic_if_selected(function);
            work(&mut follower)
        }));
        result.map_err(|payload| {
            self.is_poisoned.set(true);
            discard(payload);
            RMD_PANIC
        })
    }
}

fn record(
    function: Function,
    follower: Option<&RmdEndFollower>,
    work: impl FnOnce(&mut EndFollower),
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let Some(follower) = follower else {
            return RMD_INVALID_ARGUMENT;
        };
        follower.run(function, work).err().unwrap_or(RMD_OK)
    })
}

fn read(
    function: Function,
    follower: Option<&RmdEndFollower>,
    out_value: Option<&mut MaybeUninit<bool>>,
    work: impl FnOnce(&EndFollower) -> bool,
) -> RmdStatus {
    guarded(RMD_PANIC, || {
        let out_value = clear(out_value, false);
        let (Some(follower), Some(out_value)) = (follower, out_value) else {
            return RMD_INVALID_ARGUMENT;
        };
        write(follower.run(function, |follower| work(follower)), out_value)
    })
}
