//! The text of lists and quotes, with the markers of the items and the indents of both.

use rork_markdown_core::{Record, RecordKind};

use crate::content::{PartContent, TextElement, is_numbered};
use crate::fragment::TextRun;
use crate::style::{FontTraits, LayoutStyle, ListStyle, TextStyle};

use super::inline::children;
use super::markers::{Bounds, Bullet, Delimiter, MIN_DIGITS, MarkerWidths};
use super::{
    BlockTextOptions, Builder, Context, Host, ListItemStart, Quote, QuotedText, TextMarker,
    TextMarkerKind, add_run,
};

/// How far a marker's column may reach past the start of the next one and still count as clear of
/// it.
///
/// A column's start plus its room can differ in the last bit from the next column's start, which is
/// that column's indent minus the same room.
const COLUMN_TOLERANCE: f64 = 0.001;

/// The flag of a loose list, whose items lie apart.
pub(crate) const IS_LOOSE: u16 = 2;

/// The flag of an item with a box.
pub(crate) const IS_TASK: u16 = 1;

/// The flag of an item with a checked box.
const IS_CHECKED: u16 = 2;

/// The marker of a list item and its place.
#[derive(Clone, Copy)]
pub(super) struct Marker {
    kind: MarkerKind,
    /// The level of the item's list and whether it numbers its items.
    list: (u32, bool),
    /// The distance from the block's leading edge to the text of the item.
    text_start: f64,
    /// The distance from that edge to the text of the innermost quote around the list, which the
    /// marker never moves past.
    quote_indent: f64,
}

#[derive(Clone, Copy)]
enum MarkerKind {
    Number(u64, Delimiter),
    Bullet(Bullet),
    Task { is_checked: bool, source_start: u32 },
}

impl MarkerKind {
    /// Returns the marker of an item that is a task.
    fn task(item: &Record) -> Self {
        Self::Task {
            is_checked: item.flags & IS_CHECKED != 0,
            source_start: item.values[0],
        }
    }
}

/// The marker of an enclosing list item that comes before the marker of a nested list's first item.
#[derive(Clone, Copy)]
pub(super) struct OuterMarker {
    marker: Marker,
    /// The distance from the block's leading edge to where the marker starts.
    start: f64,
    /// The width that the marker needs together with the space after it.
    room: f64,
    /// The style of the text that the item's list sized its markers for.
    text: TextStyle,
}

/// The numbers of an ordered list, as far as they set how far the list moves its text.
#[derive(Clone, Copy)]
struct ListNumbers {
    digits: u32,
    delimiter: Delimiter,
}

/// Where the lists and quotes around some text put it.
#[derive(Clone, Copy)]
struct Indent {
    /// The distance from the block's leading edge to the text.
    text: f64,
    /// The distance from that edge to the text of the innermost quote, or 0 outside of quotes.
    quote: f64,
}

/// Where the markers of a paragraph and its text start.
pub(super) struct FirstLine {
    /// The distance from the block's leading edge to the first marker, or to the text without one.
    pub(super) indent: f64,
    /// The distances from that edge that the tabs after the outer markers go to, in order, or none
    /// without outer markers.
    pub(super) tab_stops: Vec<f64>,
}

