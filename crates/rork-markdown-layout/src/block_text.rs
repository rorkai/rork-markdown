//! The text that an element shows, with the attributes that a style gives it.
//!
//! [`BlockText::new`] reads the records of an element and gives the text that
//! [`attributed_text`](crate::attributed_text) cuts into paragraphs.
//!
//! Offsets count UTF-16 code units from the start of the text.

mod cells;
mod containers;
mod formula;
mod inline;
mod markers;
mod without_fonts;

use std::ops::Range;

use rork_markdown_core::{Record, RecordKind};

use crate::analysis::{always_divides, grapheme_cluster_ends};
use crate::attributed_text::{StyledParagraphs, TextShape, right_to_left};
use crate::content::{FirstLetter, PartContent, TextElement};
use crate::display_list::WritingDirection;
use crate::font_state::FormulaFonts;
use crate::fragment::{Shape, TextRun};
use crate::style::{FontTraits, LayoutStyle, Padding, StyleFont, TextStyle};
use crate::typesetter::{DEFAULT_TAB_STOPS, ParagraphStyle, TabAlignment, TabStop};

pub use cells::CellText;
use containers::{FirstLine, Marker, OuterMarker};
use inline::{Inline, ParagraphAttributes};

pub(crate) use formula::{IS_OPEN, delimiters, visible_lines};
pub(crate) use inline::{breaks_line, children, descendants, is_break, size, waits_for_address};

pub use containers::card_insets;
pub(crate) use containers::{IS_LOOSE, IS_TASK};
pub use markers::{Bounds, Bullet, Delimiter, MarkerWidths, MeasuredLine};

/// The most tab stops that a block with space to the left of its text sets.
///
/// A tab past the last of them moves to the next stop of the default interval, which counts from
/// the left edge.
const MAX_TAB_STOPS: u8 = 64;

/// U+200B ZERO WIDTH SPACE, which a paragraph without text holds.
const ZERO_WIDTH_SPACE: u16 = 0x200B;

/// U+2028 LINE SEPARATOR, which breaks a line inside a paragraph.
const LINE_SEPARATOR: u16 = 0x2028;

/// The depth from which records lose their structure, counted from the root of the block as in
/// [`Record::depth`].
///
/// The text of a record at this depth or deeper shows as plain text, so that the recursion over the
/// records stays shallow at any nesting depth. A card inside quotes and lists counts them too.
pub const MAX_DEPTH: u16 = 32;

/// The index of the row in an element that is a table row, after the record of its table.
const ROW: usize = 1;

pub(crate) const LINE_FEED: u16 = 0x0A;
const CARRIAGE_RETURN: u16 = 0x0D;

/// What the text of an element asks the host while it is built.
pub trait Host {
    /// Finds a face of a font of the style in the font state, by the host's number of the font.
    ///
    /// Returns `None` when the state does not take the font.
    fn font(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont>;

    /// Returns the fonts that formulas take beside text in a font, by the host's number of that
    /// font, or `None` to show their source.
    ///
    /// The text asks once for each font.
    fn formula_fonts(&mut self, font: u32) -> Option<FormulaFonts>;

    /// Returns the width and the height of the box of an image, or `None` to show its alternative
    /// text.
    ///
    /// A size that is not positive and finite counts as `None`.
    fn image_size(&mut self, image: &ImageRequest) -> Option<(f64, f64)>;

    /// Lays out a text on one line in a font of the font state, or returns `None` when the
    /// typesetter refuses it.
    fn measure(&mut self, text: &str, font: u16) -> Option<MeasuredLine>;

    /// Returns where a font of the style draws U+2022, by the host's number of the font.
    fn bullet_bounds(&mut self, font: u32) -> Bounds;
}

/// An image whose size the text asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageRequest {
    /// The index of the image's record in the element.
    pub record: usize,
    /// The width of the lines of the image's paragraph, or the largest width of a box in a cell.
    pub maximum_width: f64,
    /// The height of a line of letters around the image, in whole points.
    pub line_height: f64,
    /// The room in a table cell, or `None` for an image outside a table.
    pub cell: Option<CellRoom>,
}

/// What the room for an image in a table cell depends on.
///
/// The width of the column is no part of it, because the columns make room for the images.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellRoom {
    /// The size of the letters of the table.
    pub point_size: f64,
    /// The width that each column has if all of them share the width of the text equally.
    pub column_share: f64,
}

/// Returns the size of the box of an image, or `None` if the host gave one that is not positive and
/// finite.
pub(crate) fn box_size(size: Option<(f64, f64)>) -> Option<(f64, f64)> {
    let is_length = |length: f64| length > 0.0 && length.is_finite();
    size.filter(|&(width, height)| is_length(width) && is_length(height))
}

/// What an element's text depends on besides its records and the style.
#[derive(Clone, Copy, Debug)]
pub struct BlockTextOptions<'a> {
    /// The index of the record of a table cell, whose text is built in place of that of the
    /// element.
    pub cell: Option<usize>,
    /// The width of the block in points.
    pub width: f64,
    /// The width that lines break to fit, or infinity for none.
    pub wrapping_width: f64,
    /// The space between the left edge of the document and the padding of the block.
    pub inset: f64,
    /// The colors of parts of a code block, in the order of its text.
    pub code_colors: &'a [CodeColor],
    /// The formulas that show their source, by their [identities](Formula::identity) in ascending
    /// order.
    pub source_formulas: &'a [u32],
    /// Whether the host shows images. Their alternative texts show otherwise.
    pub shows_images: bool,
    /// The room for the images in the cells of a table row, or `None` to show their alternative
    /// texts.
    pub cell_room: Option<CellRoom>,
    /// Whether the paragraphs take the default style in place of that of the block, for text that
    /// the typesetter refuses in the style. Images then show their alternative texts.
    pub is_plain_text: bool,
    /// Whether the text tells what each record shows, in [`BlockText::record_ranges`].
    pub locates_records: bool,
    /// The widths of the markers of lists in the fonts of the font state.
    pub marker_widths: &'a MarkerWidths,
}

