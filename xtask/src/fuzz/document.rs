//! The places of the blocks of a document while its text streams.
//!
//! A stand-in for the platform gives every element a height that follows from its text, the width
//! and the style alone, so a streamed document has to end with the places of one that is laid out
//! whole. Its lengths are whole numbers, so the places of the document have to be too.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{RecordKind, TextCounts, TextMetrics};
use rork_markdown_layout::block_text::ImageRequest;
use rork_markdown_layout::content::{
    DocumentContent, DocumentContentChange, PartContent, TextElement,
};
use rork_markdown_layout::document::{
    BlockPlace, BlockValues, DocumentLayout, DocumentLayoutChange, DocumentStyle, ElementRequest,
    FragmentId, FragmentMetrics, FragmentPlace, Host, KeptFragments, LayoutElements, LayoutJob,
    VisibleAreaOptions,
};
use rork_markdown_layout::fragment::{FragmentLines, LineStart};
use rork_markdown_layout::style::Padding;
use rork_markdown_layout::table::{CellWidths, RowWidths, TableMeasures};

use super::random::Random;

const LINE_HEIGHT: f64 = 20.0;
const SPACING: f64 = 11.0;

/// The width that a document ends with.
const LAST_WIDTH: f64 = 320.0;

/// The most jobs that the end of a document may take.
const LARGEST_JOB_COUNT: usize = 10_000;

const LETTER_WIDTH: f64 = 8.0;

/// What the platform keeps for an element.
#[derive(Clone, Debug, PartialEq)]
struct Drawing {
    /// The left edges and the widths of the columns that a row of a table was laid out in, which
    /// are empty for another element.
    columns: Vec<(f64, f64)>,
    line_count: u32,
    line_height: f64,
    letters_per_line: f64,
}

impl FragmentLines for Drawing {
    fn line_starts(&self) -> impl Iterator<Item = LineStart> {
        (0..self.line_count).map(|line| {
            let start = f64::from(line) * self.letters_per_line;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "an element is short"
            )]
            let text_start = start.ceil() as u32;
            LineStart {
                top: f64::from(line) * self.line_height,
                text_start,
            }
        })
    }
}

/// A document that a view shows, scrolls and draws between the steps of a case.
pub struct Page {
    layout: DocumentLayout<Drawing>,
    style: Arc<DocumentStyle>,
    was_drawn: bool,
    platform: Platform,
    job: Option<LayoutJob>,
    first_screen_jobs: Vec<LayoutJob>,
    /// What the document follows since a new width, until the reader scrolls.
    read: Option<Read>,
    /// The generation of the first screen that no frame has shown yet.
    unseen: Option<u64>,
    random: Random,
}

impl Default for Page {
    fn default() -> Self {
        let style = Arc::new(style(LINE_HEIGHT));
        Self {
            layout: DocumentLayout::new(LAST_WIDTH, Arc::clone(&style)),
            style,
            was_drawn: false,
            platform: Platform::default(),
            job: None,
            first_screen_jobs: Vec::new(),
            read: None,
            unseen: None,
            random: Random::for_case(0, 0),
        }
    }
}

impl Page {
    /// Applies a change of the text, and then takes a few steps of a view.
    ///
    /// The steps depend on nothing but the document, so a smaller case that still fails takes the
    /// same ones.
    pub fn follow(
        &mut self,
        content: &DocumentContent,
        change: &DocumentContentChange,
        starts_over: bool,
        is_complete: bool,
    ) -> Result<(), String> {
        self.random = Random::for_case(self.layout.revision(), self.layout.height().to_bits());
        if starts_over && self.random.one_in(2) {
            self.wait();
        }
        if self.layout.blocks().len() == 0 {
            let first = content.part(0);
            let first = first.and_then(|(_, elements)| elements.elements().first());
            self.platform.draws_tall_ink =
                first.is_some_and(|first| first.text.len().is_multiple_of(2));
        }
        let before = self.anchored();
        let applied = self.layout.apply(
            content,
            change,
            starts_over,
            is_complete,
            &mut self.platform,
        );
        self.check("a change of the text", content, before, applied)?;
        self.move_read(applied);
        self.take_first_screen_job();
        for _ in 0..self.random.below(5) {
            self.step(content)?;
        }
        Ok(())
    }

