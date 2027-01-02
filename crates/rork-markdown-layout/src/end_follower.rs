//! Keeps a reader at the end of a scrolling view while its content grows.
//!
//! An [`EndFollower`] belongs to one scrolling view. The host tells it what happens there with a
//! [`ScrollEvent`], and asks it in each frame how far to scroll. The follower decides whether the
//! reader follows the end, and it glides there evenly, however fast the text arrives. The rules are
//! the same on every platform, and `docs/TextEngine.md` lists them.
//!
//! The follower knows no offset, only the [distance to the end](EndDistance), because the lists of
//! some platforms have no offset either.
//!
//! # Examples
//!
//! ```
//! use rork_markdown_layout::end_follower::{EndDistance, EndFollower, ScrollEvent, Units};
//!
//! let mut follower = EndFollower::new(Units { point: 1.0, pixel: 1.0 });
//! let mut distance = 0.0;
//! let mut show_frame = |follower: &mut EndFollower, distance: &mut f64| {
//!     let end = EndDistance::exact(*distance);
//!     *distance -= follower.step(end, 800.0, 1.0 / 60.0);
//! };
//! show_frame(&mut follower, &mut distance);
//!
//! // A reader at the end sees a new line come in within the next frames.
//! follower.handle(ScrollEvent::TextGrew);
//! distance += 24.0;
//! show_frame(&mut follower, &mut distance);
//! assert!(follower.needs_frame());
//! while follower.needs_frame() {
//!     show_frame(&mut follower, &mut distance);
//! }
//! assert_eq!(distance, 0.0);
//! ```

use std::f64::consts::{PI, TAU};

/// How far from the end a reader can be and still count as at the end, in points.
///
/// Hosts round their offsets to pixels.
const END_TOLERANCE: f64 = 1.0;

/// How long the spring takes for a distance while a text grows, in seconds.
///
/// A shorter spring shows the newest line sooner, but it moves less evenly.
const GROWING_DURATION: f64 = 1.0;

/// How long the spring takes for a distance once the text is finished, in seconds.
const SETTLING_DURATION: f64 = 0.25;

/// How long the change from one duration to the other takes, in seconds, so that the speed does not
/// jump.
const STIFFENING_DURATION: f64 = 0.1;

/// The time over which the speed of the end is measured, in seconds.
const SPEED_WINDOW: f64 = 0.7;

/// How far the content trails the end of a growing text, in points, which is about one line.
///
/// It aims as far beyond an end that is not exact, so that it catches up with many new rows.
const TRAILING_DISTANCE: f64 = 30.0;

/// The largest speed for each point that is left to the end, per second, so that the content comes
/// to rest softly.
const LANDING_RATE: f64 = 20.0;

/// The longest time for which a fling can stand still and go on, in seconds, as it does where it
/// turns around.
const LONGEST_PAUSE: f64 = 0.2;

/// The longest time between two frames of one fling, or between the frame before a fling and its
/// first one, in seconds.
///
/// A busy device can draw a frame late. After a longer time, the content rested in between.
const LONGEST_FRAME: f64 = 1.0;

/// The most by which a text counts as grown between the start of a fling and the first frame that
/// shows the last row, as a part of the height of the scrolling view.
///
/// A list chooses the target of an animated scroll when it lays out the last row, which can be one
/// screen above it. The host learns of the end only once the row shows.
const MOST_UNSEEN_GROWTH: f64 = 0.25;

/// The longest time that one step covers, in seconds.
///
/// A late frame then delays the motion. A step for all of its time would show as a jump.
const LONGEST_STEP: f64 = 1.0 / 30.0;

/// How far away the end can be for a glide, in heights of the scrolling view.
const FARTHEST_GLIDE: f64 = 2.0;

/// The lengths of a host, which are finite and larger than 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Units {
    /// The length of a point, which is a density-independent pixel on Android.
    pub point: f64,
    /// The shortest length by which the host can scroll.
    pub pixel: f64,
}

impl Units {
    /// Returns the part of a height that is a whole number of pixels.
    ///
    /// The sum of some pixels can be a little less than a whole number, which is no part of a pixel.
    fn whole(self, height: f64) -> f64 {
        (height.max(0.0) / self.pixel + 0.001).floor() * self.pixel
    }