/// The color of a part of a line of code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeColor {
    /// The index of the line in the element, or in the code for
    /// [`line_colors`](crate::code_highlights::line_colors).
    pub line: u32,
    /// The offsets of the part from the start of the line, which can end past it.
    pub range: Range<u32>,
    /// The host's number of the color.
    pub color: u32,
}

/// The rule of a thematic break and the character that it lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThematicBreak {
    /// The offset of the character.
    pub offset: u32,
    /// The space between the edge of the block where text starts and the rule.
    pub inset: f64,
    /// The space between the rule and the other edge.
    pub trailing_inset: f64,
    /// The distance from the baseline up to the top of the rule.
    pub ascent: f64,
}

/// A link with an address in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The offsets of the link's text.
    pub range: Range<u32>,
    /// The index of the address among the [strings](TextElement::string) of the element.
    pub destination: u32,
}

/// A heading in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// The offsets of the heading's text.
    pub range: Range<u32>,
    /// The level of the heading, from 1 to 6.
    pub level: u32,
}

/// A formula in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formula {
    /// The offsets of the formula's text, which leaves out its delimiters.
    pub range: Range<u32>,
    /// The offset of the formula's opening delimiter in the source text.
    pub identity: u32,
    /// The index of the formula's fonts in [`BlockText::formula_fonts`], or `None` to show its
    /// source.
    pub fonts: Option<u32>,
    /// The index of the font that the formula's source takes when it shows.
    pub source_font: u16,
    /// The source before the formula's text, such as `$`.
    pub opening: Vec<u16>,
    /// The source after the formula's text. After an open formula, it is what the parser holds
    /// back, such as the start of a command or of the closing delimiter.
    pub closing: Vec<u16>,
    /// What kind of formula it is.
    pub kind: FormulaKind,
    /// Whether the formula's closing delimiter has arrived.
    pub is_closed: bool,
    /// Whether the formula shows its source without the typesetter reading it.
    pub shows_source: bool,
}

/// How a formula lies in its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormulaKind {
    /// Between U+2066 and U+2069 among other text.
    Inline,
    /// In a paragraph of its own.
    Display,
    /// Between U+2066 and U+2069 after the marker of a list item, as a display formula that starts
    /// the item.
    DisplayAfterMarker,
}

/// A marker of a list item that the host draws as a shape.
#[derive(Clone, Debug, PartialEq)]
pub struct TextMarker {
    /// The offsets of the character of a bullet or of the tab in the place of a box.
    pub range: Range<u32>,
    /// What the marker shows.
    pub kind: TextMarkerKind,
    /// The level of the item's list, which is 1 for a list in no other list.
    pub level: u32,
    /// Whether the item's list numbers its items.
    pub is_ordered: bool,
    /// The host's number of the font of the text beside the marker.
    pub font: u32,
    /// The distance from the baseline up to the top of the shape.
    pub ascent: f64,
    /// The height of the shape.
    pub height: f64,
}

/// What the marker of a list item shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextMarkerKind {
    /// The box of a task.
    TaskBox {
        /// Whether the task is done.
        is_checked: bool,
        /// The offset in UTF-16 code units of the source where the marker of the task starts, such
        /// as `[ ]`.
        source_start: u32,
    },
    /// A bullet, which the text holds as a character that draws nothing.
    Bullet {
        /// The shape of the bullet.
        bullet: Bullet,
        /// Where the shape lies from the origin of the character.
        bounds: Bounds,
    },
}

/// What the host draws as a shape over a stretch of text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawnShape<'a> {
    /// A bullet or the box of a task.
    Marker(&'a TextMarker),
    /// The rule of a thematic break.
    ThematicBreak(&'a ThematicBreak),
}

impl DrawnShape<'_> {
    /// Returns the shape with the offsets of its text, for a style whose thematic breaks have a
    /// height.
    #[must_use]
    pub fn text_shape(&self, thematic_break_height: f64) -> TextShape {
        match self {
            Self::Marker(marker) => TextShape {
                range: marker.range.clone(),
                shape: Shape {
                    ascent: marker.ascent,
                    height: marker.height,
                    is_aligned: matches!(marker.kind, TextMarkerKind::TaskBox { .. }),
                },
            },
            Self::ThematicBreak(thematic_break) => TextShape {
                range: thematic_break.offset..thematic_break.offset + 1,
                shape: Shape {
                    ascent: thematic_break.ascent,
                    height: thematic_break_height,
                    is_aligned: true,
                },
            },
        }
    }

    fn start(&self) -> u32 {
        match self {
            Self::Marker(marker) => marker.range.start,
            Self::ThematicBreak(thematic_break) => thematic_break.offset,
        }
    }
}

