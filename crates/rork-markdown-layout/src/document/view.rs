//! The views of an app that show code blocks in place of the built-in ones.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::RecordKind;

use super::block::Block;
use super::elements::CodeExcerpt;
use super::{DocumentLayout, DocumentLayoutChange, Host, take_serial};
use crate::content::{LINES_PER_ELEMENT, TextElement};
use crate::fragment::FragmentLines;

/// When a view of an app shows a code block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeViewKind {
    /// Once a later block or the end of the document has closed it. The built-in block shows until
    /// the view has a height.
    WhenClosed,
    /// From its first line on.
    Live,
}

/// What a change means for the views of an app and for the code highlighter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeEvent {
    /// A code block needs a view.
    ViewAdded {
        /// The id of the block.
        block: u64,
        /// Tells the view apart from the other views of the block.
        serial: u64,
        /// When the view shows the block.
        kind: CodeViewKind,
    },
    /// A code block no longer has its view.
    ViewRemoved {
        /// The id of the block.
        block: u64,
        /// The number that [`ViewAdded`](Self::ViewAdded) gave the view.
        serial: u64,
    },
    /// The code in a live view changed from a line on.
    CodeChanged {
        /// The id of the block.
        block: u64,
        /// The index of the line.
        line: usize,
    },
    /// A code block with a live view closed, or had closed before it got the view.
    Closed {
        /// The id of the block.
        block: u64,
    },
    /// The code that the highlighter received changed, so its colors are gone.
    ColorsDropped {
        /// The id of the block.
        block: u64,
    },
}

/// The view of an app for a code block.
#[derive(Clone, Debug)]
pub(super) struct CodeView {
    pub(super) serial: u64,
    pub(super) kind: CodeViewKind,
    language: Option<Box<str>>,
    /// Whether the app has made the view.
    is_ready: bool,
    /// The heights that the view asked for, by the bits of the widths of the block.
    heights: HashMap<u64, f64>,
    /// The height that the block shows, or `None` before the view was measured.
    pub(super) height: Option<f64>,
    /// The elements whose code the view has, or `None` before it got any.
    pub(super) received: Option<Vec<Arc<TextElement>>>,
    /// The index of the first element that changed since then.
    pub(super) first_changed: usize,
}

impl CodeView {
    pub(super) fn is_live(&self) -> bool {
        self.kind == CodeViewKind::Live
    }

    /// Returns whether the view shows the block in place of its fragments.
    pub(super) fn is_shown(&self) -> bool {
        self.height.is_some() || self.is_live()
    }

    /// Returns whether the app has made the view, which can then be measured.
    pub(super) fn is_hosted(&self) -> bool {
        self.is_ready || self.is_live()
    }

    /// Returns the height that the view asked for at a width.
    pub(super) fn height_at(&self, width: f64) -> Option<f64> {
        self.heights.get(&width.to_bits()).copied()
    }

    /// Records the height at a width.
    ///
    /// Another height than before at the same width means that the content of the view changed, so
    /// its heights at the other widths are gone.
    fn set_height(&mut self, width: f64, height: f64) {
        let earlier = self.height_at(width);
        if earlier.is_some_and(|earlier| earlier.total_cmp(&height).is_ne()) {
            self.forget_heights();
        }
        self.heights.insert(width.to_bits(), height);
    }

    pub(super) fn forget_heights(&mut self) {
        self.heights = HashMap::new();
    }
}

impl<T> Block<T> {
    /// Returns the event that tells the host to let go of the view of the block.
    pub(super) fn view_removal(&self) -> Option<CodeEvent> {
        let view = self.view.as_ref()?;
        Some(CodeEvent::ViewRemoved {
            block: self.id,
            serial: view.serial,
        })
    }
}

impl<T: FragmentLines> DocumentLayout<T> {
    /// Gives the code blocks their views again, after the app changed which languages it draws.
    pub fn code_views_changed(&mut self, host: &mut dyn Host) -> DocumentLayoutChange {
        let anchor = self.locate_anchor(None);
        let mut first_changed = self.blocks.len();
        for index in 0..self.block_count {
            let was_removed = self.remove_view(index, host);
            if self.update_view(index, host) || was_removed {
                first_changed = first_changed.min(index);
            }
        }
        self.restack(first_changed);
        self.report(anchor, host);
        self.take_change()
    }

    /// Records that the app has made the view of a closed code block.
    ///
    /// The built-in block shows until [`set_view_heights`](Self::set_view_heights) gives the view a
    /// height.
    pub fn view_is_ready(&mut self, block: u64, serial: u64) -> DocumentLayoutChange {
        if let Some(view) = self.view_mut(block).filter(|view| view.serial == serial)
            && !view.is_hosted()
        {
            view.is_ready = true;
            self.notify(0.0);
        }
        self.take_change()
    }

