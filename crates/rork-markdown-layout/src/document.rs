//! Where the blocks of a document lie, while their text changes and is laid out.
//!
//! A [`DocumentLayout`] stacks the elements into which a [`DocumentContent`] splits the text. A
//! block without a layout has an estimated height. A host lays out elements on any thread and hands
//! the fragments back with [`install`](DocumentLayout::install). Every change keeps the text at the
//! reader's place where it is and reports how far that place moved.
//!
//! # Frames
//!
//! A view takes these steps in a frame. Places and ranges are in points from the top of the
//! document.
//!
//! - It sets the part that it shows with [`set_visible_area`](DocumentLayout::set_visible_area).
//! - It calls [`layout_visible`](DocumentLayout::layout_visible) if that part
//!   [needs a layout](DocumentLayout::needs_layout).
//! - It draws the [fragments](DocumentLayout::fragments_drawing_in) there and calls
//!   [`did_draw`](DocumentLayout::did_draw).
//!
//! The rest of the document gets its layout from jobs. While the document
//! [needs one](DocumentLayout::needs_job) and none runs, the host
//! [takes a job](DocumentLayout::take_job), runs it on another thread and installs its results.
//!
//! A document that [waited for its blocks](DocumentLayout::wait_for_blocks) lays out its first
//! screen in a job of its own. The host asks for it with
//! [`take_first_screen_job`](DocumentLayout::take_first_screen_job) after each change of the text
//! and each call of `layout_visible`. It draws nothing of the document while that job
//! [runs](DocumentLayout::waits_for_first_screen), hands the results to
//! [`install_first_screen`](DocumentLayout::install_first_screen) and calls
//! [`did_show_first_screen`](DocumentLayout::did_show_first_screen) one frame later.
//!
//! # Memory
//!
//! Most of the memory of a laid-out document is in its lines. A host that keeps many documents calls
//! [`discard_lines`](DocumentLayout::discard_lines) on those that no view shows. They keep their
//! heights, and the next frame that shows one has its lines again.
//!
//! # Whole numbers
//!
//! A host can measure in pixels and give only whole numbers. Every place and every height of the
//! document is then a whole number too. So is the distance that a change moves the text by, if the
//! visible area starts at a whole number.
//!
//! # Examples
//!
//! The blocks of a new document have estimated heights at first.
//!
//! ```
//! use std::sync::Arc;
//!
//! use rork_markdown_core::{Parser, TextMetrics};
//! use rork_markdown_layout::block_text::ImageRequest;
//! use rork_markdown_layout::document::{
//!     BlockValues, DocumentLayout, DocumentStyle, Host,
//! };
//! use rork_markdown_layout::content::{DocumentContent, TextElement};
//! use rork_markdown_layout::fragment::LayoutFragment;
//!
//! struct App;
//!
//! impl Host for App {
//!     fn card_insets(&mut self, _: &Arc<TextElement>, _: &Arc<DocumentStyle>, _: f64) -> Vec<f64> {
//!         Vec::new()
//!     }
//!
//!     fn image_size(&mut self, _: &Arc<TextElement>, _: &ImageRequest, _: u32) -> Option<(f64, f64)> {
//!         None
//!     }
//! }
//!
//! let text = TextMetrics {
//!     point_size: 17.0,
//!     line_height: 22.0,
//!     paragraph_spacing: 11.0,
//!     block_spacing: 11.0,
//! };
//! let style = Arc::new(DocumentStyle {
//!     body: text,
//!     table: text,
//!     quoted_table: text,
//!     cell_left_padding: 8.0,
//!     cell_right_padding: 8.0,
//!     code: text,
//!     letter_height: 16.0,
//!     thematic_break_height: 1.0,
//!     text_size: 0,
//!     spacing: BlockValues { other: 11.0, ..BlockValues::default() },
//!     padding: BlockValues::default(),
//!     has_background: BlockValues::default(),
//!     code_header_baseline: None,
//!     drawing_shift: 0.5,
//!     point_length: 1.0,
//! });
//!
//! let mut parser = Parser::new();
//! let mut content = DocumentContent::new();
//! let mut layout: DocumentLayout<LayoutFragment> = DocumentLayout::new(320.0, style);
//! let _ = parser.push(b"One\n\nTwo\n");
//! let change = content.update(&mut parser);
//! let change = layout.apply(&content, &change, false, true, &mut App);
//! assert_eq!(change.earlier_height, Some(0.0));
//! let places: Vec<_> = layout.blocks().collect();
//! assert_eq!(places[1].top, places[0].height + 11.0);
//! ```
//!
//! [`DocumentContent`]: crate::content::DocumentContent

