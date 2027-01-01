//! Where the focus of a keyboard goes in a document.

use std::ops::Range;

use rork_markdown_core::RecordKind;
use rork_markdown_layout::accessibility::{AccessibilityElement, AccessibilityKind};
use rork_markdown_layout::document::{self, CardContent, FragmentId, PlacedCard};
use rork_markdown_layout::focus::{ArrowKey, next_part};

use super::accessibility::Answer;
use super::selection::ScrolledCards;
use super::{Document, Shown, with_document};
use crate::drawing::whole;
use crate::jni::{NativeMethod, RawEnvironment, Reference};
use crate::{Failure, call};

/// Returns the functions that `CoreLibrary` declares for a keyboard.
pub fn functions() -> [NativeMethod; 2] {
    [
        NativeMethod::new(
            c"documentNextFocus",
            c"(JIZIIZZ[B[I)I",
            next_focus as *const _,
        ),
        NativeMethod::new(c"documentFocusMark", c"(JI[B)[B", focus_mark as *const _),
    ]
}

/// What reacts to a tap only because the app listens for it.
#[derive(Clone, Copy)]
pub(super) struct Listening<'a> {
    pub(super) tasks: bool,
    pub(super) images: bool,
    /// The numbers of the stops whose views of the app take no focus, in ascending order, or `None`
    /// when no view of the app counts. Only Kotlin knows which ones take it.
    pub(super) skipped_views: Option<&'a [i32]>,
}

/// What has the focus of a keyboard, which is a stop or the box of the task that the stop starts.
///
/// A picture in a link can be all that a task has. Its box and its link then belong to one stop, and
/// a keyboard reaches both.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    /// The number of the stop.
    pub(super) number: u32,
    is_box: bool,
}

impl Target {
    /// Reads a target from what [`code`](Self::code) gave Kotlin, which is -1 for none.
    pub(super) fn read(code: i32) -> Option<Self> {
        let code = u32::try_from(code).ok()?;
        Some(Self {
            number: code >> 1,
            is_box: code & 1 == 1,
        })
    }

    /// Returns twice the number of the stop, and 1 more for a box.
    pub(super) fn code(self) -> i32 {
        let code = self.number << 1 | u32::from(self.is_box);
        code.try_into().unwrap_or(-1)
    }
}

/// Where the focus goes from a target.
#[derive(Clone, Copy)]
enum Step {
    First,
    Last,
    Next,
    Previous,
    Arrow(ArrowKey),
}

impl Step {
    /// Returns the step that Kotlin names by its place in `FocusStep`.
    fn new(number: i32) -> Result<Self, Failure> {
        Ok(match number {
            0 => Self::First,
            1 => Self::Last,
            2 => Self::Next,
            3 => Self::Previous,
            4 => Self::Arrow(ArrowKey::Up),
            5 => Self::Arrow(ArrowKey::Down),
            6 => Self::Arrow(ArrowKey::Left),
            7 => Self::Arrow(ArrowKey::Right),
            _ => {
                let message = format!("There is no step {number}.");
                return Err(Failure::IllegalArgument(message));
            }
        })
    }
}

impl Document {
    /// Returns what takes the focus after a step, or `None` when nothing there reacts to a tap.
    ///
    /// An app can make the view lower than its text, for example to show only the start of it, and
    /// `bottom` is where the view ends in the text. Nothing below that takes the focus, because the
    /// reader cannot get to see it. From there, a step back goes to the last target above it.
    fn next_focus(
        &self,
        focused: Option<Target>,
        is_coming: bool,
        step: Step,
        bottom: f64,
        listening: Listening<'_>,
        cards: &ScrolledCards,
    ) -> Option<Target> {
        let next = self.focus_after(focused, is_coming, step, listening, cards)?;
        let shown = self.shown.as_ref()?;
        let starts_above = |(target, stop): &(Target, &AccessibilityElement)| {
            shown.heights_of_target(*target, stop).start < bottom
        };
        if starts_above(&(next, shown.stops.with_number(next.number)?)) {
            return Some(next);
        }
        let goes_back = matches!(
            step,
            Step::Last | Step::Previous | Step::Arrow(ArrowKey::Up)
        );
        if !goes_back {
            return None;
        }
        let last = shown.targets(listening).rfind(starts_above);
        last.map(|(target, _)| target)
    }

