//! The layout of the elements of a block, one after another.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{RecordKind, TextMetrics};

use super::block::distance;
use super::{
    BlockLayoutResult, CardInsets, DocumentLayout, DocumentStyle, Fragment, FragmentId,
    FragmentMetrics, Host, LARGEST_FRAME_ELEMENT, MeasuredTable, TextElement,
};
use crate::block_text::CellRoom;
use crate::display_list::WritingDirection;
use crate::script_sample::{SampledScript, ScriptSample};
use crate::table::{
    AvailableTableWidth, CellMetrics, CellWidths, MeasureCells, RowWidths, TableMeasures,
    TableOptions, cell_count,
};

/// The most rows that count as a screen when a frame estimates the columns of a table.
pub(super) const LARGEST_SAMPLED_SCREEN: u8 = 40;

/// Lays out the elements of blocks, in a job or while a frame waits.
///
/// `T` is what the host keeps for each fragment.
pub trait LayoutElements<T> {
    /// Lays out an element that is not a row of a table.
    fn element(&mut self, element: &ElementRequest<'_>) -> (FragmentMetrics, T);

    /// Lays out a row of a table in columns.
    ///
    /// The row is at least as high as `minimum_height`, so that the text below it does not move up
    /// while the table grows.
    fn row(
        &mut self,
        row: &ElementRequest<'_>,
        table: &Arc<TableMeasures>,
        minimum_height: f64,
    ) -> (FragmentMetrics, T);

    /// Returns the widths of the text in every cell of a row on lines that do not wrap, or `None`
    /// when it cannot lay out.
    fn row_widths(&mut self, row: &ElementRequest<'_>) -> Option<RowWidths>;

    /// Returns the widths of the text in one cell of a row, or `None` when it cannot lay out.
    fn cell_widths(&mut self, row: &ElementRequest<'_>, column: usize) -> Option<CellWidths>;

    /// Returns whether columns that were fitted to only some of the rows have room for all the text
    /// of a row.
    ///
    /// The layout stops before a row that they have no room for, and a job lays it out later in
    /// columns that fit every row.
    fn has_room(&mut self, row: &ElementRequest<'_>, table: &TableMeasures) -> bool;

    /// Returns a number for how the elements of a block look, which is the same for two blocks of the
    /// same text only if their layouts are.
    ///
    /// It stands for what the layout depends on beyond the request, such as the fonts of the style,
    /// the colors of code and how the app draws images. Documents that share
    /// [`RecentLayouts`](super::RecentLayouts) compare it.
    fn appearance(&mut self, block: &BlockRequest<'_>) -> u64 {
        let _ = block;
        0
    }

    /// Lays out the sentence of a script in the text of the body, or returns `None` when the host
    /// does not find a font or the typesetter refuses the text.
    ///
    /// The document asks only in a job or a frame that also lays out its own text in that script.
    /// `element` belongs to a block in the script, for which the host finds the font of the body.
    fn sample(
        &mut self,
        script: SampledScript,
        element: &Arc<TextElement>,
        style: &Arc<DocumentStyle>,
    ) -> Option<Arc<ScriptSample>> {
        let _ = (script, element, style);
        None
    }

    /// Returns whether to go on, which a layout without a visible area to fill asks before each
    /// element and before each row that it measures.
    ///
    /// The first layout of a document stops when its time is up, and a job stops once the document
    /// drops its results.
    fn should_continue(&mut self) -> bool {
        true
    }
}

/// A host that also lays out elements at once, for the calls that a frame waits for.
pub trait FrameHost<T>: Host + LayoutElements<T> {}

impl<T, H: Host + LayoutElements<T> + ?Sized> FrameHost<T> for H {}

/// An element to lay out.
#[derive(Clone, Copy, Debug)]
pub struct ElementRequest<'a> {
    /// The block that holds the element.
    pub block: &'a BlockRequest<'a>,
    /// The index of the element in the block.
    pub index: usize,
    /// The element.
    pub element: &'a Arc<TextElement>,
}

/// Some elements of a block to lay out, with what their layout depends on.
#[derive(Clone, Debug)]
pub struct BlockRequest<'a> {
    /// The id of the block.
    pub block: u64,
    /// Tells the block apart from an earlier one with the same id.
    pub version: u64,
    /// The width of the document in points.
    pub width: f64,
    /// The style of the fragments.
    pub style: Arc<DocumentStyle>,
    /// Where the card of the block lies.
    pub card_insets: CardInsets,
    /// The formulas that show their source although it may be complete by now, by the offsets of
    /// their opening delimiters in ascending order.
    pub source_formulas: Arc<Vec<u32>>,
    /// Whether a job lays out the elements, which can also do what the first draw of a fragment
    /// would do.
    pub is_in_job: bool,
    pub(super) revision: u64,
    pub(super) earlier_revision: Option<u64>,
    /// The elements in `range`, or every row of a table.
    pub(super) elements: Cow<'a, [Arc<TextElement>]>,
    /// The index in the block of the first of `elements`.
    pub(super) elements_start: usize,
    /// The number of elements in the block.
    pub(super) element_count: usize,
    pub(super) range: Range<usize>,
    /// Whether the block keeps the fragments after `range`, whose elements did not change.
    pub(super) keeps_fragments_after: bool,
    pub(super) limit: Limit,
    /// The most UTF-16 code units in an element that is laid out outside a job.
    pub(super) longest_element: usize,
    pub(super) measuring: TableMeasuring,
    /// Whether the new rows of a table join those that it shows, and so take their columns.
    ///
    /// A frame that lays out longer elements than the one before could otherwise measure every row,
    /// and find other columns than the estimate that the earlier rows lie in.
    pub(super) joins_rows: bool,
    pub(super) table: Option<TableRequest>,
    /// The script whose sentence a job lays out after the block.
    pub(super) sampled_script: Option<SampledScript>,
}

/// Where a layout stops before the end of its elements.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limit {
    /// The place that the heights of the fragments count from.
    pub(super) start: f64,
    /// The layout goes on while its fragments end above this place, if it has one.
    pub(super) end: Option<f64>,
    pub(super) asks_host: bool,
}

impl Limit {
    /// A limit that only the host sets.
    pub(super) const HOST: Self = Self {
        start: 0.0,
        end: None,
        asks_host: true,
    };