    fn wait(&mut self) {
        let text = TextCounts {
            half_ems: self.random.below(4_000),
            lines: 1,
            paragraphs: 1,
        };
        let height = *self.random.pick(&[100.0, 700.0]);
        self.layout.set_visible_area(0.0, height);
        let _ = self.layout.wait_for_blocks(text, &mut self.platform);
    }

    /// Lays out the rest of the document, and compares its blocks with those of the same text laid
    /// out whole, and with those of a document that waited for the text and scrolled before its
    /// first frame.
    pub fn finish(
        &mut self,
        whole: &DocumentContent,
        change: &DocumentContentChange,
    ) -> Result<(), String> {
        if *self.style != style(LINE_HEIGHT) {
            self.style = Arc::new(style(LINE_HEIGHT));
        }
        let _ = self.show_at(LAST_WIDTH, KeptFragments::All);
        let _ = self.layout.update_heights_off_screen(&mut self.platform);
        self.layout.restore_lines();
        self.layout_rest()?;
        let mut other = Self::default();
        other.platform.draws_tall_ink = self.platform.draws_tall_ink;
        let _ = other
            .layout
            .apply(whole, change, true, false, &mut other.platform);
        other.layout_rest()?;
        let awaited = self.awaited(whole, change)?;
        let expected = other.blocks();
        for (name, page) in [("streamed", &*self), ("awaited", &awaited)] {
            let blocks = page.blocks();
            if blocks != expected {
                return Err(format!(
                    "the {name} document has other blocks than one that is laid out whole.\n  {name}: {blocks:?}\n  whole: {expected:?}"
                ));
            }
            if !page.texts().eq(other.texts()) {
                return Err(format!(
                    "the {name} document shows another text than one that is laid out whole"
                ));
            }
            if !page.lines().eq(other.lines()) {
                return Err(format!(
                    "the {name} document has other lines than one that is laid out whole"
                ));
            }
        }
        other.random = Random::for_case(self.layout.revision(), self.layout.height().to_bits());
        other.turn()
    }

    /// Gives a document that is laid out whole another width and then its own again, and checks
    /// that the text that a reader reads on from is where it was both times.
    ///
    /// The ink of a neighbor can hold the anchor, and the markers beside a card can end below the
    /// text after them, so a document with either is left out.
    fn turn(&mut self) -> Result<(), String> {
        if self.platform.draws_tall_ink || !self.has_ends_in_order() {
            return Ok(());
        }
        self.scroll();
        let anchor = self.layout.anchor();
        self.layout.did_draw();
        self.was_drawn = true;
        if anchor <= 0.0 {
            return Ok(());
        }
        let Some((id, start, distance)) = self.read_text() else {
            return Ok(());
        };
        for width in [*self.random.pick(&[500.0, 90.0, 210.0]), LAST_WIDTH] {
            if self.random.one_in(2) {
                self.layout.keep_heights_off_screen();
            }
            let kept = *self
                .random
                .pick(&[KeptFragments::SelectedOrLong, KeptFragments::None]);
            if self.random.one_in(2) {
                self.layout.discard_lines();
            }
            let _ = self.show_at(width, kept);
            for _ in 0..self.random.below(3) {
                let _ = self.draw();
            }
            if width.total_cmp(&LAST_WIDTH).is_ne() && self.random.one_in(4) {
                continue;
            }
            self.job = self.layout.take_job(&mut self.platform);
            let _ = self.finish_job();
            let _ = self.layout.update_heights_off_screen(&mut self.platform);
            self.layout.restore_lines();
            self.layout_rest()?;
            let moved = self.distance_to(id, start) - distance;
            if !is_near(moved, anchor) {
                return Err(format!(
                    "the text at {start:?} in {id:?} moved by {moved} from the anchor {anchor} at the width {width}"
                ));
            }
        }
        let moved = self.layout.anchor() - anchor;
        if !is_near(moved, anchor) {
            return Err(format!(
                "the anchor {anchor} moved by {moved} after a width that came back"
            ));
        }
        Ok(())
    }

