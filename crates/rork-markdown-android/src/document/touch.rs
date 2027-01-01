//! The links and the boxes of tasks that a finger finds in a document.

use std::ops::Range;

use rork_markdown_core::is_task_unchanged;
use rork_markdown_layout::document::{self, CardContent, PlacedCard, TaskReach};

use super::{Document, Shown, whole, with_document};
use crate::card::{Card, CardId};
use crate::drawing::Frame;
use crate::jni::{RawEnvironment, Reference};
use crate::{Failure, call};

/// The length in bytes of the marker of a task, such as `[ ]`.
const MARKER_LENGTH: usize = 3;

/// A task whose box a finger is on.
pub(super) struct PressedTask {
    /// The whole text that the reader saw.
    text: String,
    /// The offset of the marker in UTF-16 code units.
    marker_start: u32,
    /// The offset in bytes of the end of the marker.
    marker_end: usize,
}

/// A point of a document and how far the card under it is scrolled.
struct Touch {
    x: f64,
    y: f64,
    card: CardId,
    offset: f64,
}

impl Touch {
    fn new(x: f32, y: f32, card: CardId, offset: i32) -> Self {
        Self {
            x: x.into(),
            y: y.into(),
            card,
            offset: offset.into(),
        }
    }
}

impl Document {
    /// Returns the link under a finger as bytes, which are none without a link.
    ///
    /// Every number has 32 bits and starts with its highest byte. The number of the rectangles that
    /// the link covers comes first. The left, top, right and bottom edge of each follow in whole
    /// pixels, and the address as UTF-8.
    fn link_at(&self, touch: &Touch) -> Vec<u8> {
        let found = self.shown.as_ref().and_then(|shown| {
            let cards = shown.cards_under(touch);
            shown.layout.link_at(touch.x, touch.y, 0.0, &cards)
        });
        let Some(link) = found else {
            return Vec::new();
        };
        let count = u32::try_from(link.frames.len()).unwrap_or(0);
        let mut bytes = count.to_be_bytes().to_vec();
        for frame in link.frames {
            for edge in [frame.left, frame.top, frame.right, frame.bottom] {
                bytes.extend(whole(edge).to_be_bytes());
            }
        }
        bytes.extend(link.destination.as_bytes());
        bytes
    }

    /// Returns whether a finger that landed on a link to an address can still open it.
    fn has_link(&self, destination: &str) -> bool {
        let shown = self.shown.as_ref();
        shown.is_some_and(|shown| shown.layout.has_link(destination))
    }

    /// Returns the offset of the marker of the task whose box a finger means.
    ///
    /// A box on the screen can be older than the text. It counts only if both agree on whether the
    /// task is done.
    fn task_at(&self, touch: &Touch, reach: &TaskReach) -> Option<u32> {
        let shown = self.shown.as_ref()?;
        let cards = shown.cards_under(touch);
        let touched = shown.layout.task_box_at(touch.x, touch.y, reach, &cards)?;
        let task = touched.task_box;
        let is_current = self.has_marker(task.marker_start, task.is_checked);
        is_current.then_some(task.marker_start)
    }

    /// Returns whether the newest text has the marker of a task at an offset, which says whether the
    /// task is done.
    ///
    /// While another thread reads that text, the offsets of the text before are the same in it.
    pub(super) fn has_marker(&self, marker_start: u32, is_checked: bool) -> bool {
        let end = self.marker_end(marker_start);
        match self.text().get(end - MARKER_LENGTH..end) {
            Some("[ ]") => !is_checked,
            Some("[x]" | "[X]") => is_checked,
            _ => false,
        }
    }

    /// Remembers a task that [`task_at`](Self::task_at) found until the finger lifts, or forgets the
    /// one before.
    fn press_task(&mut self, marker_start: Option<u32>) {
        self.pressed_task = marker_start.map(|marker_start| PressedTask {
            text: self.text().into_owned(),
            marker_start,
            marker_end: self.marker_end(marker_start),
        });
    }

    /// Returns the offset in bytes of the end of a marker.
    fn marker_end(&self, marker_start: u32) -> usize {
        self.parser.source().byte_offset(marker_start as usize) + MARKER_LENGTH
    }

    /// Returns the offset of the marker of the pressed task, or `None` when the text changed and the
    /// task can be another one.
    fn release_task(&mut self) -> Option<u32> {
        let pressed = self.pressed_task.take()?;
        let shown = self.shown.as_ref()?;
        let is_there = is_task_unchanged(&self.text(), &pressed.text, pressed.marker_end)
            && shown.layout.has_task(pressed.marker_start);
        is_there.then_some(pressed.marker_start)
    }
}

