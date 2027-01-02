//! The functions behind the Kotlin class `MarkdownDocument`, and the layout of its text.

pub mod accessibility;
pub mod code;
pub mod fades;
pub mod highlights;
pub mod images;
pub mod keyboard;
mod reading;
pub mod selection;
mod text;
mod touch;
pub mod views;

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rork_markdown_core::{MathDelimiters, Parser, Record, RecordKind};
use rork_markdown_layout::content::{
    ChangedPart, DocumentContent, DocumentContentChange, PART_BLOCK_BITS, PartChange, PartContent,
    TextElement,
};
use rork_markdown_layout::document::{
    self, BlockPlace, CardInsets, CardKind, DocumentLayout, DocumentLayoutChange, KeptFragments,
    KeptTexts, SelectionLines, VisibleAreaOptions,
};
use rork_markdown_layout::element_layout::ElementLayouts;
use rork_markdown_layout::fragment::LineStart;
use rork_markdown_layout::images::ImageSizes;

use crate::card::{Card, CardId};
use crate::code_header::HeaderText;
use crate::drawing::{Drawing, Frame, whole};
use crate::elements::{Elements, Fragment, Stop};
use crate::font_state::FontState;
use crate::jni::{Environment, NativeMethod, RawEnvironment, Reference};
use crate::job::{Job, LayoutJob, RunningJob};
use crate::style::{Color, Sizes};
use crate::table;
use crate::{Failure, borrow, call, free, give, share};

use accessibility::Stops;
use highlights::Highlights;
use images::SentImages;
use reading::Reading;
pub use reading::ReadingJob;
use selection::Selected;
use touch::PressedTask;

/// Returns the functions that `CoreLibrary` declares for a document.
pub fn functions() -> [NativeMethod; 37] {
    [
        NativeMethod::new(c"documentCreate", c"(I)J", create as *const _),
        NativeMethod::new(c"documentAppend", c"(J[B)I", append as *const _),
        NativeMethod::new(c"documentText", c"(J)[B", text::text as *const _),
        NativeMethod::new(c"documentSetText", c"(J[B)Z", text::set_text as *const _),
        NativeMethod::new(
            c"documentHiddenStart",
            c"(J)I",
            text::hidden_start as *const _,
        ),
        NativeMethod::new(c"documentHasFormula", c"(J)Z", has_formula as *const _),
        NativeMethod::new(c"documentFinish", c"(J)V", finish as *const _),
        NativeMethod::new(
            c"documentShowWaitingText",
            c"(J)V",
            show_waiting_text as *const _,
        ),
        NativeMethod::new(c"documentLayout", c"(JJ[FI)I", layout as *const _),
        NativeMethod::new(c"documentMeasure", c"(JJ[FIJ)I", measure as *const _),
        NativeMethod::new(c"documentSetWidth", c"(JI)V", set_width as *const _),
        NativeMethod::new(
            c"documentSetVisibleArea",
            c"(JIII)V",
            set_visible_area as *const _,
        ),
        NativeMethod::new(
            c"documentLayoutVisible",
            c"(JJ)V",
            layout_visible as *const _,
        ),
        NativeMethod::new(c"documentLayoutArea", c"(JII)V", layout_area as *const _),
        NativeMethod::new(c"documentDiscardLines", c"(J)V", discard_lines as *const _),
        NativeMethod::new(
            c"documentNeedsFirstLayout",
            c"(J)Z",
            needs_first_layout as *const _,
        ),
        NativeMethod::new(c"documentNeedsLayout", c"(JII)Z", needs_layout as *const _),
        NativeMethod::new(c"documentHeight", c"(J)I", height as *const _),
        NativeMethod::new(c"documentTakeShift", c"(J)I", take_shift as *const _),
        NativeMethod::new(c"documentRevision", c"(J)J", revision as *const _),
        NativeMethod::new(
            c"documentIsReading",
            c"(J)Z",
            reading::is_reading as *const _,
        ),
        NativeMethod::new(
            c"documentTakeReading",
            c"(J)J",
            reading::take_reading as *const _,
        ),
        NativeMethod::new(c"documentReadNow", c"(J)Z", reading::read_now as *const _),
        NativeMethod::new(
            c"documentReadLater",
            c"(J[BZ)V",
            reading::read_later as *const _,
        ),
        NativeMethod::new(c"documentPrepare", c"(JJ[FI)V", prepare as *const _),
        NativeMethod::new(c"documentLayoutState", c"(J)I", layout_state as *const _),
        NativeMethod::new(c"documentUpdateCount", c"(J)J", update_count as *const _),
        NativeMethod::new(c"documentTakeJob", c"(J)J", take_job as *const _),
        NativeMethod::new(c"documentInstall", c"(JJ)Z", install as *const _),
        NativeMethod::new(c"documentPlaces", c"(JII)[B", places as *const _),
        NativeMethod::new(c"documentDrawing", c"(JJII)[B", drawing as *const _),
        NativeMethod::new(
            c"documentLinkAt",
            c"(JFFJIII)[B",
            touch::link_at as *const _,
        ),
        NativeMethod::new(c"documentHasLink", c"(J[B)Z", touch::has_link as *const _),
        NativeMethod::new(
            c"documentTaskAt",
            c"(JFF[FJIII)I",
            touch::task_at as *const _,
        ),
        NativeMethod::new(
            c"documentPressTask",
            c"(JI)V",
            touch::press_task as *const _,
        ),
        NativeMethod::new(
            c"documentReleaseTask",
            c"(J)I",
            touch::release_task as *const _,
        ),
        NativeMethod::new(c"documentFree", c"(J)V", free_document as *const _),
    ]
}

/// The most UTF-16 code units in an element that a frame lays out.
///
/// Jobs are done with the text near the screen before a scroll gets there, so a longer element is
/// blank only after a jump or at a new width. One late frame looks better there than several
/// without the text.
const LONGEST_FRAME_ELEMENT: usize = 8_192;

/// The most times that a frame looks for text without a layout in its visible area.
const MOST_PASSES: usize = 4;

/// The document of a `MarkdownDocument`, or nothing once a call failed.
///
/// A panic can leave a document half changed, so it drops the document, and every later call fails.
type Slot = Option<Document>;

