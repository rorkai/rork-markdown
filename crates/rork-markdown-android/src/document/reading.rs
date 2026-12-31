//! The long texts that another thread reads for a document.

use std::mem;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rork_markdown_core::{MathDelimiters, Parser, TextCounts};
use rork_markdown_layout::content::{DocumentContent, DocumentContentChange, PartChange};
use rork_markdown_layout::document::Dropped;
use rork_markdown_layout::element_layout::ElementLayouts;

use super::{Document, adds_formula, text, with_document};
use crate::elements::Fragment;
use crate::jni::{RawEnvironment, Reference};
use crate::job::{Job, RunningJob};
use crate::{call, give};

/// The length in UTF-8 bytes from which another thread reads a text from its start.
///
/// The main thread took up to 0.07 ms for each KB on an emulator (2026-12-30), which makes 3 ms for
/// this length and 70 ms for 1 MB. A view can show a shorter text in its first frame.
pub(super) const LONG_TEXT: usize = 40_960;

/// How a text that a new parser reads differs from the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Difference {
    /// All of it can be other text.
    Whole,
    /// Only its tasks are checked or unchecked.
    Tasks,
    /// More follows at its end.
    Growth,
}

impl Difference {
    /// Returns whether the blocks of the text before show until the new one is read.
    pub(super) fn keeps_blocks(self) -> bool {
        self != Self::Whole
    }
}

/// A long text that another thread reads.
pub(super) struct Reading {
    /// The newest text, which can differ from the one that the thread reads.
    pub(super) text: String,
    /// Whether nothing follows the newest text.
    pub(super) is_finished: bool,
    /// How the text differs from the one before, whose blocks can show until it is read.
    pub(super) difference: Difference,
    /// The job until a thread takes it.
    job: Option<ReadingJob>,
    /// Stops the job once the document has no use for the text.
    _running: RunningJob,
}

/// The work of the thread that reads a long text, which shares nothing with the document that
/// changes.
pub struct ReadingJob {
    text: String,
    is_finished: bool,
    math: MathDelimiters,
    difference: Difference,
    /// The content of the text before, or `None` for a text that starts over.
    kept: Option<DocumentContent>,
    read: Option<ReadText>,
    /// The earlier text of the document and what else it no longer shows, which go with the job
    /// because freeing them can take long.
    earlier: Option<(Parser, DocumentContent)>,
    dropped: Dropped<Fragment>,
    is_stopped: Arc<AtomicBool>,
}

impl ReadingJob {
    /// Reads the text unless the document stopped the job.
    pub fn run(&mut self) {
        if !self.is_stopped.load(Ordering::Relaxed) {
            let kept = self.kept.take().map(|content| (content, self.difference));
            let read = ReadText::new(&self.text, self.is_finished, self.math, kept);
            self.read = Some(read);
        }
    }
}

/// A text that a new parser read from its start.
struct ReadText {
    parser: Parser,
    /// Whether the parser holds back a carriage return at the end.
    holds_return: bool,
    content: DocumentContent,
    change: DocumentContentChange,
    has_formula: bool,
    /// How the text differs from the one before, which is [`Difference::Whole`] when the change
    /// names every part as new.
    difference: Difference,
}

impl ReadText {
    /// Reads a text, which keeps the parts of an earlier one that it does not change.
    ///
    /// A text that only checks tasks can also turn `[ ]: /a` into the definition of a link, which is
    /// no block. The blocks below then take the ids of those above them, so the document starts
    /// over. It does the same if a longer text gives other ids to the blocks above the last one.
    fn new(
        text: &str,
        is_finished: bool,
        math: MathDelimiters,
        earlier: Option<(DocumentContent, Difference)>,
    ) -> Self {
        let mut parser = Parser::with_math(math);
        let _ = parser.push(text.as_bytes());
        if is_finished {
            let _ = parser.finish();
        }
        let kept = earlier.and_then(|(mut content, difference)| {
            let change = if difference == Difference::Growth {
                content.follow_growth(&mut parser)?
            } else {
                Some(content.update(&mut parser)).filter(keeps_ids)?
            };
            Some((content, change, difference))
        });
        let (content, change, difference) = kept.unwrap_or_else(|| {
            let mut content = DocumentContent::new();
            let change = content.update(&mut parser);
            (content, change, Difference::Whole)
        });
        Self {
            holds_return: !is_finished && text.ends_with('\r'),
            has_formula: adds_formula(&content, &change),
            parser,
            content,
            change,
            difference,
        }
    }
}

/// Returns whether all blocks kept their ids in a change.
fn keeps_ids(change: &DocumentContentChange) -> bool {
    let mut parts = change.parts.iter();
    change.removed.is_empty()
        && parts.all(|part| matches!(part.change, PartChange::Elements { .. }))
}

impl Document {
    /// Reads a whole text from its start in place of the one so far, on another thread if it is
    /// long.
    ///
    /// Until a long text is read, the blocks of the one before stay if the new one only checks their
    /// tasks or goes on from their end. Otherwise nothing shows, and the document has a height that
    /// is estimated from the text.
    ///
    /// It returns whether the document starts over.
    pub(super) fn read_whole(
        &mut self,
        text: &str,
        is_finished: bool,
        difference: Difference,
    ) -> bool {
        if text.len() < LONG_TEXT {
            return self.read_here(text, is_finished, difference);
        }
        self.read_elsewhere(text, is_finished, difference);
        !difference.keeps_blocks()
    }

