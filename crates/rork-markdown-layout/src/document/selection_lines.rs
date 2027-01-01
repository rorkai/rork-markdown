//! The lines of the elements that hold the ends of a selection.
//!
//! A host draws an element from the lines that its layout gives, and the document keeps none of
//! them. A question about a place in the element lays it out again. An element whose text still
//! arrives would need that for each piece of text, which costs more the longer it is. A selection
//! therefore keeps the lines of the elements with its two ends from the layout that the host draws.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::FragmentId;
use crate::element_layout::LaidOutElement;

/// The lines of the elements that hold the start and the end of a selection.
///
/// `T` is what the host draws for an element. Each layout of the element makes another one, which
/// tells its lines from those of the other layouts. The selection owns the lines, so they go away
/// with it. A job of a document adds them on its own thread.
#[derive(Debug)]
pub struct SelectionLines<T: ?Sized> {
    ends: Mutex<[Option<End<T>>; 2]>,
}

/// An element that holds an end of a selection.
#[derive(Debug)]
struct End<T: ?Sized> {
    /// The number of the document.
    document: usize,
    element: FragmentId,
    /// What the host draws for the element with the lines that it comes from, or `None` until the
    /// next layout.
    latest: Option<(Arc<T>, Arc<LaidOutElement>)>,
}

impl<T: ?Sized> Default for SelectionLines<T> {
    fn default() -> Self {
        Self {
            ends: Mutex::new([None, None]),
        }
    }
}

impl<T: ?Sized> SelectionLines<T> {
    /// Takes the elements of a document that hold the start and the end, where `None` stands for an
    /// end in another document.
    ///
    /// `document` tells the documents of the selection apart. The lines of an element that no longer
    /// holds the end go away.
    pub fn hold(&self, document: usize, elements: [Option<FragmentId>; 2]) {
        let mut ends = self.ends();
        for (end, element) in ends.iter_mut().zip(elements) {
            let Some(element) = element else {
                continue;
            };
            if !end.as_ref().is_some_and(|end| end.is(document, element)) {
                *end = Some(End {
                    document,
                    element,
                    latest: None,
                });
            }
        }
    }

    /// Returns the lines behind what the host draws for an element, if the selection kept them.
    #[must_use]
    pub fn of(&self, drawn: &Arc<T>) -> Option<Arc<LaidOutElement>> {
        let ends = self.ends();
        let mut latest = ends.iter().flatten().filter_map(|end| end.latest.as_ref());
        let (_, lines) = latest.find(|(known, _)| Arc::ptr_eq(known, drawn))?;
        Some(Arc::clone(lines))
    }

    fn ends(&self) -> MutexGuard<'_, [Option<End<T>>; 2]> {
        self.ends.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: ?Sized> End<T> {
    fn is(&self, document: usize, element: FragmentId) -> bool {
        self.document == document && self.element == element
    }
}

/// The latest selection with an end in a document, which may have ended since.
#[derive(Debug)]
pub struct HeldSelection<T: ?Sized> {
    /// The number of the document.
    document: usize,
    lines: Weak<SelectionLines<T>>,
}

impl<T: ?Sized> Clone for HeldSelection<T> {
    fn clone(&self) -> Self {
        Self {
            document: self.document,
            lines: Weak::clone(&self.lines),
        }
    }
}

impl<T: ?Sized> HeldSelection<T> {
    /// Takes the lines of a selection with an end in a document, with the number that
    /// [`SelectionLines::hold`] got for the document.
    #[must_use]
    pub fn new(document: usize, lines: &Arc<SelectionLines<T>>) -> Self {
        Self {
            document,
            lines: Arc::downgrade(lines),
        }
    }

    /// Returns whether the selection has ended.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.lines.strong_count() == 0
    }

    /// Returns whether an element of the document holds an end of the selection.
    #[must_use]
    pub fn has_end_in(&self, element: FragmentId) -> bool {
        self.lines.upgrade().is_some_and(|lines| {
            let ends = lines.ends();
            let mut ends = ends.iter().flatten();
            ends.any(|end| end.is(self.document, element))
        })
    }

    /// Returns the lines behind what the host draws for an element, if the selection kept them.
    #[must_use]
    pub fn of(&self, drawn: &Arc<T>) -> Option<Arc<LaidOutElement>> {
        self.lines.upgrade()?.of(drawn)
    }

    /// Keeps the lines of an element while it holds an end of the selection, in place of those of
    /// its earlier layout.
    pub fn keep(&self, element: FragmentId, drawn: &Arc<T>, lines: &Arc<LaidOutElement>) {
        let Some(selection) = self.lines.upgrade() else {
            return;
        };
        for end in selection.ends().iter_mut().flatten() {
            if end.is(self.document, element) {
                end.latest = Some((Arc::clone(drawn), Arc::clone(lines)));
            }
        }
    }
}