    /// Returns the element that a reader at the anchor reads on from, the offset where its first
    /// line below the anchor starts, or `None` for its end, and how far below the anchor that is.
    fn read_text(&self) -> Option<(FragmentId, Option<u32>, f64)> {
        let anchor = self.layout.anchor();
        let mut fragments = self.layout.fragments(0.0..f64::INFINITY);
        let place = fragments.find(|place| place.top + place.fragment.metrics.height > anchor)?;
        let mut lines = place.fragment.value.as_ref()?.line_starts();
        let line = lines.find(|line| place.top + line.top > anchor - 1.0);
        let start = line.map(|line| line.text_start);
        Some((place.id, start, self.distance_to(place.id, start)))
    }

    fn distance_to(&self, id: FragmentId, start: Option<u32>) -> f64 {
        let mut fragments = self.layout.fragments(0.0..f64::INFINITY);
        let top = fragments.find(|place| place.id == id).map(|place| {
            let lines = place.fragment.value.iter().flat_map(Drawing::line_starts);
            let distance = start.map_or(place.fragment.metrics.height, |start| {
                let line = lines.take_while(|line| line.text_start <= start).last();
                line.map_or(f64::INFINITY, |line| line.top)
            });
            place.top + distance
        });
        top.unwrap_or(f64::INFINITY) - self.layout.anchor()
    }

    /// Returns a document that waited for its blocks and scrolled before its first frame.
    fn awaited(
        &self,
        whole: &DocumentContent,
        change: &DocumentContentChange,
    ) -> Result<Self, String> {
        let mut page = Self {
            random: Random::for_case(self.layout.revision(), self.layout.height().to_bits()),
            ..Self::default()
        };
        page.platform.draws_tall_ink = self.platform.draws_tall_ink;
        page.wait();
        let _ = page
            .layout
            .apply(whole, change, true, false, &mut page.platform);
        page.take_first_screen_job();
        for _ in 0..page.random.below(8) {
            page.scroll();
            let _ = page.draw();
            if page.random.one_in(4) {
                let _ = page.finish_first_screen_job();
            }
        }
        page.layout_rest()?;
        Ok(page)
    }

    fn blocks(&self) -> Vec<(u64, f64, f64, f64, usize)> {
        let blocks = self.layout.blocks();
        blocks
            .map(|block| {
                let count = block.fragment_count;
                (block.id, block.top, block.height, block.estimate, count)
            })
            .collect()
    }

    /// Returns the lines of every fragment from top to bottom.
    fn lines(&self) -> impl Iterator<Item = Option<&Drawing>> {
        let fragments = self.layout.fragments(0.0..f64::INFINITY);
        fragments.map(|place| place.fragment.value.as_ref())
    }

    /// Returns the text of every fragment from top to bottom.
    fn texts(&self) -> impl Iterator<Item = &[u16]> {
        let fragments = self.layout.fragments(0.0..f64::INFINITY);
        fragments.map(|place| &*place.fragment.element.text)
    }

    /// Lets the document discard its lines or lay them out again, and checks that every place stays.
    ///
    /// Half of the time, a view then draws the document. Its first frame must show what it would have
    /// shown before. A view draws nothing while a job lays out the first screen of a new document.
    fn discard(&mut self) -> Result<DocumentLayoutChange, String> {
        if self.random.one_in(4) {
            self.layout.restore_lines();
            return Ok(DocumentLayoutChange::default());
        }
        let anchor = self.layout.anchor();
        let area = anchor..anchor + 50.0;
        let is_estimated = self.layout.is_height_estimated(&mut self.platform);
        let blocks = self.blocks();
        let shown = self.shown(area.clone());
        self.layout.discard_lines();
        let _ = self.layout.take_dropped();
        if self.blocks() != blocks
            || self.layout.is_height_estimated(&mut self.platform) != is_estimated
        {
            return Err("the document changes its blocks as it discards its lines".into());
        }
        if self.random.one_in(2) || self.layout.waits_for_first_screen() {
            return Ok(DocumentLayoutChange::default());
        }
        if !self.layout.needs_layout(area.clone()) {
            return Err("a view that draws a document without lines has nothing to do".into());
        }
        self.platform.time = 0;
        let options = VisibleAreaOptions::default();
        let change = self
            .layout
            .layout_visible(area.clone(), options, &mut self.platform);
        if self.layout.waits_for_first_screen() {
            return Ok(change);
        }
        let now = self.shown(area);
        if now.iter().any(|(_, drawing)| drawing.is_none()) {
            return Err("the first frame of a view lacks lines".into());
        }
        for (serial, drawing) in shown.into_iter().filter(|(_, drawing)| drawing.is_some()) {
            let again = now.iter().find(|(other, _)| *other == serial);
            if again.is_some_and(|(_, again)| *again != drawing) {
                return Err(format!(
                    "a fragment comes back as {again:?} and showed {drawing:?}"
                ));
            }
        }
        Ok(change)
    }