mod anchor;
mod block;
mod change;
mod changed;
mod copy;
mod elements;
mod estimate;
mod fades;
mod first;
mod install;
mod kept_texts;
mod lines;
mod off_screen;
mod place;
mod queue;
mod received;
mod request;
mod resize;
mod samples;
mod selection_lines;
mod style;
#[cfg(test)]
mod tests;
mod text;
mod touch;
mod touched_text;
mod view;
mod visible;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rork_markdown_core::{RecordKind, TextCounts};

use crate::block_text::ImageRequest;
use crate::collection::Extent;
use crate::content::{PartContent, TextElement};

pub use block::{CardInsets, CardKind, Fragment, FragmentMetrics, MeasuredTable};
pub use change::DocumentUpdate;
pub use copy::CopiedText;
pub use elements::CodeLines;
pub use fades::{
    FADE_DURATION, FadeArea, Fades, FadingAreas, FadingLine, FadingLines, FadingTexts,
};
pub use first::RecentLayouts;
pub use install::BlockLayoutResult;
pub use kept_texts::{KeptTexts, LineHost, TextLook};
pub use queue::LayoutJob;
pub use received::NewCode;
pub use request::{BlockRequest, ElementRequest, FrameHost, LayoutElements};
pub use resize::KeptFragments;
pub use selection_lines::{HeldSelection, SelectionLines};
pub use style::{BlockValues, DocumentStyle};
pub(crate) use text::TextVersion;
pub use text::{
    Caret, DocumentText, LaidOutText, SelectedArea, TextPosition, TextSelection, TextUnit,
};
pub use touch::{
    CardContent, Frame, PlacedCard, TaskBox, TaskReach, TouchTargets, Touchable, TouchedLink,
    TouchedTaskBox,
};
pub use touched_text::TouchedText;
pub use view::{CodeEvent, CodeViewKind};
pub use visible::VisibleAreaOptions;

use anchor::{DiscardedText, PlaceInElement, vertical_extent};
use block::{Block, PlacedFragment};
use changed::ChangedBlocks;
use first::{FirstLayout, FirstScreen};
use queue::Queue;
use samples::Samples;

/// How deep in points the ink of two neighbors may overlap before one of them moves.
const INK_TOLERANCE: f64 = crate::fragment::INK_TOLERANCE;

/// The most UTF-16 code units of source in an element that a host lays out while a frame waits,
/// unless [`VisibleAreaOptions::longest_element`] says otherwise.
const LARGEST_FRAME_ELEMENT: usize = 2_048;

/// What a document asks its host.
pub trait Host {
    /// Returns where the text starts in each list, item and quote around the card of an element, as
    /// [`card_insets`](crate::block_text::card_insets) describes, or nothing when the host does not
    /// find a font.
    fn card_insets(
        &mut self,
        element: &Arc<TextElement>,
        style: &Arc<DocumentStyle>,
        width: f64,
    ) -> Vec<f64>;

    /// Returns the width and the height of the box of an image, or `None` when it shows its
    /// alternative text.
    ///
    /// A size that is not positive and finite counts as `None`. `text_size` is that of the
    /// [style](DocumentStyle::text_size) of the block.
    fn image_size(
        &mut self,
        element: &Arc<TextElement>,
        image: &ImageRequest,
        text_size: u32,
    ) -> Option<(f64, f64)>;

    /// Returns whether images in the cells of tables get boxes too, rather than showing their
    /// alternative texts.
    fn shows_images_in_cells(&self) -> bool {
        false
    }

    /// Returns whether the app draws any code blocks with views of its own.
    fn has_code_views(&self) -> bool {
        false
    }

    /// Returns when a view of the app shows the code blocks in a language, or `None` when the
    /// built-in block shows them.
    fn code_view(&mut self, language: Option<&str>) -> Option<CodeViewKind> {
        let _ = language;
        None
    }
}

/// The element of a block that a fragment shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FragmentId {
    /// The id of the block.
    pub block: u64,
    /// Tells the block apart from an earlier one with the same id.
    pub version: u64,
    /// The index of the element in the block.
    pub element: usize,
}

/// What a call changed for the views that show a document.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DocumentLayoutChange {
    /// How far in points the content at the anchor moved down, or `None` when the views show the
    /// latest places already.
    pub anchor_shift: Option<f64>,
    /// The height that the document had for its host before, or `None` when it did not change.
    pub earlier_height: Option<f64>,
}