    /// Reads a whole text from its start on another thread, however long it is.
    fn read_elsewhere(&mut self, text: &str, is_finished: bool, difference: Difference) {
        let mut job = ReadingJob {
            text: text.to_owned(),
            is_finished,
            math: self.math,
            difference,
            kept: None,
            read: None,
            earlier: None,
            dropped: Dropped::default(),
            is_stopped: Arc::default(),
        };
        if difference.keeps_blocks() {
            job.kept = Some(self.content.clone());
        } else {
            self.leave_text();
            let parser = mem::replace(&mut self.parser, Parser::with_math(self.math));
            job.earlier = Some((parser, mem::take(&mut self.content)));
            self.holds_return = false;
        }
        self.reading = Some(Reading {
            text: text.to_owned(),
            is_finished,
            difference,
            _running: RunningJob(Arc::clone(&job.is_stopped)),
            job: Some(job),
        });
        self.wait_for_text();
    }

    /// Takes the job that reads the text, unless a thread has it already or none is needed.
    fn take_reading(&mut self) -> Option<ReadingJob> {
        let mut job = self.reading.as_mut()?.job.take()?;
        if let Some(shown) = &mut self.shown {
            job.dropped = shown.layout.take_dropped();
        }
        Some(job)
    }

    /// Reads a whole text on this thread, as [`read_whole`](Self::read_whole) does.
    fn read_here(&mut self, text: &str, is_finished: bool, difference: Difference) -> bool {
        let keeps_blocks = difference.keeps_blocks();
        let kept = keeps_blocks.then(|| (mem::take(&mut self.content), difference));
        self.show(ReadText::new(text, is_finished, self.math, kept))
    }

    /// Lets the layout wait for the text that another thread reads, if one does.
    pub(super) fn wait_for_text(&mut self) {
        let (Some(shown), Some(reading)) = (&mut self.shown, &self.reading) else {
            return;
        };
        match reading.difference {
            Difference::Whole => {}
            Difference::Tasks => return shown.layout.wait_for_edit(),
            Difference::Growth => return shown.layout.wait_for_growth(),
        }
        let counts = TextCounts::from_bytes(reading.text.as_bytes());
        let mut elements = ElementLayouts::new(&mut shown.elements);
        let change = shown.layout.wait_for_blocks(counts, &mut elements);
        shown.follow(change);
    }

    /// Stops the jobs and ends the selection, because other text takes the place of all of it.
    fn leave_text(&mut self) {
        self.running = None;
        self.first_screen = None;
        self.end_selection();
    }

    /// Shows a text that a new parser read, and returns whether the document starts over.
    fn show(&mut self, read: ReadText) -> bool {
        self.reading = None;
        let starts_over = !read.difference.keeps_blocks();
        if starts_over {
            self.leave_text();
        } else if let (Some(shown), Difference::Tasks) = (&mut self.shown, read.difference) {
            shown.layout.wait_for_edit();
        }
        self.parser = read.parser;
        self.holds_return = read.holds_return;
        self.content = read.content;
        self.has_formula |= read.has_formula;
        if starts_over {
            self.forget_earlier_images();
        }
        self.apply_to_layout(&read.change, starts_over);
        self.prepare_first_screen();
        starts_over
    }

    /// Shows the text that a job read and then what the text got in the meantime.
    ///
    /// It returns whether blocks go that showed until now.
    pub(super) fn install_text(&mut self, job: &mut ReadingJob) -> bool {
        if job.is_stopped.load(Ordering::Relaxed) {
            return false;
        }
        let (Some(read), Some(reading)) = (job.read.take(), self.reading.take()) else {
            return false;
        };
        let starts_over = self.show(read) && reading.difference.keeps_blocks();
        let starts_over = self.set_text(&reading.text) || starts_over;
        if reading.is_finished {
            self.finish();
        }
        starts_over
    }

    /// Reads the newest text on this thread, for a picture or a size that cannot wait for another
    /// thread.
    ///
    /// It returns whether blocks go that showed until now.
    fn read_now(&mut self) -> bool {
        self.wait_for_text();
        let Some(reading) = self.reading.take() else {
            return false;
        };
        let difference = reading.difference;
        let starts_over = self.read_here(&reading.text, reading.is_finished, difference);
        let first_screen = self.first_screen.as_mut();
        if let Some(job) = first_screen.and_then(|screen| screen.job.take()) {
            self.run_here(job);
        }
        if let Some(shown) = &mut self.shown {
            shown.did_show_first_screen();
        }
        starts_over && difference.keeps_blocks()
    }
}

/// Returns whether another thread reads the text.
pub(super) unsafe extern "system" fn is_reading(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> bool {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| Ok(document.reading.is_some()))
        })
    }
}

/// Lets another thread read the first text of a document, which [`take_reading`] then has a job for.
pub(super) unsafe extern "system" fn read_later(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    text: Reference,
    is_finished: bool,
) {
    // SAFETY: As in `is_reading`.
    unsafe {
        call(environment, |environment| {
            let text = text::read(environment, text)?;
            with_document(document, |document| {
                document.read_elsewhere(&text, is_finished, Difference::Whole);
                Ok(())
            })
        });
    }
}

/// Returns the address of the [`Job`] that reads a long text, or 0 when none waits for a thread.
pub(super) unsafe extern "system" fn take_reading(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i64 {
    // SAFETY: As in `is_reading`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                let job = document.take_reading();
                Ok(job.map_or(0, |job| give(Job::Reading(Box::new(job)))))
            })
        })
    }
}

/// Reads the newest text at once, and returns whether blocks go that showed until now.
pub(super) unsafe extern "system" fn read_now(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> bool {
    // SAFETY: As in `is_reading`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| Ok(document.read_now()))
        })
    }
}
