//! Tests that follow the end of a scroll view through the exports.

use std::mem::MaybeUninit;
use std::ptr;

use crate::{
    RMD_INVALID_ARGUMENT, RMD_OK, RMD_SCROLL_EVENT_ROW_OPENED, RMD_SCROLL_EVENT_SCROLLED,
    RMD_SCROLL_EVENT_TEXT_GREW, RMD_SCROLL_EVENT_TOUCHED, RmdEndDistance, RmdEndFollower,
    RmdScrollEvent, RmdStatus, rmd_end_follower_create, rmd_end_follower_follows_end,
    rmd_end_follower_follows_other_content, rmd_end_follower_free, rmd_end_follower_handle,
    rmd_end_follower_needs_frame, rmd_end_follower_return_to_end, rmd_end_follower_set_glides,
    rmd_end_follower_stays_at_end, rmd_end_follower_step, rmd_end_follower_step_to_item,
};

const PIXEL: f64 = 1.0 / 3.0;

struct Follower(*mut RmdEndFollower);

impl Follower {
    fn new() -> Self {
        let mut follower = MaybeUninit::uninit();
        // SAFETY: The output points to storage, which the call writes.
        unsafe {
            assert_eq!(rmd_end_follower_create(PIXEL, Some(&mut follower)), RMD_OK);
            Self(follower.assume_init())
        }
    }

    fn follower(&self) -> Option<&RmdEndFollower> {
        // SAFETY: The pointer is from this library, and only `drop` frees it.
        unsafe { self.0.as_ref() }
    }

    fn handle(&self, event: RmdScrollEvent, distance: f64) -> RmdStatus {
        // SAFETY: The follower is from this library.
        unsafe { rmd_end_follower_handle(self.follower(), event, distance) }
    }

    fn step(&self, height: f64) -> f64 {
        let end = RmdEndDistance {
            height,
            reachable_height: height,
            is_exact: true,
        };
        let mut distance = MaybeUninit::uninit();
        // SAFETY: The follower is from this library, and the output points to storage.
        unsafe {
            let status =
                rmd_end_follower_step(self.follower(), end, 600.0, 1.0 / 60.0, Some(&mut distance));
            assert_eq!(status, RMD_OK);
            distance.assume_init()
        }
    }

    fn is(
        &self,
        question: unsafe extern "C" fn(
            Option<&RmdEndFollower>,
            Option<&mut MaybeUninit<bool>>,
        ) -> RmdStatus,
    ) -> bool {
        let mut answer = MaybeUninit::uninit();
        // SAFETY: The follower is from this library, and the output points to storage.
        unsafe {
            assert_eq!(question(self.follower(), Some(&mut answer)), RMD_OK);
            answer.assume_init()
        }
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        // SAFETY: The pointer is from this library, and nothing uses it afterwards.
        unsafe {
            assert_eq!(rmd_end_follower_free(Some(&mut self.0)), RMD_OK);
            assert_eq!(rmd_end_follower_free(Some(&mut self.0)), RMD_OK);
        }
        assert!(self.0.is_null());
    }
}

#[test]
fn a_follower_takes_the_reader_to_the_end_in_whole_pixels() {
    let follower = Follower::new();
    assert_eq!(follower.step(0.0).to_bits(), 0);
    assert_eq!(follower.handle(RMD_SCROLL_EVENT_TEXT_GREW, 0.0), RMD_OK);
    assert!(follower.is(rmd_end_follower_needs_frame));
    let mut left = 60.0;
    while follower.is(rmd_end_follower_needs_frame) {
        let step = follower.step(left);
        let pixels = step / PIXEL;
        assert!((pixels - pixels.round()).abs() < 1e-6, "{step}");
        left -= step;
    }
    assert!(left.abs() < 1e-6, "{left}");
    assert!(follower.is(rmd_end_follower_follows_end));

    assert!(follower.is(rmd_end_follower_follows_other_content));
    assert_eq!(follower.handle(RMD_SCROLL_EVENT_SCROLLED, -40.0), RMD_OK);
    assert!(!follower.is(rmd_end_follower_follows_end));
    assert!(!follower.is(rmd_end_follower_follows_other_content));
    // SAFETY: The follower is from this library.
    unsafe {
        assert_eq!(rmd_end_follower_return_to_end(follower.follower()), RMD_OK);
        assert_eq!(
            rmd_end_follower_set_glides(follower.follower(), false),
            RMD_OK
        );
    }
    assert!(follower.is(rmd_end_follower_stays_at_end));
    assert!((follower.step(40.0) - 40.0).abs() < 1e-6);
    assert!(!follower.is(rmd_end_follower_stays_at_end));
}

