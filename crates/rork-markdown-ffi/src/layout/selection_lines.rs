//! The lines of the elements that hold the ends of a selection.
//!
//! The host draws an element from the lines that its layout gives, and the core keeps none of them.
//! A question about a place in the element lays it out again. An element whose text still arrives
//! would need that for each piece of text, which costs more the longer it is. A selection therefore
//! keeps the lines of the elements with its two ends from the layout that the host draws.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use rork_markdown_layout::document::FragmentId;
use rork_markdown_layout::element_layout::LaidOutElement;

use super::host::Drawn;

/// The lines of the elements that hold the start and the end of a selection.
///
/// The selection owns them, so they go away with it. A job of a document adds them on its own
/// thread.
#[derive(Debug, Default)]
pub(super) struct SelectionLines {
    ends: Mutex<[Option<End>; 2]>,
}

/// The host moves a job to another thread as a pointer, which hides from the compiler that both
/// threads share the lines.
const _: () = {
    const fn is_shared_by_threads<T: Send + Sync>() {}
    is_shared_by_threads::<SelectionLines>();
};

/// An element that holds an end of a selection.
#[derive(Debug)]
struct End {
    /// The address of the document.
    document: usize,
    element: FragmentId,
    /// What the host draws for the element with the lines that it comes from, or `None` until the
    /// next layout.
    latest: Option<(Arc<Drawn>, Arc<LaidOutElement>)>,
}

impl SelectionLines {
    /// Takes the elements of a document that hold the start and the end, where `None` stands for an
    /// end in another document.
    ///
    /// The lines of an element that no longer holds the end go away.
    pub(super) fn hold(&self, document: usize, elements: [Option<FragmentId>; 2]) {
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
    pub(super) fn of(&self, drawn: &Arc<Drawn>) -> Option<Arc<LaidOutElement>> {
        let ends = self.ends();
        let mut latest = ends.iter().flatten().filter_map(|end| end.latest.as_ref());
        let (_, lines) = latest.find(|(known, _)| Arc::ptr_eq(known, drawn))?;
        Some(Arc::clone(lines))
    }

    fn ends(&self) -> MutexGuard<'_, [Option<End>; 2]> {
        self.ends.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl End {
    fn is(&self, document: usize, element: FragmentId) -> bool {
        self.document == document && self.element == element
    }
}

/// The latest selection with an end in a document, which may have ended since.
#[derive(Clone, Debug)]
pub(super) struct HeldSelection {
    /// The address of the document.
    document: usize,
    lines: Weak<SelectionLines>,
}

impl HeldSelection {
    pub(super) fn new(document: usize, lines: &Arc<SelectionLines>) -> Self {
        Self {
            document,
            lines: Arc::downgrade(lines),
        }
    }

    /// Returns whether the selection has ended.
    pub(super) fn has_ended(&self) -> bool {
        self.lines.strong_count() == 0
    }

    /// Returns whether an element of the document holds an end of the selection.
    pub(super) fn has_end_in(&self, element: FragmentId) -> bool {
        self.lines.upgrade().is_some_and(|lines| {
            let ends = lines.ends();
            let mut ends = ends.iter().flatten();
            ends.any(|end| end.is(self.document, element))
        })
    }

    /// Keeps the lines of an element while it holds an end of the selection, in place of those of
    /// its earlier layout.
    pub(super) fn keep(&self, element: FragmentId, drawn: &Arc<Drawn>, lines: LaidOutElement) {
        let Some(selection) = self.lines.upgrade() else {
            return;
        };
        let lines = Arc::new(lines);
        for end in selection.ends().iter_mut().flatten() {
            if end.is(self.document, element) {
                end.latest = Some((Arc::clone(drawn), Arc::clone(&lines)));
            }
        }
    }
}