/// A Markdown text with its layout for the view that shows it.
struct Document {
    /// The delimiters that every parser of the text reads as math.
    math: MathDelimiters,
    parser: Parser,
    /// Whether the text ends with a carriage return that the parser holds back, because a line feed
    /// can follow it.
    holds_return: bool,
    /// The long text that another thread reads, or `None` when none does.
    reading: Option<Reading>,
    content: DocumentContent,
    /// The layout, or `None` before a view measured the document.
    shown: Option<Shown>,
    /// The job that another thread runs, which stops when the document drops this.
    running: Option<RunningJob>,
    /// The job for the first screen of a long text, which runs beside the other one.
    first_screen: Option<FirstScreen>,
    /// The task whose box a finger is on, or `None` without one.
    pressed_task: Option<PressedTask>,
    /// The text that the reader selected, or `None` without a selection.
    selected: Option<Selected>,
    /// Whether the text ever had a formula.
    has_formula: bool,
    /// What the document knows about its images, or `None` when they show their alternative texts.
    images: Option<ImageSizes>,
    /// The number of the app's loader of images, which grows with each new one.
    image_loader: u32,
    /// The images whose boxes Kotlin read last.
    sent_images: SentImages,
    highlights: Highlights,
    /// Whether the app draws some code with views of its own.
    has_code_views: bool,
}

/// The layout of a document at one width and in one style.
struct Shown {
    elements: Elements,
    layout: DocumentLayout<Fragment>,
    /// The height of the area that the view shows.
    visible_height: f64,
    /// How far the anchor of the layout lies below the top of that area, such as below a bar.
    anchor_in_view: f64,
    /// How far the text at the anchor moved down since the view last asked.
    shift: f64,
    /// Whether a view drew the text at any width.
    was_drawn: bool,
    /// The generation of a first screen that a job laid out and no frame has shown yet.
    unseen_first_screen: Option<u64>,
    /// The texts and the lines that a selection asked for last.
    kept: KeptTexts,
    /// The lines of the elements that hold the ends of the selection, or `None` without one.
    selection_lines: Option<Arc<SelectionLines<[LineStart]>>>,
    /// What a screen reader reads, which is nothing until one asks.
    stops: Stops,
    /// How far the lines of the blocks of code reach that a view asked for since the last change of
    /// the layout.
    code_reaches: RefCell<HashMap<u64, CodeReach>>,
}

/// The job that lays out the first screen of a text that another thread read.
struct FirstScreen {
    /// The job until a thread takes it.
    job: Option<LayoutJob>,
    /// Stops the job when the document drops this.
    _running: RunningJob,
}

/// How far the lines of a block of code reach.
#[derive(Clone, Copy, Default)]
struct CodeReach {
    /// The right edge of the widest line with the space after it.
    right: f64,
    /// The number of fragments that have their lines.
    fragment_count: usize,
}

impl Document {
    fn new(math: MathDelimiters) -> Self {
        Self {
            math,
            parser: Parser::with_math(math),
            holds_return: false,
            reading: None,
            content: DocumentContent::new(),
            shown: None,
            running: None,
            first_screen: None,
            pressed_task: None,
            selected: None,
            has_formula: false,
            images: None,
            image_loader: 0,
            sent_images: SentImages::default(),
            highlights: Highlights::default(),
            has_code_views: false,
        }
    }

    /// Ends the text, once another thread has read it if one does.
    fn finish(&mut self) {
        if let Some(reading) = &mut self.reading {
            reading.is_finished = true;
            return;
        }
        let _ = self.parser.finish();
        self.holds_return = false;
        self.follow_parser();
    }

    fn follow_parser(&mut self) {
        let change = self.content.update(&mut self.parser);
        self.apply(&change, false);
    }

    /// Shows the text that the parser holds back because it can still turn out to be a formula.
    ///
    /// Another thread compares the text with what shows now, so nothing changes until it is done.
    fn show_waiting_text(&mut self) {
        if self.reading.is_some() {
            return;
        }
        let change = self.content.show_waiting_text();
        self.apply(&change, false);
    }

    fn apply(&mut self, change: &DocumentContentChange, starts_over: bool) {
        self.has_formula = self.has_formula || adds_formula(&self.content, change);
        self.apply_to_layout(change, starts_over);
    }

    fn apply_to_layout(&mut self, change: &DocumentContentChange, starts_over: bool) {
        let is_complete = self.parser.is_finished();
        if let Some(shown) = &mut self.shown {
            let Shown {
                elements, layout, ..
            } = shown;
            let host = &mut ElementLayouts::new(elements);
            let shown_change = layout.apply(&self.content, change, starts_over, is_complete, host);
            let events = layout.take_events();
            shown.follow(shown_change);
            shown.measure_changed_views(&events);
            self.note_changed_code(change, &events, starts_over);
        }
    }

    /// Returns the height in pixels at a width in a style, with estimates for the text that is not
    /// laid out.
    ///
    /// A new style applies at once. A new width applies only until a view drew the document, because
    /// a parent can measure a view at several widths and then give it the one that it had.
    /// [`set_width`](Self::set_width) sets the width that the view gets. The first layout goes on for
    /// `time`, so a short document has its exact height in its first frame.
    fn measure(
        &mut self,
        fonts: &FontState,
        sizes: &Sizes,
        width: f64,
        time: Duration,
    ) -> Result<f64, Failure> {
        let end = Instant::now() + time;
        self.set_style(fonts, sizes, width)?;
        let was_drawn = self.shown.as_ref().is_some_and(|shown| shown.was_drawn);
        if !was_drawn {
            self.set_width(width);
        }
        let Some(shown) = &mut self.shown else {
            return Ok(0.0);
        };
        if shown.layout.width().total_cmp(&width).is_ne() {
            let kept = KeptFragments::None;
            let mut elements = ElementLayouts::new(&mut shown.elements);
            return Ok(shown.layout.height_at_width(width, kept, &mut elements));
        }
        shown.elements.set_stop(Stop::At(end));
        let mut elements = ElementLayouts::new(&mut shown.elements);
        let change = shown.layout.layout_from_top(None, &mut elements);
        shown.follow(change);
        Ok(shown.layout.height())
    }