    /// Returns the fragments that draw in some heights, by their serial numbers.
    fn shown(&self, heights: Range<f64>) -> Vec<(u64, Option<Drawing>)> {
        let places = self.layout.fragments_drawing_in(heights);
        places
            .map(|place| (place.serial, place.fragment.value.clone()))
            .collect()
    }

    fn step(&mut self, content: &DocumentContent) -> Result<(), String> {
        let before = self.anchored();
        let (name, change) = match self.random.below(11) {
            0 | 1 => {
                self.scroll();
                return Ok(());
            }
            2 | 3 => ("a draw", self.draw()),
            4 => {
                self.job = self
                    .job
                    .take()
                    .or_else(|| self.layout.take_job(&mut self.platform));
                return Ok(());
            }
            5 => ("a job", self.finish_job()),
            6 => (
                "the job of the first screen",
                self.finish_first_screen_job(),
            ),
            7 => (
                "new heights off screen",
                self.layout.update_heights_off_screen(&mut self.platform),
            ),
            8 => ("a measurement", self.measure()),
            9 => ("discarded lines", self.discard()?),
            _ => ("a new width or style", self.resize(content)?),
        };
        self.check(name, content, before, change)?;
        self.move_read(change);
        Ok(())
    }

    /// Shows the document at another width, in another style or both, and checks that its height is
    /// the one that it gave for the width before.
    ///
    /// That height counts the room that the document leaves for ink outside a box and for markers
    /// beside a card. The room goes with their fragments, so a document with such ink or markers is
    /// left out.
    fn resize(&mut self, content: &DocumentContent) -> Result<DocumentLayoutChange, String> {
        if self.random.one_in(2) {
            self.layout.keep_heights_off_screen();
        }
        let kept = *self.random.pick(&[
            KeptFragments::All,
            KeptFragments::SelectedOrLong,
            KeptFragments::None,
        ]);
        let width = *self
            .random
            .pick(&[LAST_WIDTH, 500.0, 90.0, self.layout.width()]);
        let expected = self.layout.height_at_width(width, kept, &mut self.platform);
        let is_new_style = self.random.one_in(3);
        if is_new_style {
            let line_height = *self.random.pick(&[LINE_HEIGHT, 33.0]);
            self.style = Arc::new(style(line_height));
        }
        let is_new_width = width.total_cmp(&self.layout.width()).is_ne();
        let next = self.next_fragment(content);
        let follows_text = if kept == KeptFragments::All {
            is_new_width && !next.is_ok_and(|next| next.is_none())
        } else {
            is_new_width || is_new_style
        };
        if follows_text && self.was_drawn {
            let known = self.read.filter(|read| self.follows(read));
            self.read = Some(Read {
                element: known.map_or(next.ok().flatten(), |read| read.element),
                anchor: known.map_or(self.layout.anchor(), |read| read.anchor),
                has_fragment: false,
            });
        }
        let change = self.show_at(width, kept);
        let height = self.layout.height();
        let has_markers = (0..content.part_count()).any(|index| is_marker(content, index));
        let is_exact =
            self.was_drawn && !is_new_style && !has_markers && !self.platform.draws_tall_ink;
        if is_exact && (height - expected).abs() > 1e-6 {
            return Err(format!(
                "the document has the height {height} at the width {width}, but gave {expected}"
            ));
        }
        Ok(change)
    }

    fn show_at(&mut self, width: f64, kept: KeptFragments) -> DocumentLayoutChange {
        let style = Arc::clone(&self.style);
        self.layout
            .set_width_and_style(width, style, kept, &mut self.platform)
    }

    fn scroll(&mut self) {
        #[expect(clippy::cast_precision_loss, reason = "the numbers are small")]
        let part = self.random.below(1_000) as f64 / 1_000.0;
        let height = *self.random.pick(&[0.0, 100.0, 700.0]);
        let top = part * self.layout.height();
        let top = if self.random.one_in(2) {
            top.floor()
        } else {
            top
        };
        self.layout.set_visible_area(top, height);
    }