    /// Returns whether the content goes to the last two screens of a way at once, which takes at least
    /// one pixel.
    fn is_far(self, left: f64, height: f64) -> bool {
        left - FARTHEST_GLIDE * height > self.pixel / 2.0
    }

    /// Returns the whole number of pixels that is closest to a height.
    fn nearest(self, height: f64) -> f64 {
        (height / self.pixel).round() * self.pixel
    }
}

/// How far the end of the content is below what the screen shows.
///
/// A host measures it from the lower edge of the visible part of the scrolling view, above any bar
/// that covers it, down to the lower edge of the last row with the space below it. It does not
/// matter whether the last row is a text or a view of the app, because the scrolling view knows the
/// height that it gave the row.
///
/// Some lists lay out only the rows on the screen. If the last row is not among them, the height
/// goes down to the end of the last row that has a layout, and the distance is not exact. The
/// follower then keeps going without slowing down for an end, and the list lays out the next rows
/// as they come up. The motion ends only at an exact distance, so no guess has to be corrected
/// there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndDistance {
    /// The height down to the end, or 0 when the content ends on the screen.
    pub height: f64,
    /// How much of the height the host can scroll in this frame.
    ///
    /// That is less than the height while a row below opens, because the height already counts all of
    /// the row. The follower goes on once the host can scroll farther.
    pub reachable_height: f64,
    /// Whether no content is below that height.
    pub is_exact: bool,
}

impl EndDistance {
    /// Returns the distance to an end that the host can scroll to in this frame, below which no content
    /// lies.
    #[must_use]
    pub const fn exact(height: f64) -> Self {
        Self {
            height,
            reachable_height: height,
            is_exact: true,
        }
    }

    /// Returns whether the host cannot scroll all of the height in this frame.
    fn is_limited(self) -> bool {
        self.reachable_height < self.height
    }

    /// Returns the part of a distance that the host can scroll in this frame.
    fn limit(self, distance: f64) -> f64 {
        if self.is_limited() {
            distance.min(self.reachable_height)
        } else {
            distance
        }
    }
}

/// Something that can start, pause or end the following.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollEvent {
    /// A finger came down on the scrolling view.
    Touched,
    /// The last finger lifted.
    LetGo,
    /// The reader or the app scrolled down by this distance, or up by a negative one. A scroll that
    /// the follower asked for does not count.
    Scrolled(f64),
    /// The scrolling view moved on by itself by this distance, as in the fling and the bounce after a
    /// drag, or in a scroll that the app animates.
    Flung(f64),
    /// A text in the scrolling view grew, or a new row shows a text that is still open.
    TextGrew,
    /// A text that had grown is finished.
    TextFinished,
    /// The reader selected text or let go of it. A line that a screen reader reads counts as
    /// selected.
    TextSelected(bool),
    /// The reader opened a row that stays in place, and what it shows takes the end off the screen.
    RowOpened,
    /// The app scrolls to the end for the reader, who follows it from then on, also if they selected
    /// text before. The content glides there, but from far away only over the last two screens.
    SentToEnd,
    /// Another document took the place of the one that the reader saw.
    DocumentReplaced,
    /// The scrolling view got another size, or its rows took new heights for it.
    Resized,
}

/// Decides whether a reader follows the end of a scrolling view, and moves them there.
#[derive(Clone, Debug)]
pub struct EndFollower {
    units: Units,
    glides: bool,
    place: Place,
    hold: Hold,
    activity: Activity,
    changes: Changes,
    fling: Option<Fling>,
    way: Way,
    /// Whether the view got another size while the reader was above the end, and its rows do not all
    /// have their heights at that size yet. If the reader is at the end next, only the size took them
    /// there, unless somebody scrolled or a text grew since.
    has_other_size: bool,
    /// The height that the scrolling view showed in the latest step.
    height: f64,
    /// The distance after the latest step, less all that the reader or the app scrolled since.
    ///
    /// It is negative after a scroll to content that came in below the earlier end.
    distance: Option<EndDistance>,
    /// Whether a text grew before the latest step, and how far it moved the end away.
    had_text: bool,
    growth: f64,
    motion: Motion,
    /// The motion to an item that the app scrolls to, or `None` while it scrolls to none.
    item_motion: Option<ItemMotion>,
}

