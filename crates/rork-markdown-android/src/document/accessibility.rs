//! What a screen reader reads in a document.

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_layout::accessibility::{
    AccessibilityContainerKind, AccessibilityElement, AccessibilityKind, AccessibilityTree,
    FormulaLanguage, SpokenRun, spoken_text, text_beside,
};
use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::document::{
    self, CopiedText, DocumentText, FragmentId, FragmentPlace, KeptTexts, LaidOutText,
    TextPosition, TextSelection, TextUnit,
};
use rork_markdown_layout::fragment::FragmentLines;
use rork_markdown_math::Spoken;

use super::keyboard::{Listening, Target};
use super::selection::{ScrolledCards, SelectedTexts, in_format, unit};
use super::{Document, Shown, with_document};
use crate::call;
use crate::drawing::{Frame, whole};
use crate::elements::Fragment;
use crate::font_state::SystemBreaks;
use crate::jni::{NativeMethod, RawEnvironment, Reference};

/// Returns the functions that `CoreLibrary` declares for a screen reader.
pub fn functions() -> [NativeMethod; 7] {
    [
        NativeMethod::new(c"documentFollowStops", c"(JIIZZ)J", follow as *const _),
        NativeMethod::new(c"documentStops", c"(J)[B", stops as *const _),
        NativeMethod::new(c"documentStop", c"(JI)[B", stop as *const _),
        NativeMethod::new(c"documentStopPlace", c"(JI)[B", place as *const _),
        NativeMethod::new(c"documentStopAt", c"(JFF[B)I", stop_at as *const _),
        NativeMethod::new(c"documentCopiedStop", c"(JII)[B", copied as *const _),
        NativeMethod::new(c"textBeside", c"([BIIZ)J", beside as *const _),
    ]
}

/// The stops of a screen reader in a document, with the texts that it asked for last.
#[derive(Default)]
pub(super) struct Stops {
    tree: AccessibilityTree,
    kept: KeptTexts,
}

/// A stop with its index.
type Found<'a> = (usize, &'a AccessibilityElement);

impl Stops {
    /// Returns the stop at an index that Kotlin has from the latest update, or `None` past the last
    /// one.
    fn at(&self, index: i32) -> Option<&AccessibilityElement> {
        self.tree.element_at(usize::try_from(index).ok()?)
    }

    /// Returns the stop with a number, or `None` when the text no longer has it.
    pub(super) fn with_number(&self, number: u32) -> Option<&AccessibilityElement> {
        self.tree.element(number)
    }

    /// Returns the stops of the latest update in their order.
    pub(super) fn all(
        &self,
    ) -> impl DoubleEndedIterator<Item = &AccessibilityElement> + ExactSizeIterator {
        self.tree.elements()
    }

    /// Lets go of the texts, because the images in them got boxes or lost them.
    pub(super) fn forget_texts(&mut self) {
        self.kept = KeptTexts::default();
    }
}

/// Collects the numbers and texts of an answer.
///
/// Every number has 32 bits and starts with its highest byte. A text is UTF-8 after the number of
/// its bytes.
#[derive(Default)]
pub(super) struct Answer(pub(super) Vec<u8>);

impl Answer {
    /// Adds a number.
    ///
    /// The compiler would otherwise repeat this code at every place that adds one, which takes more
    /// than 1 KB of the library.
    #[inline(never)]
    pub(super) fn number(&mut self, number: i32) {
        self.0.extend(number.to_be_bytes());
    }

    /// Adds a number that Kotlin holds in 31 bits, or -1 for `None` and for one that needs more.
    pub(super) fn count(&mut self, count: Option<impl TryInto<i32>>) {
        let count = count.and_then(|count| count.try_into().ok());
        self.number(count.unwrap_or(-1));
    }

    fn text(&mut self, text: &str) {
        self.count(Some(text.len()));
        self.0.extend(text.as_bytes());
    }

    /// Adds the id and the version of the block of an element, in 64 bits each.
    pub(super) fn block(&mut self, element: FragmentId) {
        for number in [element.block, element.version] {
            self.0.extend(number.to_be_bytes());
        }
    }
}