/// A quote whose rule the host draws beside the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    /// The offsets of the text in the quote.
    pub range: Range<u32>,
    /// The distance from the block's leading edge to the rule.
    pub inset: f64,
    /// Whether the quote goes on below the text, so that its rule reaches the bottom of the
    /// element.
    pub is_open: bool,
}

/// The part of a quote that a text holds, which a screen reader reads apart from the text around
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotedText {
    /// The offsets of the part.
    pub range: Range<u32>,
    /// Whether the quote starts here and not above a card that splits it.
    pub is_start: bool,
}

/// The place where the text of another list item starts, or where text goes on after a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListItemStart {
    /// The offset of the first paragraph, which starts with the item's marker.
    pub offset: u32,
    /// The number of lists around the item, or `None` for text that goes on after a list.
    pub level: Option<u32>,
    /// The index in the element of the record of the item that holds the text, or `None` for text
    /// outside of lists.
    pub item: Option<usize>,
}

/// The box that takes the place of an image, which the text holds as a U+FFFC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attachment {
    /// The offset of the U+FFFC.
    pub offset: u32,
    /// The offset of the image's `!` in the source text.
    pub identity: u32,
    /// The width of the box.
    pub width: f32,
    /// The height of the box above the baseline.
    pub height: f32,
    /// The depth of the box below the baseline, which is negative for a box that lies above it.
    pub depth: f32,
}

/// The text of an element, with its fonts, its colors and the styles of its paragraphs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockText {
    /// The text in UTF-16.
    pub text: Vec<u16>,
    /// The runs, which cover the text in order.
    pub runs: Vec<TextRun>,
    /// The links in the order of the text, which the runs name by their indices.
    pub links: Vec<Link>,
    /// The formulas in the order of the text.
    pub formulas: Vec<Formula>,
    /// The fonts that the formulas name.
    pub formula_fonts: Vec<FormulaFonts>,
    /// The attachments in the order of the text.
    pub attachments: Vec<Attachment>,
    /// The headings in the order of the text.
    pub headings: Vec<Heading>,
    /// The thematic breaks in the order of the text.
    pub thematic_breaks: Vec<ThematicBreak>,
    /// The bullets and the boxes of tasks in the order of the text.
    pub markers: Vec<TextMarker>,
    /// The quotes whose rules the host draws, where a quote comes after those inside it.
    pub quotes: Vec<Quote>,
    /// The text of each quote, also of those beside a card, whose rules the element does not draw.
    pub quoted_text: Vec<QuotedText>,
    /// The places where the text of another list item starts, in the order of the text.
    pub list_item_starts: Vec<ListItemStart>,
    /// What each record of the element shows, or nothing unless the options ask for it. The text of
    /// a cell tells only what the record of the cell and those below it show.
    ///
    /// The range of a list starts with its first marker, and that of a block inside an item starts
    /// after the item's marker. A range can start or end inside a grapheme cluster. It is empty for
    /// a record that shows nothing.
    pub record_ranges: Vec<Range<u32>>,
    /// The space that belongs above the first paragraph.
    ///
    /// An element starts at the top of its first paragraph, so one that starts inside a loose list
    /// leaves this space to whoever stacks the elements.
    pub leading_spacing: f64,
    /// The space around the text, which the indents of the paragraphs hold.
    pub padding: Padding,
    /// The cells of a table row in the order of the text, or the cell that the text is built for,
    /// or nothing for any other text.
    ///
    /// The text of a row has a tab between two cells. The width that the lines break to fit does not
    /// change it.
    pub cells: Vec<CellText>,
    paragraphs: Vec<Paragraphs>,
}

/// A stretch of text whose paragraphs have one style.
#[derive(Clone, Debug, PartialEq)]
struct Paragraphs {
    end: u32,
    /// The style without its tab stops.
    style: ParagraphStyle<'static>,
    tab_stops: Vec<TabStop>,
}

/// Where a block sits, how its text looks and what its first paragraph starts with.
#[derive(Clone)]
struct Context {
    text: TextStyle,
    /// The distance from the left edge of the document to the text.
    indent: f64,
    /// The distance from the right edge of the block to the end of each line.
    trailing_indent: f64,
    /// The direction of the paragraphs, or `None` for that of their first letter.
    direction: Option<WritingDirection>,
    tab_stops: ContextTabStops,
    /// The space above the first paragraph, unless it is the first of the element.
    spacing_before: f64,
    is_quoted: bool,
    /// The distance to the text of the innermost quote, or 0 outside of quotes.
    quote_indent: f64,
    list_level: u32,
    /// The record of the innermost list item around the block.
    list_item: Option<usize>,
    /// The marker of the list item whose first paragraph comes next.
    marker: Option<Marker>,
    /// The markers of enclosing list items that still wait for their first paragraph, outermost
    /// first, because each item's first block is a list, or a quote that starts with one.
    ///
    /// The first item of the innermost list draws a marker of its own, so these markers come before
    /// it on the same line rather than give their place to it.
    outer_markers: Vec<OuterMarker>,
}

/// Where the tabs in the text of a block go.
#[derive(Clone, Copy, PartialEq)]
enum ContextTabStops {
    /// To the start of the text and then to stops that count from the left edge.
    Indent,
    /// To stops that count from the padding of the block.
    Padding,
    /// To stops that count from the padding of the block, at the interval of code.
    Code,
}

