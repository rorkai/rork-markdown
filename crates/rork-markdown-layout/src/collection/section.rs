//! The sections of a collection, and how wide a section and its items are.

use std::ops::Range;

use super::moving::{EdgeDistances, Translation};
use super::opening::{Lag, Opening, spring};
use super::{ContentChange, ItemSize, Viewport, is_length, length};
use crate::geometry::Extent;

/// How close to open or closed the space around a section has to be to be so.
const PART_TOLERANCE: f64 = 0.002;

/// The space around a section or an item.
///
/// The leading edge is the left one, or the right one in a view that goes from right to left. A
/// margin that is not a finite number from 0 on counts as 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Margins {
    /// The space above.
    pub top: f64,
    /// The space at the leading edge.
    pub leading: f64,
    /// The space below.
    pub bottom: f64,
    /// The space at the trailing edge.
    pub trailing: f64,
}

impl Margins {
    /// Returns the margins without the numbers that are no lengths.
    fn checked(self) -> Self {
        Self {
            top: length(self.top),
            leading: length(self.leading),
            bottom: length(self.bottom),
            trailing: length(self.trailing),
        }
    }

    fn horizontal(&self) -> f64 {
        self.leading + self.trailing
    }

    /// Returns the margin at the left edge.
    fn left(&self, is_right_to_left: bool) -> f64 {
        if is_right_to_left {
            self.trailing
        } else {
            self.leading
        }
    }
}

/// The side of the view where a section lies that is narrower than the view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HorizontalAlignment {
    /// At the leading edge.
    #[default]
    Leading,
    /// In the middle.
    Center,
    /// At the trailing edge.
    Trailing,
}

/// A run of neighboring items in one box, such as a text on its background with a picture above it.
///
/// # Examples
///
/// ```
/// use rork_markdown_layout::collection::{
///     CollectionLayout, ContentChange, Extent, HorizontalAlignment, Item, ItemSize, Margins,
///     Section, Viewport,
/// };
///
/// let text = Item {
///     id: 1,
///     margins: Margins { top: 8.0, leading: 12.0, bottom: 8.0, trailing: 12.0 },
///     estimated_height: 20.0,
/// };
/// let section = Section {
///     id: 1,
///     margins: Margins { leading: 16.0, trailing: 16.0, ..Margins::default() },
///     maximum_width: Some(300.0),
///     alignment: HorizontalAlignment::Trailing,
///     hugs_content: true,
///     items: &[text],
/// };
/// let mut layout = CollectionLayout::new();
/// let _ = layout.set_viewport(Viewport { width: 400.0, height: 800.0, ..Viewport::default() });
/// let _ = layout.set_sections([section]);
///
/// // The text can be 276 points wide, and its longest line takes 100 of them.
/// assert_eq!(layout.place(1).map(|place| place.content_width), Some(276.0));
/// let size = ItemSize {
///     height: 40.0,
///     content: ContentChange::Moved(0.0),
///     extent: Some(Extent { left: 0.0, right: 100.0 }),
///     is_estimated: false,
/// };
/// let _ = layout.set_size(1, size);
/// let place = layout.sections_in(0.0..800.0).next();
/// assert_eq!(place.map(|place| (place.left, place.width)), Some((260.0, 124.0)));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Section<'a> {
    /// The id, which no other section of the collection has.
    pub id: u64,
    /// The space between the box and its neighbors, and between the box and the edges of the view.
    ///
    /// A large margin on the side away from the box limits its width. That limit follows the view
    /// when it turns, so the same sections do at every width.
    pub margins: Margins,
    /// The largest width of the box, or `None` for all the width between the margins.
    ///
    /// It keeps the lines short in a wide view, where the margins leave too much. A width that is not a
    /// finite number from 0 on counts as `None`.
    pub maximum_width: Option<f64>,
    /// The side of the view where the box lies when it is narrower than the space between the
    /// margins.
    pub alignment: HorizontalAlignment,
    /// Whether the box is only as wide as its widest item, by the [extents](Extent) of the items.
    ///
    /// An item without an extent makes the box as wide as it can be. The box keeps its width when an
    /// item gets taller. A word that moves from the longest line to the next one makes the text
    /// narrower, and the next line can soon be as long. Text that gets narrower on the lines that it
    /// has takes the box with it, as it does when its markup closes.
    pub hugs_content: bool,
    /// The items from top to bottom.
    pub items: &'a [Item],
}

/// An item, by what the layout needs to know of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Item {
    /// The id, which no other item of the collection has.
    pub id: u64,
    /// The space between the item and the items above and below it or the edges of the box.
    pub margins: Margins,
    /// The height that an item has until [`CollectionLayout::set_size`] gives it another one.
    ///
    /// [`CollectionLayout::set_size`]: super::CollectionLayout::set_size
    pub estimated_height: f64,
}