    fn move_read(&mut self, change: DocumentLayoutChange) {
        let (Some(mut read), Some(shift)) = (self.read, change.anchor_shift) else {
            return;
        };
        read.anchor += shift;
        if (self.layout.anchor() - read.anchor).abs() >= 1.0 {
            self.read = None;
            return;
        }
        let mut fragments = self.layout.fragments(0.0..f64::INFINITY);
        if fragments.any(|place| Some(place.id) == read.element) {
            read.has_fragment = true;
        } else if read.has_fragment {
            read.element = None;
        }
        self.read = Some(read);
    }

    /// Returns whether the document still follows the element, because the reader has not scrolled
    /// and it still has the block of the element.
    ///
    /// A scroll by less than 1 can pass the end of the element, which then no longer counts either.
    fn follows(&self, read: &Read) -> bool {
        let anchor = self.layout.anchor();
        let has_scrolled = (anchor - read.anchor).abs() >= 1.0;
        !has_scrolled
            && read.element.is_none_or(|id| {
                let block = self.layout.block(id.block);
                let mut fragments = self.layout.fragments(0.0..f64::INFINITY);
                let fragment = fragments.find(|place| place.id == id);
                block.is_some_and(|block| block.version == id.version)
                    && fragment
                        .is_none_or(|place| anchor < place.top + place.fragment.metrics.height)
            })
    }

    fn draw(&mut self) -> DocumentLayoutChange {
        let top = self.layout.anchor();
        let visible = top..top + *self.random.pick(&[50.0, 700.0]);
        self.platform.time = self.random.below(20);
        let options = VisibleAreaOptions {
            follows_anchor: true,
            is_shared: false,
            longest_element: *self.random.pick(&[20, 2_048]),
        };
        let mut change = DocumentLayoutChange::default();
        if self.layout.needs_layout(visible.clone()) || self.random.one_in(4) {
            change = self
                .layout
                .layout_visible(visible, options, &mut self.platform);
        }
        if self.random.one_in(2) {
            self.take_first_screen_job();
        }
        self.layout.did_draw();
        self.was_drawn = true;
        if self.random.one_in(2)
            && let Some(generation) = self.unseen.take()
        {
            self.layout.did_show_first_screen(generation);
        }
        change
    }

    fn measure(&mut self) -> DocumentLayoutChange {
        self.platform.time = self.random.below(20);
        self.layout.layout_from_top(None, &mut self.platform)
    }

    fn take_first_screen_job(&mut self) {
        let job = self.layout.take_first_screen_job(&mut self.platform);
        self.first_screen_jobs.extend(job);
    }

    fn finish_job(&mut self) -> DocumentLayoutChange {
        let Some(job) = self.job.take() else {
            return DocumentLayoutChange::default();
        };
        self.platform.time = usize::MAX;
        let results = job.run(&mut self.platform);
        self.layout
            .install(results, job.generation(), &mut self.platform)
    }

    fn finish_first_screen_job(&mut self) -> DocumentLayoutChange {
        if self.first_screen_jobs.is_empty() {
            return DocumentLayoutChange::default();
        }
        let job = self.first_screen_jobs.remove(0);
        self.platform.time = usize::MAX;
        let results = job.run(&mut self.platform);
        self.unseen = Some(job.generation());
        self.layout
            .install_first_screen(results, job.generation(), &mut self.platform)
    }

    fn layout_rest(&mut self) -> Result<(), String> {
        self.take_first_screen_job();
        while !self.first_screen_jobs.is_empty() {
            let _ = self.finish_first_screen_job();
        }
        let _ = self.finish_job();
        for _ in 0..LARGEST_JOB_COUNT {
            self.job = self.layout.take_job(&mut self.platform);
            if self.job.is_none() {
                break;
            }
            let _ = self.finish_job();
        }
        let is_estimated = self.layout.is_height_estimated(&mut self.platform);
        let everything = 0.0..self.layout.height();
        if is_estimated || !self.layout.has_current_layout(everything) {
            return Err("the document has blocks without a layout after its last job".into());
        }
        Ok(())
    }

    /// Returns whether no block ends below the one after it.
    ///
    /// Only markers do, until their card is laid out, and a search can miss them until then.
    fn has_ends_in_order(&self) -> bool {
        let blocks = self.layout.blocks();
        blocks.map(|block| block.top + block.height).is_sorted()
    }