/// Builds the text of an element.
struct Builder<'a> {
    element: &'a TextElement,
    style: &'a LayoutStyle,
    options: &'a BlockTextOptions<'a>,
    host: &'a mut dyn Host,
    /// The fonts that the host has found, by its numbers.
    fonts: Vec<(u32, FontTraits, StyleFont)>,
    formula_fonts: Vec<(u32, Option<u32>)>,
    /// The width of the lines of the paragraph that grows.
    line_width: f64,
    /// The list item that the last paragraph lies in.
    latest_item: Option<usize>,
    /// The offset of each paragraph with markers and where each of them ends, outermost first. A
    /// marker without room ends where the one before it does.
    ///
    /// It stays empty unless the text tells what each record shows.
    marker_ends: Vec<(u32, Vec<u32>)>,
    block: BlockText,
}

impl BlockText {
    /// Returns whether [`BlockText::new`] builds the text of an element, or of a cell in an element
    /// that is a table row.
    #[must_use]
    pub fn is_built(element: &TextElement, cell: Option<usize>) -> bool {
        match cell {
            Some(cell) => {
                let kind_of = |index: usize| element.records.get(index).map(|record| record.kind);
                kind_of(ROW) == Some(RecordKind::Row) && kind_of(cell) == Some(RecordKind::Cell)
            }
            None => element.records.first().is_some_and(|root| match root.kind {
                RecordKind::Table => {
                    let row = element.records.get(ROW);
                    row.is_some_and(|row| row.kind == RecordKind::Row)
                }
                kind => kind != RecordKind::Row,
            }),
        }
    }

    /// Builds the text of an element or of a cell in it.
    ///
    /// Returns `None` when the host finds no font for some text, and for an element whose text the
    /// host builds, as [`BlockText::is_built`] tells.
    #[must_use]
    pub fn new(
        element: &TextElement,
        style: &LayoutStyle,
        options: &BlockTextOptions<'_>,
        host: &mut dyn Host,
    ) -> Option<Self> {
        if !Self::is_built(element, options.cell) {
            return None;
        }
        let mut builder = Builder::new(element, style, options, host);
        if options.locates_records {
            let located = match options.cell {
                Some(cell) => cell..descendants(&element.records, cell).end,
                None => 0..element.records.len(),
            };
            builder.block.record_ranges = vec![0..0; located.len()];
        }
        match options.cell {
            Some(cell) => builder.add_cell(cell)?,
            None if element.records.first()?.kind == RecordKind::Table => builder.add_row()?,
            None => builder.add_root()?,
        }
        Some(builder.finish())
    }

    /// Returns the styles of the paragraphs, which cover the text in order.
    pub fn paragraphs(&self) -> impl ExactSizeIterator<Item = StyledParagraphs<'_>> {
        self.paragraphs.iter().map(|paragraphs| StyledParagraphs {
            end: paragraphs.end,
            style: ParagraphStyle {
                tab_stops: &paragraphs.tab_stops,
                ..paragraphs.style
            },
        })
    }

    /// Returns the markers and the thematic breaks in the order of the text, where a marker comes
    /// before a thematic break on the same character.
    ///
    /// The shapes of a layout count in this order.
    #[must_use]
    pub fn drawn_shapes(&self) -> Vec<DrawnShape<'_>> {
        let markers = self.markers.iter().map(DrawnShape::Marker);
        let rules = self.thematic_breaks.iter().map(DrawnShape::ThematicBreak);
        let mut shapes: Vec<_> = markers.chain(rules).collect();
        shapes.sort_by_key(DrawnShape::start);
        shapes
    }

    fn len(&self) -> u32 {
        to_u32(self.text.len())
    }
}

impl<'a> Builder<'a> {
    fn new(
        element: &'a TextElement,
        style: &'a LayoutStyle,
        options: &'a BlockTextOptions<'a>,
        host: &'a mut dyn Host,
    ) -> Self {
        Self {
            element,
            style,
            options,
            host,
            fonts: Vec::new(),
            formula_fonts: Vec::new(),
            line_width: 0.0,
            latest_item: None,
            marker_ends: Vec::new(),
            block: BlockText::default(),
        }
    }

    /// Adds the block at the root of the element.
    fn add_root(&mut self) -> Option<()> {
        let style = self.style;
        let root = self.element.records.first()?;
        let padding = match root.kind {
            RecordKind::Heading => style.heading_padding[heading_index(root)],
            RecordKind::Code => style.code_padding,
            RecordKind::Math => style.formula_padding,
            RecordKind::ThematicBreak => style.thematic_break_padding,
            _ => Padding::default(),
        };
        let mut context = self.context(style.body, padding);
        if root.kind == RecordKind::Code {
            context.tab_stops = ContextTabStops::Code;
        }
        self.add_block(0, &context)
    }

    /// Returns the context of the root of a block, and keeps its padding with the inset of the
    /// block.
    fn context(&mut self, text: TextStyle, padding: Padding) -> Context {
        let left = padding.left + self.options.inset;
        self.block.padding = Padding { left, ..padding };
        Context {
            text,
            indent: left,
            trailing_indent: padding.right,
            direction: None,
            tab_stops: if left > 0.0 && self.style.tab_interval > 0.0 {
                ContextTabStops::Padding
            } else {
                ContextTabStops::Indent
            },
            spacing_before: 0.0,
            is_quoted: false,
            quote_indent: 0.0,
            list_level: 0,
            list_item: None,
            marker: None,
            outer_markers: Vec::new(),
        }
    }

