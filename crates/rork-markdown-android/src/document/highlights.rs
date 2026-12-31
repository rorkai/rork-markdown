//! The calls of the highlighter that colors the code of a document.

use std::collections::BTreeSet;
use std::mem;
use std::sync::Arc;

use rork_markdown_core::RecordKind;
use rork_markdown_layout::block_text::CodeColor;
use rork_markdown_layout::code_highlights::{
    CodeHighlight, HighlightCalls, first_changed_line, line_colors,
};
use rork_markdown_layout::content::DocumentContentChange;
use rork_markdown_layout::document::{CodeEvent, CodeLines};

use super::{Document, with_document};
use crate::elements::CodeColors;
use crate::jni::{NativeMethod, RawEnvironment, Reference};
use crate::{Failure, borrow, call, free, give};

/// Returns the functions that `CoreLibrary` declares for the highlighter of a document.
pub fn functions() -> [NativeMethod; 8] {
    [
        NativeMethod::new(
            c"documentHighlightCode",
            c"(JZ)V",
            highlight_code as *const _,
        ),
        NativeMethod::new(
            c"documentTakeHighlight",
            c"(J)J",
            take_highlight as *const _,
        ),
        NativeMethod::new(
            c"documentShowHighlight",
            c"(JJ)Z",
            show_highlight as *const _,
        ),
        NativeMethod::new(c"documentEndPause", c"(JJ)V", end_pause as *const _),
        NativeMethod::new(c"highlightCode", c"(J)[B", code as *const _),
        NativeMethod::new(c"highlightLanguage", c"(J)[B", language as *const _),
        NativeMethod::new(c"highlightColor", c"(J[B)V", color as *const _),
        NativeMethod::new(c"highlightFree", c"(J)V", free_highlight as *const _),
    ]
}

/// The id of a block and the number that tells it apart from an earlier one with the same id.
type BlockKey = (u64, u64);

/// What a document knows about the highlighter of the app.
#[derive(Default)]
pub struct Highlights {
    is_on: bool,
    calls: HighlightCalls<BlockKey>,
    /// The ids of the blocks that can need a call.
    changed: BTreeSet<u64>,
    /// Whether every block of code can need one.
    has_changed_all: bool,
}

/// A call of the highlighter for the first lines of a block, which another thread makes.
pub struct Highlight {
    block: BlockKey,
    /// The number of the call.
    call: u64,
    code: CodeLines,
    /// The number of UTF-16 code units of each line, once the thread read the code.
    line_lengths: Vec<u32>,
    /// The colors that the block shows when the call starts.
    earlier: Arc<[CodeColor]>,
    colors: Arc<[CodeColor]>,
    /// The first line whose colors changed.
    first_change: Option<u32>,
}

impl Highlight {
    /// Returns the lines as one text, with a line feed between them.
    fn text(&mut self) -> String {
        let lines = self.code.lines();
        let lengths = lines.iter().map(|line| line.len());
        self.line_lengths = lengths
            .map(|length| length.try_into().unwrap_or(u32::MAX))
            .collect();
        String::from_utf16_lossy(&lines.join(&0x0A))
    }

    /// Takes the colors of the highlighter, as three numbers for each part of the code.
    ///
    /// The first two are the UTF-16 offsets where the part starts and ends, and the third is an ARGB
    /// color.
    fn color(&mut self, bytes: &[u8]) {
        let (numbers, _) = bytes.as_chunks::<4>();
        let numbers: Vec<_> = numbers
            .iter()
            .map(|bytes| u32::from_be_bytes(*bytes))
            .collect();
        let (parts, _) = numbers.as_chunks::<3>();
        let highlights: Vec<_> = parts
            .iter()
            .map(|&[start, end, color]| CodeHighlight {
                range: start..end,
                color: color_number(color),
            })
            .collect();
        self.colors = line_colors(&highlights, &self.line_lengths).into();
        self.first_change = first_changed_line(&self.earlier, &self.colors);
    }
}