impl Document {
    /// Follows the text, and returns the number of the stop that has the focus of a screen reader now
    /// and what has that of a keyboard.
    ///
    /// The arguments have both before the change. The focus of a screen reader goes from a stop that
    /// is gone to the one in its place, or to the closest one with something to say. That of a
    /// keyboard goes to the closest one that reacts to a tap.
    ///
    /// Both stay as they are before the first layout and while another thread reads a text that shows
    /// nothing until then, because the text can still have their stops.
    fn follow_stops(
        &mut self,
        reader: Option<u32>,
        keyboard: Option<Target>,
        listening: Listening<'_>,
    ) -> (Option<u32>, Option<Target>) {
        if self.waits_for_stops() {
            return (reader, keyboard);
        }
        let Some(shown) = &mut self.shown else {
            return (reader, keyboard);
        };
        let Stops { tree, kept } = &mut shown.stops;
        let mut texts = SelectedTexts::new(&shown.layout, &mut shown.elements, kept);
        let blocks = &self.parser.document().blocks;
        let focused = [reader, keyboard.map(|target| target.number)];
        let [read, stop] = tree.update(&shown.layout, blocks, &mut texts, focused);
        let is_read =
            |stop: &AccessibilityElement| !stop.part.is_silent || Some(stop.number) == focused[0];
        let read = read.and_then(|number| shown.closest_stop(number, is_read));
        let kept = |(target, number)| shown.kept_target(target, number, listening);
        (
            read.map(|stop| stop.number),
            keyboard.zip(stop).and_then(kept),
        )
    }

    /// Returns whether another thread reads a text that shows nothing until then.
    pub(super) fn waits_for_stops(&self) -> bool {
        self.reading
            .as_ref()
            .is_some_and(|text| !text.difference.keeps_blocks())
    }

    /// Returns how the stops lie in each other, as the latest [`follow_stops`](Self::follow_stops)
    /// found them.
    ///
    /// The number of the lists and tables comes first, and for each of them its own number, that of
    /// the list around it or -1, and then 0, the count of its items and its level for a list, or 1 and
    /// the counts of its rows and columns for a table. After the count of the stops, each has its
    /// number and that of the list or the table around it or -1. Last come the count of the stops
    /// that views of the app show, and the number of each with the id of its block in 64 bits.
    ///
    /// The answer is empty as long as `follow_stops` finds no text.
    fn stops(&self) -> Vec<u8> {
        let mut answer = Answer::default();
        let Some(shown) = self.shown.as_ref().filter(|_| !self.waits_for_stops()) else {
            return answer.0;
        };
        let tree = &shown.stops.tree;
        answer.count(Some(tree.containers().len()));
        for container in tree.containers() {
            answer.count(Some(container.number));
            answer.count(container.parent);
            let (kind, sizes) = match container.kind {
                AccessibilityContainerKind::List { item_count, level } => (0, [item_count, level]),
                AccessibilityContainerKind::Table {
                    row_count,
                    column_count,
                } => (1, [row_count, column_count]),
            };
            answer.number(kind);
            for size in sizes {
                answer.count(Some(size));
            }
        }
        answer.count(Some(tree.elements().len()));
        for element in tree.elements() {
            answer.count(Some(element.number));
            answer.count(element.container);
        }
        let is_shown_by_app = |element: &&AccessibilityElement| is_view(element);
        let views: Vec<_> = tree.elements().filter(is_shown_by_app).collect();
        answer.count(Some(views.len()));
        for element in views {
            answer.count(Some(element.number));
            answer.0.extend(element.fragment.block.to_be_bytes());
        }
        answer.0
    }