/// Where the box of a section shows, which is on the way to its place while it moves.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionPlace {
    /// The id of the section.
    pub id: u64,
    /// The number of sections above this one.
    pub index: usize,
    /// The indexes of its items.
    pub items: Range<usize>,
    /// The distance from the left edge of the view.
    pub left: f64,
    /// The distance from the top of the content.
    pub top: f64,
    /// The width.
    pub width: f64,
    /// The height with the margins of the items.
    pub height: f64,
    /// How opaque the box is, from 0 to 1. It is less than 1 while all of the section comes or goes.
    pub opacity: f64,
}

/// A section with its box.
#[derive(Clone, Debug)]
pub(super) struct PlacedSection {
    id: u64,
    pub(super) margins: Margins,
    maximum_width: Option<f64>,
    alignment: HorizontalAlignment,
    hugs_content: bool,
    pub(super) items: Range<usize>,
    pub(super) left: f64,
    pub(super) top: f64,
    pub(super) width: f64,
    pub(super) height: f64,
    /// How much of the section shows while all of it comes or goes, from 0 to 1.
    pub(super) part: f64,
    /// The change of the part per second.
    speed: f64,
    /// Whether all items of the section close.
    pub(super) closes: bool,
    /// How far the edges of the box show from their places.
    pub(super) edges: EdgeDistances,
}

impl PlacedSection {
    pub(super) fn new(section: &Section<'_>, items: Range<usize>) -> Self {
        Self {
            id: section.id,
            margins: section.margins.checked(),
            maximum_width: section.maximum_width.filter(|width| is_length(*width)),
            alignment: section.alignment,
            hugs_content: section.hugs_content,
            items,
            left: 0.0,
            top: 0.0,
            width: 0.0,
            height: 0.0,
            part: 1.0,
            speed: 0.0,
            closes: false,
            edges: EdgeDistances::default(),
        }
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    pub(super) fn bottom(&self) -> f64 {
        self.top + self.height
    }

    /// Shows as much of the section as another one did before an update.
    pub(super) fn go_on_from(&mut self, earlier: &Self) {
        (self.part, self.speed) = (earlier.part, earlier.speed);
    }

    /// Shows all of the section at once.
    pub(super) fn open_at_once(&mut self) {
        (self.part, self.speed) = (1.0, 0.0);
    }

    /// How much of the section shows once it is open or closed.
    fn target(&self) -> f64 {
        if self.closes { 0.0 } else { 1.0 }
    }

    /// Returns whether the box is on the way to its place or the space around it changes.
    pub(super) fn moves(&self) -> bool {
        !self.edges.is_at_rest() || self.changes_space()
    }

    fn changes_space(&self) -> bool {
        self.part.total_cmp(&self.target()).is_ne()
    }

    /// Moves on the box and the space around it, and returns whether the space changed.
    pub(super) fn advance(&mut self, seconds: f64) -> bool {
        self.edges.advance(seconds);
        if !self.changes_space() {
            return false;
        }
        let left;
        (left, self.speed) = spring(self.part - self.target(), self.speed, seconds);
        self.part = (self.target() + left).clamp(0.0, 1.0);
        if left.abs() < PART_TOLERANCE {
            (self.part, self.speed) = (self.target(), 0.0);
        }
        true
    }

    /// Returns whether items that are closed can leave the section, which waits until the space around it
    /// is closed too if it has no others.
    pub(super) fn lets_go_of_closed_items(&self) -> bool {
        !self.closes || self.part == 0.0
    }

    /// Returns by how much the space above and below the box still grows until the section is open or
    /// closed.
    pub(super) fn coming_margins(&self) -> (f64, f64) {
        let coming = self.target() - self.part;
        (self.margins.top * coming, self.margins.bottom * coming)
    }

    /// Returns where the left and the right edge of the box show.
    pub(super) fn shown_columns(&self) -> Range<f64> {
        let right = self.left + self.width + self.edges.right.points();
        self.left + self.edges.left.points()..right
    }

    /// Returns where the top and the bottom of the box show.
    pub(super) fn shown_heights(&self) -> Range<f64> {
        self.top + self.edges.top.points()..self.bottom() + self.edges.bottom.points()
    }

    /// Returns the space above and below the box as far as it shows, which comes and goes with the
    /// section.
    pub(super) fn shown_margins(&self) -> (f64, f64) {
        (
            self.margins.top * self.part,
            self.margins.bottom * self.part,
        )
    }

    pub(super) fn place(&self, index: usize) -> SectionPlace {
        let EdgeDistances {
            left,
            right,
            top,
            bottom,
        } = self.edges;
        SectionPlace {
            id: self.id,
            index,
            items: self.items.clone(),
            left: self.left + left.points(),
            top: self.top + top.points(),
            width: (self.width + right.points() - left.points()).max(0.0),
            height: (self.height + bottom.points() - top.points()).max(0.0),
            opacity: self.part,
        }
    }

    /// Returns the width between the margins of the section.
    fn space(&self, viewport: &Viewport) -> f64 {
        (viewport.width - self.margins.horizontal()).max(0.0)
    }

    /// Returns the largest width that the box can have.
    fn largest_width(&self, viewport: &Viewport) -> f64 {
        let space = self.space(viewport);
        self.maximum_width.map_or(space, |width| width.min(space))
    }

    /// Gives the items of the section the width that their content can have at most.
    pub(super) fn set_content_widths(&self, items: &mut [PlacedItem], viewport: &Viewport) {
        let width = self.largest_width(viewport);
        for item in &mut items[self.items.clone()] {
            item.set_content_width((width - item.margins.horizontal()).max(0.0));
        }
    }

    /// Gives the box the width that its items ask for and moves it to its side.
    pub(super) fn fit(&mut self, items: &[PlacedItem], viewport: &Viewport) {
        let largest = self.largest_width(viewport);
        self.width = if self.hugs_content {
            let widths = items[self.items.clone()].iter().map(PlacedItem::width);
            widths.fold(0.0, f64::max).min(largest)
        } else {
            largest
        };
        let free = self.space(viewport) - self.width;
        let before = match self.alignment {
            HorizontalAlignment::Leading => 0.0,
            HorizontalAlignment::Center => free / 2.0,
            HorizontalAlignment::Trailing => free,
        };
        let leading = self.margins.leading + before;
        self.left = if viewport.is_right_to_left {
            viewport.width - leading - self.width
        } else {
            leading
        };
    }
}

/// An item with its place.
#[derive(Clone, Copy, Debug)]
pub(super) struct PlacedItem {
    pub(super) id: u64,
    /// The index of the section.
    pub(super) section: usize,
    pub(super) margins: Margins,
    pub(super) top: f64,
    pub(super) height: f64,
    /// The width that the content is laid out at.
    pub(super) content_width: f64,
    extent: Option<Extent>,
    /// The largest width that the extent had before the item got taller, which the box keeps.
    kept_width: f64,
    /// Whether the item waits for a layout.
    pub(super) needs_layout: bool,
    /// Whether the height can still change without new content.
    pub(super) is_estimated: bool,
    /// How much of the item shows, or `None` for all of it.
    pub(super) opening: Option<Opening>,
    /// How far what shows is behind the latest height.
    pub(super) lag: Lag,
    /// How far the item shows from its place.
    pub(super) translation: Translation,
}

impl PlacedItem {
    pub(super) fn new(item: &Item, section: usize) -> Self {
        Self {
            id: item.id,
            section,
            margins: item.margins.checked(),
            top: 0.0,
            height: length(item.estimated_height),
            content_width: 0.0,
            extent: None,
            kept_width: 0.0,
            needs_layout: true,
            is_estimated: true,
            opening: None,
            lag: Lag::default(),
            translation: Translation::default(),
        }
    }