impl Shown {
    /// Returns the cards at the height of a finger, where the one under it is scrolled.
    fn cards_under(&self, touch: &Touch) -> Vec<PlacedCard> {
        self.placed_cards(touch.y..touch.y.next_up(), |id| {
            if id == touch.card { touch.offset } else { 0.0 }
        })
    }

    /// Returns the cards in some heights, where each lies as far to the left as `offset_of` says.
    ///
    /// A paragraph there adds the cards of all its wide formulas, because a link can go on over
    /// several of its lines.
    pub(super) fn placed_cards(
        &self,
        heights: Range<f64>,
        offset_of: impl Fn(CardId) -> f64,
    ) -> Vec<PlacedCard> {
        let (blocks, _) = self.cards(heights.clone());
        let scrolled = |card: &Card, content| PlacedCard {
            content,
            frame: placed(card.outside),
            columns: card.frame.left..card.frame.right,
            offset: offset_of(card.id),
        };
        let blocks = blocks.iter();
        let blocks = blocks.map(|card| scrolled(card, CardContent::Block(card.id.block)));
        let fragments = self.layout.fragments_drawing_in(heights);
        let formulas = fragments.flat_map(|place| {
            let formulas = place
                .fragment
                .value
                .iter()
                .flat_map(|shown| &shown.formulas);
            formulas.map(move |formula| {
                let card = formula.card(place.id.block, place.top);
                let content = CardContent::Line {
                    fragment: place.id,
                    line: formula.line,
                };
                scrolled(&card, content)
            })
        });
        blocks.chain(formulas).collect()
    }
}

fn placed(frame: Frame) -> document::Frame {
    document::Frame {
        left: frame.left,
        top: frame.top,
        right: frame.right,
        bottom: frame.bottom,
    }
}

/// Returns an offset as Kotlin reads it, which is -1 for `None`.
fn offset(start: Option<u32>) -> i32 {
    start.and_then(|start| start.try_into().ok()).unwrap_or(-1)
}

/// Returns the link at a point, as [`Document::link_at`] describes it.
pub(super) unsafe extern "system" fn link_at(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    x: f32,
    y: f32,
    block: i64,
    formula: i32,
    part: i32,
    card_offset: i32,
) -> Reference {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                let card = CardId::new(block, formula, part);
                let touch = Touch::new(x, y, card, card_offset);
                environment.byte_array(&document.link_at(&touch))
            })
        })
    }
}

/// Returns whether the document has a link to an address, as [`Document::has_link`] describes it.
pub(super) unsafe extern "system" fn has_link(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    address: Reference,
) -> bool {
    // SAFETY: As in `link_at`.
    unsafe {
        call(environment, |environment| {
            let address = environment.all_bytes(address)?;
            with_document(document, |document| {
                Ok(document.has_link(&String::from_utf8_lossy(&address)))
            })
        })
    }
}

/// Returns the offset of the marker of the task under a finger, or -1 without one.
///
/// `reach` holds the shortest side of the area around a box, and how far it can reach past the left
/// and the right edge of the text.
pub(super) unsafe extern "system" fn task_at(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    x: f32,
    y: f32,
    reach: Reference,
    block: i64,
    formula: i32,
    part: i32,
    card_offset: i32,
) -> i32 {
    // SAFETY: As in `link_at`.
    unsafe {
        call(environment, |environment| {
            let [shortest_side, past_left, past_right] = environment.floats(reach)?[..] else {
                let message = "The reach of a box needs three numbers.".to_owned();
                return Err(Failure::IllegalArgument(message));
            };
            let reach = TaskReach {
                shortest_side: shortest_side.into(),
                past_left: past_left.into(),
                past_right: past_right.into(),
            };
            with_document(document, |document| {
                let card = CardId::new(block, formula, part);
                let touch = Touch::new(x, y, card, card_offset);
                Ok(offset(document.task_at(&touch, &reach)))
            })
        })
    }
}

/// Remembers a task by the offset of its marker, which [`task_at`] gave for the text of now, or
/// forgets the one before for -1.
pub(super) unsafe extern "system" fn press_task(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    marker_start: i32,
) {
    // SAFETY: As in `link_at`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.press_task(u32::try_from(marker_start).ok());
                Ok(())
            })
        });
    }
}

/// Forgets the task under a finger that lifts, and returns the offset of its marker, or -1 when the
/// task is not the one that the reader saw any more.
pub(super) unsafe extern "system" fn release_task(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i32 {
    // SAFETY: As in `link_at`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| Ok(offset(document.release_task())))
        })
    }
}