/// Returns where the text starts in each list, item and quote around a card, as the distance from
/// the edge of the document where the lines of the text start.
///
/// The distances are in the order of [`TextElement::card_containers`]. The card starts at the last
/// of them, and the rule of a quote lies at the one before its own, or at 0 when it comes first.
/// `width` is the width of the document. Returns `None` when the host does not find a font.
pub fn card_insets(
    element: &TextElement,
    style: &LayoutStyle,
    width: f64,
    marker_widths: &MarkerWidths,
    host: &mut dyn Host,
) -> Option<Vec<f64>> {
    let options = BlockTextOptions {
        cell: None,
        width,
        wrapping_width: width,
        inset: 0.0,
        code_colors: &[],
        source_formulas: &[],
        shows_images: false,
        cell_room: None,
        is_plain_text: false,
        locates_records: false,
        marker_widths,
    };
    let mut builder = Builder::new(element, style, &options, host);
    let mut font = style.body.font;
    let mut indent = Indent {
        text: 0.0,
        quote: 0.0,
    };
    let mut level = 0;
    let mut numbers = None;
    let mut number = 0;
    let mut insets = Vec::with_capacity(element.card_containers.len());
    for (record, container) in element.card_containers.iter().zip(&element.containers) {
        match record.kind {
            RecordKind::Quote => {
                indent.text = quote_text_start(indent.text, style, width);
                indent.quote = indent.text;
                font = style.quote.text.font;
            }
            RecordKind::List => {
                level += 1;
                numbers = is_numbered(record).then(|| ListNumbers {
                    digits: container.marker_digits,
                    delimiter: delimiter(record),
                });
                number = u64::from(record.values[0]) + u64::from(container.position);
            }
            RecordKind::Item => {
                let is_ordered = numbers.is_some();
                let list = style.list(level, is_ordered);
                let marker = match numbers {
                    _ if record.flags & IS_TASK != 0 => MarkerKind::task(record),
                    Some(ListNumbers { delimiter, .. }) => MarkerKind::Number(number, delimiter),
                    None => MarkerKind::Bullet(Bullet::of_level(level)),
                };
                let gutter = builder.gutter(list, numbers, font)?;
                indent.text =
                    builder.item_text_start(marker, gutter, (list, is_ordered), indent, font)?;
            }
            _ => {}
        }
        insets.push(indent.text);
    }
    Some(insets)
}

