//! The functions behind the Kotlin class `EndFollower`, which count in whole pixels.

use rork_markdown_layout::end_follower::{EndDistance, EndFollower, ScrollEvent, Units};

use crate::drawing::whole;
use crate::jni::{NativeMethod, RawEnvironment, Reference};
use crate::{Failure, borrow, call, free, give};

/// Returns the functions that `CoreLibrary` declares for a follower.
pub fn functions() -> [NativeMethod; 8] {
    [
        NativeMethod::new(c"endFollowerCreate", c"(F)J", create as *const _),
        NativeMethod::new(c"endFollowerSetGlides", c"(JZ)V", set_glides as *const _),
        NativeMethod::new(c"endFollowerHandle", c"(JII)V", handle as *const _),
        NativeMethod::new(c"endFollowerStep", c"(JIZIF)I", step as *const _),
        NativeMethod::new(c"endFollowerNeedsFrame", c"(J)Z", needs_frame as *const _),
        NativeMethod::new(c"endFollowerFollowsEnd", c"(J)Z", follows_end as *const _),
        NativeMethod::new(
            c"endFollowerReturnToEnd",
            c"(J)V",
            return_to_end as *const _,
        ),
        NativeMethod::new(c"endFollowerFree", c"(J)V", free_follower as *const _),
    ]
}

/// Returns the event for its place in the Kotlin enumeration `ScrollEvent`.
fn event(kind: i32, distance: i32) -> Option<ScrollEvent> {
    Some(match kind {
        0 => ScrollEvent::Touched,
        1 => ScrollEvent::LetGo,
        2 => ScrollEvent::Scrolled(f64::from(distance)),
        3 => ScrollEvent::Flung(f64::from(distance)),
        4 => ScrollEvent::TextGrew,
        5 => ScrollEvent::TextFinished,
        6 => ScrollEvent::TextSelected(true),
        7 => ScrollEvent::TextSelected(false),
        8 => ScrollEvent::DocumentReplaced,
        9 => ScrollEvent::Resized,
        _ => return None,
    })
}

unsafe extern "system" fn create(
    environment: *mut RawEnvironment,
    _library: Reference,
    density: f32,
) -> i64 {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe {
        call(environment, |_| {
            Ok(give(EndFollower::new(Units {
                point: f64::from(density),
                pixel: 1.0,
            })))
        })
    }
}

unsafe extern "system" fn set_glides(
    environment: *mut RawEnvironment,
    _library: Reference,
    follower: i64,
    glides: u8,
) {
    // SAFETY: The virtual machine passes the environment of the thread, and `EndFollower` a follower
    // that it has not freed and that no other call uses.
    unsafe {
        call(environment, |_| {
            borrow::<EndFollower>(follower).set_glides(glides != 0);
            Ok(())
        });
    }
}

unsafe extern "system" fn handle(
    environment: *mut RawEnvironment,
    _library: Reference,
    follower: i64,
    kind: i32,
    distance: i32,
) {
    // SAFETY: As in `set_glides`.
    unsafe {
        call(environment, |_| {
            let event = event(kind, distance)
                .ok_or_else(|| Failure::IllegalArgument(format!("There is no event {kind}.")))?;
            borrow::<EndFollower>(follower).handle(event);
            Ok(())
        });
    }
}

unsafe extern "system" fn step(
    environment: *mut RawEnvironment,
    _library: Reference,
    follower: i64,
    distance: i32,
    is_exact: u8,
    height: i32,
    seconds: f32,
) -> i32 {
    // SAFETY: As in `set_glides`.
    unsafe {
        call(environment, |_| {
            let end = EndDistance {
                is_exact: is_exact != 0,
                ..EndDistance::exact(f64::from(distance))
            };
            let step =
                borrow::<EndFollower>(follower).step(end, f64::from(height), f64::from(seconds));
            Ok(whole(step))
        })
    }
}

unsafe extern "system" fn needs_frame(
    environment: *mut RawEnvironment,
    _library: Reference,
    follower: i64,
) -> bool {
    // SAFETY: As in `set_glides`.
    unsafe {
        call(environment, |_| {
            Ok(borrow::<EndFollower>(follower).needs_frame())
        })
    }
}

unsafe extern "system" fn follows_end(
    environment: *mut RawEnvironment,
    _library: Reference,
    follower: i64,
) -> bool {
    // SAFETY: As in `set_glides`.
    unsafe {
        call(environment, |_| {
            Ok(borrow::<EndFollower>(follower).follows_end())
        })
    }
}

unsafe extern "system" fn return_to_end(
    environment: *mut RawEnvironment,
    _library: Reference,
    follower: i64,
) {
    // SAFETY: As in `set_glides`.
    unsafe {
        call(environment, |_| {
            borrow::<EndFollower>(follower).return_to_end();
            Ok(())
        });
    }
}

unsafe extern "system" fn free_follower(
    environment: *mut RawEnvironment,
    _library: Reference,
    follower: i64,
) {
    // SAFETY: As in `set_glides`. `EndFollower` never uses the address again.
    unsafe {
        call(environment, |_| {
            free::<EndFollower>(follower);
            Ok(())
        });
    }
}