    /// Lays out all of the text at a width in a style, and returns the height in pixels.
    ///
    /// A job that runs keeps a part of the text to itself, so the layout then starts over.
    fn layout(&mut self, fonts: &FontState, sizes: &Sizes, width: f64) -> Result<f64, Failure> {
        if self.running.is_some() || self.first_screen.is_some() {
            self.start_over(fonts, sizes, width)?;
        }
        self.prepare(fonts, sizes, width)?;
        while let Some(job) = self.take_job() {
            self.run_here(job);
        }
        Ok(self
            .shown
            .as_ref()
            .map_or(0.0, |shown| shown.layout.height()))
    }

    /// Lets jobs lay out all of the text at a width in a style, with the lines that the document
    /// freed.
    fn prepare(&mut self, fonts: &FontState, sizes: &Sizes, width: f64) -> Result<(), Failure> {
        self.set_style(fonts, sizes, width)?;
        self.set_width(width);
        if let Some(shown) = &mut self.shown {
            shown.layout.restore_lines();
        }
        Ok(())
    }

    /// Returns 0 when all of the text is laid out, 1 while only lines of text with an exact height
    /// are missing, 2 while the height is an estimate and 3 before the first layout.
    ///
    /// The views of the app do not count, as [`lacks_view_heights`](Self::lacks_view_heights) tells
    /// about them.
    fn layout_state(&mut self) -> i32 {
        let has_jobs = self.running.is_some() || self.first_screen.is_some();
        let Some(shown) = &mut self.shown else {
            return 3;
        };
        if self.reading.is_some() || shown.layout.is_text_height_estimated() {
            2
        } else {
            i32::from(has_jobs || shown.layout.has_waiting_blocks())
        }
    }

    /// Lays out the document in another style from now on, unless it has that style already.
    ///
    /// The first layout of the document takes the width.
    fn set_style(&mut self, fonts: &FontState, sizes: &Sizes, width: f64) -> Result<(), Failure> {
        let shown = self.shown.as_ref();
        if shown.is_some_and(|shown| shown.elements.is_for(fonts, sizes)) {
            return Ok(());
        }
        self.start_over(fonts, sizes, width)
    }

    /// Drops the layout for one in a style, which the first layout of the document does at a width.
    fn start_over(&mut self, fonts: &FontState, sizes: &Sizes, width: f64) -> Result<(), Failure> {
        let mut elements = Elements::new(fonts, sizes, self.images_to_size()).ok_or_else(|| {
            Failure::IllegalState("The core cannot read the fonts of the system.".to_owned())
        })?;
        elements.set_code_views(self.has_code_views);
        if let Some(shown) = &mut self.shown {
            elements.set_code_colors(Arc::clone(shown.elements.code_colors()));
            if shown.elements.keeps_recent() {
                elements.keep_recent();
            }
            elements.set_selection(shown.elements.selection().cloned());
            shown.elements = elements;
            let width = shown.layout.width();
            self.set_width_and_style(width);
        } else {
            let layout = DocumentLayout::new(width, elements.document_style());
            self.shown = Some(Shown {
                elements,
                layout,
                visible_height: 0.0,
                anchor_in_view: 0.0,
                shift: 0.0,
                was_drawn: false,
                unseen_first_screen: None,
                kept: KeptTexts::default(),
                selection_lines: None,
                stops: Stops::default(),
                code_reaches: RefCell::default(),
            });
            self.apply(&all_parts(&self.content), true);
            self.wait_for_text();
        }
        Ok(())
    }

    /// Lays out the document at another width from now on.
    fn set_width(&mut self, width: f64) {
        let shown = self.shown.as_ref();
        if shown.is_some_and(|shown| shown.layout.width().total_cmp(&width).is_ne()) {
            self.set_width_and_style(width);
        }
    }