impl Builder<'_> {
    /// Adds the blocks of a quote.
    pub(super) fn add_quote(&mut self, index: usize, context: &Context) -> Option<()> {
        let (element, style) = (self.element, self.style);
        let mut inner = Context {
            is_quoted: true,
            indent: quote_text_start(context.indent, style, self.options.width),
            text: style.quote.text,
            ..context.clone()
        };
        inner.quote_indent = inner.indent;
        let start = self.next_paragraph_start();
        self.add_blocks(index, &mut inner, style.quote.paragraph_spacing)?;
        let range = start..self.block.len();
        self.block.quoted_text.push(QuotedText {
            range: range.clone(),
            is_start: cut(element, index).is_none(),
        });
        if element.content != PartContent::Marker {
            self.block.quotes.push(Quote {
                range,
                inset: context.indent,
                is_open: element
                    .open_quotes
                    .iter()
                    .any(|open| *open as usize == index),
            });
        }
        Some(())
    }

    /// Adds the items of a list.
    pub(super) fn add_list(&mut self, index: usize, context: &Context) -> Option<()> {
        let element = self.element;
        let list = &element.records[index];
        let is_ordered = is_numbered(list);
        let level = context.list_level + 1;
        let style = self.style.list(level, is_ordered);
        let spacing = if list.flags & IS_LOOSE == 0 {
            0.0
        } else {
            style.paragraph_spacing
        };
        let item_count = children(&element.records, index).count();
        let delimiter = delimiter(list);
        let numbers = is_ordered.then(|| ListNumbers {
            digits: self.marker_digits(index, item_count),
            delimiter,
        });
        let gutter = self.gutter(style, numbers, context.text.font)?;
        let first_position = self.first_position(index);
        for (position, item) in (first_position..).zip(children(&element.records, index)) {
            let start = self.next_paragraph_start();
            let record = &element.records[item];
            let kind = if record.flags & IS_TASK != 0 {
                MarkerKind::task(record)
            } else if is_ordered {
                let number = u64::from(list.values[0]) + u64::from(position);
                MarkerKind::Number(number, delimiter)
            } else {
                MarkerKind::Bullet(Bullet::of_level(level))
            };
            let mut inner = Context {
                outer_markers: Vec::new(),
                list_level: level,
                list_item: Some(item),
                indent: self.item_text_start(
                    kind,
                    gutter,
                    (style, is_ordered),
                    Indent {
                        text: context.indent,
                        quote: context.quote_indent,
                    },
                    context.text.font,
                )?,
                ..context.clone()
            };
            if let Some(marker) = context.marker.filter(|_| position == 0) {
                let (start, room) = self.place(&marker, context.text.font)?;
                inner.outer_markers.clone_from(&context.outer_markers);
                inner.outer_markers.push(OuterMarker {
                    marker,
                    start,
                    room,
                    text: context.text,
                });
            }
            inner.marker = cut(element, item).is_none().then_some(Marker {
                kind,
                list: (level, is_ordered),
                text_start: inner.indent,
                quote_indent: context.quote_indent,
            });
            if position > 0 {
                inner.spacing_before = spacing;
            }
            self.add_blocks(item, &mut inner, spacing)?;
            self.locate(item, start);
        }
        Some(())
    }

    /// Adds the blocks of a quote or of a list item, `spacing` apart, or an empty paragraph without
    /// any. The markers that wait lie before the first of them.
    fn add_blocks(&mut self, parent: usize, context: &mut Context, spacing: f64) -> Option<()> {
        let mut blocks = children(&self.element.records, parent).peekable();
        if blocks.peek().is_none() {
            return self.add_paragraph(context, |_, _, _| Some(()));
        }
        for block in blocks {
            self.add_block(block, context)?;
            context.marker = None;
            context.outer_markers.clear();
            context.spacing_before = spacing;
        }
        Some(())
    }

    /// Adds the markers that wait for the paragraph that starts here, and returns where its first
    /// line starts.
    pub(super) fn add_markers(&mut self, context: &Context) -> Option<FirstLine> {
        let start = self.block.len();
        if context.list_item != self.latest_item {
            self.latest_item = context.list_item;
            self.block.list_item_starts.push(ListItemStart {
                offset: start,
                level: context.marker.map(|_| context.list_level),
                item: context.list_item,
            });
        }
        let marker_start = match &context.marker {
            Some(marker) => self.place(marker, context.text.font)?.0,
            None => context.indent,
        };
        let outer_markers = fitting_outer_markers(&context.outer_markers, marker_start);
        let mut ends = Vec::new();
        for outer in &outer_markers {
            self.add_marker(&outer.marker, &outer.text)?;
            ends.push(self.block.len());
        }
        ends.resize(context.outer_markers.len(), self.block.len());
        if let Some(marker) = &context.marker {
            self.add_marker(marker, &context.text)?;
            ends.push(self.block.len());
        }
        if self.options.locates_records && !ends.is_empty() {
            self.marker_ends.push((start, ends));
        }
        let mut tab_stops = Vec::new();
        if !outer_markers.is_empty() {
            tab_stops.extend(outer_markers[1..].iter().map(|outer| outer.start));
            tab_stops.extend([marker_start, context.indent]);
        }
        Some(FirstLine {
            indent: outer_markers
                .first()
                .map_or(marker_start, |outer| outer.start),
            tab_stops,
        })
    }

    /// Adds the marker of a list item with the tab after it, or for a task, the tab that holds the
    /// place of its box.
    ///
    /// The host draws a bullet as a shape, so its character has the hidden color. The character
    /// stays in the text for copying, the selection and screen readers.
    fn add_marker(&mut self, marker: &Marker, text: &TextStyle) -> Option<()> {
        let (level, is_ordered) = marker.list;
        let style = self.style.list(level, is_ordered);
        let start = self.block.len();
        let (characters, color, traits) = match marker.kind {
            MarkerKind::Number(number, delimiter) => (
                format!("{number}{}\t", delimiter.as_str()),
                style.number_color,
                MARKER,
            ),
            MarkerKind::Bullet(bullet) => (
                format!("{}\t", bullet.character()),
                self.style.hidden_color,
                MARKER,
            ),
            MarkerKind::Task { .. } => ("\t".to_owned(), text.color, FontTraits::default()),
        };
        let run = TextRun {
            font: self.face(text.font, traits)?.index(),
            color,
            ..TextRun::default()
        };
        self.block.text.extend(characters.encode_utf16());
        let end = self.block.len();
        add_run(&mut self.block.runs, end, &run);
        let (kind, ascent, height) = match marker.kind {
            MarkerKind::Number(..) => return Some(()),
            MarkerKind::Bullet(bullet) => {
                let disc = self.disc(text.font)?;
                let room = self.place(marker, text.font)?.1;
                let mut bounds = bullet.bounds(style.bullet_size, disc);
                bounds.x = room - style.marker_spacing - bounds.width;
                (
                    TextMarkerKind::Bullet { bullet, bounds },
                    bounds.y + bounds.height,
                    bounds.height,
                )
            }
            MarkerKind::Task {
                is_checked,
                source_start,
            } => (
                TextMarkerKind::TaskBox {
                    is_checked,
                    source_start,
                },
                f64::midpoint(text.x_height, style.task_box_size),
                style.task_box_size,
            ),
        };
        self.block.markers.push(TextMarker {
            range: start..(end - 1).max(start + 1),
            kind,
            level,
            is_ordered,
            font: text.font,
            ascent,
            height,
        });
        Some(())
    }

    /// Returns where the marker of an item starts and the room that it needs before the text.
    ///
    /// Every marker ends right before the text, so it starts later the narrower it is.
    fn place(&mut self, marker: &Marker, font: u32) -> Option<(f64, f64)> {
        let (level, is_ordered) = marker.list;
        let style = self.style.list(level, is_ordered);
        let room = self.room(marker.kind, style, font)?;
        Some(((marker.text_start - room).max(0.0), room))
    }

    /// Returns the width of a marker with the space after it, beside text in a font.
    ///
    /// The character that the text holds for a bullet also ends at least a point before the item's
    /// text, or the tab after it would skip to the next tab stop.
    fn room(&mut self, marker: MarkerKind, list: &ListStyle, font: u32) -> Option<f64> {
        Some(match marker {
            MarkerKind::Number(number, delimiter) => {
                let number = format!("{number}{}", delimiter.as_str());
                self.marker_width(&number, font)? + list.marker_spacing
            }
            MarkerKind::Bullet(bullet) => {
                let shape = bullet.bounds(list.bullet_size, self.disc(font)?);
                let character = self.marker_width(bullet.character(), font)?;
                (shape.width + list.marker_spacing).max(character + self.style.point_length)
            }
            MarkerKind::Task { .. } => list.task_box_size + list.marker_spacing,
        })
    }

    /// Returns how far a list moves the text of its items, unless a marker needs more room.
    ///
    /// Every list leaves room for any number with two digits, so that the text of all lists starts
    /// at the same place and streamed items line up. A list without numbers that has an indent of
    /// its own does not need it.
    fn gutter(&mut self, list: &ListStyle, numbers: Option<ListNumbers>, font: u32) -> Option<f64> {
        if let (None, Some(indent)) = (numbers, list.indent) {
            return Some(indent);
        }
        let of_two_digits = |delimiter| ListNumbers {
            digits: MIN_DIGITS,
            delimiter,
        };
        let widest = [Delimiter::Period, Delimiter::Parenthesis].map(of_two_digits);
        let mut width = 0.0_f64;
        for numbers in widest.into_iter().chain(numbers) {
            width = width.max(self.widest_number(numbers, font)?);
        }
        let room = whole_points(width + list.marker_spacing);
        Some(list.indent.unwrap_or(0.0).max(room))
    }

    /// Returns where the text of a list item starts.
    ///
    /// Indents of lists stop growing at two fifths of the width, which leaves room for the text of
    /// deep levels. At the largest text size, a word such as "because" then fits a line of a
    /// document that is 330 points wide. In a quote, the marker still gets its room past that
    /// limit, as far as [`maximum_indent`], so that it stays clear of the quote's rule. There,
    /// every item of a numbered list gets the same room, so that the text of the items lines up.
    fn item_text_start(
        &mut self,
        marker: MarkerKind,
        gutter: f64,
        (list, is_ordered): (&ListStyle, bool),
        around: Indent,
        font: u32,
    ) -> Option<f64> {
        let width = self.options.width;
        let room = whole_points(self.room(marker, list, font)?);
        let distance = gutter.max(room);
        let least = around.quote + if is_ordered { distance } else { room };
        let limit = (width * 2.0 / 5.0)
            .max(around.text)
            .max(least.min(maximum_indent(width)));
        Some((around.text + distance).min(limit))
    }

    /// Returns the width of the characters of a marker beside text in a font.
    fn marker_width(&mut self, marker: &str, font: u32) -> Option<f64> {
        let index = self.face(font, MARKER)?.index();
        let host = &mut *self.host;
        let measure = &mut |text: &str| host.measure(text, index);
        self.options.marker_widths.width(marker, index, measure)
    }

    fn widest_number(&mut self, numbers: ListNumbers, font: u32) -> Option<f64> {
        let index = self.face(font, MARKER)?.index();
        let host = &mut *self.host;
        let measure = &mut |text: &str| host.measure(text, index);
        let ListNumbers { digits, delimiter } = numbers;
        self.options
            .marker_widths
            .widest(digits, delimiter, index, measure)
    }

    /// Returns where a font draws its own bullet.
    fn disc(&mut self, font: u32) -> Option<Bounds> {
        let index = self.font(font)?.index();
        let host = &mut *self.host;
        Some(
            self.options
                .marker_widths
                .disc(index, || host.bullet_bounds(font)),
        )
    }

    /// Returns the position of the first child that the element holds of a list among all of the
    /// list's items.
    fn first_position(&self, index: usize) -> u32 {
        match &self.element.children {
            Some(children) if index == 0 => children.start,
            _ => cut(self.element, index).map_or(0, |cut| cut.0),
        }
    }

    /// Returns the number of digits that an ordered list keeps room for, which are those of its
    /// last number, whether the element holds it or not.
    fn marker_digits(&self, index: usize, item_count: usize) -> u32 {
        if let Some((_, digits)) = cut(self.element, index) {
            return digits;
        }
        if index == 0 {
            return self.element.marker_digits;
        }
        let first = u64::from(self.element.records[index].values[0]);
        let last = first + (item_count as u64).saturating_sub(1);
        last.checked_ilog10().unwrap_or(0) + 1
    }
}