    /// Adds a block, and notes what it shows after the markers that wait for it.
    fn add_block(&mut self, index: usize, context: &Context) -> Option<()> {
        let start = self.next_paragraph_start();
        let known = self.marker_ends.len();
        self.add_content(index, context, start)?;
        let markers = context.outer_markers.len() + usize::from(context.marker.is_some());
        let first = self.marker_ends.get(known);
        let marker_end = first
            .filter(|(paragraph, _)| *paragraph == start)
            .and_then(|(_, ends)| ends.iter().take(markers).next_back().copied());
        self.locate(index, marker_end.unwrap_or(start));
        Some(())
    }

    fn add_content(&mut self, index: usize, context: &Context, start: u32) -> Option<()> {
        let (element, style) = (self.element, self.style);
        let record = &element.records[index];
        if record.depth >= MAX_DEPTH {
            let text = segment_text(
                element,
                &element.records[descendants(&element.records, index)],
            );
            return self.add_plain_paragraph(&text, context);
        }
        match record.kind {
            RecordKind::Paragraph => self.add_text_block(index, context),
            RecordKind::Heading => {
                let mut heading = context.clone();
                heading.text = style.headings[heading_index(record)];
                if context.is_quoted {
                    heading.text.color = context.text.color;
                }
                self.add_text_block(index, &heading)?;
                self.block.headings.push(Heading {
                    range: start..self.block.len(),
                    level: record.values[0].clamp(1, 6),
                });
                Some(())
            }
            RecordKind::Quote => self.add_quote(index, context),
            RecordKind::List => self.add_list(index, context),
            RecordKind::Math if index > 0 || element.children.is_none() => {
                self.add_display_formula(index, context)
            }
            RecordKind::Code | RecordKind::Math => {
                let mut code = context.clone();
                code.text = style.code;
                if record.kind == RecordKind::Math {
                    code.text.color = style.formula_color.unwrap_or(context.text.color);
                }
                code.direction = Some(WritingDirection::LeftToRight);
                self.add_lines(index, code)
            }
            RecordKind::Html => self.add_lines(index, context.clone()),
            RecordKind::ThematicBreak => self.add_thematic_break(index, context),
            _ => self.add_plain_paragraph(source(element, record.start..record.end), context),
        }
    }

    /// Adds the text of a paragraph or a heading.
    fn add_text_block(&mut self, index: usize, context: &Context) -> Option<()> {
        self.add_paragraph(context, |builder, attributes, text| {
            builder.add_inlines(index, Inline::default(), text, attributes)
        })
    }

    /// Adds a paragraph of text without any structure.
    fn add_plain_paragraph(&mut self, characters: &[u16], context: &Context) -> Option<()> {
        self.add_paragraph(context, |builder, attributes, text| {
            let run = builder.run(Inline::default(), text)?;
            builder.add_text(characters, run, Inline::default(), attributes);
            Some(())
        })
    }

    /// Adds the line that holds a thematic break, which is a line of its own unless markers wait
    /// for it.
    fn add_thematic_break(&mut self, index: usize, context: &Context) -> Option<()> {
        let mut line = context.clone();
        if index == 0 {
            line.text = self.style.thematic_break;
        }
        self.add_paragraph(&line, |_, _, _| Some(()))?;
        let font = self.font(line.text.font)?;
        let height = self.style.thematic_break_height;
        self.block.thematic_breaks.push(ThematicBreak {
            offset: self.block.len() - 1,
            inset: line.indent,
            trailing_inset: line.trailing_indent,
            ascent: f64::midpoint(font.ascent() - font.descent(), height),
        });
        Some(())
    }

    /// Adds a paragraph with what `add` adds to the text and to the attributes of its parts, after
    /// the markers that wait for it.
    ///
    /// A paragraph without text or markers holds a zero-width space with the attributes of the
    /// context.
    fn add_paragraph(
        &mut self,
        context: &Context,
        add: impl FnOnce(&mut Self, &mut ParagraphAttributes, &TextStyle) -> Option<()>,
    ) -> Option<()> {
        self.block.end_paragraph();
        self.add_paragraph_text(context, true, add)
    }

    /// Adds a paragraph right at the end of the text, without a separator before it.
    ///
    /// `fills_empty_text` tells whether a paragraph without text holds a zero-width space.
    fn add_paragraph_text(
        &mut self,
        context: &Context,
        fills_empty_text: bool,
        add: impl FnOnce(&mut Self, &mut ParagraphAttributes, &TextStyle) -> Option<()>,
    ) -> Option<()> {
        let paragraph = self.block.text.len();
        let first_line = self.add_markers(context)?;
        let start = self.block.text.len();
        let edges = context.indent + context.trailing_indent;
        self.line_width = (self.options.width - edges).max(self.style.point_length);
        let mut attributes = ParagraphAttributes::default();
        add(self, &mut attributes, &context.text)?;
        if self.block.text.len() == paragraph && fills_empty_text {
            let run = self.run(Inline::default(), &context.text)?;
            self.block.text.push(ZERO_WIDTH_SPACE);
            attributes = ParagraphAttributes::default();
            attributes.add(self.block.len(), run, None);
        }
        attributes.finish(self.element, &mut self.block, start);
        self.end_paragraphs(context, paragraph, first_line)
    }