    /// Returns what takes the focus after a step in a view that is as high as its text.
    ///
    /// Without a focus, the next target is the first one below the top of the screen, and the
    /// previous one the last above its bottom. Nothing takes the focus while another thread reads a
    /// text that shows nothing until then.
    ///
    /// `is_coming` says that the page still scrolls to the focused target, so that an arrow key goes
    /// on from there. The text there can have no layout yet, and the key then goes through it in its
    /// order.
    fn focus_after(
        &self,
        focused: Option<Target>,
        is_coming: bool,
        step: Step,
        listening: Listening<'_>,
        cards: &ScrolledCards,
    ) -> Option<Target> {
        if self.waits_for_stops() {
            return None;
        }
        let shown = self.shown.as_ref()?;
        let mut screen = shown.visible_area();
        if let Some(target) = focused.filter(|_| is_coming)
            && let Some(stop) = shown.stops.with_number(target.number)
        {
            screen = moved_to(&screen, &shown.heights_of_target(target, stop));
        }
        let key = match step {
            Step::First => return shown.targets(listening).next().map(|(target, _)| target),
            Step::Last => {
                return shown
                    .targets(listening)
                    .next_back()
                    .map(|(target, _)| target);
            }
            Step::Arrow(key) => {
                let beside = shown.focus_beside(focused, key, &screen, listening, cards);
                let coming = focused.filter(|_| is_coming);
                return beside
                    .or_else(|| shown.focus_without_layout(coming?, key, &screen, listening));
            }
            Step::Next => ArrowKey::Down,
            Step::Previous => ArrowKey::Up,
        };
        let is_next = key == ArrowKey::Down;
        let is_focused = |(target, _): &(Target, _)| Some(*target) == focused;
        if shown.targets(listening).any(|target| is_focused(&target)) {
            let mut targets = shown.targets(listening);
            let found = if is_next {
                targets.find(is_focused).and_then(|_| targets.next())
            } else {
                targets.rfind(is_focused).and_then(|_| targets.next_back())
            };
            return found.map(|(target, _)| target);
        }
        let near = shown.focus_beside(None, key, &screen, listening, cards);
        if near.is_some() {
            return near;
        }
        let is_far = |(target, stop): &(Target, &AccessibilityElement)| {
            let heights = shown.heights_of_target(*target, stop);
            if is_next {
                heights.start >= screen.end
            } else {
                heights.end <= screen.start
            }
        };
        let mut targets = shown.targets(listening);
        let far = if is_next {
            targets.find(is_far)
        } else {
            targets.rfind(is_far)
        };
        far.map(|(target, _)| target)
    }

    /// Returns what marks the target with the focus, or nothing when it has no layout or the document
    /// no longer has it.
    ///
    /// Every number has 32 bits and starts with its highest byte. The first one is 0 for text and
    /// images, 1 for the box of a task and 2 for the button above code. The left and the right edge
    /// of the whole target follow in whole pixels, as they are before the reader scrolls its card.
    /// Next come the count of the rectangles of it that the card does not hide, which can be 0, and
    /// the left, top, right and bottom edge of each. For a button, the id and the version of its
    /// block come last, in 64 bits each.
    fn focus_mark(&self, target: Target, cards: &ScrolledCards) -> Vec<u8> {
        let Some(shown) = &self.shown else {
            return Vec::new();
        };
        let Some(stop) = shown.stops.with_number(target.number) else {
            return Vec::new();
        };
        let whole_frames = shown.frames_of(target, stop, &[]);
        let left = whole_frames.iter().map(|frame| frame.left);
        let right = whole_frames.iter().map(|frame| frame.right);
        let (Some(left), Some(right)) = (left.reduce(f64::min), right.reduce(f64::max)) else {
            return Vec::new();
        };
        let heights = shown.heights_of(stop.fragment);
        let cards = shown.placed_cards(heights, |id| cards.offset(id));
        let frames = shown.frames_of(target, stop, &cards);
        let is_button = stop.part.kind == AccessibilityKind::CopyButton;
        let kind = if is_button {
            2
        } else {
            i32::from(target.is_box)
        };
        let mut answer = Answer::default();
        answer.number(kind);
        answer.number(whole(left));
        answer.number(whole(right));
        answer.count(Some(frames.len()));
        for frame in &frames {
            for edge in [frame.left, frame.top, frame.right, frame.bottom] {
                answer.number(whole(edge));
            }
        }
        if is_button {
            answer.block(stop.fragment);
        }
        answer.0
    }
}