    /// Returns what the stop at an index of the latest [`stops`](Self::stops) is and says, or nothing
    /// past the last one.
    ///
    /// These numbers come first.
    ///
    /// 1. What the stop is: 0 for text, 1 for a formula, 2 for a link, 3 for an image, 4 for a
    ///    cell, 5 for the name of the language in the row above code, 6 for the button there, 7
    ///    for code that a view of the app shows and 8 for a cell that holds nothing but an image.
    /// 2. The level of the heading that it is, or -1.
    /// 3. The place in its list of the item that it starts, or the row of a cell, or -1.
    /// 4. The column of a cell, or -1.
    /// 5. Whether the task that it starts is done, which is 0 or 1, or -1 without a task.
    /// 6. The offset of the marker of that task in UTF-16 code units, or -1 without one in the
    ///    current text.
    /// 7. Whether it starts a quote.
    /// 8. Whether it has text to copy.
    /// 9. Whether a screen reader leaves it out, because it has nothing to say there.
    /// 10. The language of its formulas, which is 0 for English and 1 for Russian.
    ///
    /// The address of its link follows, which is empty without one, and then the count of the parts
    /// of its text. A part is 0 and a text, or 1 for a bullet, or 2, the count of the tokens of a
    /// formula and the tokens. [`token`] tells what a token has. For a button, the id and the version
    /// of its block come last, in 64 bits each.
    fn stop(&mut self, index: i32) -> Vec<u8> {
        let Some((element, source)) = self.stop_with_source(index) else {
            return Vec::new();
        };
        let part = &element.part;
        let task = part
            .task
            .filter(|task| self.has_marker(task.marker_start, task.is_checked));
        let Some(shown) = &mut self.shown else {
            return Vec::new();
        };
        let Stops { tree, kept } = &mut shown.stops;
        let mut texts = SelectedTexts::new(&shown.layout, &mut shown.elements, kept);
        let Some(text) = texts.text(element.fragment) else {
            return Vec::new();
        };
        let runs = if is_view(&element) {
            let code = shown.layout.code(element.fragment.block);
            let code = String::from_utf16_lossy(&code.unwrap_or_default());
            vec![SpokenRun::Text(code)]
        } else {
            spoken_text(&source, &text, part)
        };
        let mut answer = Answer::default();
        let (kind, destination) = match part.kind {
            AccessibilityKind::Text => (0, None),
            AccessibilityKind::Formula => (1, None),
            AccessibilityKind::Link { destination } => (2, Some(destination)),
            AccessibilityKind::Image => (3, None),
            AccessibilityKind::Cell { is_image: true, .. } => (8, None),
            AccessibilityKind::Cell { destination, .. } => (4, destination),
            AccessibilityKind::CodeLanguage => (5, None),
            AccessibilityKind::CopyButton => (6, None),
            AccessibilityKind::CodeView => (7, None),
        };
        answer.number(kind);
        answer.count(part.heading_level);
        if let AccessibilityKind::Cell { column, .. } = part.kind {
            answer.count(Some(element.fragment.element));
            answer.count(Some(column));
        } else {
            answer.count(element.position);
            answer.number(-1);
        }
        answer.count(part.task.map(|task| u32::from(task.is_checked)));
        answer.count(task.map(|task| task.marker_start));
        answer.number(part.starts_quote.into());
        let can_copy = part.copied.as_ref().is_some_and(|range| !range.is_empty());
        answer.number(can_copy.into());
        answer.number(part.is_silent.into());
        let has_formula = runs.iter().any(|run| matches!(run, SpokenRun::Formula(_)));
        let is_russian =
            has_formula && tree.formula_language(element.fragment) == FormulaLanguage::Russian;
        answer.number(is_russian.into());
        let destination = destination.and_then(|index| source.string(index));
        answer.text(destination.unwrap_or_default());
        answer.count(Some(runs.len()));
        for run in &runs {
            match run {
                SpokenRun::Text(text) => {
                    answer.number(0);
                    answer.text(text);
                }
                SpokenRun::Bullet => answer.number(1),
                SpokenRun::Formula(tokens) => {
                    answer.number(2);
                    answer.count(Some(tokens.len()));
                    for spoken in tokens {
                        token(&mut answer, spoken);
                    }
                }
            }
        }
        if part.kind == AccessibilityKind::CopyButton {
            answer.block(element.fragment);
        }
        answer.0
    }