    /// Drops the layout for one at a width and in the style of the elements, and stops the job that
    /// runs, whose results are of no use then.
    fn set_width_and_style(&mut self, width: f64) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        let style = shown.elements.document_style();
        let kept = KeptFragments::None;
        let mut elements = ElementLayouts::new(&mut shown.elements);
        let change = shown
            .layout
            .set_width_and_style(width, style, kept, &mut elements);
        shown.follow(change);
        self.running = None;
        self.first_screen = None;
    }

    /// Lays out the text of the visible area that has only an estimated height, for the frame that
    /// is about to draw it.
    ///
    /// The heights that this corrects can move other text into the area, so it looks again up to
    /// [`MOST_PASSES`] times. The first layout goes on below the area for `time`.
    fn layout_visible(&mut self, time: Duration) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        let options = VisibleAreaOptions {
            follows_anchor: true,
            longest_element: LONGEST_FRAME_ELEMENT,
            ..VisibleAreaOptions::default()
        };
        shown.elements.set_stop(Stop::At(Instant::now() + time));
        for _ in 0..MOST_PASSES {
            let visible = shown.visible_area();
            let revision = shown.layout.revision();
            if !shown.layout.needs_layout(visible.clone()) {
                return;
            }
            let mut elements = ElementLayouts::new(&mut shown.elements);
            let change = shown.layout.layout_visible(visible, options, &mut elements);
            shown.follow(change);
            if shown.layout.revision() == revision {
                return;
            }
        }
    }

    /// Lays out the text in some heights that has only an estimated height, for a picture that no
    /// frame waits for.
    ///
    /// The first screen of a long text stays with the job that lays it out.
    fn layout_area(&mut self, heights: Range<f64>) {
        let shown = self.shown.as_mut();
        let Some(shown) = shown.filter(|shown| !shown.layout.waits_for_first_screen()) else {
            return;
        };
        let options = VisibleAreaOptions {
            longest_element: usize::MAX,
            ..VisibleAreaOptions::default()
        };
        shown.elements.set_stop(Stop::At(Instant::now()));
        let mut elements = ElementLayouts::new(&mut shown.elements);
        let change = shown.layout.layout_visible(heights, options, &mut elements);
        shown.follow(change);
    }

    /// Frees the lines of the text, which [`layout_visible`](Self::layout_visible) and jobs bring
    /// back.
    fn discard_lines(&mut self) {
        if let Some(shown) = &mut self.shown {
            shown.layout.discard_lines();
            shown.elements.forget_recent();
            shown.code_reaches.get_mut().clear();
            drop(shown.layout.take_dropped());
        }
    }

    /// Returns the next text to lay out on another thread, or `None` when a job runs already or
    /// nothing waits.
    ///
    /// The job for the first screen of a long text comes first and does not wait for another one.
    ///
    /// The job also frees what the document no longer shows. Without a job, that happens here.
    fn take_job(&mut self) -> Option<LayoutJob> {
        self.prepare_first_screen();
        let first_screen = self.first_screen.as_mut();
        if let Some(job) = first_screen.and_then(|screen| screen.job.take()) {
            return Some(job);
        }
        if self.running.is_some() {
            return None;
        }
        let shown = self.shown.as_mut()?;
        let mut elements = ElementLayouts::new(&mut shown.elements);
        let Some(blocks) = shown.layout.take_job(&mut elements) else {
            drop(shown.layout.take_dropped());
            return None;
        };
        let (job, running) = shown.job(blocks);
        self.running = Some(running);
        Some(job)
    }

    /// Takes the job for the first screen from the layout, which has one after the blocks of a long
    /// text arrived and after a scroll in the frame that shows them.
    fn prepare_first_screen(&mut self) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        let mut elements = ElementLayouts::new(&mut shown.elements);
        if let Some(blocks) = shown.layout.take_first_screen_job(&mut elements) {
            let (mut job, running) = shown.job(blocks);
            job.is_first_screen = true;
            self.first_screen = Some(FirstScreen {
                job: Some(job),
                _running: running,
            });
        }
    }

    /// Does all of a job on this thread.
    fn run_here(&mut self, mut job: LayoutJob) {
        job.elements.set_stop(Stop::Never);
        job.run();
        self.install(&mut job);
    }

    /// Puts the results of a job in place, unless the document stopped it.
    fn install(&mut self, job: &mut LayoutJob) {
        if job.is_stopped.load(Ordering::Relaxed) {
            return;
        }
        if job.is_first_screen {
            self.first_screen = None;
        } else {
            self.running = None;
        }
        if let Some(shown) = &mut self.shown {
            let results = mem::take(&mut job.results);
            let generation = job.blocks.generation();
            shown.elements.share_findings_of(&job.elements);
            let mut elements = ElementLayouts::new(&mut shown.elements);
            let change = if job.is_first_screen {
                shown.unseen_first_screen = Some(generation);
                let layout = &mut shown.layout;
                layout.install_first_screen(results, generation, &mut elements)
            } else {
                shown.layout.install(results, generation, &mut elements)
            };
            shown.follow(change);
            job.dropped.push(shown.layout.take_dropped());
        }
    }

    /// Returns the places of the fragments that draw something in some heights, and what the document
    /// draws behind them there.
    ///
    /// Every number starts with its highest byte and has 32 bits, except for the ids of blocks and
    /// the serial numbers, which have 64. Distances are in whole pixels.
    ///
    /// - The number of [cards](Card) comes first. These numbers follow for each card.
    ///   1. The id of its block.
    ///   2. The UTF-16 offset of the formula in the source text, or -1 for a table and for code.
    ///   3. The UTF-16 offset of the part on the card in the text of the formula, or 0 without one.
    ///   4. The left, top, right and bottom edge of its frame.
    ///   5. The radius of its lower corners and that of its upper ones.
    ///   6. The smallest and the largest distance that its content can move to the left.
    ///   7. Whether it lacks lines that can be longer, which is 0 or 1.
    ///   8. The number of bytes that describe the columns of a table that scrolls, and these bytes.
    ///      They are for [`adjusted_offset`](table::adjusted_offset) alone.
    /// - Then comes the number of drawings. A fragment has one for its text and one more for each of
    ///   its wide formulas in these heights. These numbers follow for each drawing.
    ///   1. The serial number of the fragment.
    ///   2. The index of the line that holds the wide formula, or -1 for the text.
    ///   3. The top and the height of the fragment.
    ///   4. The index of the card, or -1 for text without one.
    /// - The remaining bytes are a [`Drawing`] of the cards and of the quote rules beside them, which
    ///   can reach out of the heights.
    ///
    /// A view asks for them when it draws, so the document counts as drawn from then on. While a job
    /// lays out the first screen of a long text, nothing draws anything, because the blocks have
    /// only estimated places.
    fn places(&mut self, heights: Range<f64>) -> Vec<u8> {
        let Some(shown) = &mut self.shown else {
            return [0; 12].to_vec();
        };
        shown.layout.did_draw();
        shown.was_drawn = true;
        if shown.layout.waits_for_first_screen() {
            return [0; 12].to_vec();
        }
        shown.did_show_first_screen();
        let (mut cards, background) = shown.cards(heights.clone());
        let mut drawings = Vec::new();
        let block_cards = cards.len();
        let mut next = 0;
        for place in shown.layout.fragments_drawing_in(heights.clone()) {
            let block = place.id.block;
            let Some(fragment) = &place.fragment.value else {
                continue;
            };
            let is_on_card = fragment.columns.is_some() || fragment.code_right > 0.0;
            let mut below = cards[next..block_cards].iter();
            let card = is_on_card.then(|| below.position(|card| card.id.block == block));
            let card = card.flatten().map(|distance| next + distance);
            next = card.unwrap_or(next);
            let height = place.fragment.metrics.height;
            let mut add = |line: Option<usize>, card: Option<usize>| {
                drawings.push((place.serial, line, place.top, height, card));
            };
            add(None, card);
            let first = fragment
                .formulas
                .partition_point(|formula| place.top + formula.frame.bottom <= heights.start);
            for formula in &fragment.formulas[first..] {
                let card = formula.card(block, place.top);
                if card.frame.top >= heights.end {
                    break;
                }
                add(Some(formula.line), Some(cards.len()));
                cards.push(card);
            }
        }
        let mut bytes = count(cards.len()).to_be_bytes().to_vec();
        for card in &cards {
            card.write(&mut bytes);
        }
        bytes.extend(count(drawings.len()).to_be_bytes());
        for (serial, line, top, height, card) in drawings {
            bytes.extend(serial.to_be_bytes());
            let index = |index: Option<usize>| index.map_or(-1, count);
            for number in [index(line), whole(top), whole(height), index(card)] {
                bytes.extend(number.to_be_bytes());
            }
        }
        bytes.extend(background.to_bytes());
        bytes
    }

    /// Returns a drawing of the fragment that has a serial number and lies at a top, or `None` when
    /// the document has no such fragment any more or not its lines.
    ///
    /// It is that of the wide formula on a line, or that of the text without a line. The lines of a
    /// table row are made only here. A table can have many more columns than its rows have cells, so
    /// lines that each row keeps could take far more memory than its text.
    fn drawing(&self, serial: u64, line: Option<usize>, top: f64) -> Option<Cow<'_, Drawing>> {
        let shown = self.shown.as_ref()?;
        let mut fragments = shown.layout.fragments(top - 1.0..top + 1.0);
        let found = fragments.find(|fragment| fragment.serial == serial)?;
        let document::Fragment { value, metrics, .. } = found.fragment;
        let value = value.as_ref()?;
        if let Some(line) = line {
            let formulas = &value.formulas;
            let found = formulas.binary_search_by_key(&line, |formula| formula.line);
            return Some(Cow::Borrowed(&formulas[found.ok()?].drawing));
        }
        let Some(columns) = &value.columns else {
            return Some(Cow::Borrowed(&value.drawing));
        };
        let mut drawing = Drawing::default();
        let is_header = found.id.element == 0;
        let sizes = shown.elements.sizes();
        table::draw_row(&mut drawing, columns, metrics.height, is_header, sizes);
        drawing.add(&value.drawing);
        Some(Cow::Owned(drawing))
    }
}