impl Shown {
    /// Returns what keeps the focus of a keyboard after the text changed, where `number` names the
    /// stop that the tree gave for that of the earlier target.
    ///
    /// If that stop does not react to a tap, the next one that does takes its place, or else the
    /// last one before it.
    pub(super) fn kept_target(
        &self,
        earlier: Target,
        number: u32,
        listening: Listening<'_>,
    ) -> Option<Target> {
        let same = Target { number, ..earlier };
        if self.targets(listening).any(|(target, _)| target == same) {
            return Some(same);
        }
        let reacts = |stop: &AccessibilityElement| {
            let mut targets = self.targets_of(stop, listening);
            targets.next().is_some()
        };
        let taking = self.closest_stop(number, reacts)?;
        self.targets_of(taking, listening).next()
    }

    /// Returns the first stop from one on that a condition holds for, or else the last one before it.
    pub(super) fn closest_stop(
        &self,
        number: u32,
        holds: impl Fn(&AccessibilityElement) -> bool,
    ) -> Option<&AccessibilityElement> {
        let holds = |stop: &&AccessibilityElement| holds(stop);
        let place = self.stops.all().position(|stop| stop.number == number)?;
        let next = self.stops.all().skip(place).find(holds);
        next.or_else(|| self.stops.all().take(place).rfind(holds))
    }

    /// Returns all that reacts to a tap, with its stop, in the order of the text.
    fn targets(
        &self,
        listening: Listening<'_>,
    ) -> impl DoubleEndedIterator<Item = (Target, &AccessibilityElement)> {
        let stops = self.stops.all();
        stops.flat_map(move |stop| {
            let targets = self.targets_of(stop, listening);
            targets.map(move |target| (target, stop))
        })
    }

    /// Returns what reacts to a tap in a stop, where the box of a task comes first.
    fn targets_of(
        &self,
        stop: &AccessibilityElement,
        listening: Listening<'_>,
    ) -> impl DoubleEndedIterator<Item = Target> + use<> {
        let has_address = |destination: u32| {
            let element = self.layout.element(stop.fragment);
            let address = element.and_then(|element| element.string(destination));
            address.is_some_and(|address| !address.is_empty())
        };
        let reacts = match stop.part.kind {
            AccessibilityKind::Link { destination } => has_address(destination),
            AccessibilityKind::Cell { is_image: true, .. } | AccessibilityKind::Image => {
                listening.images
            }
            AccessibilityKind::Cell { destination, .. } => destination.is_some_and(has_address),
            AccessibilityKind::CopyButton => true,
            AccessibilityKind::CodeView => {
                let number = i32::try_from(stop.number).unwrap_or(i32::MAX);
                let skipped = listening.skipped_views;
                skipped.is_some_and(|skipped| skipped.binary_search(&number).is_err())
            }
            AccessibilityKind::Text
            | AccessibilityKind::Formula
            | AccessibilityKind::CodeLanguage => false,
        };
        let has_box = listening.tasks && stop.part.task.is_some();
        let number = stop.number;
        let targets = [has_box.then_some(true), reacts.then_some(false)];
        let targets = targets.into_iter().flatten();
        targets.map(move |is_box| Target { number, is_box })
    }