/// The place of a block or of a part of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockPlace {
    /// The id of the block.
    pub id: u64,
    /// Tells the block apart from an earlier one with the same id.
    pub version: u64,
    /// The number of blocks above this one.
    pub index: usize,
    /// The distance in points from the top of the document to the content of the block, below its
    /// padding.
    pub top: f64,
    /// The height of the content.
    pub height: f64,
    /// The part of the height that is only an estimate, below the last fragment.
    ///
    /// A block that a [live](CodeViewKind::Live) view of the app shows keeps here the height that
    /// it takes before the view has one.
    pub estimate: f64,
    /// The space above the content.
    pub top_padding: f64,
    /// The space below the content.
    pub bottom_padding: f64,
    /// The distance from the top of the card to the end of the markers beside it, or 0 without
    /// them.
    pub marker_height: f64,
    /// What lies on the card of the block, or `None` without a card.
    pub card: Option<CardKind>,
    /// The index of the element that the first fragment shows.
    pub first_fragment: usize,
    /// The number of fragments.
    pub fragment_count: usize,
    /// The number of elements of the latest text, also of those without a fragment.
    pub element_count: usize,
    /// The width of the document that the fragments were laid out at, or `None` without fragments.
    pub fragments_width: Option<f64>,
    /// The kind of the record at the root of the block, or that of its card for a card inside a list
    /// or a quote.
    pub kind: Option<RecordKind>,
    /// The level of the heading that the block is, or 0 for another block.
    pub heading_level: u32,
    /// What the block holds of a list or a quote that a card divides.
    pub content: PartContent,
    /// Whether a view of the app shows the block in place of its fragments.
    pub is_in_view: bool,
    /// Whether the block shows its latest text and waits for no layout of the rest, as one that a
    /// view of the app shows.
    pub shows_latest_text: bool,
    /// Whether a later block or the end of the document closed the block.
    pub is_finished: bool,
}

/// Where a block with a card, or with a view of the app, lies between the edges of the document.
#[derive(Clone, Debug, PartialEq)]
pub struct CardPlace {
    /// Where the lists and the quotes around the block put it.
    pub insets: CardInsets,
    /// The part of the width that the card can take, in points from the left edge of the document.
    pub columns: Range<f64>,
    /// The number of the block's view, as [`CodeEvent::ViewAdded`] gives it, or `None` without a view
    /// of the app.
    pub view: Option<u64>,
    /// Whether the block has a view of the app that did not report its height at this width.
    pub needs_height: bool,
}

/// The place of a fragment.
#[derive(Clone, Copy, Debug)]
pub struct FragmentPlace<'a, T> {
    /// The element that the fragment shows.
    pub id: FragmentId,
    /// Tells the fragment apart from every other one, also of other documents.
    pub serial: u64,
    /// The distance in points from the top of the document.
    pub top: f64,
    /// The level of the heading that the fragment shows, or 0 for another block.
    pub heading_level: u32,
    /// Whether the fragment is the markers beside the card in the next block.
    pub is_marker: bool,
    /// What lies on the card of the block, or `None` without a card.
    pub card: Option<CardKind>,
    /// The fragment.
    pub fragment: &'a Fragment<T>,
}

/// The blocks of a document with their places.
///
/// `T` is what the host keeps for each fragment. The document finds the reader's line by it at a
/// new width, so the calls that can move the text need its
/// [`FragmentLines`](crate::fragment::FragmentLines).
#[derive(Debug)]
pub struct DocumentLayout<T> {
    width: f64,
    style: Arc<DocumentStyle>,
    blocks: Vec<Block<T>>,
    /// The indexes of the blocks by their ids.
    indexes: HashMap<u64, usize>,
    /// The number of blocks before the plain text that the parser did not read.
    block_count: usize,
    height: f64,
    anchor: f64,
    /// The height of the area that a view shows, from the anchor down.
    visible_height: f64,
    /// The height of that area when the blocks outside it began to keep their heights at a new width,
    /// or `None` if they do not.
    ///
    /// A list can ask for the height at the new width before it sets the visible height there.
    /// Without this one, more blocks would keep their heights once the document has the width than
    /// when the list asked.
    earlier_visible_height: Option<f64>,
    /// The part of the document that a view shows at the end of its scroll view.
    scroll_end_area: Option<Range<f64>>,
    /// Where the anchor is in or above an element that waits for its layout at a new width.
    anchor_in_element: Option<PlaceInElement>,
    /// The place by the text that the reader read on from before the latest new width, until they
    /// scroll.
    ///
    /// The anchor follows this element, because a fragment above it that still has the earlier
    /// width can hold the anchor and change its height later.
    reader_place: Option<PlaceInElement>,
    /// The text that the reader read on from when its element last lost its lines.
    discarded_text: Option<DiscardedText>,
    pixel_origin: f64,
    selection: Option<TextSelection>,
    /// How far the ink of any fragment so far reaches past its box.
    ink_overflow: InkOverflow,
    /// The formulas that showed their source while they were open, by the offsets of their opening
    /// delimiters in ascending order.
    ///
    /// They keep their source, so that no formula turns from its source into its typeset form.
    source_formulas: Arc<Vec<u32>>,
    text: TextProgress,
    queue: Queue,
    samples: Samples,
    /// Whether the document lets go of lines as soon as it has them, because no view shows it.
    discards_lines: bool,
    /// Whether the layout of a table can hold images, also one that a job still makes.
    shows_images_in_cells: bool,
    first_layout: FirstLayout,
    first_screen: FirstScreen,
    /// Tells the results of jobs apart that started before a new width, style or document.
    generation: u64,
    changed: ChangedBlocks,
    next_version: u64,
    revision: u64,
    reset_count: u64,
    last_reset_removed_anchor: bool,
    /// The height that the host knows.
    reported_height: f64,
    change: DocumentLayoutChange,
    events: Vec<CodeEvent>,
    dropped: Dropped<T>,
}