impl Shown {
    /// Lets the layout of a frame reach the text next to the first screen of a long text, which no
    /// job has to lay out any more.
    fn did_show_first_screen(&mut self) {
        if let Some(generation) = self.unseen_first_screen.take() {
            self.layout.did_show_first_screen(generation);
        }
    }

    /// Returns a job for some blocks, and what stops it.
    fn job(&mut self, blocks: document::LayoutJob) -> (LayoutJob, RunningJob) {
        let is_stopped = Arc::new(AtomicBool::new(false));
        let mut elements = self.elements.clone();
        elements.set_stop(Stop::Set(Arc::clone(&is_stopped)));
        let job = LayoutJob {
            blocks,
            elements,
            results: Vec::new(),
            is_first_screen: false,
            dropped: vec![self.layout.take_dropped()],
            is_stopped: Arc::clone(&is_stopped),
        };
        (job, RunningJob(is_stopped))
    }

    /// Adds up how far the text of the reader moved, and forgets how far the code reached.
    fn follow(&mut self, change: DocumentLayoutChange) {
        self.shift += change.anchor_shift.unwrap_or(0.0);
        self.code_reaches.get_mut().clear();
        let _ = self.layout.take_events();
    }

    fn visible_area(&self) -> Range<f64> {
        let top = self.layout.anchor() - self.anchor_in_view;
        top..top + self.visible_height
    }

    /// Returns the cards of the tables and the code in some heights, and draws these cards without
    /// what scrolls on them, the boxes behind headings and formulas, and the rules of the quotes
    /// beside the cards.
    ///
    /// A rule can lie in these heights while its card does not. [`heights_of_rule`] looks past the
    /// markers of a card at one more part on each side, so two neighbors are enough.
    fn cards(&self, heights: Range<f64>) -> (Vec<Card>, Drawing) {
        let mut cards = Vec::new();
        let mut drawing = Drawing::default();
        let places = self.layout.blocks_around(heights, 2);
        let part = |place| self.part(place).or_else(|| self.part_in_view(place));
        let parts: Vec<_> = places.filter_map(part).collect();
        let sizes = self.elements.sizes();
        for (index, part) in parts.iter().enumerate() {
            let insets = &part.insets;
            let card = self.room(part);
            if let Some(style) = sizes.box_behind(&part.place) {
                drawing.block_box(&style, card.on_pixels());
            }
            let columns = part.drawing.and_then(|drawing| drawing.columns.as_ref());
            match (part.place.card, columns) {
                (Some(CardKind::Code), _) => {
                    let card = card.on_pixels();
                    let color = Color::CodeBackground.number();
                    drawing.in_background(|drawing| drawing.fill(color, sizes.code_radius, card));
                    let border = Color::CodeBorder.number();
                    drawing.outline(border, sizes.code_radius, sizes.code_border, card);
                    let header = self.elements.code_header();
                    if let Some((style, text)) = header.zip(part.code_header()) {
                        style.draw(&mut drawing, text, card, sizes);
                    }
                    cards.push(self.code_card(part, card));
                }
                (Some(CardKind::Table), Some(columns)) => {
                    let id = part.place.id;
                    cards.push(table::draw_card(&mut drawing, id, columns, card, sizes));
                }
                _ => {}
            }
            for (quote, distance) in &insets.quote_rules {
                let left = if insets.is_right_to_left {
                    self.layout.width() - distance - sizes.quote_rule
                } else {
                    *distance
                };
                let heights = heights_of_rule(&parts, index, *quote);
                let rule = Frame {
                    left,
                    top: heights.start,
                    right: left + sizes.quote_rule,
                    bottom: heights.end,
                };
                drawing.fill(Color::QuoteRule.number(), 0.0, rule.on_pixels());
            }
        }
        (cards, drawing)
    }