    fn anchored(&self) -> Anchored {
        let place = match self.read.filter(|read| self.follows(read)) {
            Some(read) => {
                let mut fragments = self.layout.fragments(0.0..f64::INFINITY);
                fragments.find(|place| Some(place.id) == read.element)
            }
            None => self.fragment_at_anchor(),
        };
        Anchored {
            anchor: self.layout.anchor(),
            fragment: place.map(|place| (place.serial, place.top)),
        }
    }

    /// Returns the fragment whose box holds the anchor, or `None` if the ink or the markers of
    /// another one can hold it.
    fn fragment_at_anchor(&self) -> Option<FragmentPlace<'_, Drawing>> {
        if self.platform.draws_tall_ink || !self.has_ends_in_order() {
            return None;
        }
        let anchor = self.layout.anchor();
        let mut fragments = self.layout.fragments(anchor..anchor + 1.0);
        fragments.find(|place| {
            let heights = place.top..place.top + place.fragment.metrics.height;
            heights.contains(&anchor)
        })
    }

    /// Returns the element that holds the anchor or comes next, or `None` if it has no fragment.
    ///
    /// A document that keeps its fragments at a new width has no line to follow in such an element.
    fn next_fragment(&self, content: &DocumentContent) -> Result<Option<FragmentId>, HiddenAnchor> {
        if self.platform.draws_tall_ink || !self.has_ends_in_order() {
            return Err(HiddenAnchor);
        }
        let anchor = self.layout.anchor();
        let mut blocks = self.layout.blocks();
        let block = blocks
            .find(|block| block.top + block.height > anchor && !is_marker(content, block.index))
            .ok_or(HiddenAnchor)?;
        let mut fragments = self.layout.fragments(0.0..f64::INFINITY);
        let fragment = fragments.find(|place| {
            place.id.block == block.id && place.top + place.fragment.metrics.height > anchor
        });
        let follows_estimate = |place: &FragmentPlace<'_, Drawing>| {
            place.id.element > 0 && place.id.element == block.first_fragment && place.top > anchor
        };
        Ok(fragment
            .filter(|place| !follows_estimate(place))
            .map(|place| place.id))
    }

    /// Checks that every place is a whole number, that the rows of a table lie in the same columns,
    /// and that a search finds the blocks and the fragments around the anchor.
    fn check_places(&self, name: &str) -> Result<(), String> {
        let blocks = self.layout.blocks();
        let tops = blocks.flat_map(|block| [block.top, block.height]);
        let fragments = self.layout.fragments(0.0..f64::INFINITY);
        let tops = tops.chain(fragments.map(|place| place.top));
        if let Some(place) = tops
            .chain([self.layout.height()])
            .find(|&place| !is_whole(place))
        {
            return Err(format!("a place is {place} after {name}"));
        }
        let mut rows = HashMap::new();
        for place in self.layout.fragments(0.0..f64::INFINITY) {
            let Some(drawing) = &place.fragment.value else {
                continue;
            };
            let columns = &drawing.columns;
            if rows.entry(place.id.block).or_insert(columns) != &columns {
                return Err(format!("a table has rows in other columns after {name}"));
            }
        }
        if !self.has_ends_in_order() {
            return Ok(());
        }
        let area = self.layout.anchor() - 30.0..self.layout.anchor() + 90.0;
        let expected = self.layout.blocks().filter(|block| {
            let bottom = block.top + block.height + block.bottom_padding;
            bottom > area.start && block.top - block.top_padding < area.end
        });
        let found = ids(self.layout.blocks_in(area.clone()));
        let expected = ids(expected);
        if found != expected {
            return Err(format!(
                "a search in {area:?} after {name} finds the blocks {found:?}, not {expected:?}"
            ));
        }
        let expected = self.layout.fragments(0.0..f64::INFINITY).filter(|place| {
            let metrics = &place.fragment.metrics;
            let (ink_top, ink_bottom) = metrics.ink.unwrap_or_default();
            let bottom = place.top + metrics.height.max(ink_bottom);
            bottom > area.start && place.top + ink_top.min(0.0) < area.end
        });
        let serial = |place: FragmentPlace<'_, Drawing>| place.serial;
        let found = self.layout.fragments_drawing_in(area.clone());
        if !found.map(serial).eq(expected.map(serial)) {
            return Err(format!(
                "a search in {area:?} after {name} finds other fragments than those that draw there"
            ));
        }
        Ok(())
    }

    /// Checks that the blocks lie one below the other, and that the anchor and the text there moved as
    /// far as the document says.
    fn check(
        &self,
        name: &str,
        content: &DocumentContent,
        before: Anchored,
        change: DocumentLayoutChange,
    ) -> Result<(), String> {
        self.check_places(name)?;
        let mut bottom = 0.0;
        for (index, block) in self.layout.blocks().enumerate() {
            if block.height <= 0.0 || is_marker(content, index) {
                continue;
            }
            if block.top - block.top_padding < bottom - 1e-6 {
                return Err(format!(
                    "block {} starts at {} after {name}, above the end of the block before it at {bottom}",
                    block.id, block.top
                ));
            }
            bottom = block.top + block.height + block.bottom_padding;
        }
        let reported = change.anchor_shift.unwrap_or(0.0);
        let moved = self.layout.anchor() - before.anchor;
        if (moved - reported).abs() > 1e-6 {
            return Err(format!(
                "the anchor moved by {moved} after {name}, but the document reports {reported}"
            ));
        }
        if is_whole(before.anchor) && !is_whole(reported) {
            return Err(format!(
                "the document moves an anchor at a whole number by {reported} after {name}"
            ));
        }
        let Some((serial, top)) = before.fragment else {
            return Ok(());
        };
        let mut fragments = self.layout.fragments(0.0..f64::INFINITY);
        let Some(place) = fragments.find(|place| place.serial == serial) else {
            return Ok(());
        };
        let moved = place.top - top;
        if (moved - reported).abs() > 1e-6 {
            return Err(format!(
                "the text at the anchor moved by {moved} after {name}, but the document reports {reported}"
            ));
        }
        Ok(())
    }
}

