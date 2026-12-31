//! The text of a document, which can grow at its end or give way to another one.

use std::borrow::Cow;

use rork_markdown_core::only_checks_tasks;
use rork_markdown_layout::content::DocumentContent;

use super::reading::{Difference, LONG_TEXT};
use super::{Document, with_document};
use crate::jni::{Environment, RawEnvironment, Reference};
use crate::{Failure, call};

impl Document {
    /// Returns the whole text so far, also while another thread reads it.
    pub(super) fn text(&self) -> Cow<'_, str> {
        if let Some(reading) = &self.reading {
            return Cow::Borrowed(&reading.text);
        }
        let text = self.parser.text();
        if self.holds_return {
            Cow::Owned(format!("{text}\r"))
        } else {
            Cow::Borrowed(text)
        }
    }

    /// Reads more of the text.
    ///
    /// The end of a finished text can mean something else once more follows, so the whole text is
    /// read again then, and the blocks so far stay until that is done. While another thread reads a
    /// long text, what is added waits for it.
    pub(super) fn append(&mut self, added: &str) {
        if added.is_empty() {
            return;
        }
        if let Some(reading) = &mut self.reading {
            reading.text.push_str(added);
            reading.is_finished = false;
        } else if self.parser.is_finished() || added.len() >= LONG_TEXT && self.text().is_empty() {
            let text = self.text().into_owned() + added;
            let shows_blocks = self.content.part_count() > 0;
            let difference = if shows_blocks {
                Difference::Growth
            } else {
                Difference::Whole
            };
            self.read_whole(&text, false, difference);
        } else {
            let _ = self.parser.push(added.as_bytes());
            self.holds_return = added.ends_with('\r');
            self.follow_parser();
        }
    }

    /// Shows a whole text in place of the one so far.
    ///
    /// If the text starts with the earlier one, it goes on as after [`append`](Self::append). If it
    /// only checks tasks, the blocks that it does not change keep their layout, and a finished
    /// document stays finished. The same text changes nothing.
    ///
    /// The call first frees what the document dropped before. A job does that while a view shows the
    /// document, but without a view every replaced text would stay in memory.
    ///
    /// While another thread reads a long text, a new text waits for it. Only blocks that still show
    /// do not wait and go at once, unless the new text goes on from theirs.
    ///
    /// It returns whether the document starts over. The blocks of the new text then take ids that
    /// those of the earlier one had.
    pub(super) fn set_text(&mut self, text: &str) -> bool {
        if let Some(shown) = &mut self.shown {
            drop(shown.layout.take_dropped());
        }
        let earlier = self.text();
        let only_checks_tasks = only_checks_tasks(text, &earlier);
        let added = text.strip_prefix(&*earlier);
        if let Some(reading) = &mut self.reading {
            if reading.difference.keeps_blocks() && !only_checks_tasks && added.is_none() {
                return self.read_whole(text, false, Difference::Whole);
            }
            reading.is_finished &= only_checks_tasks;
            text.clone_into(&mut reading.text);
            return false;
        }
        if let Some(added) = added {
            self.append(added);
            return false;
        }
        let is_finished = only_checks_tasks && self.parser.is_finished();
        let difference = if only_checks_tasks {
            Difference::Tasks
        } else {
            Difference::Whole
        };
        self.read_whole(text, is_finished, difference)
    }

    /// Returns where the text starts that the document hides because it can still become a formula,
    /// or -1 when it hides none.
    ///
    /// While another thread reads the text, the document cannot show what it hides.
    pub(super) fn hidden_start(&self) -> i32 {
        let content = self.reading.is_none().then_some(&self.content);
        let start = content.and_then(DocumentContent::hidden_wait);
        start.and_then(|start| start.try_into().ok()).unwrap_or(-1)
    }
}

/// Reads a text that Kotlin passes as UTF-8.
pub(super) fn read(environment: &Environment, text: Reference) -> Result<String, Failure> {
    String::from_utf8(environment.all_bytes(text)?)
        .map_err(|_| Failure::IllegalArgument("The text is not UTF-8.".to_owned()))
}

/// Returns the whole text as UTF-8.
pub(super) unsafe extern "system" fn text(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> Reference {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                environment.byte_array(document.text().as_bytes())
            })
        })
    }
}

/// Replaces the text and returns whether the document starts over.
pub(super) unsafe extern "system" fn set_text(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    text: Reference,
) -> bool {
    // SAFETY: As in `text`.
    unsafe {
        call(environment, |environment| {
            let text = read(environment, text)?;
            with_document(document, |document| Ok(document.set_text(&text)))
        })
    }
}

/// Returns the offset that [`Document::hidden_start`] describes.
pub(super) unsafe extern "system" fn hidden_start(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i32 {
    // SAFETY: As in `text`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| Ok(document.hidden_start()))
        })
    }
}