    /// Records the heights that views ask for at the widths of their blocks, by the ids of the
    /// blocks, and shows each view in place of its built-in block from then on.
    ///
    /// A view whose content changed can ask for another height at the same width. The document then
    /// asks again for its heights at the other widths.
    ///
    /// The blocks below the views move once for all of them.
    pub fn set_view_heights(
        &mut self,
        heights: &[(u64, f64)],
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        let mut anchor = None;
        let mut first_changed = None;
        for &(id, height) in heights {
            let Some(index) = self
                .index(id)
                .filter(|&index| self.blocks[index].view.is_some())
            else {
                continue;
            };
            let height = if height.is_finite() {
                height.max(0.0)
            } else {
                0.0
            };
            let width = self.card_column_width(index, host);
            let was_shown = self.blocks[index].is_in_view();
            let Some(view) = &mut self.blocks[index].view else {
                continue;
            };
            view.set_height(width, height);
            if was_shown && view.height == Some(height) {
                continue;
            }
            if first_changed.is_none() {
                anchor = self.locate_anchor(None);
            }
            if let Some(view) = &mut self.blocks[index].view {
                view.height = Some(height);
            }
            if !was_shown {
                self.drop_fragments(index, host);
            }
            first_changed = Some(first_changed.map_or(index, |first: usize| first.min(index)));
        }
        if let Some(first) = first_changed {
            self.restack(first);
            self.report(anchor, host);
        }
        self.take_change()
    }

    /// Asks for new heights of live views whose code changed.
    pub fn measure_views_again(
        &mut self,
        blocks: &[u64],
        host: &mut dyn Host,
    ) -> DocumentLayoutChange {
        let anchor = self.locate_anchor(None);
        let mut has_live_view = false;
        let mut first_resized = None;
        for &id in blocks {
            let Some(index) = self.index(id) else {
                continue;
            };
            let Some(view) = self.blocks[index]
                .view
                .as_mut()
                .filter(|view| view.is_live())
            else {
                continue;
            };
            has_live_view = true;
            view.forget_heights();
            if self.forget_empty_height(index, host) {
                first_resized = Some(first_resized.map_or(index, |first: usize| first.min(index)));
            }
        }
        if let Some(first) = first_resized {
            self.restack(first);
            self.report(anchor, host);
        } else if has_live_view {
            self.notify(0.0);
        }
        self.take_change()
    }

    fn view_mut(&mut self, block: u64) -> Option<&mut CodeView> {
        let index = self.index(block)?;
        self.blocks[index].view.as_mut()
    }

    /// Adds, keeps or removes the views of the blocks that a change can have closed or altered, and
    /// returns the first code block among them, whose height can have changed.
    ///
    /// Every block above the last one has closed already, unless it changed. A change can therefore
    /// close only the blocks that it changed and the one that was last before it. When it replaced
    /// the blocks or completed the document, it can close every block.
    pub(super) fn update_views(
        &mut self,
        changed: &[u64],
        last_block: Option<u64>,
        all: bool,
        host: &mut dyn Host,
    ) -> usize {
        if !host.has_code_views() {
            return self.blocks.len();
        }
        let mut indexes: Vec<usize> = if all {
            (0..self.block_count).collect()
        } else {
            let ids = changed.iter().copied().chain(last_block);
            let indexes = ids.filter_map(|id| self.index(id));
            indexes.filter(|&index| index < self.block_count).collect()
        };
        indexes.sort_unstable();
        indexes.dedup();
        let mut first = self.blocks.len();
        for index in indexes {
            self.update_view(index, host);
            if self.blocks[index].elements.kind() == Some(RecordKind::Code) {
                first = first.min(index);
            }
        }
        first
    }

    /// Adds, keeps or removes the view of a block, and returns whether its height can have changed.
    ///
    /// A block that a later block or the end of the document closed stays closed.
    fn update_view(&mut self, index: usize, host: &mut dyn Host) -> bool {
        if index >= self.block_count || self.blocks[index].elements.kind() != Some(RecordKind::Code)
        {
            return self.remove_view(index, host);
        }
        let is_finished = self.is_finished(index);
        let block = &mut self.blocks[index];
        let was_closed = block.is_closed;
        block.is_closed |= is_finished;
        let is_closed = block.is_closed;
        let id = block.id;
        let mut height_changed = false;
        if let Some(view) = &block.view {
            if view.language.as_deref() == block.elements.code_language() {
                if !was_closed && is_closed && view.is_live() {
                    self.events.push(CodeEvent::Closed { block: id });
                }
                return false;
            }
            height_changed = self.remove_view(index, host);
        }
        let language = self.blocks[index].elements.code_language();
        let Some(kind) = host.code_view(language) else {
            return height_changed;
        };
        if kind == CodeViewKind::WhenClosed && !is_closed {
            return height_changed;
        }
        let view = CodeView {
            serial: take_serial(),
            kind,
            language: self.blocks[index].elements.code_language().map(Box::from),
            is_ready: false,
            heights: HashMap::new(),
            height: None,
            received: None,
            first_changed: 0,
        };
        self.events.push(CodeEvent::ViewAdded {
            block: id,
            serial: view.serial,
            kind,
        });
        self.blocks[index].view = Some(view);
        if kind == CodeViewKind::Live {
            if is_closed {
                self.events.push(CodeEvent::Closed { block: id });
            }
            self.drop_fragments(index, host);
            return true;
        }
        height_changed
    }