    /// Returns where a stop lies, or nothing past the last one.
    ///
    /// Its left, top, right and bottom edge in whole pixels come first, and then the top and the
    /// bottom of the text that holds it, whether its text has a layout, which is 0 or 1, and the id of
    /// its table in 64 bits.
    ///
    /// The text that holds a link or an image is that of the stop before it in the same paragraph or
    /// cell. For any other stop it is the stop itself.
    /// The id is -1 outside of tables. The edges of a cell and of a link in it are those with the
    /// card of the table at its start, and they can lie past the edges of the card. For text that has
    /// no layout yet, the edges are those of its block, and the id is -1.
    fn stop_place(&mut self, index: i32) -> Vec<u8> {
        let Some(shown) = &mut self.shown else {
            return Vec::new();
        };
        let Some(element) = shown.stops.at(index).cloned() else {
            return Vec::new();
        };
        let id = element.fragment;
        let place = shown.layout.fragment(id);
        let fragment = place.and_then(|place| place.fragment.value.as_ref());
        let is_row = fragment.is_some_and(|fragment| fragment.columns.is_some());
        let laid_out = shown.frame_of(&element);
        let frame = laid_out.or_else(|| {
            let block = shown.layout.block(id.block)?;
            Some(Frame {
                left: 0.0,
                top: block.top,
                right: shown.layout.width(),
                bottom: block.top + block.height,
            })
        });
        let Some(frame) = frame else {
            return Vec::new();
        };
        let around = shown.text_around(index, &element).unwrap_or(frame);
        let mut answer = Answer::default();
        for edge in [frame.left, frame.top, frame.right, frame.bottom] {
            answer.number(whole(edge));
        }
        answer.number(whole(around.top.min(frame.top)));
        answer.number(whole(around.bottom.max(frame.bottom)));
        answer.number(laid_out.is_some().into());
        let table = if is_row { id.block.cast_signed() } else { -1 };
        answer.0.extend(table.to_be_bytes());
        answer.0
    }

    /// Returns the index of the stop under a finger, or of the closest one on the line that the
    /// height of the finger finds.
    ///
    /// A finger on a link or an image finds that and not the text around it. In the row above code,
    /// it finds the button or else the name of the language, and on a view of the app the stop of the
    /// whole view.
    fn stop_at(&mut self, x: f64, y: f64, cards: &ScrolledCards) -> Option<usize> {
        let shown = self.shown.as_mut()?;
        let button = shown.button_at(x, y).map(|(block, _)| block);
        if let Some(block) = button.or_else(|| shown.row_at(x, y)) {
            let is_meant = |element: &AccessibilityElement| match element.part.kind {
                AccessibilityKind::CodeLanguage => button.is_none(),
                AccessibilityKind::CopyButton => true,
                _ => false,
            };
            let mut stops = shown.stops.tree.elements();
            return stops.position(|stop| stop.fragment.block == block && is_meant(stop));
        }
        let mut blocks = shown.layout.blocks_in(y..y.next_up());
        if let Some(view) = blocks.find(|block| block.is_in_view) {
            let mut stops = shown.stops.tree.elements();
            return stops.position(|stop| stop.fragment.block == view.id && is_view(stop));
        }
        let placed = shown.cards_beside(cards, Some(y));
        let Stops { tree, kept } = &mut shown.stops;
        kept.start_frame();
        let mut texts = SelectedTexts::new(&shown.layout, &mut shown.elements, kept);
        let mut text = DocumentText::new(&shown.layout, &placed, &mut texts);
        let place = text.caret_at(x, y)?.position;
        let character = text.range_at(x, y, TextUnit::Character);
        let character = character.unwrap_or(place..place);
        let areas = text.selection_areas(&character.clone().into(), y..y.next_up());
        let is_on_character = areas.iter().any(|area| {
            let columns = area.frame.left..area.frame.right;
            columns.contains(&x) && (area.frame.top..area.frame.bottom).contains(&y)
        });
        let line = line_at(&shown.layout.fragment(place.fragment)?, y);
        let is_on_line = |(_, element): &Found<'_>| {
            let Range { start, end } = element.part.range;
            start < line.end && line.start < end.max(start.saturating_add(1))
        };
        let beside = |(_, element): &Found<'_>| {
            let part = &element.part;
            element.fragment == place.fragment && !is_in_code_row(part.kind) && !part.is_silent
        };
        let holds = |(_, element): &Found<'_>| {
            let Range { start, end } = element.part.range;
            start <= character.start.offset && character.end.offset <= end
        };
        let is_around = |(_, element): &Found<'_>| {
            let kind = &element.part.kind;
            !matches!(
                kind,
                AccessibilityKind::Link { .. } | AccessibilityKind::Image
            )
        };
        let mut found = tree.elements().enumerate().filter(beside).filter(holds);
        let found = if is_on_character {
            found.next_back()
        } else {
            found.filter(is_on_line).find(is_around)
        };
        let closest = || {
            let distance = |stop: &Found<'_>| {
                let Range { start, end } = stop.1.part.range;
                let offset = place.offset;
                let distance = start.saturating_sub(offset).max(offset.saturating_sub(end));
                (!is_on_line(stop), distance)
            };
            let stops = tree.elements().enumerate().filter(beside);
            stops.min_by_key(distance)
        };
        found.or_else(closest).map(|(index, _)| index)
    }

    /// Returns what a copy of a stop takes, or `None` when it has nothing to copy.
    fn copied_stop(&mut self, index: i32) -> Option<CopiedText> {
        let (element, _) = self.stop_with_source(index)?;
        let range = element.part.copied.filter(|range| !range.is_empty())?;
        let shown = self.shown.as_mut()?;
        let kept = &mut shown.stops.kept;
        let mut texts = SelectedTexts::new(&shown.layout, &mut shown.elements, kept);
        let mut text = DocumentText::new(&shown.layout, &[], &mut texts);
        Some(text.copied(&selection(element.fragment, &range)))
    }

    /// Returns a stop with the element that it reads, or `None` past the last one.
    fn stop_with_source(&self, index: i32) -> Option<(AccessibilityElement, Arc<TextElement>)> {
        let shown = self.shown.as_ref()?;
        let element = shown.stops.at(index)?.clone();
        let source = Arc::clone(shown.layout.element(element.fragment)?);
        Some((element, source))
    }
}