#[test]
fn a_follower_takes_the_reader_to_an_item_in_whole_pixels() {
    let follower = Follower::new();
    assert_eq!(follower.handle(RMD_SCROLL_EVENT_ROW_OPENED, 0.0), RMD_OK);
    let mut left: f64 = -200.0;
    let mut frames = 0;
    while left < -1e-6 {
        let mut distance = MaybeUninit::uninit();
        // SAFETY: The follower is from this library, and the output points to storage.
        let step = unsafe {
            let status = rmd_end_follower_step_to_item(
                follower.follower(),
                left,
                600.0,
                1.0 / 60.0,
                Some(&mut distance),
            );
            assert_eq!(status, RMD_OK);
            distance.assume_init()
        };
        let pixels = step / PIXEL;
        assert!((pixels - pixels.round()).abs() < 1e-6, "{step}");
        assert!(step <= 0.0 && step >= left - 1e-6, "{step}");
        left -= step;
        frames += 1;
        assert!(frames < 60, "{left}");
    }
    assert!(frames > 5, "{frames}");
}

#[test]
fn a_follower_refuses_what_it_cannot_use() {
    let follower = Follower::new();
    let mut pointer = MaybeUninit::uninit();
    let mut distance = MaybeUninit::uninit();
    let end = RmdEndDistance {
        height: f64::NAN,
        reachable_height: 0.0,
        is_exact: true,
    };
    // SAFETY: Null pointers are allowed, and the outputs point to storage.
    unsafe {
        for pixel in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let status = rmd_end_follower_create(pixel, Some(&mut pointer));
            assert_eq!(status, RMD_INVALID_ARGUMENT);
            assert!(pointer.assume_init().is_null());
        }
        assert_eq!(rmd_end_follower_create(1.0, None), RMD_INVALID_ARGUMENT);
        assert_eq!(rmd_end_follower_free(None), RMD_INVALID_ARGUMENT);
        let status =
            rmd_end_follower_step(follower.follower(), end, 600.0, 0.0, Some(&mut distance));
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        assert_eq!(distance.assume_init().to_bits(), 0);
        let status = rmd_end_follower_step_to_item(
            follower.follower(),
            f64::INFINITY,
            600.0,
            0.0,
            Some(&mut distance),
        );
        assert_eq!(status, RMD_INVALID_ARGUMENT);
        assert_eq!(distance.assume_init().to_bits(), 0);
        assert_eq!(
            rmd_end_follower_handle(None, RMD_SCROLL_EVENT_TOUCHED, 0.0),
            RMD_INVALID_ARGUMENT
        );
        assert_eq!(
            rmd_end_follower_follows_end(ptr::null::<RmdEndFollower>().as_ref(), None),
            RMD_INVALID_ARGUMENT
        );
    }
    let unknown = u8::MAX;
    assert_eq!(follower.handle(unknown, 0.0), RMD_INVALID_ARGUMENT);
    assert_eq!(
        follower.handle(RMD_SCROLL_EVENT_SCROLLED, f64::NAN),
        RMD_INVALID_ARGUMENT
    );
}