/// Where a change comes from that a document waits for with its blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AwaitedChange {
    /// Checked or unchecked task boxes.
    Edit,
    /// Text at the end.
    Growth,
}

/// How much of its text a document has.
#[derive(Debug, Default)]
struct TextProgress {
    /// The counts of the text whose blocks the document waits for.
    awaited: Option<TextCounts>,
    /// What the next change comes from while the blocks stay until then, or `None` when nothing is
    /// on its way.
    awaited_change: Option<AwaitedChange>,
    has_started: bool,
    is_complete: bool,
    update_count: u64,
}

/// How far ink reaches past the boxes of fragments, in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct InkOverflow {
    above: f64,
    below: f64,
    /// How far ink reaches below the advance of its fragment, which can be more than `below` where a
    /// box reaches past its advance.
    below_advance: f64,
}

/// What a document no longer shows, which can take long to free.
///
/// A host drops it on another thread.
#[derive(Debug)]
pub struct Dropped<T> {
    fragments: Vec<Fragment<T>>,
    blocks: Vec<Block<T>>,
    results: Vec<BlockLayoutResult<T>>,
}

impl<T> Default for Dropped<T> {
    fn default() -> Self {
        Self {
            fragments: Vec::new(),
            blocks: Vec::new(),
            results: Vec::new(),
        }
    }
}

impl<T> Dropped<T> {
    /// Returns whether there is nothing to free.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fragments.is_empty() && self.blocks.is_empty() && self.results.is_empty()
    }

    /// Returns the fragments.
    pub fn fragments(&self) -> impl Iterator<Item = &Fragment<T>> {
        let of_blocks = self.blocks.iter().flat_map(|block| &block.fragments);
        let of_results = self.results.iter().flat_map(|result| &result.fragments);
        let of_blocks = of_blocks.map(|placed| &placed.fragment);
        self.fragments.iter().chain(of_blocks).chain(of_results)
    }

    /// Returns about how many bytes of memory the elements that no fragment shows take.
    #[must_use]
    pub fn text_byte_count(&self) -> usize {
        let hidden = self.blocks.iter().flat_map(|block| {
            let elements = block.elements.items().iter().enumerate();
            elements.filter(|(index, element)| {
                let index = index.checked_sub(block.first_fragment);
                let placed = index.and_then(|index| block.fragments.get(index));
                !placed.is_some_and(|placed| Arc::ptr_eq(&placed.fragment.element, element))
            })
        });
        hidden.map(|(_, element)| element.byte_count()).sum()
    }

    /// Takes the next piece, which is a fragment, a block with its fragments or what a job made of
    /// one.
    ///
    /// A host that frees a long document piece by piece calls it until nothing is
    /// [left](Self::is_empty).
    #[must_use]
    pub fn take_next(&mut self) -> Self {
        let mut next = Self::default();
        if let Some(fragment) = self.fragments.pop() {
            next.fragments.push(fragment);
        } else if let Some(block) = self.blocks.pop() {
            next.blocks.push(block);
        } else {
            next.results.extend(self.results.pop());
        }
        next
    }
}

impl<T> DocumentLayout<T> {
    /// Creates an empty document whose text wraps at a width in points.
    #[must_use]
    pub fn new(width: f64, style: Arc<DocumentStyle>) -> Self {
        Self {
            width: width.max(0.0),
            style,
            blocks: Vec::new(),
            indexes: HashMap::new(),
            block_count: 0,
            height: 0.0,
            anchor: 0.0,
            visible_height: 0.0,
            earlier_visible_height: None,
            scroll_end_area: None,
            anchor_in_element: None,
            reader_place: None,
            discarded_text: None,
            pixel_origin: 0.0,
            selection: None,
            ink_overflow: InkOverflow::default(),
            source_formulas: Arc::default(),
            text: TextProgress::default(),
            queue: Queue::default(),
            samples: Samples::default(),
            discards_lines: false,
            shows_images_in_cells: false,
            first_layout: FirstLayout::default(),
            first_screen: FirstScreen::default(),
            generation: 0,
            changed: ChangedBlocks::default(),
            next_version: 1,
            revision: 0,
            reset_count: 0,
            last_reset_removed_anchor: false,
            reported_height: 0.0,
            change: DocumentLayoutChange::default(),
            events: Vec::new(),
            dropped: Dropped::default(),
        }
    }