    /// Returns the card of a block of code, which covers `outside` with its border.
    ///
    /// The code scrolls below the row above it, and inside the border unless a style has less space
    /// around the code than that.
    fn code_card(&self, part: &Part<'_>, outside: Frame) -> Card {
        let sizes = self.elements.sizes();
        let reach = self.code_reach(part.place.id);
        let radius = (sizes.code_radius - sizes.code_border).max(0.0);
        let padding = sizes.code_padding(None);
        let mut frame = outside.inset(sizes.code_border);
        frame.left = frame.left.min(outside.left + padding.left);
        frame.right = frame.right.max(outside.right - padding.right);
        frame.top = frame.top.min(outside.top + padding.top);
        frame.bottom = frame.bottom.max(outside.bottom - padding.bottom);
        let header = self.elements.code_header();
        if let Some(style) = header {
            frame.top = outside.top + style.header.height;
            frame.bottom = frame.bottom.max(frame.top);
        }
        Card {
            id: CardId {
                block: part.place.id,
                formula: None,
            },
            outside,
            frame,
            radius,
            top_radius: if header.is_some() { 0.0 } else { radius },
            offsets: 0.0..(reach.right - outside.right).max(0.0).ceil(),
            lacks_lines: reach.fragment_count < part.place.element_count,
            columns: Vec::new(),
        }
    }

    /// Returns how far the lines of a block of code reach.
    ///
    /// The widest line can be in any fragment of the block, and a long block has thousands of them.
    /// A view asks for the cards several times in each frame of a scroll, so this goes over the
    /// fragments only once after each change of the layout.
    fn code_reach(&self, block: u64) -> CodeReach {
        let mut reaches = self.code_reaches.borrow_mut();
        *reaches.entry(block).or_insert_with(|| {
            let fragments = self.layout.fragments_of(block);
            let fragments = fragments.filter_map(|place| place.fragment.value.as_ref());
            fragments.fold(CodeReach::default(), |reach, fragment| CodeReach {
                right: fragment.code_right.max(reach.right),
                fragment_count: reach.fragment_count + 1,
            })
        })
    }

    /// Returns the part of the document that a card can take.
    fn room(&self, part: &Part<'_>) -> Frame {
        let insets = &part.insets;
        let heights = part.heights();
        Frame {
            left: insets.left(),
            top: heights.start,
            right: self.layout.width() - insets.right(),
            bottom: heights.end,
        }
    }

    /// Returns a part of the document by its place, or `None` when it has no lines.
    fn part(&self, place: BlockPlace) -> Option<Part<'_>> {
        let mut fragments = self.layout.fragments_of(place.id);
        let first = fragments.next()?.fragment;
        let last = fragments.next_back().map_or(first, |last| last.fragment);
        let mut fragments = self.layout.fragments_of(place.id);
        let drawing = fragments.find_map(|place| place.fragment.value.as_ref())?;
        Some(Part {
            place,
            first: &first.element,
            last: &last.element,
            insets: Cow::Borrowed(&drawing.card_insets),
            drawing: Some(drawing),
        })
    }

    /// Returns a block of code that a view of the app shows, or `None` for any other part.
    fn part_in_view(&self, place: BlockPlace) -> Option<Part<'_>> {
        let elements = self.layout.elements_of(place.id);
        let (first, last) = elements.first().zip(elements.last())?;
        if !place.is_in_view {
            return None;
        }
        let mut host = self.elements.clone();
        let mut host = ElementLayouts::new(&mut host);
        Some(Part {
            place,
            first,
            last,
            insets: Cow::Owned(self.layout.card_place(place.id, &mut host)?.insets),
            drawing: None,
        })
    }
}

/// A part of the document with its place and the elements that it starts and ends with.
struct Part<'a> {
    place: BlockPlace,
    first: &'a TextElement,
    last: &'a TextElement,
    /// Where the lists and the quotes around the part put it.
    insets: Cow<'a, CardInsets>,
    /// What the first fragment with lines draws, which is not the first one while the lines above it
    /// have no layout, or `None` for code that a view of the app shows.
    drawing: Option<&'a Fragment>,
}

impl Part<'_> {
    /// Returns where the part lies with its padding.
    fn heights(&self) -> Range<f64> {
        let place = &self.place;
        place.top - place.top_padding..place.top + place.height + place.bottom_padding
    }

    fn content(&self) -> PartContent {
        self.first.content
    }

    /// Returns the row above the code of the part, or `None` for anything else.
    fn code_header(&self) -> Option<&HeaderText> {
        self.drawing?.code_header.as_deref()
    }

    fn is_in_block_of(&self, other: &Self) -> bool {
        const BLOCK: u64 = (1 << PART_BLOCK_BITS) - 1;
        self.place.id & BLOCK == other.place.id & BLOCK
    }

    /// Returns whether the part starts before the end of a container of its block, which the index
    /// of its record names.
    fn starts_in(&self, container: u32) -> bool {
        let mut containers = self.first.containers.iter();
        containers.any(|around| around.record == container)
    }

    /// Returns whether a container of the block starts in the part or above it.
    fn ends_after_start_of(&self, container: u32) -> bool {
        let element = self.last;
        let shared = element.containers.len() - element.card_containers.len();
        let own = u32::try_from(element.records.len() - shared).unwrap_or(u32::MAX);
        container < element.first_record.saturating_add(own)
    }

    /// Returns whether the part is a card in an item of a list that is inside a quote.
    fn is_in_item_of(&self, quote: u32) -> bool {
        let element = self.first;
        let around = element.containers.iter().zip(&element.card_containers);
        around
            .skip_while(|(container, _)| container.record != quote)
            .any(|(_, record)| record.kind == RecordKind::Item)
    }
}