    /// Adds each line of a block's segments as a paragraph of its own.
    ///
    /// A block that splits into runs of lines then lays out the same element by element as it does
    /// whole.
    fn add_lines(&mut self, index: usize, mut context: Context) -> Option<()> {
        let element = self.element;
        let run = self.run(Inline::default(), &context.text)?;
        let text = segment_text(
            element,
            &element.records[descendants(&element.records, index)],
        );
        let mut colors = if index == 0 && element.records[0].kind == RecordKind::Code {
            self.options.code_colors
        } else {
            &[]
        };
        self.block.end_paragraph();
        let mut start = self.block.text.len();
        let mut first_line = self.add_markers(&context)?;
        let has_marker = self.block.text.len() > start;
        let mut lines = (0..).zip(lines(&text)).peekable();
        while let Some((number, line)) = lines.next() {
            let (own, later) =
                colors.split_at(colors.partition_point(|color| color.line <= number));
            colors = later;
            if !line.is_empty() || number > 0 || !has_marker {
                self.block.add_line(line, &run, own);
            }
            let is_first = number == 0 && (has_marker || context.spacing_before > 0.0);
            if !is_first && lines.peek().is_some() {
                self.block.end_line();
                continue;
            }
            self.end_paragraphs(&context, start, first_line)?;
            if lines.peek().is_some() {
                self.block.end_paragraph();
            }
            start = self.block.text.len();
            context.marker = None;
            context.outer_markers.clear();
            context.spacing_before = 0.0;
            first_line = FirstLine {
                indent: context.indent,
                tab_stops: Vec::new(),
            };
        }
        Some(())
    }

    /// Gives the paragraphs from an offset on the style that a context asks for.
    ///
    /// Paragraphs that come after others in the same style share it with them.
    fn end_paragraphs(
        &mut self,
        context: &Context,
        start: usize,
        first_line: FirstLine,
    ) -> Option<()> {
        let (style, options) = (self.style, self.options);
        let font = self.font(context.text.font)?;
        if start == 0 {
            self.block.leading_spacing = context.spacing_before;
        }
        let end = self.block.len();
        if options.is_plain_text {
            let plain = ParagraphStyle {
                width: options.wrapping_width,
                tab_stops: &[],
                point_length: style.point_length,
                ..ParagraphStyle::default()
            };
            let tab_stops = DEFAULT_TAB_STOPS.map(|stop| TabStop {
                location: stop.location * style.point_length,
                ..stop
            });
            self.block.add_style(end, plain, tab_stops.to_vec());
            return Some(());
        }
        let is_code = context.tab_stops == ContextTabStops::Code;
        let interval = if is_code {
            style.code_tab_interval
        } else {
            style.tab_interval
        };
        let left = self.block.padding.left;
        let tab_stops = if first_line.tab_stops.is_empty() {
            match context.tab_stops {
                ContextTabStops::Indent => vec![tab_stop(context.indent)],
                ContextTabStops::Padding => tab_stops(left, interval, options.width),
                ContextTabStops::Code => tab_stops(left, interval, f64::INFINITY),
            }
        } else {
            first_line.tab_stops.into_iter().map(tab_stop).collect()
        };
        let mut paragraph = ParagraphStyle {
            width: options.wrapping_width,
            direction: context.direction,
            first_line_head_indent: first_line.indent,
            head_indent: context.indent,
            tail_indent: -context.trailing_indent,
            tab_stops: &[],
            default_tab_interval: interval,
            paragraph_spacing_before: if start == 0 {
                0.0
            } else {
                context.spacing_before
            },
            point_length: style.point_length,
            ..ParagraphStyle::default()
        };
        context.text.set_line_height(&font, &mut paragraph);
        self.block.add_style(end, paragraph, tab_stops);
        Some(())
    }

    /// Returns the text with the directions of what has no letter to give it one.
    fn finish(mut self) -> BlockText {
        if !self.options.is_plain_text {
            self.direct_paragraphs();
        }
        self.end_ranges(0..usize::MAX);
        self.block
    }

    /// Ends the ranges of some records where the text ends.
    fn end_ranges(&mut self, records: Range<usize>) {
        let length = self.block.len();
        let first = self.options.cell.unwrap_or(0);
        let ranges = self
            .block
            .record_ranges
            .iter_mut()
            .skip(records.start.saturating_sub(first));
        for range in ranges.take(records.len()) {
            range.end = range.end.min(length);
            range.start = range.start.min(range.end);
        }
    }

    /// Gives the markers beside a card and the thematic breaks the direction of the text around
    /// them.
    fn direct_paragraphs(&mut self) {
        let is_right_to_left = self.element.direction == Some(WritingDirection::RightToLeft);
        if is_right_to_left && self.element.content == PartContent::Marker {
            let paragraphs = &self.block.paragraphs;
            let ends: Vec<_> = paragraphs.iter().map(|style| (style.end, true)).collect();
            self.block.mirror(&ends);
        }
        self.block.direct_thematic_breaks();
    }

    /// Notes that a record shows the text from an offset on.
    fn locate(&mut self, index: usize, start: u32) {
        let end = self.block.len();
        let position = index.checked_sub(self.options.cell.unwrap_or(0));
        let range = position.and_then(|position| self.block.record_ranges.get_mut(position));
        if let Some(range) = range {
            *range = start.min(end)..end;
        }
    }

    /// Returns the offset where the text of the next paragraph starts.
    fn next_paragraph_start(&self) -> u32 {
        match self.block.len() {
            0 => 0,
            length => length + 1,
        }
    }