/// The motion of the content to an item that the app scrolls to.
#[derive(Clone, Copy, Debug)]
struct ItemMotion {
    is_down: bool,
    motion: Motion,
}

/// Where the reader is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// Above the end, so growing content does not move them.
    Above,
    /// At the end, or on the way there after it moved away.
    AtEnd,
    /// Where the end was before other content or another size put it below the reader, who follows
    /// only the next text.
    AtEarlierEnd,
}

/// How the reader gets to the end from where they are.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// The content glides, unless the reader turned animations off.
    Glide,
    /// They go there at once, however many steps that takes, along with everything that comes in below
    /// until they arrive.
    AtOnce,
    /// They go there at once in the next step, because the latest one left its frame to a scroll of
    /// the reader or the app.
    AtOnceAfterScroll,
    /// The app sent them there. The content glides over the last screens, and takes them along with
    /// everything that comes in below until they arrive.
    Sent,
}

impl Way {
    /// Returns whether everything that comes in below moves the reader too.
    fn takes_all_along(self) -> bool {
        matches!(self, Self::AtOnce | Self::Sent)
    }

    /// Returns the way in a step, which depends on whether somebody scrolled in its frame.
    fn next(self, end: EndDistance, goes_at_once: bool, has_scrolled: bool) -> Self {
        match (goes_at_once, has_scrolled) {
            (true, false) => Self::AtOnce,
            (true, true) => Self::AtOnceAfterScroll,
            (false, false) if self == Self::Sent && EndFollower::is_away(end) => Self::Sent,
            (false, _) => Self::Glide,
        }
    }
}

/// What happened in the scrolling view so far.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Activity {
    /// Nobody scrolled and no text grew, so a reader is at the end only because all content fits. A
    /// reader above it whom another size took there counts as such a reader too.
    Nothing,
    /// The reader or the app scrolled, or a text grew before the last touch.
    Something,
    /// A text grew since the last touch, so other content below it moves the reader too.
    TextSinceTouch,
}

/// What the reader does to keep the text where it is.
#[derive(Clone, Copy, Debug, Default)]
struct Hold {
    is_touched: bool,
    is_selected: bool,
}

/// A move of the scrolling view that goes on by itself.
///
/// A fling can aim at the end that the content had when it began. While a text grows, it stops there,
/// above the new end, or it goes past it first and then settles back.
#[derive(Clone, Copy, Debug)]
struct Fling {
    /// How far the content is past the end that it had when the fling began, or a negative distance
    /// before it.
    ///
    /// The distance is infinite until the end is known. It counts only the moves of the fling, so it
    /// stays right when rows above the reader take other heights.
    past_end: f64,
    /// How far the end can have moved away before it was known.
    unseen_growth: f64,
    /// Whether a text grew since the fling began.
    has_text: bool,
    /// The time since the latest move, in seconds.
    pause: f64,
    /// Whether the fling began after the latest step.
    is_new: bool,
}

impl Fling {
    /// Creates a fling that begins now, and has not moved yet.
    ///
    /// It moves for the first time in the frame after it chose its target. So `growth` is how far a
    /// text moved the end away in the latest step, and `has_text` counts that step too.
    fn new(end: Option<EndDistance>, growth: f64, has_text: bool) -> Self {
        Self {
            past_end: end.map_or(f64::NEG_INFINITY, |end| -end.height),
            unseen_growth: end.map_or(0.0, |end| growth.min(end.height).max(0.0)),
            has_text,
            pause: 0.0,
            is_new: true,
        }
    }

    /// Returns the fling after the time since the latest step, or `None` once it is over.
    fn wait(
        mut self,
        seconds: f64,
        changes: Changes,
        end: EndDistance,
        height: f64,
    ) -> Option<Self> {
        if seconds > LONGEST_FRAME {
            if !self.is_new {
                return None;
            }
            self.unseen_growth = 0.0;
            self.has_text = changes.has_text;
        }
        self.is_new = false;
        if !changes.has_scrolled {
            self.pause += seconds;
        }
        if self.past_end == f64::NEG_INFINITY && end.is_exact {
            self.past_end = -end.height;
            self.unseen_growth = MOST_UNSEEN_GROWTH * height;
        }
        (self.pause <= LONGEST_PAUSE).then_some(self)
    }