    /// Returns whether to go on after fragments of a height.
    fn allows<T>(&self, height: f64, host: &mut dyn LayoutElements<T>) -> bool {
        self.end.is_none_or(|end| self.start + height < end) && self.host_allows(host)
    }

    /// Returns whether the host lets the layout go on, or does not limit it.
    fn host_allows<T>(&self, host: &mut dyn LayoutElements<T>) -> bool {
        !self.asks_host || host.should_continue()
    }
}

/// How a layout finds the columns of a table with more changed rows than a frame has time to
/// measure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TableMeasuring {
    /// It measures every changed row.
    EveryRow,
    /// It estimates the columns from some rows, because a frame waits for the rows that fill a
    /// height in points.
    Rows { height: f64 },
    /// It leaves the table to a later layout.
    Later,
}

/// What laying out some rows of a table needs, because the text of every row sets the widths of
/// the columns.
#[derive(Clone, Debug)]
pub(super) struct TableRequest {
    /// The part of the width of the document that the table can take.
    pub(super) room: AvailableTableWidth,
    /// The number of columns, which is that of the cells in the header row.
    pub(super) column_count: usize,
    /// The width of the table for the sizes of its images, or `None` if their alternative texts
    /// show.
    pub(super) width_for_images: Option<f64>,
    /// The measures from the latest layout of the table, or `None` without one in the same style.
    pub(super) measured: Option<MeasuredTable>,
    /// The columns of the rows that stay above the first one to lay out.
    pub(super) shown: Option<Arc<TableMeasures>>,
    /// The heights of the rows that the table shows from `first_shown_row` on.
    ///
    /// While a document streams, a row keeps at least this height, so that the text below it never
    /// moves up.
    pub(super) shown_heights: Vec<f64>,
    pub(super) first_shown_row: usize,
}

impl TableRequest {
    /// Returns the least height of a row in new columns.
    ///
    /// It is 0 when the table starts to scroll. Its columns then widen once and the cells need fewer
    /// lines, so the earlier heights would leave blank space below them.
    fn minimum_height(&self, row: usize, table: &TableMeasures) -> f64 {
        let scrolled = self.measured.as_ref().map(|table| table.measures.columns());
        if table.columns().scrolls && scrolled.is_some_and(|columns| !columns.scrolls) {
            return 0.0;
        }
        let position = row.checked_sub(self.first_shown_row);
        let height = position.and_then(|position| self.shown_heights.get(position));
        height.copied().unwrap_or(0.0)
    }
}

