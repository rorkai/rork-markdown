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

/// Returns the marks of a text by where they start. A heading comes before what it holds, and a link
/// before the images in it. A link that shows nothing is left out.
pub(super) fn marks(text: &BlockText) -> Vec<Mark> {
    let mut marks = Vec::new();
    for heading in &text.headings {
        let level = heading.level;
        add(&mut marks, &heading.range, MarkKind::Heading { level });
    }
    let mut others = Vec::new();
    for (index, formula) in text.formulas.iter().enumerate() {
        add(&mut others, &formula.range, MarkKind::Formula(index));
    }
    marks = merged(marks, others);
    let mut others = Vec::new();
    for link in text.links.iter().filter(|link| !link.range.is_empty()) {
        let destination = link.destination;
        add(&mut others, &link.range, MarkKind::Link { destination });
    }
    marks = merged(marks, others);
    let mut others = Vec::new();
    for (index, image) in text.attachments.iter().enumerate() {
        let range = image.offset..image.offset + 1;
        add(&mut others, &range, MarkKind::Image(index));
    }
    marks = merged(marks, others);
    let mut others = Vec::new();
    for marker in &text.markers {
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