    /// Returns whether the content is at the end that it had when the fling began, or past it.
    fn is_past_end(&self, units: Units) -> bool {
        let growth = if self.has_text {
            self.unseen_growth
        } else {
            0.0
        };
        self.past_end + growth >= -END_TOLERANCE * units.point
    }
}

/// What happened to the scrolling view since the latest step.
#[derive(Clone, Copy, Debug, Default)]
struct Changes {
    has_text: bool,
    has_scrolled: bool,
    is_resized: bool,
}

/// A critically damped spring that keeps its speed when its target moves away.
#[derive(Clone, Copy, Debug)]
struct Motion {
    /// The speed of the content per second.
    speed: f64,
    /// The speed at which the end moves away, per second.
    end_speed: f64,
    duration: f64,
    /// Whether a text still grows, so that the end goes on moving away.
    is_growing: bool,
    /// How far the content would be ahead if the host could scroll by parts of a pixel.
    remainder: f64,
}

impl Motion {
    const REST: Self = Self {
        speed: 0.0,
        end_speed: 0.0,
        duration: GROWING_DURATION,
        is_growing: false,
        remainder: 0.0,
    };

    /// Stops the content, and goes on measuring the end.
    fn stop(&mut self) {
        self.speed = 0.0;
        self.remainder = 0.0;
    }

    /// Measures how fast the end moves away, as a mean over the last moments.
    fn measure(&mut self, growth: f64, seconds: f64) {
        self.end_speed *= (-seconds / SPEED_WINDOW).exp();
        self.end_speed += growth.max(0.0) / SPEED_WINDOW;
    }

    /// Returns how far the content goes in one step, without the part that is less than a pixel.
    fn step(&mut self, end: EndDistance, seconds: f64, units: Units) -> f64 {
        self.duration = if self.is_growing {
            GROWING_DURATION
        } else {
            let change = (GROWING_DURATION - SETTLING_DURATION) * seconds / STIFFENING_DURATION;
            (self.duration - change).max(SETTLING_DURATION)
        };
        let left = end.height - self.remainder;
        let line = TRAILING_DISTANCE * units.point;
        let ahead = self.end_speed * self.duration / PI;
        let lead = if !end.is_exact {
            ahead + line
        } else if self.is_growing {
            (ahead - line).max(0.0)
        } else {
            0.0
        };
        let rate = TAU / self.duration;
        let start = -(left + lead);
        let push = self.speed + rate * start;
        let decay = (-rate * seconds).exp();
        let mut step = (start + push * seconds) * decay - start;
        self.speed = (self.speed - rate * push * seconds) * decay;
        if end.is_exact {
            let landing_speed = left.max(0.0) * LANDING_RATE;
            self.speed = self.speed.min(landing_speed);
            step = step.min(landing_speed * seconds);
        }
        let place = self.remainder + step.max(0.0);
        let mut pixels = (place / units.pixel).round() * units.pixel;
        if end.is_exact && end.height - pixels < units.pixel {
            pixels = end.height;
            self.stop();
        } else {
            self.remainder = place - pixels;
        }
        pixels
    }
}

impl EndFollower {
    /// Creates a follower for a scrolling view that nobody has seen yet.
    ///
    /// # Panics
    ///
    /// Panics if one of the lengths is not finite or not larger than 0.
    #[must_use]
    pub fn new(units: Units) -> Self {
        for length in [units.point, units.pixel] {
            assert!(
                length.is_finite() && length > 0.0,
                "The length of a point or a pixel must be finite and larger than 0."
            );
        }
        Self {
            units,
            glides: true,
            place: Place::Above,
            hold: Hold::default(),
            activity: Activity::Nothing,
            changes: Changes::default(),
            fling: None,
            way: Way::Glide,
            has_other_size: false,
            height: f64::INFINITY,
            distance: None,
            had_text: false,
            growth: 0.0,
            motion: Motion::REST,
            item_motion: None,
        }
    }

    /// Sets whether the content glides to the end, or goes there at once for a reader who turned
    /// animations off.
    pub fn set_glides(&mut self, glides: bool) {
        self.glides = glides;
    }