impl<'a> BlockRequest<'a> {
    /// Returns a request for the only element of a block, which has no place in a document.
    pub(crate) fn of_element(
        element: &'a Arc<TextElement>,
        style: &Arc<DocumentStyle>,
        width: f64,
    ) -> Self {
        BlockRequest {
            block: element.block,
            version: 0,
            width,
            style: Arc::clone(style),
            source_formulas: Arc::default(),
            is_in_job: false,
            revision: 0,
            earlier_revision: None,
            elements: Cow::Borrowed(std::slice::from_ref(element)),
            elements_start: 0,
            element_count: 1,
            range: 0..1,
            keeps_fragments_after: false,
            limit: Limit::HOST,
            longest_element: LARGEST_FRAME_ELEMENT,
            measuring: TableMeasuring::Later,
            joins_rows: false,
            table: None,
            card_insets: CardInsets::default(),
            sampled_script: None,
        }
    }

    /// Returns the request of [`of_element`](Self::of_element) with the place that the element has in
    /// a document.
    pub(crate) fn at(self, id: FragmentId) -> Self {
        BlockRequest {
            block: id.block,
            version: id.version,
            elements_start: id.element,
            element_count: id.element + 1,
            range: id.element..id.element + 1,
            ..self
        }
    }
}

impl ElementRequest<'_> {
    /// Returns the id of the fragment that shows the element.
    #[must_use]
    pub const fn id(&self) -> FragmentId {
        FragmentId {
            block: self.block.block,
            version: self.block.version,
            element: self.index,
        }
    }

    /// Returns the room for the images in the cells of a row.
    ///
    /// The header row gives the number of columns, because another row can have fewer cells. A row
    /// outside a document has only its own.
    pub(crate) fn cell_room(&self) -> CellRoom {
        let (block, style) = (self.block, &self.block.style);
        let room = block.available_table_width();
        let width = room.map_or(block.width, |room| room.width());
        let table = block.table.as_ref();
        let columns = table.map_or_else(|| cell_count(self.element), |table| table.column_count);
        #[expect(
            clippy::cast_precision_loss,
            reason = "a table has far fewer columns than an f64 counts"
        )]
        let column = width / columns.max(1) as f64;
        CellRoom {
            point_size: block.table_text().point_size,
            column_share: column - style.cell_left_padding - style.cell_right_padding,
        }
    }
}