    /// Returns the height in points, with estimates for the blocks that are not laid out.
    #[must_use]
    pub const fn height(&self) -> f64 {
        self.height
    }

    /// Returns from where to where the text reaches in the width of the document, or `None` when a
    /// part of it takes the whole width.
    ///
    /// Code blocks, tables, thematic breaks, blocks with a background and views of the app take the
    /// whole width. So does text that still has the layout of another width, and text without a
    /// layout that is estimated at more than a line, because a line that wraps is about as wide as
    /// the document. The extent starts at the leading edge of each paragraph, so a narrower
    /// background around the text leaves the indents of lists and quotes as they are.
    #[must_use]
    pub fn extent(&self) -> Option<Extent> {
        if self.text.awaited.is_some() {
            return None;
        }
        let longest_estimate = 2.0 * self.style.body.line_height;
        let mut extent: Option<Extent> = None;
        for block in &self.blocks {
            let has_other_width = block
                .fragments_width
                .is_some_and(|width| width.total_cmp(&self.width).is_ne());
            let waits = block.first_fragment > 0 || block.estimate() >= longest_estimate;
            let kind = block.elements.kind().filter(|_| !block.is_plain_text());
            let crosses = kind == Some(RecordKind::Table) || block.waits_for_thematic_break();
            if self.frames_ink(block) || crosses || has_other_width || waits {
                return None;
            }
            let fragments = block.fragments.iter().map(PlacedFragment::metrics);
            for metrics in fragments.filter(|metrics| metrics.first_baseline.is_some()) {
                let lines = metrics.extent?;
                extent = Some(extent.map_or(lines, |extent| extent.joined(lines)));
            }
        }
        extent.map(|extent| {
            let is_empty = extent.left > extent.right;
            let nothing = Extent {
                left: 0.0,
                right: 0.0,
            };
            if is_empty { nothing } else { extent }
        })
    }

    /// Returns the width in points that the text wraps at.
    #[must_use]
    pub const fn width(&self) -> f64 {
        self.width
    }

    /// Returns the distance in points from the top of the document to the content that stays in
    /// place, such as the top of the visible area.
    ///
    /// A change that moves this content moves the anchor with it.
    #[must_use]
    pub const fn anchor(&self) -> f64 {
        self.anchor
    }

    /// Sets the anchor and the height of the area that a view shows from there down.
    ///
    /// The anchor is where the reader reads from, such as the lower edge of a bar that covers the
    /// top of the view.
    pub const fn set_visible_area(&mut self, anchor: f64, height: f64) {
        self.anchor = anchor;
        self.visible_height = height;
    }

    /// Sets the part of the document that a view shows when its scroll view shows the end of its
    /// content, or `None` when the view then shows none of the document.
    ///
    /// A scroll view that keeps its end in view, such as one anchored at the bottom, can move there
    /// in the frame that gives the document its exact height. Jobs lay out this area together with
    /// the visible one, so that the move does not show blocks that still have estimated heights or
    /// an earlier width.
    pub fn set_scroll_end_area(&mut self, area: Option<Range<f64>>) {
        self.scroll_end_area = area;
    }

    /// Returns the height that the views round the places of the content from.
    ///
    /// It moves with the content at the anchor. A change above that content then moves everything
    /// below by the same number of whole pixels.
    #[must_use]
    pub const fn pixel_origin(&self) -> f64 {
        self.pixel_origin
    }

    /// Sets the text that the reader selected, of which only the blocks count.
    ///
    /// With [`KeptFragments::SelectedOrLong`], a document that a view [drew](Self::did_draw) keeps
    /// the fragments of their blocks and of those in between until the new ones are there. A copy
    /// meanwhile has all of its text.
    pub const fn set_selection(&mut self, selection: Option<TextSelection>) {
        self.selection = selection;
    }

    /// Records that a view drew the document.
    ///
    /// From then on, a [new width](Self::set_width_and_style) can keep the fragments until the new
    /// ones are there.
    pub const fn did_draw(&mut self) {
        self.first_layout.has_been_drawn = true;
    }