    /// Returns what an arrow key goes to, as [`next_part`] finds it.
    ///
    /// A cell that its table scrolled out of sight counts at the place that it has beside the table,
    /// because the table scrolls to it once it has the focus.
    fn focus_beside(
        &self,
        focused: Option<Target>,
        key: ArrowKey,
        screen: &Range<f64>,
        listening: Listening<'_>,
        cards: &ScrolledCards,
    ) -> Option<Target> {
        let reach = screen.end - screen.start;
        let near = screen.start - reach..screen.end + reach;
        let is_near = |top: f64, bottom: f64| top < near.end && bottom > near.start;
        let mut placed = self.placed_cards(near.clone(), |id| cards.offset(id));
        for card in &mut placed {
            card.columns = f64::NEG_INFINITY..f64::INFINITY;
        }
        let targets = self.targets(listening).filter(|(_, stop)| {
            let heights = self.heights_of(stop.fragment);
            is_near(heights.start, heights.end)
        });
        let placed = targets.map(|(target, stop)| (target, self.frames_of(target, stop, &placed)));
        let (targets, frames): (Vec<_>, Vec<_>) = placed
            .filter(|(_, frames)| frames.iter().any(|frame| is_near(frame.top, frame.bottom)))
            .unzip();
        let focused = targets.iter().position(|&target| Some(target) == focused);
        let screen = document::Frame {
            left: 0.0,
            top: screen.start,
            right: self.layout.width(),
            bottom: screen.end,
        };
        next_part(&frames, focused, key, &screen).map(|next| targets[next])
    }

    /// Returns the target that follows another one in the text, or the one before it for a key that
    /// goes up, if one of the two has no layout.
    ///
    /// Only the estimated heights of its element are known of such a target. The search leaves out the
    /// box of the same task and the cells of the same row, which are beside the focused target. It
    /// goes half a screen past what the reader will see, as [`next_part`] does, and finds nothing in a
    /// higher element that holds both targets, because they can be far apart there.
    fn focus_without_layout(
        &self,
        focused: Target,
        key: ArrowKey,
        screen: &Range<f64>,
        listening: Listening<'_>,
    ) -> Option<Target> {
        let mut targets = self.targets(listening);
        let is_focused = |(target, _): &(Target, _)| *target == focused;
        let is_beside = |first: &AccessibilityElement, second: &AccessibilityElement| {
            first.number == second.number
                || first.fragment == second.fragment && self.is_row(first.fragment)
        };
        let ((_, from), (next, stop)) = match key {
            ArrowKey::Down => {
                let from = targets.find(is_focused)?;
                (from, targets.find(|(_, stop)| !is_beside(from.1, stop))?)
            }
            ArrowKey::Up => {
                let from = targets.rfind(is_focused)?;
                (from, targets.rfind(|(_, stop)| !is_beside(from.1, stop))?)
            }
            ArrowKey::Left | ArrowKey::Right => return None,
        };
        let has_layout = |target, stop| !self.frames_of(target, stop, &[]).is_empty();
        if has_layout(focused, from) && has_layout(next, stop) {
            return None;
        }
        let is_same_element = from.fragment == stop.fragment;
        let from = self.heights_of_target(focused, from);
        let heights = self.heights_of_target(next, stop);
        let reach = (screen.end - screen.start) / 2.0;
        if is_same_element && heights.end - heights.start > reach {
            return None;
        }
        let is_near = if key == ArrowKey::Down {
            heights.start < screen.end.max(from.end) + reach
        } else {
            heights.end > screen.start.min(from.start) - reach
        };
        is_near.then_some(next)
    }

    /// Returns whether an element is a row of a table.
    fn is_row(&self, id: FragmentId) -> bool {
        let block = self.layout.block(id.block);
        block.is_some_and(|block| block.kind == Some(RecordKind::Table))
    }

    /// Returns the heights of an element, or those of its block while it has no layout and when a view
    /// of the app shows it.
    fn heights_of(&self, id: FragmentId) -> Range<f64> {
        if let Some(place) = self.layout.fragment(id) {
            return place.top..place.top + place.fragment.metrics.height;
        }
        let block = self.layout.block(id.block);
        block.map_or(0.0..0.0, |block| block.top..block.top + block.height)
    }

    /// Returns the heights of a target, or those of its element while that has no layout.
    fn heights_of_target(&self, target: Target, stop: &AccessibilityElement) -> Range<f64> {
        let frames = self.frames_of(target, stop, &[]);
        let heights = frames.iter().map(|frame| frame.top..frame.bottom);
        let heights = heights.reduce(|a, b| a.start.min(b.start)..a.end.max(b.end));
        heights.unwrap_or_else(|| self.heights_of(stop.fragment))
    }