    /// Finds a font of the style by the host's number.
    fn font(&mut self, font: u32) -> Option<StyleFont> {
        self.face(font, FontTraits::default())
    }

    /// Finds a face of a font of the style, and asks the host only once for each.
    fn face(&mut self, font: u32, traits: FontTraits) -> Option<StyleFont> {
        let known = |known: &&(u32, FontTraits, StyleFont)| (known.0, known.1) == (font, traits);
        if let Some(&(_, _, found)) = self.fonts.iter().find(known) {
            return Some(found);
        }
        let found = self.host.font(font, traits)?;
        self.fonts.push((font, traits, found));
        Some(found)
    }
}

/// Returns the index of the style of a heading among those of the levels.
fn heading_index(heading: &Record) -> usize {
    heading.values[0].clamp(1, 6) as usize - 1
}

impl BlockText {
    /// Ends the paragraph at the end of the text, if there is one, whose style goes on over the
    /// separator.
    fn end_paragraph(&mut self) {
        if let Some(paragraphs) = self.paragraphs.last_mut() {
            paragraphs.end += 1;
            self.end_line();
        }
    }

    /// Ends the line at the end of the text, whose last run and last link go on over the separator.
    fn end_line(&mut self) {
        let Some(last) = self.runs.last_mut() else {
            return;
        };
        self.text.push(LINE_FEED);
        last.end += 1;
        if let Some(link) = last.link.and_then(|link| self.links.get_mut(link as usize)) {
            link.range.end += 1;
        }
    }

    /// Gives the paragraphs up to an offset a style.
    fn add_style(&mut self, end: u32, style: ParagraphStyle<'static>, tab_stops: Vec<TabStop>) {
        match self.paragraphs.last_mut() {
            Some(last) if last.style == style && last.tab_stops == tab_stops => last.end = end,
            _ => self.paragraphs.push(Paragraphs {
                end,
                style,
                tab_stops,
            }),
        }
    }

    /// Runs thematic breaks right to left where the text around them does, so that their rules
    /// start on the side where the text of the same quote or list item starts.
    ///
    /// The paragraph of a break has no letter that would give it a direction. It takes the
    /// direction of the nearest paragraph with a letter before it, or after it when none comes
    /// before.
    fn direct_thematic_breaks(&mut self) {
        if self.thematic_breaks.is_empty() || self.text.iter().all(|unit| *unit < 0x0590) {
            return;
        }
        let mut breaks = self
            .thematic_breaks
            .iter()
            .map(|rule| rule.offset)
            .peekable();
        let mut styles = self.paragraphs.iter().peekable();
        let mut direction = None;
        let mut undirected = Vec::new();
        let mut paragraphs: Vec<(u32, bool)> = Vec::new();
        for paragraph in self
            .text
            .split_inclusive(|unit| matches!(*unit, LINE_FEED | CARRIAGE_RETURN | 0x2029))
        {
            let start = paragraphs.last().map_or(0, |last| last.0);
            let end = start + to_u32(paragraph.len());
            while styles.next_if(|style| style.end <= start).is_some() {}
            let is_natural = styles
                .peek()
                .is_some_and(|style| style.style.direction.is_none());
            let is_break = breaks.next_if(|offset| *offset < end).is_some();
            if is_break && is_natural && direction.is_none() {
                undirected.push(paragraphs.len());
            }
            let runs_right_to_left = direction == Some(WritingDirection::RightToLeft);
            paragraphs.push((end, is_break && is_natural && runs_right_to_left));
            if is_break || !is_natural {
                continue;
            }
            let text = String::from_utf16_lossy(paragraph);
            if let Some(found) = FirstLetter::default().direction(&text) {
                direction = Some(found);
                for index in undirected.drain(..) {
                    paragraphs[index].1 = found == WritingDirection::RightToLeft;
                }
            }
        }
        if paragraphs.iter().any(|paragraph| paragraph.1) {
            self.mirror(&paragraphs);
        }
    }

    /// Runs some paragraphs right to left, with their indents and tab stops on the other side.
    ///
    /// `paragraphs` hold where each paragraph, or each stretch of paragraphs in one style, ends and
    /// whether it changes.
    fn mirror(&mut self, paragraphs: &[(u32, bool)]) {
        let padding = (self.padding.left, self.padding.right);
        let styles = std::mem::take(&mut self.paragraphs);
        let mut styles = styles.iter().peekable();
        for &(end, is_mirrored) in paragraphs {
            while styles.next_if(|style| style.end < end).is_some() {}
            let Some(style) = styles.peek() else {
                return;
            };
            if !is_mirrored {
                self.add_style(end, style.style, style.tab_stops.clone());
                continue;
            }
            let whole = ParagraphStyle {
                tab_stops: &style.tab_stops,
                ..style.style
            };
            let mut tab_stops = Vec::new();
            let mirrored = right_to_left(&whole, padding, &mut tab_stops);
            let mirrored = ParagraphStyle {
                width: mirrored.width,
                direction: mirrored.direction,
                first_line_head_indent: mirrored.first_line_head_indent,
                head_indent: mirrored.head_indent,
                tail_indent: mirrored.tail_indent,
                tab_stops: &[],
                ..style.style
            };
            self.add_style(end, mirrored, tab_stops);
        }
    }

