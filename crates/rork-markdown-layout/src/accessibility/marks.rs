//! Lists what a screen reader reads in another way than the text around it.

use std::ops::Range;

use crate::block_text::{BlockText, TextMarkerKind};

/// A stretch of a text that is more than its letters.
pub(super) struct Mark {
    pub(super) range: Range<u32>,
    pub(super) kind: MarkKind,
}

/// What a [`Mark`] is, with the index of a formula or an image in the text.
#[derive(Clone, Copy)]
pub(super) enum MarkKind {
    Heading { level: u32 },
    Formula(usize),
    Link { destination: u32 },
    Image(usize),
    Bullet,
    TaskBox { source_start: u32, is_checked: bool },
}

/// Returns the marks that a range of a text touches, by where they start. A heading comes before what
/// it holds, and a link before the images in it. A link that shows nothing is left out.
pub(super) fn marks(text: &BlockText, range: &Range<u32>) -> Vec<Mark> {
    let mut marks = Vec::new();
    for heading in &text.headings[touching(&text.headings, range, |heading| &heading.range)] {
        let level = heading.level;
        add(&mut marks, &heading.range, MarkKind::Heading { level });
    }
    let mut others = Vec::new();
    for index in touching(&text.formulas, range, |formula| &formula.range) {
        let formula = &text.formulas[index].range;
        add(&mut others, formula, MarkKind::Formula(index));
    }
    marks = merged(marks, others);
    let mut others = Vec::new();
    let links = &text.links[touching(&text.links, range, |link| &link.range)];
    for link in links.iter().filter(|link| !link.range.is_empty()) {
        let destination = link.destination;
        add(&mut others, &link.range, MarkKind::Link { destination });
    }
    marks = merged(marks, others);
    let mut others = Vec::new();
    for index in images_in(text, range) {
        let offset = text.attachments[index].offset;
        add(&mut others, &(offset..offset + 1), MarkKind::Image(index));
    }
    marks = merged(marks, others);
    let mut others = Vec::new();
    for marker in &text.markers[touching(&text.markers, range, |marker| &marker.range)] {
        let kind = match marker.kind {
            TextMarkerKind::Bullet { .. } => MarkKind::Bullet,
            TextMarkerKind::TaskBox {
                source_start,
                is_checked,
            } => MarkKind::TaskBox {
                source_start,
                is_checked,
            },
        };
        add(&mut others, &marker.range, kind);
    }
    merged(marks, others)
}

/// Returns the indexes of the images in a range of a text.
pub(super) fn images_in(text: &BlockText, range: &Range<u32>) -> Range<usize> {
    let images = &text.attachments;
    let first = images.partition_point(|image| image.offset < range.start);
    first
        ..images
            .partition_point(|image| image.offset < range.end)
            .max(first)
}

/// Returns the indexes of the items that touch a range, given in the order of the text.
fn touching<T>(items: &[T], range: &Range<u32>, of: fn(&T) -> &Range<u32>) -> Range<usize> {
    let first = items.partition_point(|item| of(item).end <= range.start);
    first
        ..items
            .partition_point(|item| of(item).start < range.end)
            .max(first)
}

fn add(marks: &mut Vec<Mark>, range: &Range<u32>, kind: MarkKind) {
    let range = range.clone();
    marks.push(Mark { range, kind });
}

/// Puts the marks of two lists into one in the order of the text. Of two that start together, the
/// one of `outer` comes first.
fn merged(outer: Vec<Mark>, inner: Vec<Mark>) -> Vec<Mark> {
    if outer.is_empty() || inner.is_empty() {
        return if inner.is_empty() { outer } else { inner };
    }
    let mut merged = Vec::with_capacity(outer.len() + inner.len());
    let mut inner = inner.into_iter().peekable();
    for mark in outer {
        while let Some(next) = inner.next_if(|next| next.range.start < mark.range.start) {
            merged.push(next);
        }
        merged.push(mark);
    }
    merged.extend(inner);
    merged
}