    /// Takes the reader to the end in the next step, because they followed it in another scrolling
    /// view with the same content.
    ///
    /// A host calls it for a new view that takes the place of the one before, as when the system
    /// builds the screen again after a turn. Other content moves the reader only once a text grows in
    /// the new view, because the last touch can be later than the last text.
    pub fn return_to_end(&mut self) {
        self.place = Place::AtEnd;
        if self.activity == Activity::Nothing {
            self.activity = Activity::Something;
        }
        self.way = Way::AtOnce;
        self.changes.has_scrolled = false;
        self.distance = None;
    }

    /// Returns whether the reader follows the end, so that they are there again in a view of another
    /// size.
    #[must_use]
    pub fn follows_end(&self) -> bool {
        self.place == Place::AtEnd && self.activity != Activity::Nothing
    }

    /// Returns whether other content than text moves the reader with the end too, because a text still
    /// grows or has grown since the last touch.
    ///
    /// Someone who taps "More" in a finished list wants to read what comes, so the end goes down. While
    /// a text grows, its next words would bring the reader back to the end anyway.
    #[must_use]
    pub fn follows_other_content(&self) -> bool {
        let has_text = self.motion.is_growing || self.activity == Activity::TextSinceTouch;
        has_text && self.follows()
    }

    /// Returns whether the reader stays at the end while rows take other heights in the same frame.
    ///
    /// They do from a step that took them to an end that is not exact until a step finds an exact one.
    /// A host that learns the heights only as it shows the rows then scrolls to the new end once more
    /// before it draws the frame.
    #[must_use]
    pub fn stays_at_end(&self) -> bool {
        self.way == Way::AtOnce && self.follows()
    }

    /// Notes what happened in the scrolling view.
    ///
    /// The host reports the events of a frame before it calls [`step`](Self::step), and asks for a
    /// frame if [`needs_frame`](Self::needs_frame) returns `true` afterwards. It makes no difference
    /// whether it reports a scroll before or after a text that grew.
    pub fn handle(&mut self, event: ScrollEvent) {
        if !matches!(
            event,
            ScrollEvent::LetGo
                | ScrollEvent::TextGrew
                | ScrollEvent::TextFinished
                | ScrollEvent::Resized
        ) {
            self.item_motion = None;
        }
        match event {
            ScrollEvent::Touched => {
                self.hold.is_touched = true;
                self.fling = None;
                if self.activity == Activity::TextSinceTouch {
                    self.activity = Activity::Something;
                }
                self.motion.stop();
            }
            ScrollEvent::LetGo => self.hold.is_touched = false,
            ScrollEvent::Scrolled(distance) if distance != 0.0 => {
                self.fling = None;
                self.scrolled(distance, distance < 0.0);
            }
            ScrollEvent::Flung(distance) if distance != 0.0 => self.flung(distance),
            ScrollEvent::Scrolled(_) | ScrollEvent::Flung(_) => {}
            ScrollEvent::TextGrew | ScrollEvent::TextFinished => {
                self.motion.is_growing = event == ScrollEvent::TextGrew;
                self.activity = Activity::TextSinceTouch;
                self.has_other_size = false;
                self.changes.has_text = true;
                if let Some(fling) = &mut self.fling {
                    fling.has_text = true;
                }
            }
            ScrollEvent::TextSelected(is_selected) => {
                self.hold.is_selected = is_selected;
                self.fling = None;
                self.place = Place::Above;
                self.motion.stop();
                if let Some(end) = self.distance {
                    self.note_end(end);
                }
            }
            ScrollEvent::RowOpened => {
                self.fling = None;
                self.place = Place::Above;
                self.distance = None;
                self.motion.stop();
            }
            ScrollEvent::SentToEnd => {
                self.hold.is_selected = false;
                self.fling = None;
                self.return_to_end();
                self.way = Way::Sent;
            }
            ScrollEvent::DocumentReplaced => {
                *self = Self {
                    glides: self.glides,
                    hold: self.hold,
                    ..Self::new(self.units)
                };
            }
            ScrollEvent::Resized => self.changes.is_resized = true,
        }
    }