impl BlockRequest<'_> {
    /// Returns the request with its own copy of the elements, because those of the document can
    /// change while a job runs.
    pub(super) fn for_job(self) -> BlockRequest<'static> {
        BlockRequest {
            elements: Cow::Owned(self.elements.into_owned()),
            is_in_job: true,
            ..self
        }
    }

    /// Returns the room of a table, or `None` for another block.
    pub(super) fn available_table_width(&self) -> Option<AvailableTableWidth> {
        self.table.as_ref().map(|table| table.room)
    }

    /// Returns whether the measures of an earlier layout can decide the columns.
    pub(super) fn has_measured_table(&self) -> bool {
        let table = self.table.as_ref();
        table.is_some_and(|table| table.measured.is_some())
    }

    /// Returns whether the block is a table inside a quote, whose text can take the font of the
    /// quote.
    #[must_use]
    pub fn is_quoted_table(&self) -> bool {
        self.table.is_some() && !self.card_insets.quote_rules.is_empty()
    }

    /// Returns the sizes of the text in the rows of a table, which can be another one in a quote.
    pub(crate) fn table_text(&self) -> &TextMetrics {
        if self.is_quoted_table() {
            &self.style.quoted_table
        } else {
            &self.style.table
        }
    }

    /// Returns the elements to lay out.
    pub(super) fn elements(&self) -> &[Arc<TextElement>] {
        let start = self.range.start - self.elements_start;
        self.elements.get(start..).unwrap_or_default()
    }

    pub(crate) fn element(&self, index: usize) -> ElementRequest<'_> {
        ElementRequest {
            block: self,
            index,
            element: &self.elements[index - self.elements_start],
        }
    }

    /// Returns whether a frame has time for an element, which every element has in a job.
    fn has_time_for(&self, index: usize) -> bool {
        self.is_in_job || self.element(index).element.text.len() <= self.longest_element
    }

    /// Returns the result of the layout of some elements from an index on.
    pub(super) fn result<T>(
        &self,
        first: usize,
        fragments: Vec<Fragment<T>>,
        table: Option<MeasuredTable>,
    ) -> BlockLayoutResult<T> {
        let end = if self.keeps_fragments_after {
            self.range.end
        } else {
            self.element_count
        };
        let is_estimate = table
            .as_ref()
            .is_some_and(|table| table.measures.is_estimate());
        BlockLayoutResult {
            block: self.block,
            version: self.version,
            revision: self.revision,
            earlier_revision: self.earlier_revision,
            first,
            is_complete: first + fragments.len() == end && !is_estimate,
            fragments,
            table,
            card_insets: self.card_insets.clone(),
            keeps_fragments_after: self.keeps_fragments_after,
            sample: None,
        }
    }

    /// Lays out the elements from the first one down, until the limit or an element that is too long
    /// for a frame.
    ///
    /// With `above`, the elements follow that fragment, and their height counts from its top.
    ///
    /// A table measures its changed rows first. If a frame waits for a long table, the columns fit
    /// some of the rows, and the result is not complete even when it holds every row. Outside a job,
    /// the layout of a table also stops at the most rows that a frame lays out, of which
    /// `frame_rows` count already, and the next frame or job goes on from there. It stops before a
    /// row that the columns have no room for as well, which only a job can lay out.
    pub(super) fn layout_down<T>(
        &self,
        frame_rows: usize,
        above: Option<&FragmentMetrics>,
        host: &mut dyn LayoutElements<T>,
    ) -> BlockLayoutResult<T> {
        let start = self.range.start;
        let has_time = self.range.is_empty() || self.has_time_for(start);
        let table = has_time.then(|| self.measure_table(false, host)).flatten();
        if !has_time || self.lacks_columns(table.as_ref()) {
            return self.result(start, Vec::new(), None);
        }
        let starts_over = self.is_in_job && self.has_other_columns(table.as_ref());
        let (first, end) = if starts_over {
            (0, self.element_count)
        } else {
            (start, self.range.end)
        };
        let most = self.largest_count(table.as_ref(), frame_rows);
        let mut fragments: Vec<Fragment<T>> = Vec::new();
        let mut height = 0.0;
        while first + fragments.len() < end && fragments.len() < most {
            let index = first + fragments.len();
            let last = fragments.last().map(|last| &last.metrics);
            if last.is_some_and(|last| !self.limit.allows(height + last.height, host))
                || !self.has_time_for(index)
                || !self.has_room(index, table.as_ref(), host)
            {
                break;
            }
            let fragment = self.fragment(index, table.as_ref(), host);
            if let Some(above) = last.or(above) {
                height += distance(above, &fragment.metrics);
            }
            fragments.push(fragment);
        }
        let mut result = self.result(first, fragments, table);
        if starts_over && self.keeps_fragments_after {
            result.keeps_fragments_after = false;
            result.is_complete = result.fragments.len() == end;
        }
        result
    }

    /// Lays out the elements from the last one up, until the limit or an element that is too long
    /// for a frame.
    ///
    /// The height of the fragments reaches from the top of the highest one to the top of `below`,
    /// the fragment after them, or to the bottom of the last one without it. The layout of a table
    /// stops where [`layout_down`](Self::layout_down) says.
    pub(super) fn layout_up<T>(
        &self,
        frame_rows: usize,
        below: Option<&FragmentMetrics>,
        host: &mut dyn LayoutElements<T>,
    ) -> BlockLayoutResult<T> {
        let mut first = self.range.end;
        let has_time = self.range.is_empty() || self.has_time_for(first - 1);
        let table = has_time.then(|| self.measure_table(true, host)).flatten();
        if !has_time || self.lacks_columns(table.as_ref()) {
            return self.result(first, Vec::new(), None);
        }
        let most = self.largest_count(table.as_ref(), frame_rows);
        let mut fragments: Vec<Fragment<T>> = Vec::new();
        let mut height = 0.0;
        while first > self.range.start
            && fragments.len() < most
            && self.limit.allows(height, host)
            && self.has_time_for(first - 1)
            && self.has_room(first - 1, table.as_ref(), host)
        {
            first -= 1;
            let fragment = self.fragment(first, table.as_ref(), host);
            let below = fragments.last().map(|last| &last.metrics).or(below);
            height += below.map_or(fragment.metrics.height, |below| {
                distance(&fragment.metrics, below)
            });
            fragments.push(fragment);
        }
        fragments.reverse();
        self.result(first, fragments, table)
    }

    fn fragment<T>(
        &self,
        index: usize,
        table: Option<&MeasuredTable>,
        host: &mut dyn LayoutElements<T>,
    ) -> Fragment<T> {
        let element = self.element(index);
        let (metrics, value) = match table.zip(self.table.as_ref()) {
            Some((table, request)) => {
                let height = request.minimum_height(index, &table.measures);
                host.row(&element, &table.measures, height)
            }
            None => host.element(&element),
        };
        Fragment {
            element: Arc::clone(element.element),
            metrics,
            value: Some(value),
        }
    }

    /// Returns the most elements that the layout adds to the rows that the frame laid out before.
    fn largest_count(&self, table: Option<&MeasuredTable>, frame_rows: usize) -> usize {
        let table = table.filter(|_| !self.is_in_job);
        table.map_or(usize::MAX, |table| {
            let largest = table.measures.largest_frame_row_count();
            largest.saturating_sub(frame_rows)
        })
    }

    /// Returns whether a table has other columns than the rows that stay above the first one to lay
    /// out, so that a job starts over from the first row.
    fn has_other_columns(&self, table: Option<&MeasuredTable>) -> bool {
        let shown = self.table.as_ref().and_then(|table| table.shown.as_ref());
        let columns = table.map(|table| table.measures.columns());
        shown.is_some_and(|shown| Some(shown.columns()) != columns)
    }

    fn has_room<T>(
        &self,
        index: usize,
        table: Option<&MeasuredTable>,
        host: &mut dyn LayoutElements<T>,
    ) -> bool {
        let table = table.filter(|table| table.measures.is_estimate());
        table.is_none_or(|table| host.has_room(&self.element(index), &table.measures))
    }

    /// Returns whether the block is a table whose columns the layout did not find.
    const fn lacks_columns(&self, table: Option<&MeasuredTable>) -> bool {
        self.table.is_some() && table.is_none()
    }

    /// Finds the columns of a table.
    ///
    /// An estimate measures as many rows as one line of text in each of them would need to fill the
    /// height, from the first row to lay out on or up to the last one.
    ///
    /// The result is `None` for a long table that the request leaves to a later layout, for one
    /// whose header row alone is too long for a frame, when the host stops before a row, and for a
    /// block that is not a table.
    fn measure_table<T>(
        &self,
        shows_end: bool,
        host: &mut dyn LayoutElements<T>,
    ) -> Option<MeasuredTable> {
        let table = self.table.as_ref()?;
        if self.joins_rows && table.measured.is_some() {
            return table.measured.clone();
        }
        let text = self.table_text();
        let shown = match self.measuring {
            TableMeasuring::Rows { height } => {
                let row_height = text.line_height + text.paragraph_spacing;
                Some(self.shown_rows(height / row_height.max(1.0), shows_end))
            }
            TableMeasuring::EveryRow | TableMeasuring::Later => None,
        };
        let measures_every_row = self.measuring == TableMeasuring::EveryRow;
        let options = TableOptions {
            earlier: table.measured.as_ref().map(|table| &table.measures),
            changed_rows: table
                .measured
                .as_ref()
                .and_then(|table| table.changed_rows.clone()),
            room: table.room,
            metrics: CellMetrics {
                point_size: text.point_size,
                left_padding: self.style.cell_left_padding,
                right_padding: self.style.cell_right_padding,
                point_length: self.style.point_length,
            },
            longest_row: (!measures_every_row).then_some(self.longest_element),
            shown_rows: shown.as_deref(),
        };
        let rows: Vec<&TextElement> = self.elements.iter().map(Arc::as_ref).collect();
        let mut cells = Cells {
            request: self,
            host,
        };
        let measures = TableMeasures::new(&rows, &options, &mut cells)?;
        Some(MeasuredTable {
            measures,
            changed_rows: None,
            width_for_images: table.width_for_images,
        })
    }

    /// Returns the indexes of the rows that fill a number of lines, the most important first.
    fn shown_rows(&self, lines: f64, shows_end: bool) -> Vec<usize> {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the number lies between 0 and the largest sampled screen"
        )]
        let count = lines.clamp(0.0, f64::from(LARGEST_SAMPLED_SCREEN)).ceil() as usize;
        let rows = self.range.clone();
        if shows_end {
            rows.rev().take(count).collect()
        } else {
            rows.take(count).collect()
        }
    }
}