impl Shown {
    /// Returns where the text lies that holds a link or an image, or `None` for any other stop and
    /// for one that no text holds.
    fn text_around(&mut self, index: i32, element: &AccessibilityElement) -> Option<Frame> {
        let is_text = |kind: &AccessibilityKind| {
            !matches!(
                kind,
                AccessibilityKind::Link { .. } | AccessibilityKind::Image
            )
        };
        if is_text(&element.part.kind) {
            return None;
        }
        let before = (0..index).rev().map_while(|index| self.stops.at(index));
        let mut before = before.take_while(|before| before.fragment == element.fragment);
        let text = before.find(|before| is_text(&before.part.kind))?.clone();
        self.frame_of(&text)
    }

    /// Returns where a stop lies in the document, or `None` when its text has no layout yet.
    ///
    /// Text covers its lines from edge to edge, which needs no other layout. A screen reader asks for
    /// many stops at once.
    fn frame_of(&mut self, element: &AccessibilityElement) -> Option<Frame> {
        let id = element.fragment;
        let range = &element.part.range;
        if is_in_code_row(element.part.kind) {
            let button = self.button_of(id.block)?;
            return Some(if element.part.kind == AccessibilityKind::CopyButton {
                button.area
            } else {
                button.name
            });
        }
        if is_view(element) {
            let place = self.view_place(id.block)?;
            return Some(place.frame);
        }
        let place = self.layout.fragment(id)?;
        let fragment = place.fragment.value.as_ref()?;
        let heights = place.top..place.top + place.fragment.metrics.height;
        if let AccessibilityKind::Cell { column, .. } = element.part.kind {
            let column = fragment.columns.as_ref()?.columns.get(column as usize)?;
            let padding = self.elements.sizes().table_block.padding;
            return Some(Frame {
                left: column.left - padding.left,
                top: heights.start,
                right: column.left + column.width + padding.right,
                bottom: heights.end,
            });
        }
        if element.part.kind != AccessibilityKind::Text {
            let kept = &mut self.stops.kept;
            kept.start_frame();
            let mut texts = SelectedTexts::new(&self.layout, &mut self.elements, kept);
            let mut text = DocumentText::new(&self.layout, &[], &mut texts);
            let areas = text.selection_areas(&selection(id, range), heights.clone());
            let areas = areas.into_iter().map(|area| area.frame);
            let area = areas.reduce(|first, second| document::Frame {
                left: first.left.min(second.left),
                top: first.top.min(second.top),
                right: first.right.max(second.right),
                bottom: first.bottom.max(second.bottom),
            });
            if let Some(area) = area {
                return Some(Frame {
                    left: area.left,
                    top: area.top,
                    right: area.right,
                    bottom: area.bottom,
                });
            }
        }
        let mut lines = Frame {
            left: 0.0,
            top: heights.start,
            right: self.layout.width(),
            bottom: heights.end,
        };
        for line in fragment.line_starts() {
            let top = heights.start + line.top;
            if line.text_start <= range.start {
                lines.top = top;
            } else if line.text_start >= range.end {
                lines.bottom = top;
                break;
            }
        }
        Some(lines)
    }
}