    /// Returns how far the host scrolls down in this frame, which is a whole number of pixels.
    ///
    /// The host calls it in every frame that it draws, after it laid out the content, and scrolls
    /// before the frame shows. It asks for frames of its own only while
    /// [`needs_frame`](Self::needs_frame) returns `true`.
    ///
    /// `end` is the distance to the end in this frame, `height` is the height of what the scrolling
    /// view shows, and `seconds` is the time since the frame of the previous call. The height is 0
    /// before the view has a size, and also while bars and the keyboard cover all of it for a moment. A
    /// reader who follows the end goes there at once in the second case.
    ///
    /// The result can be more than is left to an end that is not exact. The host then scrolls as far
    /// as its content goes. It is never more than the [reachable height](EndDistance::reachable_height)
    /// if that is less than the height to the end.
    pub fn step(&mut self, end: EndDistance, height: f64, seconds: f64) -> f64 {
        let end = EndDistance {
            height: self.units.whole(end.height),
            reachable_height: self.units.whole(end.reachable_height),
            ..end
        };
        let height = self.units.whole(height);
        self.height = height;
        if height == 0.0 && self.distance.is_none() {
            self.motion.stop();
            return 0.0;
        }
        let seconds = seconds.max(0.0);
        let earlier = self.distance.unwrap_or(end);
        self.note_end(earlier);
        self.fling = self
            .fling
            .and_then(|fling| fling.wait(seconds, self.changes, end, height));
        let Changes {
            has_text,
            has_scrolled,
            is_resized,
        } = std::mem::take(&mut self.changes);
        if has_text && self.place == Place::AtEarlierEnd {
            self.place = Place::AtEnd;
        }
        if is_resized && self.place == Place::AtEnd && self.activity == Activity::Nothing {
            self.place = Place::AtEarlierEnd;
        }
        if is_resized && self.place != Place::AtEnd && !has_text && !has_scrolled {
            self.has_other_size = true;
        }
        let growth = end.height - earlier.height;
        let has_more = earlier.is_exact && (growth > self.units.pixel / 2.0 || !end.is_exact);
        let follows_all = self.activity == Activity::TextSinceTouch;
        let is_sent = self.way == Way::Sent;
        let is_followed = follows_all || has_text || is_resized || self.way.takes_all_along();
        if has_more && self.place == Place::AtEnd && !is_followed {
            self.place = if has_scrolled {
                Place::Above
            } else {
                Place::AtEarlierEnd
            };
        }
        if self.place == Place::Above && !self.hold.is_selected && self.is_past_earlier_end() {
            self.place = if follows_all {
                Place::AtEnd
            } else {
                Place::AtEarlierEnd
            };
        }
        self.distance = Some(end);
        self.had_text = has_text;
        self.growth = if has_text && earlier.is_exact && end.is_exact {
            growth.max(0.0)
        } else {
            0.0
        };
        let is_far = self.units.is_far(end.height, height);
        let goes_at_once = self.place == Place::AtEnd
            && Self::is_away(end)
            && (is_resized || !is_sent && (self.way != Way::Glide || is_far));
        self.way = self.way.next(end, goes_at_once, has_scrolled);
        let is_measured = self.follows() && !is_resized;
        self.motion
            .measure(if is_measured { growth } else { 0.0 }, seconds);
        if !self.follows() || has_scrolled {
            self.motion.stop();
            self.note_end(end);
            self.has_other_size &= !end.is_exact;
            return 0.0;
        }
        let distance = if goes_at_once || !self.glides {
            self.motion.stop();
            self.motion.end_speed = 0.0;
            self.way = if end.is_exact && !end.is_limited() {
                Way::Glide
            } else {
                Way::AtOnce
            };
            end.height + if end.is_exact { 0.0 } else { height }
        } else if is_sent && is_far {
            self.motion.stop();
            self.units.whole(end.height - FARTHEST_GLIDE * height)
        } else {
            let seconds = seconds.min(LONGEST_STEP);
            self.motion.step(end, seconds, self.units)
        };
        let distance = end.limit(distance);
        let left = EndDistance {
            height: (end.height - distance).max(0.0),
            ..end
        };
        if is_sent && !Self::is_away(left) {
            self.way = Way::Glide;
        }
        self.distance = Some(left);
        if let Some(fling) = &mut self.fling {
            fling.past_end += distance;
        }
        distance
    }