    /// Returns the item with the size that it had before, in the section and with the margins that
    /// it has now.
    ///
    /// An item that closed opens again over some frames if `is_animated`, and is open otherwise.
    pub(super) fn with_size_of(self, earlier: &Self, is_animated: bool) -> Self {
        Self {
            id: self.id,
            section: self.section,
            margins: self.margins,
            opening: earlier
                .opening
                .filter(|opening| is_animated || !opening.closes)
                .map(Opening::reopened),
            ..*earlier
        }
    }

    /// Returns a new item, which opens over some frames if `is_animated`.
    pub(super) fn opened_if(self, is_animated: bool) -> Self {
        Self {
            opening: is_animated.then_some(Opening::CLOSED),
            ..self
        }
    }

    pub(super) fn closes(&self) -> bool {
        self.opening.is_some_and(|opening| opening.closes)
    }

    /// Whether the height that shows changes in the next frame.
    pub(super) fn moves(&self) -> bool {
        self.opening.is_some() || !self.lag.is_at_rest()
    }

    /// Returns the height of the whole item with its margins.
    pub(super) fn rest_height(&self) -> f64 {
        self.margins.top + self.height + self.margins.bottom
    }

    /// Returns the height with the margins that shows.
    pub(super) fn shown_outer_height(&self) -> f64 {
        self.lag.shown(self.settled_height())
    }

    /// Returns the height with the margins that shows once the item has taken its latest height.
    fn settled_height(&self) -> f64 {
        let height = self.rest_height();
        self.opening.map_or(height, |opening| opening.shown(height))
    }