/// Returns the number of an ARGB color, which is the color itself.
///
/// The first 64 numbers are those of [`Color`](crate::style::Color). As ARGB colors they are
/// transparent, and so is the number that stands for all transparent colors here.
const fn color_number(color: u32) -> u32 {
    const TRANSPARENT: u32 = 0x00FF_FFFF;
    if color >> 24 == 0 { TRANSPARENT } else { color }
}

impl Document {
    /// Calls another highlighter from now on, or shows all code in the color of the style.
    ///
    /// The code keeps its colors until the other highlighter gives new ones, so that it does not
    /// show without them in between.
    fn highlight_code(&mut self, is_on: bool) {
        let highlights = &mut self.highlights;
        highlights.is_on = is_on;
        highlights.has_changed_all = is_on;
        highlights.changed.clear();
        highlights.calls.restart_all();
        if is_on {
            return;
        }
        if let Some(shown) = &mut self.shown {
            let colors = Arc::clone(shown.elements.code_colors());
            shown.elements.set_code_colors(CodeColors::default());
            for (block, _) in colors.keys() {
                shown.layout.set_highlighted_lines(*block, None);
                shown.layout.code_colors_changed(*block, 0, false);
            }
        }
    }

    /// Notes which code a change of the text touched, and drops the colors that no longer fit.
    ///
    /// `events` are those of the layout after the change.
    pub(super) fn note_changed_code(
        &mut self,
        change: &DocumentContentChange,
        events: &[CodeEvent],
        starts_over: bool,
    ) {
        let is_complete = self.parser.is_finished();
        let (Some(shown), highlights) = (&mut self.shown, &mut self.highlights) else {
            return;
        };
        for event in events {
            if let CodeEvent::ColorsDropped { block } = *event
                && let Some(place) = shown.layout.block(block)
            {
                let block = (block, place.version);
                highlights.calls.restart(block);
                shown.elements.code_colors_mut().remove(&block);
            }
        }
        if starts_over || !change.removed.is_empty() {
            let layout = &shown.layout;
            let is_there = |(id, version): BlockKey| {
                let place = layout.block(id);
                place.is_some_and(|place| place.version == version)
            };
            highlights.calls.retain(is_there);
            if !shown.elements.code_colors().is_empty() {
                let colors = shown.elements.code_colors_mut();
                colors.retain(|block, _| is_there(*block));
            }
        }
        if starts_over || is_complete {
            highlights.has_changed_all = true;
            highlights.changed.clear();
        } else if highlights.is_on && !highlights.has_changed_all {
            let changed = change.parts.iter().map(|part| part.id);
            highlights.changed.extend(changed);
        }
    }

    /// Returns the next call of the highlighter, or `None` when no code needs one now.
    fn take_highlight(&mut self) -> Option<Highlight> {
        let highlights = &mut self.highlights;
        let shown = self.shown.as_mut().filter(|_| highlights.is_on)?;
        if mem::take(&mut highlights.has_changed_all) {
            let blocks = shown.layout.blocks();
            let code = blocks.filter(|block| block.kind == Some(RecordKind::Code));
            highlights.changed = code.map(|block| block.id).collect();
        }
        while let Some(id) = highlights.changed.pop_first() {
            let Some(line_count) = shown.layout.ended_line_count(id) else {
                continue;
            };
            let Some(place) = shown.layout.block(id) else {
                continue;
            };
            let block = (id, place.version);
            let Some(call) = highlights.calls.start(block, line_count) else {
                continue;
            };
            let code = shown.layout.first_lines(id, line_count)?;
            shown.layout.set_highlighted_lines(id, Some(line_count));
            let earlier = shown.elements.code_colors().get(&block);
            return Some(Highlight {
                block,
                call,
                code,
                line_lengths: Vec::new(),
                earlier: earlier.map_or_else(Arc::default, Arc::clone),
                colors: Arc::default(),
                first_change: None,
            });
        }
        None
    }