/// Returns whether a view of the app shows what a stop reads.
pub(super) fn is_view(stop: &AccessibilityElement) -> bool {
    stop.part.kind == AccessibilityKind::CodeView
}

/// Returns whether a stop is in the row above some code, which is no part of its text.
fn is_in_code_row(kind: AccessibilityKind) -> bool {
    matches!(
        kind,
        AccessibilityKind::CodeLanguage | AccessibilityKind::CopyButton
    )
}

/// Returns the text of the line at a height of the document, whose end is open for the last line.
///
/// The cells of a row lie beside each other, so a row counts as one line.
fn line_at(place: &FragmentPlace<'_, Fragment>, y: f64) -> Range<u32> {
    let mut line = 0..u32::MAX;
    let fragment = place.fragment.value.as_ref();
    let lines = fragment.filter(|fragment| fragment.columns.is_none());
    for start in lines.iter().flat_map(|fragment| fragment.line_starts()) {
        if place.top + start.top > y {
            line.end = start.text_start;
            break;
        }
        line.start = start.text_start;
    }
    line
}

/// Adds a token of a formula as its place in `FormulaToken`, two numbers and a text.
///
/// The numbers are the rows and the columns of a matrix, or that of a row or a column, and 0
/// otherwise. The text is a character, a number, a name or a text, and otherwise empty.
fn token(answer: &mut Answer, token: &Spoken) {
    let mut numbers = [0, 0];
    let mut text = "";
    let mut character = [0; 4];
    let kind = match token {
        Spoken::Symbol(symbol) => {
            text = symbol.encode_utf8(&mut character);
            0
        }
        Spoken::Number(digits) => {
            text = digits;
            1
        }
        Spoken::Name(name) => {
            text = name;
            2
        }
        Spoken::Text(words) => {
            text = words;
            3
        }
        Spoken::StartMatrix { rows, columns } => {
            numbers = [*rows, *columns];
            4
        }
        Spoken::Row(row) => {
            numbers[0] = *row;
            5
        }
        Spoken::Column(column) => {
            numbers[0] = *column;
            6
        }
        Spoken::Not => 7,
        Spoken::StartFraction => 8,
        Spoken::Over => 9,
        Spoken::EndFraction => 10,
        Spoken::StartBinomial => 11,
        Spoken::Choose => 12,
        Spoken::EndBinomial => 13,
        Spoken::RootIndex => 14,
        Spoken::StartRoot => 15,
        Spoken::EndRoot => 16,
        Spoken::Superscript => 17,
        Spoken::Subscript => 18,
        Spoken::Baseline => 19,
        Spoken::Underscript => 20,
        Spoken::Overscript => 21,
        Spoken::Endscripts => 22,
        Spoken::ModifyingAbove => 23,
        Spoken::ModifyingBelow => 24,
        Spoken::With => 25,
        Spoken::EndMatrix => 26,
        Spoken::StartLayout => 27,
        Spoken::EndLayout => 28,
    };
    answer.number(kind);
    for number in numbers {
        answer.count(Some(number));
    }
    answer.text(text);
}