    /// Returns the height with the margins that shows once the item is open or closed.
    pub(super) fn coming_outer_height(&self) -> f64 {
        if self.closes() {
            0.0
        } else {
            self.rest_height()
        }
    }

    /// Returns by how much the height with the margins that shows still grows until the item is open or
    /// closed.
    pub(super) fn coming_growth(&self) -> f64 {
        self.coming_outer_height() - self.shown_outer_height()
    }

    /// Returns the height without the margins that shows.
    pub(super) fn shown_height(&self) -> f64 {
        if !self.moves() {
            return self.height;
        }
        let shown = self.shown_outer_height() - self.margins.top;
        shown
            .min(self.height)
            .max(shown - self.margins.bottom)
            .max(0.0)
    }

    /// Returns how far below the top of the item the reader's place can lie, which is where the next
    /// item begins.
    pub(super) fn lowest_distance(&self) -> f64 {
        self.outer_heights().end - self.top
    }

    /// Returns the lower edge of what shows.
    pub(super) fn bottom(&self) -> f64 {
        self.top + self.shown_height()
    }

    /// Returns the heights where the item shows, which differ from its place while it moves.
    pub(super) fn shown_heights(&self) -> Range<f64> {
        let shift = self.translation.y.points();
        self.top + shift..self.bottom() + shift
    }

    /// Returns the heights of the item with its margins, as far as they show.
    pub(super) fn outer_heights(&self) -> Range<f64> {
        let height = self.shown_outer_height();
        let start = self.top - self.margins.top.min(height);
        start..start + height
    }

    /// Returns how far the item lies outside some heights.
    pub(super) fn distance(&self, heights: &Range<f64>) -> f64 {
        (heights.start - self.bottom())
            .max(self.top - heights.end)
            .max(0.0)
    }

    /// Returns the width that the item asks for with its margins, which has no end when the content
    /// did not tell where it reaches.
    fn width(&self) -> f64 {
        let width = self.extent.map_or(f64::INFINITY, |extent| extent.width());
        width.max(self.kept_width) + self.margins.horizontal()
    }

    /// Takes the width that the content can have.
    ///
    /// Content that was laid out at another width waits for a layout again, and nobody knows where
    /// it reaches until then.
    fn set_content_width(&mut self, width: f64) {
        if self.content_width.total_cmp(&width).is_ne() {
            self.content_width = width;
            self.extent = None;
            self.kept_width = 0.0;
            self.needs_layout = true;
            self.is_estimated = true;
        }
    }

    /// Takes a new size.
    ///
    /// With a `space`, which is the largest height of the item that somebody can see, the height that
    /// shows follows over some frames. Without one, it changes at once. What is left of an earlier change
    /// goes on if the item gets higher, as a text that grows, and ends if the item gets lower.
    pub(super) fn set_size(&mut self, size: &ItemSize, space: Option<f64>) {
        let earlier = self.shown_outer_height();
        let earlier_settled = self.settled_height();
        let gets_lower = size.height < self.height;
        if gets_lower || size.content == ContentChange::Scaled {
            self.kept_width = 0.0;
        } else if size.height > self.height
            && let Some(extent) = self.extent
        {
            self.kept_width = self.kept_width.max(extent.width());
        }
        self.height = size.height;
        self.is_estimated = size.is_estimated;
        self.extent = size
            .extent
            .and_then(|extent| extent.within(self.content_width));
        match space {
            Some(space) => self.lag.note_change(earlier, self.settled_height(), space),
            None if gets_lower => self.lag = Lag::default(),
            None => {
                let height = self.settled_height();
                self.lag
                    .note_growth(earlier + height - earlier_settled, height);
            }
        }
    }

    /// Goes on from the height that shows after a scroll, if the height still changes.
    ///
    /// `space` is the largest height of the item that somebody can see now.
    pub(super) fn follow_height(&mut self, space: f64) {
        if !self.lag.is_at_rest() {
            let shown = self.shown_outer_height();
            self.lag.note_change(shown, self.settled_height(), space);
        }
    }

    /// Returns the left edge and the width of the item in the box of its section, and the left edge
    /// of the content.
    ///
    /// The part of the content that its extent names lies in the item as it lay in the width of the
    /// layout. Text from the left stays at the left edge, centered text in the middle and text from
    /// the right at the right edge.
    pub(super) fn columns(
        &self,
        section: &PlacedSection,
        is_right_to_left: bool,
    ) -> (f64, f64, f64) {
        let left = section.left + self.margins.left(is_right_to_left);
        let width = (section.width - self.margins.horizontal()).max(0.0);
        let shift = self.extent.map_or(0.0, |extent| {
            let free = self.content_width - extent.width();
            let part = if free > 0.0 { extent.left / free } else { 0.0 };
            part * (width - extent.width()) - extent.left
        });
        (left, width, left + shift)
    }
}