/// Returns whether a part of a document holds the markers beside the card below it.
fn is_marker(content: &DocumentContent, index: usize) -> bool {
    let part = content.part(index);
    let first = part.and_then(|(_, elements)| elements.elements().first());
    first.is_some_and(|element| element.content == PartContent::Marker)
}

/// Returns the blocks with a height among some, by their ids.
fn ids(blocks: impl Iterator<Item = BlockPlace>) -> Vec<(u64, u64)> {
    let shown = blocks.filter(|block| block.height > 0.0);
    shown.map(|block| (block.id, block.version)).collect()
}

/// Returns whether a number is whole but for the error of a few sums.
fn is_whole(number: f64) -> bool {
    (number - number.round()).abs() < 1e-6
}

/// Returns whether text moved from its place by no more than an anchor that moves by whole numbers
/// can move it.
fn is_near(moved: f64, anchor: f64) -> bool {
    let largest_move = if is_whole(anchor) { 1e-6 } else { 0.5 + 1e-6 };
    moved.abs() <= largest_move
}

/// What a document follows since a new width.
#[derive(Clone, Copy)]
struct Read {
    /// The element with the text that the reader reads on from, or `None` if the check does not
    /// know it.
    element: Option<FragmentId>,
    /// The anchor at the new width, moved as the document said since.
    anchor: f64,
    /// Whether the element has had a fragment since the new width.
    ///
    /// The document stops following an element that loses it again.
    has_fragment: bool,
}

/// The ink or the markers of another element can hold the anchor, or no element follows it.
#[derive(Clone, Copy, Debug)]
struct HiddenAnchor;

/// The anchor before a step.
#[derive(Clone, Copy)]
struct Anchored {
    anchor: f64,
    /// The fragment that it follows, by its serial number, with its top, or `None` if the check
    /// does not know it.
    fragment: Option<(u64, f64)>,
}

/// The stand-in for a platform.
#[derive(Default)]
struct Platform {
    /// How many more questions it has time for.
    time: usize,
    /// Whether the ink of some elements reaches past their boxes.
    draws_tall_ink: bool,
}

impl Host for Platform {
    fn card_insets(
        &mut self,
        element: &Arc<TextElement>,
        _: &Arc<DocumentStyle>,
        _: f64,
    ) -> Vec<f64> {
        element.card_containers.iter().map(|_| 24.0).collect()
    }