/// The cells of a table that its measures ask for.
struct Cells<'a, T> {
    request: &'a BlockRequest<'a>,
    host: &'a mut dyn LayoutElements<T>,
}

impl<T> MeasureCells for Cells<'_, T> {
    fn row(&mut self, row: usize) -> Option<RowWidths> {
        self.host.row_widths(&self.request.element(row))
    }

    fn cell(&mut self, row: usize, column: usize) -> Option<CellWidths> {
        self.host.cell_widths(&self.request.element(row), column)
    }

    fn should_continue(&mut self) -> bool {
        self.request.limit.host_allows(self.host)
    }
}

impl<T> DocumentLayout<T> {
    /// Returns what laying out some elements of a block in a style needs.
    ///
    /// Only the host limits the layout, which leaves a table that takes long to measure to a later
    /// one.
    pub(super) fn request<'a>(
        &'a self,
        index: usize,
        range: Range<usize>,
        style: &Arc<DocumentStyle>,
        host: &mut dyn Host,
    ) -> BlockRequest<'a> {
        let block = &self.blocks[index];
        let items = block.elements.items();
        let end = range.end.min(items.len());
        let range = range.start.min(end)..end;
        let card_insets = Self::insets(block, style, self.width, host);
        let is_table = !block.is_plain_text() && block.elements.kind() == Some(RecordKind::Table);
        let (elements, elements_start) = if is_table {
            (items, 0)
        } else {
            (&items[range.clone()], range.start)
        };
        BlockRequest {
            block: block.id,
            version: block.version,
            width: self.width,
            style: Arc::clone(style),
            source_formulas: Arc::clone(&self.source_formulas),
            is_in_job: false,
            revision: block.revision,
            earlier_revision: block.shown_revision,
            elements: Cow::Borrowed(elements),
            elements_start,
            element_count: items.len(),
            range,
            keeps_fragments_after: false,
            limit: Limit::HOST,
            longest_element: LARGEST_FRAME_ELEMENT,
            measuring: TableMeasuring::Later,
            joins_rows: false,
            table: is_table.then(|| self.table_request(index, &card_insets, style, host)),
            card_insets,
            sampled_script: None,
        }
    }

    /// Returns what laying out rows of a table needs besides the rows themselves.
    ///
    /// The rows keep their heights only while the table grows or moves to the other side of the
    /// document. A new width or style, or new text in place of the whole document, lays them out as
    /// if they had never been shown. Rows in estimated columns keep no height either, because they
    /// can be too tall.
    ///
    /// The widths of text hold at every width of the document, but those of images do not. A table that
    /// starts or stops to show its images also lays out as if it had never been shown.
    fn table_request(
        &self,
        index: usize,
        card_insets: &CardInsets,
        style: &Arc<DocumentStyle>,
        host: &dyn Host,
    ) -> TableRequest {
        let block = &self.blocks[index];
        let is_style = |other: &Option<Arc<DocumentStyle>>| {
            other
                .as_ref()
                .is_some_and(|other| Arc::ptr_eq(other, style))
        };
        let room = if block.elements.has_card_containers() {
            AvailableTableWidth {
                left: card_insets.left(),
                right: self.width - card_insets.right(),
                direction: Some(if card_insets.is_right_to_left {
                    WritingDirection::RightToLeft
                } else {
                    WritingDirection::LeftToRight
                }),
            }
        } else {
            AvailableTableWidth {
                left: 0.0,
                right: self.width,
                direction: None,
            }
        };
        let width_for_images = host.shows_images_in_cells().then(|| room.width());
        let measured = block
            .table
            .as_ref()
            .filter(|_| is_style(&block.table_style));
        let rows_with_images = measured
            .filter(|table| table.width_for_images != width_for_images)
            .and_then(|_| block.elements.range_with_images(None));
        let measured = measured.filter(|table| {
            let showed_images = table.width_for_images.is_some();
            rows_with_images.is_none() || showed_images == width_for_images.is_some()
        });
        let width = block.fragments_width;
        let keeps_heights = measured.is_some_and(|table| !table.measures.is_estimate())
            && is_style(&block.fragments_style)
            && width.is_some_and(|width| width.total_cmp(&self.width).is_eq())
            && block
                .fragments_insets
                .leading
                .total_cmp(&card_insets.leading)
                .is_eq();
        let shown = block.fragments.iter().filter(|_| keeps_heights);
        let mut measured = measured.cloned();
        if let (Some(table), Some(rows)) = (&mut measured, rows_with_images) {
            table.discard_rows(rows);
        }
        let header = block.elements.items().first();
        TableRequest {
            room,
            column_count: header.map_or(0, |header| cell_count(header)),
            width_for_images,
            measured,
            shown: block
                .table
                .as_ref()
                .map(|table| Arc::clone(&table.measures)),
            shown_heights: shown.map(|placed| placed.metrics().height).collect(),
            first_shown_row: block.first_fragment,
        }
    }
}