/// Returns from where to where the rule of a quote reaches beside the card at an index.
///
/// Text above and below the card draws the rule beside itself, so this one fills the space between
/// them. It starts at the bottom of another card above, and at the markers of the items that start
/// with the card when these lie higher than the card.
fn heights_of_rule(parts: &[Part<'_>], card: usize, quote: u32) -> Range<f64> {
    let (above, below) = (&parts[..card], &parts[card + 1..]);
    let card = &parts[card];
    let is_near = |part: &&Part<'_>| part.is_in_block_of(card);
    let is_marker = |part: &&Part<'_>| part.content() == PartContent::Marker;
    let mut heights = card.heights();
    let markers = above.last().filter(is_marker).filter(is_near);
    let above = above
        .iter()
        .rev()
        .find(|part| !is_marker(part))
        .filter(is_near);
    if let Some(above) = above.filter(|part| part.ends_after_start_of(quote)) {
        heights.start = above.heights().end;
    } else if let Some(markers) = markers.filter(|_| card.is_in_item_of(quote)) {
        heights.start = heights.start.min(markers.place.top);
    }
    let below = below.iter().find(|part| !is_marker(part)).filter(is_near);
    let text = below.filter(|part| part.content() == PartContent::Text && part.starts_in(quote));
    if let Some(text) = text {
        heights.end = heights.end.max(text.place.top);
    }
    heights
}

/// Returns whether changed text has a formula, or can still get one from its last `$`.
fn adds_formula(content: &DocumentContent, change: &DocumentContentChange) -> bool {
    let is_formula =
        |record: &Record| matches!(record.kind, RecordKind::Math | RecordKind::InlineMath);
    let has_formula = |part: &ChangedPart| {
        let first = match part.change {
            PartChange::Elements { from, .. } => from,
            PartChange::New | PartChange::Replaced => 0,
        };
        let elements = content.part(part.index).map(|(_, part)| part.elements());
        let mut changed = elements.into_iter().flatten().skip(first);
        changed.any(|element| element.records.iter().any(is_formula))
    };
    content.hidden_wait().is_some() || change.parts.iter().any(has_formula)
}

/// Returns a change that names every part of a text as new.
fn all_parts(content: &DocumentContent) -> DocumentContentChange {
    let parts = (0..content.part_count()).filter_map(|index| {
        let (id, _) = content.part(index)?;
        Some(ChangedPart {
            index,
            id,
            change: PartChange::New,
            same_element_count: 0,
        })
    });
    DocumentContentChange {
        parts: parts.collect(),
        removed: Vec::new(),
    }
}

/// Returns a number of things, or the largest one that fits.
pub fn count(things: usize) -> i32 {
    things.try_into().unwrap_or(i32::MAX)
}

/// Runs the work of a call on the document that Kotlin holds.
///
/// # Safety
///
/// As for [`borrow`] with a [`Slot`].
unsafe fn with_document<T>(
    document: i64,
    work: impl FnOnce(&mut Document) -> Result<T, Failure>,
) -> Result<T, Failure> {
    // SAFETY: The caller guarantees what `borrow` asks for.
    let slot = unsafe { borrow::<Slot>(document) };
    let mut document = slot.take().ok_or_else(|| {
        Failure::IllegalState("An earlier call of the document failed.".to_owned())
    })?;
    let result = work(&mut document);
    *slot = Some(document);
    result
}

/// Returns what a document knows about its layout, or the default before a view measured it.
///
/// # Safety
///
/// As for [`call`] and [`with_document`].
unsafe fn ask<T: Default>(
    environment: *mut RawEnvironment,
    document: i64,
    question: impl FnOnce(&mut Shown) -> T,
) -> T {
    // SAFETY: The caller guarantees what both functions ask for.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                Ok(document.shown.as_mut().map_or_else(T::default, question))
            })
        })
    }
}

fn read_sizes(environment: &Environment, sizes: Reference) -> Result<Sizes, Failure> {
    Sizes::read(&environment.floats(sizes)?).ok_or_else(|| {
        Failure::IllegalArgument("The style has a number that is no size.".to_owned())
    })
}

/// Returns a time in nanoseconds, which is zero for a negative number.
fn duration(nanoseconds: i64) -> Duration {
    Duration::from_nanos(nanoseconds.try_into().unwrap_or(0))
}

/// Creates a document, which reads the delimiters in `math` as [`math_delimiters`] describes.
unsafe extern "system" fn create(
    environment: *mut RawEnvironment,
    _library: Reference,
    math: i32,
) -> i64 {
    // SAFETY: The virtual machine passes the environment of the thread.
    unsafe {
        call(environment, |_| {
            let document = Document::new(math_delimiters(math));
            Ok(give::<Slot>(Some(document)))
        })
    }
}

/// Returns the delimiters whose bits are set, where each has a bit in the order of the enum
/// `MarkdownMathDelimiter`.
fn math_delimiters(bits: i32) -> MathDelimiters {
    let delimiters = [
        MathDelimiters::DOLLAR,
        MathDelimiters::DOUBLE_DOLLAR,
        MathDelimiters::PARENTHESES,
        MathDelimiters::BRACKETS,
        MathDelimiters::FENCE,
    ];
    let is_set = |(index, delimiter)| (bits >> index & 1 == 1).then_some(delimiter);
    let chosen = delimiters.into_iter().enumerate().filter_map(is_set);
    chosen.fold(MathDelimiters::default(), MathDelimiters::union)
}

/// Returns the offset of the text that the parser holds back from its start on, or -1 without any.
unsafe extern "system" fn append(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    text: Reference,
) -> i32 {
    // SAFETY: The virtual machine passes the environment of the thread, and `MarkdownDocument` a
    // document that it has not freed and that no other call uses.
    unsafe {
        call(environment, |environment| {
            let text = text::read(environment, text)?;
            with_document(document, |document| {
                document.append(&text);
                Ok(document.hidden_start())
            })
        })
    }
}

/// Returns whether the text ever had a formula, for which a layout needs the math font.
unsafe extern "system" fn has_formula(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> bool {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| Ok(document.has_formula))
        })
    }
}

unsafe extern "system" fn finish(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.finish();
                Ok(())
            })
        });
    }
}

unsafe extern "system" fn show_waiting_text(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.show_waiting_text();
                Ok(())
            })
        });
    }
}

unsafe extern "system" fn layout(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    fonts: i64,
    sizes: Reference,
    width: i32,
) -> i32 {
    // SAFETY: As in `append`, and `FontState` passes a state that nothing frees during the call.
    unsafe {
        call(environment, |environment| {
            let sizes = read_sizes(environment, sizes)?;
            let fonts = share::<FontState>(fonts);
            with_document(document, |document| {
                let height = document.layout(fonts, &sizes, f64::from(width))?;
                Ok(whole(height.ceil()))
            })
        })
    }
}

