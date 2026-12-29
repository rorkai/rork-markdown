//! The text of a document, which can grow at its end or give way to another one.

use std::borrow::Cow;

use rork_markdown_core::{MathDelimiters, Parser, only_checks_tasks};
use rork_markdown_layout::content::{DocumentContent, PartChange};

use super::{Document, with_document};
use crate::jni::{Environment, RawEnvironment, Reference};
use crate::{Failure, call};

impl Document {
    /// Returns the whole text so far.
    pub(super) fn text(&self) -> Cow<'_, str> {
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
    /// read again then.
    pub(super) fn append(&mut self, added: &str) {
        if added.is_empty() {
            return;
        }
        if self.parser.is_finished() {
            let text = self.text().into_owned() + added;
            self.replace_text(&text);
        } else {
            self.push(added);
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
    /// It returns whether the document starts over. The blocks of the new text then take ids that
    /// those of the earlier one had.
    fn set_text(&mut self, text: &str) -> bool {
        if let Some(shown) = &mut self.shown {
            drop(shown.layout.take_dropped());
        }
        let earlier = self.text();
        if let Some(added) = text.strip_prefix(&*earlier) {
            self.append(added);
            return false;
        }
        if only_checks_tasks(text, &earlier) && self.check_tasks(text) {
            return false;
        }
        self.replace_text(text);
        true
    }

    /// Shows a text that differs only in the boxes of tasks, and returns whether all blocks kept
    /// their ids.
    ///
    /// Such an edit can also turn `[ ]: /a` into the definition of a link, which is no block. The
    /// blocks below then take the ids of those above them, and nothing shows until the document
    /// starts over.
    fn check_tasks(&mut self, text: &str) -> bool {
        let is_finished = self.parser.is_finished();
        self.parse(text);
        if is_finished {
            let _ = self.parser.finish();
            self.holds_return = false;
        }
        let change = self.content.update(&mut self.parser);
        let mut parts = change.parts.iter();
        let keeps_ids = change.removed.is_empty()
            && parts.all(|part| matches!(part.change, PartChange::Elements { .. }));
        if keeps_ids {
            if let Some(shown) = &mut self.shown {
                shown.layout.wait_for_edit();
            }
            self.apply(&change, false);
        }
        keeps_ids
    }

    /// Drops the document for the one of another text, and stops the job that runs.
    fn replace_text(&mut self, text: &str) {
        self.running = None;
        self.end_selection();
        self.parse(text);
        self.content = DocumentContent::new();
        let change = self.content.update(&mut self.parser);
        self.forget_earlier_images();
        self.apply(&change, true);
    }

    /// Reads a whole text with a new parser.
    fn parse(&mut self, text: &str) {
        self.parser = Parser::with_math(MathDelimiters::ALL);
        self.holds_return = false;
        self.push(text);
    }

    fn push(&mut self, added: &str) {
        let _ = self.parser.push(added.as_bytes());
        self.holds_return = added.ends_with('\r');
    }

    /// Returns where the text starts that the document hides because it can still become a formula,
    /// or -1 when it hides none.
    pub(super) fn hidden_start(&self) -> i32 {
        let start = self.content.hidden_wait();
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