    /// Returns what a target covers, line after line, without what `cards` hide.
    ///
    /// The result is empty while the text has no layout.
    fn frames_of(
        &self,
        target: Target,
        stop: &AccessibilityElement,
        cards: &[PlacedCard],
    ) -> Vec<document::Frame> {
        let id = stop.fragment;
        let part = &stop.part;
        if let Some(task) = part.task.filter(|_| target.is_box) {
            let frame = self.layout.task_box_frame(id, task.marker_start);
            return frame.into_iter().collect();
        }
        match part.kind {
            AccessibilityKind::CopyButton => {
                let button = self.button_of(id.block);
                let frame = button.map(|button| document::Frame {
                    left: button.area.left,
                    top: button.area.top,
                    right: button.area.right,
                    bottom: button.area.bottom,
                });
                frame.into_iter().collect()
            }
            AccessibilityKind::CodeView => {
                let place = self.view_place(id.block);
                let frame = place.map(|place| document::Frame {
                    left: place.frame.left,
                    top: place.frame.top,
                    right: place.frame.right,
                    bottom: place.frame.bottom,
                });
                frame.into_iter().collect()
            }
            AccessibilityKind::Cell { is_image: true, .. } | AccessibilityKind::Image => {
                let frame = self.layout.fragment(id).and_then(|place| {
                    let images = &place.fragment.value.as_ref()?.images;
                    let offset = part.range.start;
                    let index = images.binary_search_by_key(&offset, |image| image.text_offset);
                    let frame = images[index.ok()?].frame;
                    let on_card = CardContent::Block(id.block);
                    let card = cards.iter().find(|card| card.content == on_card);
                    let (mut left, mut right) = (frame.left, frame.right);
                    if let Some(card) = card {
                        left = (left - card.offset).max(card.columns.start);
                        right = (right - card.offset).min(card.columns.end);
                    }
                    (left < right).then_some(document::Frame {
                        left,
                        top: place.top + frame.top,
                        right,
                        bottom: place.top + frame.bottom,
                    })
                });
                frame.into_iter().collect()
            }
            _ => self.layout.link_frames(id, part.range.start, cards),
        }
    }
}

/// Returns the heights of the screen after it scrolled no farther than it takes to show some others.
fn moved_to(screen: &Range<f64>, heights: &Range<f64>) -> Range<f64> {
    let down = (heights.end - screen.end).max(0.0);
    let up = (heights.start - screen.start - down).min(0.0);
    screen.start + down + up..screen.end + down + up
}

/// Returns the [`code`](Target::code) of what takes the focus after a step, as
/// [`Document::next_focus`] describes, or -1.
///
/// `focused` is the code of what has the focus, or -1. `bottom` is in pixels. `cards` names those
/// that the reader scrolled, as [`ScrolledCards::read`] describes. `skipped_views` holds the numbers
/// of the stops whose views of the app take no focus, in ascending order.
unsafe extern "system" fn next_focus(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    focused: i32,
    is_coming: bool,
    step: i32,
    bottom: i32,
    tasks: bool,
    images: bool,
    cards: Reference,
    skipped_views: Reference,
) -> i32 {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |environment| {
            let step = Step::new(step)?;
            let cards = ScrolledCards::read(&environment.all_bytes(cards)?);
            let focused = Target::read(focused);
            let skipped_views = environment.integers(skipped_views)?;
            let listening = Listening {
                tasks,
                images,
                skipped_views: Some(&skipped_views),
            };
            let bottom = f64::from(bottom);
            with_document(document, |document| {
                let next = document.next_focus(focused, is_coming, step, bottom, listening, &cards);
                Ok(next.map_or(-1, Target::code))
            })
        })
    }
}

/// Returns what marks the target with the focus, as [`Document::focus_mark`] describes.
///
/// `focused` and `cards` are as in [`next_focus`].
unsafe extern "system" fn focus_mark(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    focused: i32,
    cards: Reference,
) -> Reference {
    // SAFETY: As in `next_focus`.
    unsafe {
        call(environment, |environment| {
            let cards = ScrolledCards::read(&environment.all_bytes(cards)?);
            with_document(document, |document| {
                let mark = Target::read(focused).map(|target| document.focus_mark(target, &cards));
                environment.byte_array(&mark.unwrap_or_default())
            })
        })
    }
}