/// Lets jobs lay out the document, as [`Document::prepare`] describes.
unsafe extern "system" fn prepare(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    fonts: i64,
    sizes: Reference,
    width: i32,
) {
    // SAFETY: As in `append`, and `FontState` passes a state that nothing frees during the call.
    unsafe {
        call(environment, |environment| {
            let sizes = read_sizes(environment, sizes)?;
            let fonts = share::<FontState>(fonts);
            with_document(document, |document| {
                document.prepare(fonts, &sizes, f64::from(width))
            })
        });
    }
}

/// Returns how far the layout is, as [`Document::layout_state`] describes.
unsafe extern "system" fn layout_state(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i32 {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| Ok(document.layout_state()))
        })
    }
}

unsafe extern "system" fn measure(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    fonts: i64,
    sizes: Reference,
    width: i32,
    nanoseconds: i64,
) -> i32 {
    // SAFETY: As in `append`, and `FontState` passes a state that nothing frees during the call.
    unsafe {
        call(environment, |environment| {
            let sizes = read_sizes(environment, sizes)?;
            let fonts = share::<FontState>(fonts);
            with_document(document, |document| {
                let time = duration(nanoseconds);
                let height = document.measure(fonts, &sizes, f64::from(width), time)?;
                Ok(whole(height.ceil()))
            })
        })
    }
}

unsafe extern "system" fn set_width(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    width: i32,
) {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.set_width(f64::from(width));
                Ok(())
            })
        });
    }
}

unsafe extern "system" fn set_visible_area(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    top: i32,
    height: i32,
    anchor: i32,
) {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                if let Some(shown) = &mut document.shown {
                    let below_anchor = top + height - anchor;
                    let height = f64::from(height);
                    shown.visible_height = height;
                    shown.anchor_in_view = f64::from(anchor - top);
                    let below_anchor = if below_anchor > 0 {
                        f64::from(below_anchor)
                    } else {
                        height
                    };
                    shown
                        .layout
                        .set_visible_area(f64::from(anchor), below_anchor);
                }
                Ok(())
            })
        });
    }
}

unsafe extern "system" fn layout_visible(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    nanoseconds: i64,
) {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.layout_visible(duration(nanoseconds));
                Ok(())
            })
        });
    }
}

unsafe extern "system" fn layout_area(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    top: i32,
    bottom: i32,
) {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.layout_area(f64::from(top)..f64::from(bottom));
                Ok(())
            })
        });
    }
}

unsafe extern "system" fn discard_lines(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                document.discard_lines();
                Ok(())
            })
        });
    }
}

/// Returns whether a view should lay out the start of the text before it first draws it, unless a
/// job does that.
unsafe extern "system" fn needs_first_layout(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> bool {
    // SAFETY: As in `append`.
    unsafe {
        ask(environment, document, |shown| {
            shown.layout.needs_first_layout() && !shown.layout.waits_for_first_screen()
        })
    }
}

/// Returns whether some heights show text without its lines, also while a job lays it out.
unsafe extern "system" fn needs_layout(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    top: i32,
    bottom: i32,
) -> bool {
    // SAFETY: As in `append`.
    unsafe {
        ask(environment, document, |shown| {
            let heights = f64::from(top)..f64::from(bottom);
            shown.layout.waits_for_first_screen() || shown.layout.needs_layout(heights)
        })
    }
}

unsafe extern "system" fn height(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i32 {
    // SAFETY: As in `append`.
    unsafe {
        ask(environment, document, |shown| {
            whole(shown.layout.height().ceil())
        })
    }
}

/// Returns how far the text at the anchor moved down since the last call.
unsafe extern "system" fn take_shift(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i32 {
    // SAFETY: As in `append`.
    unsafe {
        ask(environment, document, |shown| {
            whole(mem::take(&mut shown.shift))
        })
    }
}

/// Returns a number that changes when the places of the fragments do.
unsafe extern "system" fn revision(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i64 {
    // SAFETY: As in `append`.
    unsafe {
        ask(environment, document, |shown| {
            shown.layout.revision().cast_signed()
        })
    }
}

/// Returns how often the document got more text or ended.
unsafe extern "system" fn update_count(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i64 {
    // SAFETY: As in `append`.
    unsafe {
        ask(environment, document, |shown| {
            shown.layout.update_count().cast_signed()
        })
    }
}

/// Returns the address of a [`Job`], or 0 when the document needs none now.
unsafe extern "system" fn take_job(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) -> i64 {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                let job = document.take_job();
                Ok(job.map_or(0, |job| give(Job::Layout(Box::new(job)))))
            })
        })
    }
}

/// Takes the results of a [`Job`], and returns whether blocks go that showed until now.
unsafe extern "system" fn install(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    job: i64,
) -> bool {
    // SAFETY: As in `append`, and `LayoutJob` passes a job that it has not freed and that no other
    // call uses.
    unsafe {
        call(environment, |_| {
            with_document(document, |document| {
                Ok(match borrow::<Job>(job) {
                    Job::Reading(job) => document.install_text(job),
                    Job::Layout(job) => {
                        document.install(job);
                        false
                    }
                })
            })
        })
    }
}

unsafe extern "system" fn places(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    top: i32,
    bottom: i32,
) -> Reference {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |environment: &Environment| {
            with_document(document, |document| {
                environment.byte_array(&document.places(top.into()..bottom.into()))
            })
        })
    }
}

/// Returns one of the drawings of a fragment as [`Drawing`] describes it, which is empty when the
/// document has no such fragment.
unsafe extern "system" fn drawing(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
    serial: i64,
    line: i32,
    top: i32,
) -> Reference {
    // SAFETY: As in `append`.
    unsafe {
        call(environment, |environment: &Environment| {
            with_document(document, |document| {
                let line = usize::try_from(line).ok();
                let drawing = document.drawing(serial.cast_unsigned(), line, top.into());
                environment.byte_array(&drawing.unwrap_or_default().to_bytes())
            })
        })
    }
}

unsafe extern "system" fn free_document(
    environment: *mut RawEnvironment,
    _library: Reference,
    document: i64,
) {
    // SAFETY: As in `append`. `MarkdownDocument` never uses the address again.
    unsafe {
        call(environment, |_| {
            free::<Slot>(document);
            crate::images::forget_asked();
            Ok(())
        });
    }
}