    /// Removes the view of a block, so that the built-in block shows again, and returns whether its
    /// height can have changed.
    pub(super) fn remove_view(&mut self, index: usize, host: &mut dyn Host) -> bool {
        let block = &mut self.blocks[index];
        let was_shown = block.is_in_view();
        self.events.extend(block.view_removal());
        block.view = None;
        if was_shown {
            self.changed.add(index);
            self.estimate_whole_block(index, host);
            self.invalidate(index, 0);
        }
        was_shown
    }

    /// Forgets a height of zero, so that the block shows what it showed before its view was first
    /// measured, and returns whether the height of the block changed.
    ///
    /// The host finds the views to measure by their area, and a block without height has none.
    pub(super) fn forget_empty_height(&mut self, index: usize, host: &mut dyn Host) -> bool {
        let view = self.blocks[index].view.as_mut();
        let Some(view) = view.filter(|view| view.height == Some(0.0)) else {
            return false;
        };
        view.height = None;
        self.changed.add(index);
        self.estimate_whole_block(index, host);
        self.invalidate(index, 0);
        true
    }

    /// Brings the view of a block up to date after its elements changed from a record on.
    ///
    /// The text of a closed block does not change. After a change the block had therefore not
    /// closed, so its view goes and it counts as open until it closes again.
    pub(super) fn view_code_changed(&mut self, index: usize, record: usize, host: &mut dyn Host) {
        let block = &mut self.blocks[index];
        let is_open = !block.is_closed;
        if let Some(view) = block.view.as_mut().filter(|view| is_open && view.is_live()) {
            let line = block.elements.code_line_holding(record);
            view.first_changed = view.first_changed.min(line / LINES_PER_ELEMENT);
            self.events.push(CodeEvent::CodeChanged {
                block: block.id,
                line,
            });
            self.estimate_whole_block(index, host);
        } else {
            self.remove_view(index, host);
            self.blocks[index].is_closed = false;
        }
    }

    /// Lets go of the fragments of a block once its view shows, or before a part of a list or a quote
    /// turns from text into markers or a card, or back.
    pub(super) fn drop_fragments(&mut self, index: usize, host: &mut dyn Host) {
        self.queue.remove(self.blocks[index].id);
        self.clear_fragments(index);
        self.blocks[index].set_estimate(0.0);
        let view = self.blocks[index].view.as_ref();
        if view.is_some_and(CodeView::is_live) {
            self.estimate_whole_block(index, host);
        }
    }

    /// Returns the code of a closed block, or `None` while the block is open.
    pub(super) fn closed_code(block: &Block<T>) -> Option<CodeExcerpt> {
        let is_closed = block.is_closed;
        is_closed.then(|| CodeExcerpt::of_every_line(&block.elements))
    }

    /// Records how many lines the latest call of the code highlighter for a block received, or
    /// `None` after the host dropped its colors.
    pub fn set_highlighted_lines(&mut self, block: u64, lines: Option<usize>) {
        if let Some(index) = self.index(block) {
            self.blocks[index].highlighted_lines = lines;
        }
    }

    /// Records that a code block shows other colors from a line on, so that it lays out again from
    /// there unless a view shows it.
    ///
    /// `has_colors` tells whether the block has any colors now.
    pub fn code_colors_changed(&mut self, block: u64, line: usize, has_colors: bool) {
        if let Some(index) = self.index(block) {
            self.blocks[index].has_code_colors = has_colors;
            self.invalidate(index, line / LINES_PER_ELEMENT);
        }
    }

    /// Returns the lines of a code block from the one that holds a record to the last one that the
    /// highlighter received.
    pub(super) fn highlighted_code(block: &Block<T>, record: usize) -> Option<CodeExcerpt> {
        let lines = block.highlighted_lines?;
        let range: Range<usize> = block.elements.code_line_holding(record).min(lines)..lines;
        Some(CodeExcerpt::new(&block.elements, range))
    }

    /// Drops the colors of a block if its code no longer matches the code that the highlighter
    /// received.
    pub(super) fn drop_outdated_colors(&mut self, index: usize, received: Option<&CodeExcerpt>) {
        let block = &mut self.blocks[index];
        if received.is_none_or(|received| received.matches(&block.elements)) {
            return;
        }
        block.highlighted_lines = None;
        self.events
            .push(CodeEvent::ColorsDropped { block: block.id });
        if std::mem::take(&mut block.has_code_colors) {
            self.invalidate(index, 0);
        }
    }
}
