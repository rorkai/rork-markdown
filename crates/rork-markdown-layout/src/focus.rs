//! Finds where an arrow key moves the focus of a keyboard in a document.
//!
//! The focus goes from one part that reacts to a tap to the next, such as a link, a task or a
//! button. Tab goes through them in the order of the text, which needs no rule. An arrow key goes
//! to the part that lies closest in its direction, and the rule is the same on every platform.

use crate::document::Frame;

/// An arrow key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArrowKey {
    /// The key that points up.
    Up,
    /// The key that points down.
    Down,
    /// The key that points to the left.
    Left,
    /// The key that points to the right.
    Right,
}

/// Returns the index of the part that an arrow key goes to, or `None` when the key does something
/// else, such as scroll the text.
///
/// Each part has a rectangle for every line that it covers. `focused` is the index of the part with
/// the focus, and `screen` is what the reader sees of the document.
///
/// - Down goes to the next line with a part, and there to the part closest to the side of the
///   focused one. Up does the same with the line before.
/// - Left and right go to the closest part on the same line.
/// - A line more than half a screen past the edge of the screen is too far, because the reader would
///   miss the text in between.
/// - If the reader scrolled away from the focused part, down starts at the top of the screen and up
///   at its bottom. The same happens without a focused part. Down then takes the first part of the
///   line, and up the last one.
///
/// # Example
///
/// ```
/// use rork_markdown_layout::document::Frame;
/// use rork_markdown_layout::focus::{ArrowKey, next_part};
///
/// let link = |left: f64, top: f64| {
///     vec![Frame { left, top, right: left + 40.0, bottom: top + 20.0 }]
/// };
/// let links = [link(0.0, 0.0), link(60.0, 0.0), link(0.0, 30.0)];
/// let screen = Frame { left: 0.0, top: 0.0, right: 300.0, bottom: 600.0 };
/// assert_eq!(next_part(&links, Some(0), ArrowKey::Right, &screen), Some(1));
/// assert_eq!(next_part(&links, Some(0), ArrowKey::Down, &screen), Some(2));
/// assert_eq!(next_part(&links, Some(2), ArrowKey::Down, &screen), None);
/// ```
#[must_use]
pub fn next_part(
    parts: &[Vec<Frame>],
    focused: Option<usize>,
    key: ArrowKey,
    screen: &Frame,
) -> Option<usize> {
    let screen = ahead(screen, key);
    let ahead_of = |frames: &Vec<Frame>| frames.iter().map(|frame| ahead(frame, key)).collect();
    let parts: Vec<Vec<Frame>> = parts.iter().map(ahead_of).collect();
    let shows = |frame: &Frame| frame.top < screen.bottom && frame.bottom > screen.top;
    let focused = focused.filter(|&index| {
        let frames = parts.get(index);
        frames.is_some_and(|frames| frames.iter().any(shows))
    });
    let own = focused.map_or(&[][..], |index| &parts[index]);
    let others = parts.iter().enumerate();
    let others = others.filter(|&(index, _)| Some(index) != focused);
    let others = others.flat_map(|(index, frames)| frames.iter().map(move |frame| (index, frame)));
    match key {
        ArrowKey::Down => on_next_line(own, others, &screen),
        ArrowKey::Up => on_next_line(own, others.rev(), &screen),
        ArrowKey::Left | ArrowKey::Right => on_same_line(own, others),
    }
}

/// Returns a rectangle as it lies in a document that is mirrored for the keys up and left, so that
/// every key points down or to the right.
fn ahead(frame: &Frame, key: ArrowKey) -> Frame {
    match key {
        ArrowKey::Down | ArrowKey::Right => *frame,
        ArrowKey::Up => Frame {
            top: -frame.bottom,
            bottom: -frame.top,
            ..*frame
        },
        ArrowKey::Left => Frame {
            left: -frame.right,
            right: -frame.left,
            ..*frame
        },
    }
}

fn on_next_line<'a>(
    own: &[Frame],
    others: impl Iterator<Item = (usize, &'a Frame)>,
    screen: &Frame,
) -> Option<usize> {
    let last = own.iter().max_by(|a, b| a.bottom.total_cmp(&b.bottom));
    let start = last.map_or(screen.top, |frame| frame.bottom);
    let end = screen.bottom + (screen.bottom - screen.top) / 2.0;
    let is_beside = |frame: &Frame| last.is_some_and(|last| are_level(last, frame));
    let is_below = |frame: &Frame| middle(frame) >= start && frame.top < end;
    let below = others.filter(|(_, frame)| is_below(frame) && !is_beside(frame));
    let below: Vec<_> = below.collect();
    let (_, highest) = below
        .iter()
        .min_by(|(_, a), (_, b)| a.top.total_cmp(&b.top))?;
    let on_line = below
        .iter()
        .filter(|(_, frame)| frame.top <= middle(highest));
    let Some(last) = last else {
        let mut on_line = on_line;
        return on_line.next().map(|&(index, _)| index);
    };
    let distances = |frame: &Frame| {
        let gap = (frame.left - last.right).max(last.left - frame.right);
        (gap.max(0.0), (center(frame) - center(last)).abs())
    };
    let closest = on_line.min_by(|(_, a), (_, b)| {
        let (a, b) = (distances(a), distances(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    closest.map(|&(index, _)| index)
}

fn on_same_line<'a>(
    own: &[Frame],
    others: impl Iterator<Item = (usize, &'a Frame)>,
) -> Option<usize> {
    let gap = |frame: &Frame| {
        let beside = own
            .iter()
            .filter(|own| are_level(own, frame) && center(frame) > center(own));
        let gaps = beside.map(|own| frame.left - own.right);
        gaps.min_by(f64::total_cmp)
    };
    let beside = others.filter_map(|(index, frame)| Some((index, gap(frame)?)));
    let closest = beside.min_by(|(_, a), (_, b)| a.total_cmp(b));
    closest.map(|(index, _)| index)
}

/// Returns whether two rectangles are on the same line, where one can be taller than the other.
fn are_level(a: &Frame, b: &Frame) -> bool {
    (a.top..a.bottom).contains(&middle(b)) || (b.top..b.bottom).contains(&middle(a))
}

/// Returns the height halfway between the top and the bottom.
fn middle(frame: &Frame) -> f64 {
    f64::midpoint(frame.top, frame.bottom)
}

/// Returns the place halfway between the left and the right edge.
fn center(frame: &Frame) -> f64 {
    f64::midpoint(frame.left, frame.right)
}
