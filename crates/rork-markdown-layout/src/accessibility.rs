//! What a screen reader reads in a document, and where it stops.
//!
//! A screen reader goes through a document stop by stop. [`parts`] cuts the text of an element into
//! the parts that are such stops, and [`spoken_text`] gives what the reader hears there. A
//! formula comes as tokens, because its words belong to the language of the reader and stay with the
//! platform. An [`AccessibilityTree`] numbers the parts of a whole document and keeps the numbers
//! while its text changes, so that the reader does not lose their place. [`text_beside`] finds the
//! letters, the words and the paragraphs that a reader steps through inside a stop.
//!
//! Offsets count UTF-16 code units from the start of the text of an element.

mod marks;
mod parts;
mod spoken;
mod steps;
mod tree;
mod words;

pub use parts::{AccessibilityKind, AccessibilityPart, AccessibilityTask, parts};
pub use spoken::{SpokenRun, spoken_text};
pub use steps::text_beside;
pub use tree::{
    AccessibilityContainer, AccessibilityContainerKind, AccessibilityElement, AccessibilityTree,
};
pub use words::FormulaLanguage;