    /// Returns how far the host scrolls in this frame on the way to an item that the app scrolls to,
    /// which is a whole number of pixels.
    ///
    /// The content moves as it does to the end. It glides over the last two screens, and goes there at
    /// once from farther away or for a reader who turned animations off. The host reports the start as
    /// [`ScrollEvent::RowOpened`], and calls this in each frame before [`step`](Self::step) until it is
    /// there. After a touch or another scroll, the next call starts from rest. The reader follows the
    /// end afterwards only if the item took them there.
    ///
    /// `distance` is how far down the item is in this frame, or a negative distance up. `height` and
    /// `seconds` are those of [`step`](Self::step). The result is never more than the distance.
    pub fn step_to_item(&mut self, distance: f64, height: f64, seconds: f64) -> f64 {
        let is_down = distance > 0.0;
        let left = self.units.nearest(distance.abs());
        let height = self.units.whole(height);
        let mut motion = self
            .item_motion
            .filter(|latest| latest.is_down == is_down)
            .map_or(Motion::REST, |latest| latest.motion);
        let moved = if !self.glides || left == 0.0 {
            motion = Motion::REST;
            left
        } else if self.units.is_far(left, height) {
            motion = Motion::REST;
            self.units.whole(left - FARTHEST_GLIDE * height)
        } else {
            let end = EndDistance::exact(left);
            let seconds = seconds.clamp(0.0, LONGEST_STEP);
            motion.step(end, seconds, self.units)
        };
        self.item_motion = Some(ItemMotion { is_down, motion });
        if moved == 0.0 {
            return 0.0;
        }
        let moved = if is_down { moved } else { -moved };
        self.fling = None;
        self.scrolled(moved, !is_down);
        moved
    }

    /// Returns whether the host has to draw another frame, because the content still moves or a text
    /// grew since the latest step.
    #[must_use]
    pub fn needs_frame(&self) -> bool {
        self.height > 0.0
            && self.follows()
            && (self.changes.has_text || self.distance.is_some_and(Self::is_away))
    }

    /// Returns whether the end is below what the screen shows.
    fn is_away(end: EndDistance) -> bool {
        !end.is_exact || end.height > 0.0
    }

    fn follows(&self) -> bool {
        let is_at_end = match self.place {
            Place::Above => false,
            Place::AtEnd => true,
            Place::AtEarlierEnd => self.changes.has_text,
        };
        is_at_end && !self.hold.is_touched && !self.hold.is_selected
    }

    /// Notes that the reader is at the end, if the distance to it says so.
    ///
    /// Other content that comes in below them can grow by less than the tolerance in each frame. So
    /// a reader whom it does not move is at the end again only where nothing is left.
    fn note_end(&mut self, end: EndDistance) {
        let tolerance = if self.place == Place::AtEarlierEnd {
            self.units.pixel / 2.0
        } else {
            END_TOLERANCE * self.units.point
        };
        if !self.hold.is_selected && end.is_exact && end.height.abs() <= tolerance {
            self.place = Place::AtEnd;
            if std::mem::take(&mut self.has_other_size) {
                self.activity = Activity::Nothing;
            }
        }
    }

    fn flung(&mut self, distance: f64) {
        let end = self.distance.filter(|end| end.is_exact);
        let mut fling = self.fling.unwrap_or_else(|| {
            Fling::new(end, self.growth, self.changes.has_text || self.had_text)
        });
        fling.past_end += distance;
        fling.pause = 0.0;
        self.fling = Some(fling);
        let is_up = distance < 0.0 && !self.is_past_earlier_end();
        self.scrolled(distance, is_up);
        if is_up {
            self.fling = None;
        }
    }

    /// Returns whether a fling got to the end that the content had when it began, or past it.
    fn is_past_earlier_end(&self) -> bool {
        self.fling
            .is_some_and(|fling| fling.is_past_end(self.units))
    }

    fn scrolled(&mut self, distance: f64, is_up: bool) {
        self.changes.has_scrolled = true;
        self.has_other_size = false;
        if self.activity == Activity::Nothing {
            self.activity = Activity::Something;
        }
        self.motion.stop();
        if is_up || distance > 0.0 && self.place == Place::AtEarlierEnd {
            self.place = Place::Above;
        }
        self.distance = self
            .distance
            .filter(|end| end.is_exact)
            .map(|end| EndDistance {
                height: end.height - distance,
                ..end
            });
    }
}