/// The face of a marker's characters, whose digits all have one width.
const MARKER: FontTraits = FontTraits {
    is_bold: false,
    is_italic: false,
    has_monospaced_digits: true,
};

/// Returns the position of the first child and the digits of a list, an item or a quote that the
/// element holds in part, or `None` for a record that it holds whole.
fn cut(element: &TextElement, index: usize) -> Option<(u32, u32)> {
    element
        .cuts
        .iter()
        .find(|cut| cut.record as usize == index)
        .map(|cut| (cut.first_position, cut.marker_digits))
}

const fn delimiter(list: &Record) -> Delimiter {
    if list.values[1] == 0x29 {
        Delimiter::Parenthesis
    } else {
        Delimiter::Period
    }
}

/// Returns where the text of a quote starts.
///
/// A quote may move its text past the limit of lists, as far as [`maximum_indent`], so that its
/// rule stays beside the text in a deep list.
fn quote_text_start(indent: f64, style: &LayoutStyle, width: f64) -> f64 {
    (indent + style.quote.indent).min(maximum_indent(width).max(indent))
}

/// Returns the largest distance from the block's leading edge to nested text.
fn maximum_indent(width: f64) -> f64 {
    width * 3.0 / 5.0
}

/// Returns the fewest whole points that a distance fits in, up to an error in its last bits.
fn whole_points(distance: f64) -> f64 {
    (distance - COLUMN_TOLERANCE).ceil()
}

/// Returns the outer markers that have room on a first line before the marker that starts at a
/// distance, outermost first.
///
/// Each marker sits where its item's marker sits. Indents stop growing at a share of the width, so
/// in deep or narrow lists the columns of nested items close up, and markers move left to keep
/// their room. If they do not all fit, the innermost are left out rather than drawn over the next
/// one.
fn fitting_outer_markers(outer_markers: &[OuterMarker], start: f64) -> Vec<OuterMarker> {
    for count in (1..=outer_markers.len()).rev() {
        let mut fitting = outer_markers[..count].to_vec();
        let mut next = start;
        for outer in fitting.iter_mut().rev() {
            next = outer.start.min(next - outer.room);
            outer.start = next;
        }
        if fitting
            .iter()
            .all(|outer| outer.start >= outer.marker.quote_indent - COLUMN_TOLERANCE)
        {
            return fitting;
        }
    }
    Vec::new()
}