    /// Returns the number that tells the results of jobs apart that started before a new width, a
    /// new style or another document.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns how many changes the document has reported to its views.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns how many times the document got more text or ended since its first text.
    ///
    /// Checked task boxes, or other text in its place, count only if they end the document.
    #[must_use]
    pub const fn update_count(&self) -> u64 {
        self.text.update_count
    }

    /// Returns how many times the document forgot its blocks, after which an id can name another
    /// block, and whether the last time removed the text at the anchor.
    #[must_use]
    pub const fn resets(&self) -> (u64, bool) {
        (self.reset_count, self.last_reset_removed_anchor)
    }

    /// Returns the formulas that show their source, by the
    /// [starts](rork_markdown_core::Record::start) of their records in ascending order.
    #[must_use]
    pub fn source_formulas(&self) -> &[u32] {
        &self.source_formulas
    }

    /// Returns the places of the blocks from top to bottom.
    pub fn blocks(&self) -> impl ExactSizeIterator<Item = BlockPlace> + '_ {
        (0..self.blocks.len()).map(|index| self.block_place(index))
    }

    /// Returns the place of a block by its id, or `None` when the document has no such block.
    #[must_use]
    pub fn block(&self, id: u64) -> Option<BlockPlace> {
        let index = self.index(id)?;
        Some(self.block_place(index))
    }

    /// Returns the places of the blocks that overlap some heights of the document, from top to
    /// bottom.
    ///
    /// The padding of a block counts as a part of it, also while the block has no height. A host
    /// then finds a view of the app that needs a height as soon as its block arrives at the end of
    /// the document. The markers beside a card are a block of their own.
    pub fn blocks_in(&self, heights: Range<f64>) -> impl Iterator<Item = BlockPlace> + '_ {
        self.blocks_around(heights, 0)
    }

    /// Returns the places of the blocks that [`blocks_in`](Self::blocks_in) returns, and of up to
    /// some neighbors above and below them, from top to bottom.
    ///
    /// A view needs the neighbors for what it draws from one block to the next, such as the rule of
    /// a quote beside a card. In a space between two blocks, they are the only ones.
    pub fn blocks_around(
        &self,
        heights: Range<f64>,
        neighbors: usize,
    ) -> impl Iterator<Item = BlockPlace> + '_ {
        let first = self.first_block(|block| self.bottom(block) > heights.start);
        let below = self.blocks[first..].iter();
        let shown = below.take_while(|block| block.top - self.padding(block).top < heights.end);
        let end = (first + shown.count()).saturating_add(neighbors);
        let blocks = first.saturating_sub(neighbors)..end.min(self.blocks.len());
        blocks.map(|index| self.block_place(index))
    }

    fn block_place(&self, index: usize) -> BlockPlace {
        let block = &self.blocks[index];
        let padding = self.padding(block);
        BlockPlace {
            id: block.id,
            version: block.version,
            index,
            top: block.top,
            height: block.height(),
            estimate: block.estimate(),
            top_padding: padding.top,
            bottom_padding: padding.bottom,
            marker_height: block.marker_height,
            card: block.card(),
            first_fragment: block.first_fragment,
            fragment_count: block.fragments.len(),
            element_count: block.elements.len(),
            fragments_width: block
                .fragments_width
                .filter(|_| !block.fragments.is_empty()),
            kind: block.elements.kind(),
            heading_level: block.elements.heading_level(),
            content: block.elements.content(),
            is_in_view: block.is_in_view(),
            shows_latest_text: block.is_in_view() || block.is_current() && !block.is_partial,
            is_finished: self.is_finished(index),
        }
    }

    /// Returns the elements of the latest text of a block, which can be ahead of its fragments, or
    /// none when the document has no block with the id.
    #[must_use]
    pub fn elements_of(&self, id: u64) -> &[Arc<TextElement>] {
        let block = self.index(id).map(|index| &self.blocks[index]);
        block.map_or(&[], |block| block.elements.items())
    }

    /// Returns the code of a block in UTF-16 as a reader copies it, or `None` when the document has no
    /// code block with the id.
    ///
    /// The lines of the latest text are joined by line feeds, whatever ends them in the source, and
    /// the last one ends without one. The call takes time that grows with the length of the block.
    #[must_use]
    pub fn code(&self, id: u64) -> Option<Vec<u16>> {
        self.blocks[self.index(id)?].elements.code()
    }

    /// Returns the number of lines of a code block that a highlighter can color, or `None` when the
    /// document has no code block with the id.
    ///
    /// The line that still arrives does not count, unless the text is complete. The time that the call
    /// takes does not grow with the length of the block.
    #[must_use]
    pub fn ended_line_count(&self, id: u64) -> Option<usize> {
        let elements = &self.blocks[self.index(id)?].elements;
        (elements.kind() == Some(RecordKind::Code))
            .then(|| elements.ended_line_count(self.text.is_complete))
    }

    /// Returns the first lines of a code block, or `None` when the document has no code block with the
    /// id.
    #[must_use]
    pub fn first_lines(&self, id: u64, line_count: usize) -> Option<CodeLines> {
        self.blocks[self.index(id)?]
            .elements
            .first_lines(line_count)
    }

    /// Returns the style that places a block, which is that of its fragments.
    ///
    /// `place` is one that the document gave since its last change.
    #[must_use]
    pub fn style_of_block(&self, place: &BlockPlace) -> &Arc<DocumentStyle> {
        let block = self.blocks.get(place.index);
        block.map_or(&self.style, |block| self.style_of(block))
    }

    /// Returns the fragments whose boxes overlap some heights of the document, from top to bottom.
    ///
    /// A view that draws the document needs
    /// [`fragments_drawing_in`](Self::fragments_drawing_in) instead.
    pub fn fragments(&self, heights: Range<f64>) -> impl Iterator<Item = FragmentPlace<'_, T>> {
        let first = self.first_block_below(heights.start);
        let blocks = self.blocks[first..].iter();
        let end = heights.end;
        blocks
            .take_while(move |block| block.top < end)
            .flat_map(move |block| {
                let first = block.first_fragment_below(heights.start);
                let shown = block.fragments[first..].iter().enumerate();
                shown
                    .map(move |(index, placed)| place(block, first + index, placed))
                    .take_while(move |place| place.top < end)
            })
    }

    /// Returns the fragments of a block by its id from top to bottom.
    ///
    /// There are none when the block has only an estimated height, or when the document has no such
    /// block.
    pub fn fragments_of(&self, id: u64) -> impl DoubleEndedIterator<Item = FragmentPlace<'_, T>> {
        let block = self.index(id).map(|index| &self.blocks[index]);
        block.into_iter().flat_map(|block| {
            let fragments = block.fragments.iter().enumerate();
            fragments.map(move |(index, placed)| place(block, index, placed))
        })
    }

    /// Returns a fragment by its id, or `None` when it is not laid out or the document has no such
    /// block any more.
    #[must_use]
    pub fn fragment(&self, id: FragmentId) -> Option<FragmentPlace<'_, T>> {
        let block = &self.blocks[self.index_of_version(id.block, id.version)?];
        let position = id.element.checked_sub(block.first_fragment)?;
        let placed = block.fragments.get(position)?;
        Some(place(block, position, placed))
    }

    /// Returns the next fragment below another one, or the first one of the document for `None`.
    ///
    /// It skips fragments whose lines the document [discarded](Self::discard_lines). The other one need
    /// not be laid out. The result is `None` after the last fragment, and when
    /// the document no longer has the block of the other one.
    #[must_use]
    pub fn fragment_below(&self, id: Option<FragmentId>) -> Option<FragmentPlace<'_, T>> {
        let mut first = 0;
        if let Some(id) = id {
            let index = self.index_of_version(id.block, id.version)?;
            let block = &self.blocks[index];
            let next = id.element.saturating_add(1);
            let next = next.saturating_sub(block.first_fragment);
            if let Some(found) = with_lines(block, next..usize::MAX).next() {
                return Some(found);
            }
            first = index + 1;
        }
        let mut blocks = self.blocks[first..].iter();
        blocks.find_map(|block| with_lines(block, 0..usize::MAX).next())
    }

    /// Returns the next fragment above another one, or the last one of the document for `None`.
    ///
    /// It skips fragments whose lines the document [discarded](Self::discard_lines). The other one need
    /// not be laid out. The result is `None` before the first fragment, and when
    /// the document no longer has the block of the other one.
    #[must_use]
    pub fn fragment_above(&self, id: Option<FragmentId>) -> Option<FragmentPlace<'_, T>> {
        let mut end = self.blocks.len();
        if let Some(id) = id {
            let index = self.index_of_version(id.block, id.version)?;
            let block = &self.blocks[index];
            let above = id.element.saturating_sub(block.first_fragment);
            if let Some(found) = with_lines(block, 0..above).next_back() {
                return Some(found);
            }
            end = index;
        }
        let mut blocks = self.blocks[..end].iter().rev();
        blocks.find_map(|block| with_lines(block, 0..usize::MAX).next_back())
    }

    /// Returns the fragments whose boxes or ink overlap some heights of the document, from top to
    /// bottom.
    ///
    /// Ink such as marks stacked on a letter can reach past the box of its fragment, so a view that
    /// draws these heights draws these fragments. The search among the boxes goes one step of `f64`
    /// further on each side, because the sums can round to the edge of a box.
    pub fn fragments_drawing_in(
        &self,
        heights: Range<f64>,
    ) -> impl Iterator<Item = FragmentPlace<'_, T>> {
        let start = (heights.start - self.ink_overflow.below).next_down();
        let end = (heights.end + self.ink_overflow.above).next_up();
        self.fragments(start..end).filter(move |place| {
            let (top, bottom) = vertical_extent(place.top, &place.fragment.metrics);
            bottom > heights.start && top < heights.end
        })
    }

    /// Takes what the calls since the last one meant for the views of an app and for the code
    /// highlighter.
    #[must_use]
    pub fn take_events(&mut self) -> Vec<CodeEvent> {
        std::mem::take(&mut self.events)
    }

    /// Returns whether any block waits for a layout, also one that
    /// [keeps the height of an earlier width](Self::keep_heights_off_screen).
    #[must_use]
    pub fn has_waiting_blocks(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Returns whether the document waits for its blocks, for an [edit](Self::wait_for_edit) or for
    /// [text at its end](Self::wait_for_growth).
    #[must_use]
    pub const fn waits_for_text(&self) -> bool {
        self.text.awaited.is_some() || self.text.awaited_change.is_some()
    }

    /// Returns whether the document has anything for [`take_events`](Self::take_events) to take.
    #[must_use]
    pub const fn has_events(&self) -> bool {
        !self.events.is_empty()
    }

    /// Returns whether the document has anything for [`take_dropped`](Self::take_dropped) to take.
    #[must_use]
    pub fn has_dropped(&self) -> bool {
        !self.dropped.is_empty()
    }

    /// Takes what the document no longer shows.
    #[must_use]
    pub fn take_dropped(&mut self) -> Dropped<T> {
        std::mem::take(&mut self.dropped)
    }

    /// Returns the index of a block by its id.
    fn index(&self, id: u64) -> Option<usize> {
        self.indexes.get(&id).copied()
    }

    /// Returns the index of a block by its id, unless another block has taken the id since.
    fn index_of_version(&self, id: u64, version: u64) -> Option<usize> {
        self.index(id)
            .filter(|&index| self.blocks[index].version == version)
    }

    /// Returns the index of the first block that ends below a height.
    fn first_block_below(&self, height: f64) -> usize {
        self.first_block(|block| self.content_bottom(block) > height)
    }

    /// Returns the index of the first block whose end meets a condition that the ends of all blocks
    /// after it meet too.
    ///
    /// A marker taller than its card can end below the blocks after it, so the ends of the blocks are
    /// not always in order. The search is written out because the standard library does not say what
    /// it finds then, and a document has to find the same block with each version of the compiler.
    fn first_block(&self, ends: impl Fn(&Block<T>) -> bool) -> usize {
        let (mut low, mut high) = (0, self.blocks.len());
        while low < high {
            let middle = low + (high - low) / 2;
            if ends(&self.blocks[middle]) {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        low
    }

    /// Returns whether a later block or the end of the document closed a block.
    fn is_finished(&self, index: usize) -> bool {
        index + 1 < self.block_count || self.text.is_complete
    }

    /// Records that the views need to show the document again.
    fn notify(&mut self, shift: f64) {
        self.revision += 1;
        let earlier = self.change.anchor_shift.unwrap_or(0.0);
        self.change.anchor_shift = Some(earlier + shift);
    }

    /// Returns what the call that ends changed.
    fn take_change(&mut self) -> DocumentLayoutChange {
        let mut change = std::mem::take(&mut self.change);
        if self.height.total_cmp(&self.reported_height).is_ne() {
            change.earlier_height = Some(self.reported_height);
            self.reported_height = self.height;
        }
        change
    }
}

/// Returns a number that no other fragment or view has, also not one of another document.
fn take_serial() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Returns the fragments of a block at some positions that have their lines, from top to bottom.
fn with_lines<T>(
    block: &Block<T>,
    positions: Range<usize>,
) -> impl DoubleEndedIterator<Item = FragmentPlace<'_, T>> {
    let end = positions.end.min(block.fragments.len());
    let positions = positions.start.min(end)..end;
    positions
        .map(|position| place(block, position, &block.fragments[position]))
        .filter(|place| place.fragment.value.is_some())
}

fn place<'a, T>(
    block: &Block<T>,
    position: usize,
    placed: &'a PlacedFragment<T>,
) -> FragmentPlace<'a, T> {
    FragmentPlace {
        id: FragmentId {
            block: block.id,
            version: block.version,
            element: block.first_fragment + position,
        },
        serial: placed.serial,
        top: block.top + placed.offset,
        heading_level: block.elements.heading_level(),
        is_marker: block.is_marker(),
        card: block.card(),
        fragment: &placed.fragment,
    }
}
