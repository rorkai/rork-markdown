//! The code that a view of an app has of its block, and what the view still lacks.

use std::mem;
use std::sync::Arc;

use super::DocumentLayout;
use super::elements::code_lines;
use crate::analysis::grapheme_cluster_ends;
use crate::content::TextElement;

const LINE_FEED: u16 = 0x0A;

/// The code that a view of an app lacks, in UTF-16.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewCode {
    /// All code of the block, in place of what the view has.
    Whole(Vec<u16>),
    /// What follows the code that the view has, which is never empty.
    Added(Vec<u16>),
}

impl<T> DocumentLayout<T> {
    /// Returns the code that the view of a block lacks, and notes that the view has it from now on.
    ///
    /// `is_new_view` says that the app made another view for the block since the call before, which
    /// then gets the whole code. The result is `None` when the view has all code, and when the
    /// document has no view with the id.
    ///
    /// The lines are joined by line feeds as in [`code`](Self::code), and the one before a line
    /// arrives together with that line. A view gets the whole code again when the text changed the
    /// code before its end, or when the new code goes on with the last grapheme cluster that the
    /// view has.
    ///
    /// The time of a call grows with the elements that changed, which are the last lines of the block
    /// while code arrives, and not with the length of the block.
    pub fn new_code(&mut self, id: u64, is_new_view: bool) -> Option<NewCode> {
        let index = self.index(id)?;
        let block = &mut self.blocks[index];
        let items = block.elements.items();
        let view = block.view.as_mut()?;
        let first_changed = mem::replace(&mut view.first_changed, usize::MAX);
        let Some(received) = view.received.as_mut().filter(|_| !is_new_view) else {
            view.received = Some(items.to_vec());
            return Some(NewCode::Whole(code_from(items, 0)));
        };
        let first = first_changed.min(received.len()).min(items.len());
        let known = code_from(received, first);
        let latest = code_from(items, first);
        received.truncate(first);
        received.extend_from_slice(&items[first..]);
        match latest.strip_prefix(&known[..]) {
            Some([]) => None,
            Some(added) if starts_cluster(&latest, known.len()) => {
                Some(NewCode::Added(added.to_vec()))
            }
            _ => Some(NewCode::Whole(code_from(items, 0))),
        }
    }
}

/// Returns the lines of a code block from an element on, each after the line feed that parts it from
/// the line before.
fn code_from(items: &[Arc<TextElement>], first: usize) -> Vec<u16> {
    let mut code = Vec::new();
    for (index, line) in code_lines(&items[first..], 0..usize::MAX)
        .iter()
        .enumerate()
    {
        if first > 0 || index > 0 {
            code.push(LINE_FEED);
        }
        code.extend(line);
    }
    code
}

/// Returns whether a grapheme cluster starts at an offset of some code.
fn starts_cluster(code: &[u16], offset: usize) -> bool {
    let (before, after) = code.split_at(offset);
    let is_ascii = |unit: &u16| *unit < 0x80;
    if before.last().is_some_and(is_ascii) && after.first().is_some_and(is_ascii) {
        return true;
    }
    let start = before.iter().rposition(|&unit| unit == LINE_FEED);
    let end = after.iter().position(|&unit| unit == LINE_FEED);
    let start = start.map_or(0, |feed| feed + 1);
    if start == offset || end == Some(0) {
        return true;
    }
    let known = String::from_utf16_lossy(&code[start..offset]).len();
    let line = &code[start..end.map_or(code.len(), |end| offset + end)];
    let line = String::from_utf16_lossy(line);
    grapheme_cluster_ends(&line).any(|end| end == known)
}