    fn image_size(&mut self, _: &Arc<TextElement>, _: &ImageRequest, _: u32) -> Option<(f64, f64)> {
        None
    }
}

impl LayoutElements<Drawing> for Platform {
    fn element(&mut self, element: &ElementRequest<'_>) -> (FragmentMetrics, Drawing) {
        #[expect(clippy::cast_precision_loss, reason = "an element is short")]
        let letters = element.element.text.len() as f64;
        let letters_per_line = element.block.width.max(1.0) / LETTER_WIDTH;
        let last_letter = (letters - 1.0).max(0.0);
        let lines = (last_letter / letters_per_line).floor() + 1.0;
        let leading_spacing = if element.index > 0 { 4.0 } else { 0.0 };
        let line_height = element.block.style.body.line_height;
        let mut metrics = metrics(lines * line_height, leading_spacing);
        if self.draws_tall_ink && element.element.text.len().is_multiple_of(5) {
            metrics.ink = Some((-7.0, metrics.height + 9.0));
            metrics.clear_ink = metrics.ink;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "an element is short"
        )]
        let line_count = lines as u32;
        let drawing = Drawing {
            columns: Vec::new(),
            line_count,
            line_height,
            letters_per_line,
        };
        (metrics, drawing)
    }

    fn row(
        &mut self,
        row: &ElementRequest<'_>,
        table: &Arc<TableMeasures>,
        minimum_height: f64,
    ) -> (FragmentMetrics, Drawing) {
        let line_height = row.block.style.table.line_height;
        let columns = table.columns().columns.iter();
        let columns = columns.map(|column| (column.left, column.width));
        let metrics = metrics(line_height.max(minimum_height), 0.0);
        let drawing = Drawing {
            columns: columns.collect(),
            line_count: 1,
            line_height,
            letters_per_line: 0.0,
        };
        (metrics, drawing)
    }

    fn row_widths(&mut self, row: &ElementRequest<'_>) -> Option<RowWidths> {
        let records = row.element.records.iter();
        let cells = records.filter(|record| record.kind == RecordKind::Cell);
        let cells = cells.enumerate().map(|(column, cell)| {
            #[expect(clippy::cast_precision_loss, reason = "a cell is short")]
            let text = (cell.end - cell.start) as f32 * 7.0;
            CellWidths {
                column,
                text,
                word: text.min(40.0),
                piece: 0.0,
            }
        });
        Some(RowWidths {
            cells: cells.collect(),
            direction: None,
        })
    }

    fn cell_widths(&mut self, row: &ElementRequest<'_>, column: usize) -> Option<CellWidths> {
        self.row_widths(row)?.cells.get(column).copied()
    }

    fn has_room(&mut self, row: &ElementRequest<'_>, _: &TableMeasures) -> bool {
        !row.element.text.len().is_multiple_of(7)
    }

    fn should_continue(&mut self) -> bool {
        self.time = self.time.saturating_sub(1);
        self.time > 0
    }
}

fn metrics(height: f64, leading_spacing: f64) -> FragmentMetrics {
    FragmentMetrics {
        height,
        advance: height,
        leading_spacing,
        ink: Some((2.0, height - 2.0)),
        clear_ink: Some((2.0, height - 2.0)),
        can_overflow: true,
        first_baseline: Some(15.0),
        ..FragmentMetrics::default()
    }
}

fn style(line_height: f64) -> DocumentStyle {
    let text = TextMetrics {
        point_size: 16.0,
        line_height,
        paragraph_spacing: 4.0,
        block_spacing: SPACING,
    };
    let card = Padding {
        top: 9.0,
        bottom: 9.0,
        ..Padding::default()
    };
    DocumentStyle {
        body: text,
        table: text,
        quoted_table: text,
        cell_left_padding: 8.0,
        cell_right_padding: 8.0,
        code: text,
        letter_height: 12.0,
        thematic_break_height: 1.0,
        text_size: 0,
        spacing: BlockValues {
            headings: [SPACING; 6],
            code: SPACING,
            math: SPACING,
            table: SPACING,
            thematic_break: SPACING,
            other: SPACING,
        },
        padding: BlockValues {
            code: card,
            ..BlockValues::default()
        },
        has_background: BlockValues::default(),
        code_header_baseline: Some(17.0),
        drawing_shift: 0.5,
        point_length: 1.0,
    }
}