    /// Adds a line of a paragraph.
    ///
    /// A part of a color that starts or ends inside a grapheme cluster gives or takes the whole
    /// cluster, which gets the color of its first character.
    fn add_line(&mut self, line: &[u16], run: &TextRun, colors: &[CodeColor]) {
        if line.is_empty() {
            self.text.push(ZERO_WIDTH_SPACE);
            let end = self.len();
            add_run(&mut self.runs, end, run);
            return;
        }
        let start = self.len();
        let length = to_u32(line.len());
        self.text.extend_from_slice(line);
        let mut boundaries = Boundaries::new(line);
        for color in colors {
            let range = color.range.start.min(length)..color.range.end.min(length);
            if range.is_empty() {
                continue;
            }
            let part = TextRun {
                color: color.color,
                ..*run
            };
            let end = start + boundaries.at_or_after(range.start);
            add_run(&mut self.runs, end, run);
            let end = start + boundaries.at_or_after(range.end);
            add_run(&mut self.runs, end, &part);
        }
        add_run(&mut self.runs, start + length, run);
    }
}

/// Gives the text up to an offset the attributes of `run`, unless the text there has a run already.
fn add_run(runs: &mut Vec<TextRun>, end: u32, run: &TextRun) {
    let start = runs.last().map_or(0, |last| last.end);
    if end <= start {
        return;
    }
    match runs.last_mut() {
        Some(last)
            if (TextRun {
                end: run.end,
                ..*last
            }) == *run =>
        {
            last.end = end;
        }
        _ => runs.push(TextRun { end, ..*run }),
    }
}

/// The ends of the grapheme clusters of a line, which it looks for only beside a character that can
/// share a cluster with the one next to it.
struct Boundaries<'a> {
    line: &'a [u16],
    /// The offsets where the clusters end, once an offset lies beside such a character.
    ends: Option<Vec<u32>>,
}

impl<'a> Boundaries<'a> {
    const fn new(line: &'a [u16]) -> Self {
        Self { line, ends: None }
    }

    /// Returns an offset, or the end of the grapheme cluster that it lies inside.
    fn at_or_after(&mut self, offset: u32) -> u32 {
        let index = offset as usize;
        let is_ascii = |index: usize| self.line.get(index).is_none_or(|unit| *unit < 0x80);
        if index == 0 || index >= self.line.len() || (is_ascii(index - 1) && is_ascii(index)) {
            return offset;
        }
        let character = |index: usize| char::from_u32(u32::from(*self.line.get(index)?));
        if let (Some(before), Some(after)) = (character(index - 1), character(index))
            && always_divides(before, after)
        {
            return offset;
        }
        let line = self.line;
        let ends = self.ends.get_or_insert_with(|| cluster_ends(line));
        let next = ends.partition_point(|end| *end < offset);
        ends.get(next).copied().unwrap_or(offset)
    }
}

/// Returns the offsets where the grapheme clusters of a text end.
fn cluster_ends(text: &[u16]) -> Vec<u32> {
    let text = String::from_utf16_lossy(text);
    let mut start = 0;
    let mut length = 0;
    grapheme_cluster_ends(&text)
        .map(|end| {
            length += to_u32(text[start..end].encode_utf16().count());
            start = end;
            length
        })
        .collect()
}

/// Returns the text that the segments among some records of an element show, one after the other.
pub(crate) fn segment_text(element: &TextElement, records: &[Record]) -> Vec<u16> {
    let mut text = Vec::new();
    for record in records {
        match record.kind {
            RecordKind::Text => text.extend_from_slice(source(element, record.start..record.end)),
            RecordKind::Replaced => {
                text.extend(
                    element
                        .string(record.values[0])
                        .unwrap_or("")
                        .encode_utf16(),
                );
            }
            _ => {}
        }
    }
    text
}

/// Returns the part of the source text in a range that the element holds.
pub(crate) fn source(element: &TextElement, range: Range<u32>) -> &[u16] {
    let index =
        |offset: u32| (offset.saturating_sub(element.text_start) as usize).min(element.text.len());
    element
        .text
        .get(index(range.start)..index(range.end))
        .unwrap_or(&[])
}

/// Splits a text at each CRLF, LF or lone CR.
///
/// A line ending at the very end starts no new line, and a text without any is one line.
pub(crate) fn lines(text: &[u16]) -> impl Iterator<Item = &[u16]> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let Some(end) = text
            .iter()
            .position(|unit| matches!(*unit, LINE_FEED | CARRIAGE_RETURN))
        else {
            rest = None;
            return Some(text);
        };
        let is_pair = text[end..].starts_with(&[CARRIAGE_RETURN, LINE_FEED]);
        let next = &text[end + 1 + usize::from(is_pair)..];
        rest = (!next.is_empty()).then_some(next);
        Some(&text[..end])
    })
}

/// Returns tab stops that lie an interval apart, from one interval past `start` up to `reach`.
///
/// The first of them is there however close `reach` is.
fn tab_stops(start: f64, interval: f64, reach: f64) -> Vec<TabStop> {
    let count = ((reach - start) / interval).max(1.0);
    (1..=MAX_TAB_STOPS)
        .map(f64::from)
        .take_while(|&index| index <= count)
        .map(|index| tab_stop(start + index * interval))
        .collect()
}

const fn tab_stop(location: f64) -> TabStop {
    TabStop {
        location,
        alignment: TabAlignment::Natural,
    }
}

/// Returns a length or an index in the 32 bits that offsets have.
fn to_u32(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