/// Returns the selection of a part of an element.
fn selection(fragment: FragmentId, range: &Range<u32>) -> TextSelection {
    let place = |offset| TextPosition { fragment, offset };
    (place(range.start)..place(range.end)).into()
}

/// Follows the text, as [`Document::follow_stops`] describes.
///
/// `reader` is the number of the stop with the focus of a screen reader, and `keyboard` the
/// [`code`](Target::code) of what has that of a keyboard. Either is -1 for none. The result has the
/// first in its upper 32 bits and the second in the lower ones.
pub(super) unsafe extern "system" fn follow(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    reader: i32,
    keyboard: i32,
    tasks: bool,
    images: bool,
) -> i64 {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |_| {
            let (reader, keyboard) = (u32::try_from(reader).ok(), Target::read(keyboard));
            let listening = Listening {
                tasks,
                images,
                skipped_views: None,
            };
            with_document(document, |document| {
                let (reader, keyboard) = document.follow_stops(reader, keyboard, listening);
                let reader = reader.unwrap_or(u32::MAX);
                let keyboard = keyboard.map_or(-1, Target::code).cast_unsigned();
                Ok(i64::from(reader) << 32 | i64::from(keyboard))
            })
        })
    }
}

/// Returns the stops of the text, as [`Document::stops`] describes.
pub(super) unsafe extern "system" fn stops(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> Reference {
    // SAFETY: As in `follow`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                environment.byte_array(&document.stops())
            })
        })
    }
}

/// Returns what a stop is and says, as [`Document::stop`] describes.
pub(super) unsafe extern "system" fn stop(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    index: i32,
) -> Reference {
    // SAFETY: As in `follow`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                environment.byte_array(&document.stop(index))
            })
        })
    }
}

/// Returns where a stop lies, as [`Document::stop_place`] describes.
pub(super) unsafe extern "system" fn place(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    index: i32,
) -> Reference {
    // SAFETY: As in `follow`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                environment.byte_array(&document.stop_place(index))
            })
        })
    }
}

/// Returns the index of the stop under a finger, or -1 without one.
///
/// `cards` names those that the reader scrolled, as [`ScrolledCards::read`] describes.
pub(super) unsafe extern "system" fn stop_at(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    x: f32,
    y: f32,
    cards: Reference,
) -> i32 {
    // SAFETY: As in `follow`.
    unsafe {
        call(environment, |environment| {
            let cards = ScrolledCards::read(&environment.all_bytes(cards)?);
            with_document(document, |document| {
                let found = document.stop_at(x.into(), y.into(), &cards);
                Ok(found.and_then(|index| index.try_into().ok()).unwrap_or(-1))
            })
        })
    }
}

/// Returns the text that a copy of a stop takes in a format of [`in_format`], which is empty when it
/// has none.
pub(super) unsafe extern "system" fn copied(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    index: i32,
    format: i32,
) -> Reference {
    // SAFETY: As in `follow`.
    unsafe {
        call(environment, |environment| {
            with_document(document, |document| {
                let copied = document.copied_stop(index);
                let text = in_format(&copied.unwrap_or_default(), format);
                environment.byte_array(text.as_bytes())
            })
        })
    }
}

/// Returns the unit of a text beside an offset in UTF-16 code units, with its start in the upper 32
/// bits and its end in the lower ones, or -1 when the text has no more on that side.
///
/// The text is UTF-8, and `number` names the unit by its place in `SelectionUnit`.
pub(super) unsafe extern "system" fn beside(
    environment: *mut RawEnvironment,
    _library: Reference,
    text: Reference,
    offset: i32,
    number: i32,
    is_forward: bool,
) -> i64 {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe {
        call(environment, |environment| {
            let unit = unit(number)?;
            let text = environment.all_bytes(text)?;
            let text: Vec<u16> = String::from_utf8_lossy(&text).encode_utf16().collect();
            let offset = u32::try_from(offset).unwrap_or(0);
            let found = text_beside(&text, offset, unit, is_forward, Some(&SystemBreaks));
            let pack = |range: Range<u32>| i64::from(range.start) << 32 | i64::from(range.end);
            Ok(found.map_or(-1, pack))
        })
    }
}
