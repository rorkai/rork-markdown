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

/// A long text that another thread reads.
pub(super) struct Reading {
    /// The newest text, which can differ from the one that the thread reads.
    pub(super) text: String,
    /// Whether nothing follows the newest text.
    pub(super) is_finished: bool,
    /// Whether the text only checks tasks of the one before, whose blocks show until it is read.
    pub(super) is_edit: bool,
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
    /// The content before the tasks were checked, or `None` for a text that starts over.
    edited: Option<DocumentContent>,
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
            let edited = self.edited.take();
            let read = ReadText::new(&self.text, self.is_finished, self.math, edited);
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
    /// Whether the change names every part of the text as new.
    starts_over: bool,
}

impl ReadText {
    /// Reads a text, which keeps the parts of `edited` that it does not change.
    ///
    /// A text that only checks tasks can also turn `[ ]: /a` into the definition of a link, which is
    /// no block. The blocks below then take the ids of those above them, so the document starts
    /// over.
    fn new(
        text: &str,
        is_finished: bool,
        math: MathDelimiters,
        edited: Option<DocumentContent>,
    ) -> Self {
        let mut parser = Parser::with_math(math);
        let _ = parser.push(text.as_bytes());
        if is_finished {
            let _ = parser.finish();
        }
        let kept = edited.and_then(|mut content| {
            let change = content.update(&mut parser);
            keeps_ids(&change).then_some((content, change))
        });
        let starts_over = kept.is_none();
        let (content, change) = kept.unwrap_or_else(|| {
            let mut content = DocumentContent::new();
            let change = content.update(&mut parser);
            (content, change)
        });
        Self {
            holds_return: !is_finished && text.ends_with('\r'),
            has_formula: adds_formula(&content, &change),
            parser,
            content,
            change,
            starts_over,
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
    /// tasks. Otherwise nothing shows, and the document has a height that is estimated from the
    /// text.
    ///
    /// It returns whether the document starts over.
    pub(super) fn read_whole(&mut self, text: &str, is_finished: bool, is_edit: bool) -> bool {
        if text.len() < LONG_TEXT {
            return self.read_here(text, is_finished, is_edit);
        }
        self.read_elsewhere(text, is_finished, is_edit);
        !is_edit
    }

    /// Reads a whole text from its start on another thread, however long it is.
    fn read_elsewhere(&mut self, text: &str, is_finished: bool, is_edit: bool) {
        let mut job = ReadingJob {
            text: text.to_owned(),
            is_finished,
            math: self.math,
            edited: None,
            read: None,
            earlier: None,
            dropped: Dropped::default(),
            is_stopped: Arc::default(),
        };
        if is_edit {
            job.edited = Some(self.content.clone());
        } else {
            self.leave_text();
            let parser = mem::replace(&mut self.parser, Parser::with_math(self.math));
            job.earlier = Some((parser, mem::take(&mut self.content)));
            self.holds_return = false;
        }
        self.reading = Some(Reading {
            text: text.to_owned(),
            is_finished,
            is_edit,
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
    fn read_here(&mut self, text: &str, is_finished: bool, is_edit: bool) -> bool {
        let edited = is_edit.then(|| mem::take(&mut self.content));
        self.show(ReadText::new(text, is_finished, self.math, edited))
    }

    /// Lets the layout wait for the text that another thread reads, if one does.
    pub(super) fn wait_for_text(&mut self) {
        let (Some(shown), Some(reading)) = (&mut self.shown, &self.reading) else {
            return;
        };
        if reading.is_edit {
            shown.layout.wait_for_edit();
            return;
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
        if read.starts_over {
            self.leave_text();
        } else if let Some(shown) = &mut self.shown {
            shown.layout.wait_for_edit();
        }
        self.parser = read.parser;
        self.holds_return = read.holds_return;
        self.content = read.content;
        self.has_formula |= read.has_formula;
        if read.starts_over {
            self.forget_earlier_images();
        }
        self.apply_to_layout(&read.change, read.starts_over);
        self.prepare_first_screen();
        read.starts_over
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
        let starts_over = self.show(read) && reading.is_edit;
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
        let is_edit = reading.is_edit;
        let starts_over = self.read_here(&reading.text, reading.is_finished, is_edit);
        let first_screen = self.first_screen.as_mut();
        if let Some(job) = first_screen.and_then(|screen| screen.job.take()) {
            self.run_here(job);
        }
        if let Some(shown) = &mut self.shown {
            shown.did_show_first_screen();
        }
        starts_over && is_edit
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
                document.read_elsewhere(&text, is_finished, false);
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