    /// Gives a block the colors of a call, and returns whether it needs another layout.
    ///
    /// Nothing changes when the block or the highlighter is another one by now.
    fn show_highlight(&mut self, highlight: &Highlight) -> bool {
        let Highlight { block, call, .. } = *highlight;
        let highlights = &mut self.highlights;
        let shown = self.shown.as_mut();
        let Some(shown) = shown.filter(|_| highlights.calls.is_current(block, call)) else {
            return false;
        };
        let Some(line) = highlight.first_change else {
            return false;
        };
        let colors = shown.elements.code_colors_mut();
        if highlight.colors.is_empty() {
            colors.remove(&block);
        } else {
            colors.insert(block, Arc::clone(&highlight.colors));
        }
        let has_colors = !highlight.colors.is_empty();
        shown
            .layout
            .code_colors_changed(block.0, line as usize, has_colors);
        true
    }

    /// Lets the block of a call have the next one if it needs one.
    fn end_pause(&mut self, highlight: &Highlight) {
        let Highlight { block, call, .. } = *highlight;
        if self.highlights.calls.end_pause(block, call) {
            self.highlights.changed.insert(block.0);
        }
    }
}

unsafe extern "system" fn highlight_code(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    is_on: bool,
) {
    // SAFETY: The virtual machine passes the environment of the thread, and `CoreDocument` a document
    // that it has not freed and that no other call uses.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.highlight_code(is_on);
                Ok(())
            })
        });
    }
}

/// Returns the address of a [`Highlight`], or 0 when no code needs a call now.
unsafe extern "system" fn take_highlight(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i64 {
    // SAFETY: As in `highlight_code`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                Ok(document.take_highlight().map_or(0, give::<Highlight>))
            })
        })
    }
}

unsafe extern "system" fn show_highlight(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    highlight: i64,
) -> bool {
    // SAFETY: As in `highlight_code`, and `HighlightCall` passes a call that it has not freed and that
    // no other call uses.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                Ok(document.show_highlight(borrow::<Highlight>(highlight)))
            })
        })
    }
}

unsafe extern "system" fn end_pause(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    highlight: i64,
) {
    // SAFETY: As in `show_highlight`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.end_pause(borrow::<Highlight>(highlight));
                Ok(())
            })
        });
    }
}

/// Returns the code that the highlighter gets, as UTF-8.
unsafe extern "system" fn code(
    environment: *mut RawEnvironment,
    _library: Reference,
    highlight: i64,
) -> Reference {
    // SAFETY: The virtual machine passes the environment of the thread, and `HighlightCall` a call that
    // it has not freed and that no other call uses.
    unsafe {
        call(environment, |environment| {
            environment.byte_array(borrow::<Highlight>(highlight).text().as_bytes())
        })
    }
}

/// Returns the word that names the language of the code as UTF-8, or nothing without one.
unsafe extern "system" fn language(
    environment: *mut RawEnvironment,
    _library: Reference,
    highlight: i64,
) -> Reference {
    // SAFETY: As in `code`.
    unsafe {
        call(environment, |environment| {
            let language = borrow::<Highlight>(highlight).code.language();
            environment.byte_array(language.unwrap_or_default().as_bytes())
        })
    }
}

/// Takes the colors of the highlighter, as [`Highlight::color`] reads them.
unsafe extern "system" fn color(
    environment: *mut RawEnvironment,
    _library: Reference,
    highlight: i64,
    colors: Reference,
) {
    // SAFETY: As in `code`.
    unsafe {
        call(environment, |environment| -> Result<(), Failure> {
            borrow::<Highlight>(highlight).color(&environment.all_bytes(colors)?);
            Ok(())
        });
    }
}

unsafe extern "system" fn free_highlight(
    environment: *mut RawEnvironment,
    _library: Reference,
    highlight: i64,
) {
    // SAFETY: As in `code`. `HighlightCall` never uses the address again.
    unsafe {
        call(environment, |_| {
            free::<Highlight>(highlight);
            Ok(())
        });
    }
}
