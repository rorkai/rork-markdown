//! The style of a document, made from the sizes that the Kotlin class `DocumentStyle` writes.
//!
//! The style names a color by what it is for, so a document that turns dark needs no new layout.

use std::array;
use std::slice;
use std::sync::Arc;

use rork_markdown_core::{RecordKind, TextMetrics};
use rork_markdown_layout::code_header::CodeHeader;
use rork_markdown_layout::content::PLAIN_TEXT_PART;
use rork_markdown_layout::document::{BlockPlace, BlockValues, DocumentStyle};
use rork_markdown_layout::style::{
    CodeSpanStyle, LIST_LEVELS, LayoutStyle, LineHeight, LinkStyle, ListStyle, Padding, QuoteStyle,
    TextStyle,
};

/// The width in pixels at which a line of code wraps after all.
///
/// The view draws in single precision, which is exact to a hundredth of a pixel up to this width.
pub const LONGEST_CODE_LINE: f64 = 100_000.0;

/// The most in pixels that drawing can move the ink of a line down.
///
/// The top of a fragment and the baseline in it each go to the nearest whole pixel, which can take
/// half a pixel each.
pub const DRAWING_SHIFT: f64 = 1.0;

/// What a color is for, by the number that the Kotlin object `ColorRole` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Text,
    /// Headings of level 1. The numbers after it are for the other levels.
    Heading,
    QuotedText = 7,
    Code,
    CodeBackground,
    CodeBorder,
    /// The name of the language above code, and the symbol of the button beside it.
    CodeHeader,
    /// The line between that row and the code.
    CodeHeaderBorder,
    CodeSpan,
    CodeSpanBackground,
    Link,
    CheckMark,
    QuoteRule,
    /// Thematic breaks.
    Rule,
    Table,
    TableHeader,
    /// The text of tables in quotes.
    QuotedTable,
    QuotedTableHeader,
    TableBackground,
    TableHeaderBackground,
    /// The border of tables and the lines in them.
    TableBorder,
    /// Formulas that stand alone.
    Formula,
    /// Formulas between words.
    InlineFormula,
    /// Characters that draw nothing, because a shape stands in their place.
    Hidden,
    /// The box behind headings of level 1. The numbers after it are for the other levels.
    HeadingBackground,
    /// The border of that box, with a number for each level too.
    HeadingBorder = 35,
    /// The box behind formulas that stand alone.
    FormulaBackground = 41,
    FormulaBorder,
    /// The numbers and the bullets of the lists at level 1 without numbers, and the outline of an
    /// open task there. The numbers after it are for the other [lists](list_index).
    Marker,
    /// The box of a done task, with a number for each of the lists too.
    TaskBox = 63,
}

impl Color {
    /// Returns the number that a style and a drawing hold for the color.
    pub const fn number(self) -> u32 {
        self as u32
    }
}

/// The numbers that a style holds for its fonts, of which the headings have one for each level.
const BODY: u32 = 0;
const FIRST_HEADING: u32 = 1;
pub const CODE: u32 = 7;
const CODE_SPAN: u32 = 8;
const THEMATIC_BREAK: u32 = 9;
const QUOTE: u32 = 10;
const TABLE: u32 = 11;
const TABLE_HEADER: u32 = 12;
const QUOTED_TABLE: u32 = 13;
const QUOTED_TABLE_HEADER: u32 = 14;
const FORMULA: u32 = 15;
pub const CODE_HEADER: u32 = 16;

/// The number of the sans-serif typeface of the system in the Kotlin object `Typefaces`.
pub const SANS_SERIF: u32 = 0;

/// The number of the monospaced typeface of the system there.
pub const MONOSPACE: u32 = 1;

/// The number of the first typeface there that can come from the app.
pub const FIRST_OF_APP: u32 = 3;

/// The typeface, the size, the weight and the line height of some text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextSizes {
    /// The number of the typeface in the Kotlin object `Typefaces`.
    pub typeface: u32,
    /// The size of the font.
    pub size: f32,
    /// The weight from 1 to 1000, where 400 is regular and 700 is bold.
    pub weight: f32,
    /// The distance between two baselines.
    line_height: f32,
}

/// Returns the place of a list among those of all levels, first without numbers and then with them.
///
/// The first level is 1, and lists below the last level count as those at it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Lists have only a few levels with a look of their own."
)]
pub const fn list_index(level: u32, is_ordered: bool) -> u32 {
    const LEVELS: u32 = LIST_LEVELS as u32;
    let level = if level < LEVELS {
        level.saturating_sub(1)
    } else {
        LEVELS - 1
    };
    if is_ordered { LEVELS + level } else { level }
}

/// The sizes of the lists at one level, with or without numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ListSizes {
    /// The least distance from the text around a list to that of its items, or `None` for the room
    /// of any number with two digits.
    indent: Option<f64>,
    /// The space between the marker of a list item and its text.
    marker_spacing: f64,
    /// The width of a disc, or `None` for that of the font's own bullet.
    bullet_size: Option<f64>,
    /// The space between two items of a loose list and between two blocks in an item.
    paragraph_spacing: f64,
}

/// The sizes of the box behind a heading or a formula.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxSizes {
    /// Whether the style gives the block a box at all.
    is_visible: bool,
    /// The radius of the corners.
    pub radius: f64,
    /// The width of the border, which lies inside the box.
    pub border: f64,
    /// The sum of the numbers of the sides that have the border, which are 1 for the left one, 2 for
    /// the top, 4 for the right one and 8 for the bottom.
    pub sides: u32,
}

/// The number for a border on all sides.
pub const ALL_SIDES: u32 = 15;

/// The box behind a heading or a formula.
#[derive(Clone, Copy, Debug)]
pub struct BoxStyle {
    pub sizes: BoxSizes,
    /// The numbers of its colors.
    pub background: u32,
    pub border: u32,
}

/// The space around the text of the blocks of one kind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BlockSizes {
    /// The space between the edges of the block and its text, or of each cell in a table.
    pub padding: Padding,
    /// The space between the block and the next one.
    spacing: f64,
}

/// The sizes of the row above the code of a code block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeHeaderSizes {
    /// The text that names the language.
    text: TextSizes,
    /// The width of the line between the row and the code.
    pub border: f64,
}

/// The sizes of a document in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Sizes {
    body: TextSizes,
    headings: [TextSizes; 6],
    heading_blocks: [BlockSizes; 6],
    heading_boxes: [BoxSizes; 6],
    code: TextSizes,
    code_block: BlockSizes,
    /// The radius of the corners of a code block.
    pub code_radius: f64,
    /// The width of the border of a code block.
    pub code_border: f64,
    /// The row above the code, or `None` for code blocks without one.
    pub code_header: Option<CodeHeaderSizes>,
    code_span: TextSizes,
    /// The color of code spans, or `None` for that of the text around them.
    code_span_color: Option<Color>,
    is_link_underlined: bool,
    quote: TextSizes,
    quote_indent: f64,
    /// The width of the rule beside a quote.
    pub quote_rule: f64,
    /// The space between two blocks in a quote.
    quote_paragraph_spacing: f64,
    tab_interval: f64,
    task_box: f64,
    pub task_box_radius: f64,
    /// The width of the outline of an open task.
    pub task_line: f64,
    /// The space between two items of a loose list, for the estimate of the height of any list.
    list_paragraph_spacing: f64,
    /// The lists at each [index](list_index).
    lists: [ListSizes; 2 * LIST_LEVELS],
    table: TextSizes,
    table_header: TextSizes,
    /// The text of tables in quotes.
    quoted_table: TextSizes,
    quoted_table_header: TextSizes,
    /// Whether header rows take the bold face of their font.
    is_table_header_bold: bool,
    pub table_block: BlockSizes,
    pub table_radius: f64,
    /// The width of the border of a table and of the lines in it.
    pub table_border: f64,
    /// The size of the text that display formulas are as large as, or `None` for that of the text
    /// around them.
    formula_size: Option<f32>,
    formula_block: BlockSizes,
    formula_box: BoxSizes,
    /// The color of display formulas, or `None` for that of the text around them.
    formula_color: Option<Color>,
    /// The color of the formulas between words, or `None` for that of these words.
    inline_formula_color: Option<Color>,
    /// The height of thematic breaks.
    pub rule: f64,
    rule_block: BlockSizes,
    /// The weight of strong text, unless the text around it is bolder.
    pub bold_weight: f32,
    /// The space between two blocks that do not have their own.
    block_spacing: f64,
    /// The number of pixels in a density-independent pixel (dp).
    pub density: f64,
    /// Whether the screen has a layout from right to left, which turns the row above code around.
    pub is_right_to_left: bool,
}

/// The numbers that `DocumentStyle` writes, which are read one after another.
///
/// Every function returns `None` when a number is missing, and all but one also when it is negative.
struct Numbers<'a>(slice::Iter<'a, f32>);

impl Numbers<'_> {
    fn number(&mut self) -> Option<f32> {
        self.any().filter(|number| *number >= 0.0)
    }

    /// Reads a number that is negative when it stands for no value.
    fn any(&mut self) -> Option<f32> {
        self.0.next().copied()
    }

    fn length(&mut self) -> Option<f64> {
        self.number().map(f64::from)
    }

    fn flag(&mut self) -> Option<bool> {
        self.number().map(|number| number > 0.0)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Kotlin wrote a small integer."
    )]
    fn integer(&mut self) -> Option<u32> {
        self.number().map(|number| number as u32)
    }

    fn text(&mut self) -> Option<TextSizes> {
        Some(TextSizes {
            typeface: self.integer()?,
            size: self.number()?,
            weight: self.number()?,
            line_height: self.number()?,
        })
    }

    fn code_header(&mut self) -> Option<CodeHeaderSizes> {
        Some(CodeHeaderSizes {
            text: self.text()?,
            border: self.length()?,
        })
    }

    fn list(&mut self) -> Option<ListSizes> {
        let chosen = |length: f32| Some(f64::from(length)).filter(|length| *length >= 0.0);
        Some(ListSizes {
            indent: chosen(self.any()?),
            marker_spacing: self.length()?,
            bullet_size: chosen(self.any()?),
            paragraph_spacing: self.length()?,
        })
    }

    fn block_box(&mut self) -> Option<BoxSizes> {
        Some(BoxSizes {
            is_visible: self.flag()?,
            radius: self.length()?,
            border: self.length()?,
            sides: self.integer()?,
        })
    }

    fn block(&mut self) -> Option<BlockSizes> {
        let (top, side, bottom) = (self.length()?, self.length()?, self.length()?);
        Some(BlockSizes {
            padding: Padding {
                top,
                left: side,
                bottom,
                right: side,
            },
            spacing: self.length()?,
        })
    }
}

impl Sizes {
    /// Reads the numbers in the order in which `DocumentStyle` writes them, or returns `None` when
    /// some are missing, left over or not finite, when one is negative that has to be there, or when
    /// the density is 0.
    pub fn read(numbers: &[f32]) -> Option<Self> {
        if !numbers.iter().all(|number| number.is_finite()) {
            return None;
        }
        let value = |number: f32| Some(number).filter(|number| *number >= 0.0);
        let mut numbers = Numbers(numbers.iter());
        let body = numbers.text()?;
        let (mut headings, mut heading_blocks) = ([body; 6], [BlockSizes::default(); 6]);
        let mut heading_boxes = [BoxSizes::default(); 6];
        for ((text, block), behind) in headings
            .iter_mut()
            .zip(&mut heading_blocks)
            .zip(&mut heading_boxes)
        {
            (*text, *block, *behind) = (numbers.text()?, numbers.block()?, numbers.block_box()?);
        }
        let sizes = Self {
            body,
            headings,
            heading_blocks,
            heading_boxes,
            code: numbers.text()?,
            code_block: numbers.block()?,
            code_radius: numbers.length()?,
            code_border: numbers.length()?,
            code_header: {
                let is_visible = numbers.flag()?;
                let header = numbers.code_header()?;
                is_visible.then_some(header)
            },
            code_span: numbers.text()?,
            code_span_color: numbers.flag()?.then_some(Color::CodeSpan),
            is_link_underlined: numbers.flag()?,
            quote: numbers.text()?,
            quote_indent: numbers.length()?,
            quote_rule: numbers.length()?,
            quote_paragraph_spacing: numbers.length()?,
            tab_interval: numbers.length()?,
            task_box: numbers.length()?,
            task_box_radius: numbers.length()?,
            task_line: numbers.length()?,
            list_paragraph_spacing: numbers.length()?,
            lists: {
                let mut lists = [ListSizes::default(); _];
                for list in &mut lists {
                    *list = numbers.list()?;
                }
                lists
            },
            table: numbers.text()?,
            table_header: numbers.text()?,
            quoted_table: numbers.text()?,
            quoted_table_header: numbers.text()?,
            is_table_header_bold: numbers.flag()?,
            table_block: numbers.block()?,
            table_radius: numbers.length()?,
            table_border: numbers.length()?,
            formula_size: value(numbers.any()?),
            formula_block: numbers.block()?,
            formula_box: numbers.block_box()?,
            formula_color: numbers.flag()?.then_some(Color::Formula),
            inline_formula_color: numbers.flag()?.then_some(Color::InlineFormula),
            rule: numbers.length()?,
            rule_block: numbers.block()?,
            bold_weight: numbers.number()?,
            block_spacing: numbers.length()?,
            density: numbers.length().filter(|density| *density > 0.0)?,
            is_right_to_left: numbers.flag()?,
        };
        numbers.0.next().is_none().then_some(sizes)
    }

    /// Returns the typeface, the weight and the size of a font of the style, by its number.
    pub fn font(&self, number: u32) -> TextSizes {
        match number {
            FIRST_HEADING..CODE => self.headings[(number - FIRST_HEADING) as usize],
            CODE => self.code,
            CODE_SPAN => self.code_span,
            THEMATIC_BREAK => self.thematic_break(),
            QUOTE => self.quote,
            TABLE => self.table,
            TABLE_HEADER => self.table_header,
            QUOTED_TABLE => self.quoted_table,
            QUOTED_TABLE_HEADER => self.quoted_table_header,
            FORMULA => self.formula(),
            CODE_HEADER => self.code_header.map_or(self.body, |header| header.text),
            _ => self.body,
        }
    }

    /// Returns the box behind a block, or `None` when it has none.
    ///
    /// A heading or a formula in a list or a quote belongs to the block of that, so it has none.
    pub fn box_behind(&self, block: &BlockPlace) -> Option<BoxStyle> {
        if block.id & PLAIN_TEXT_PART != 0 {
            return None;
        }
        let (sizes, background, border, index) = match block.kind? {
            RecordKind::Heading => {
                let index = block.heading_level.clamp(1, 6) - 1;
                let sizes = self.heading_boxes[index as usize];
                (sizes, Color::HeadingBackground, Color::HeadingBorder, index)
            }
            RecordKind::Math => {
                let sizes = self.formula_box;
                (sizes, Color::FormulaBackground, Color::FormulaBorder, 0)
            }
            _ => return None,
        };
        sizes.is_visible.then(|| BoxStyle {
            sizes,
            background: background.number() + index,
            border: border.number() + index,
        })
    }

    /// Returns the text on the line that holds a thematic break.
    ///
    /// The line is as high as the rule, so that the padding of the break is all the space around
    /// it. The font is one of the system in half that size, because a line is never lower than its
    /// font.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Kotlin wrote the height as a number of 32 bits."
    )]
    fn thematic_break(&self) -> TextSizes {
        TextSizes {
            typeface: SANS_SERIF,
            size: self.rule as f32 / 2.0,
            weight: self.body.weight,
            line_height: self.rule as f32,
        }
    }

    /// Returns the text that a display formula with a size of its own is as large as.
    fn formula(&self) -> TextSizes {
        TextSizes {
            size: self.formula_size.unwrap_or_default(),
            ..self.body
        }
    }

    /// Returns the space around the code of a block, which has the row above the code in it.
    pub fn code_padding(&self, header: Option<&CodeHeader>) -> Padding {
        let padding = self.code_block.padding;
        Padding {
            top: padding.top + header.map_or(0.0, |header| header.height),
            ..padding
        }
    }

    /// Makes the styles of the text in the elements of a document, first for all but the tables in
    /// quotes and then for those.
    ///
    /// `x_height` returns the height of a lowercase x in a font of the style, and `header` has the
    /// measures of the row above code.
    pub fn layout_styles(
        &self,
        code_tab_interval: f64,
        header: Option<&CodeHeader>,
        mut x_height: impl FnMut(u32) -> f64,
    ) -> [LayoutStyle; 2] {
        let mut text = |font: u32, sizes: TextSizes, color: u32| TextStyle {
            font,
            point_size: f64::from(sizes.size),
            x_height: x_height(font),
            color,
            line_height: LineHeight::Exact(f64::from(sizes.line_height)),
        };
        let body = text(BODY, self.body, Color::Text.number());
        let mut headings = [body; 6];
        for ((heading, sizes), level) in headings.iter_mut().zip(self.headings).zip(0..) {
            *heading = text(
                FIRST_HEADING + level,
                sizes,
                Color::Heading.number() + level,
            );
        }
        let mut lists = self.lists.iter().zip(Color::Marker.number()..);
        let mut ten_lists = || {
            array::from_fn(|_| {
                let (sizes, color) = lists.next().unwrap_or((&self.lists[0], 0));
                ListStyle {
                    indent: sizes.indent,
                    marker_spacing: sizes.marker_spacing,
                    paragraph_spacing: sizes.paragraph_spacing,
                    number_color: color,
                    bullet_size: sizes.bullet_size,
                    task_box_size: self.task_box,
                }
            })
        };
        let style = LayoutStyle {
            body,
            headings,
            code: text(CODE, self.code, Color::Code.number()),
            thematic_break: text(
                THEMATIC_BREAK,
                self.thematic_break(),
                Color::Hidden.number(),
            ),
            table: text(TABLE, self.table, Color::Table.number()),
            table_header: text(TABLE_HEADER, self.table_header, Color::TableHeader.number()),
            is_table_header_bold: self.is_table_header_bold,
            code_span: CodeSpanStyle {
                font: Some(CODE_SPAN),
                color: self.code_span_color.map(Color::number),
                background: Some(Color::CodeSpanBackground.number()),
            },
            link: LinkStyle {
                color: Some(Color::Link.number()),
                is_underlined: self.is_link_underlined,
            },
            quote: QuoteStyle {
                text: text(QUOTE, self.quote, Color::QuotedText.number()),
                indent: self.quote_indent,
                paragraph_spacing: self.quote_paragraph_spacing,
                rule_width: self.quote_rule,
            },
            bulleted_lists: ten_lists(),
            ordered_lists: ten_lists(),
            hidden_color: Color::Hidden.number(),
            inline_formula_color: self.inline_formula_color.map(Color::number),
            formula_font: self.formula_size.map(|_| FORMULA),
            formula_color: self.formula_color.map(Color::number),
            heading_padding: self.heading_blocks.map(|block| block.padding),
            code_padding: self.code_padding(header),
            code_line_width: Some(LONGEST_CODE_LINE),
            formula_padding: self.formula_block.padding,
            thematic_break_padding: self.rule_block.padding,
            code_tab_interval,
            tab_interval: self.tab_interval,
            thematic_break_height: self.rule,
            point_length: self.density,
        };
        let header = Color::QuotedTableHeader.number();
        let quoted = LayoutStyle {
            table: text(QUOTED_TABLE, self.quoted_table, Color::QuotedTable.number()),
            table_header: text(QUOTED_TABLE_HEADER, self.quoted_table_header, header),
            ..style
        };
        [style, quoted]
    }

    /// Makes the distances that place the blocks of a document and estimate their heights.
    ///
    /// `header` has the measures of the row above code.
    pub fn document_style(&self, header: Option<&CodeHeader>) -> Arc<DocumentStyle> {
        let text = |sizes: TextSizes, paragraph_spacing: f64| TextMetrics {
            point_size: f64::from(sizes.size),
            line_height: f64::from(sizes.line_height),
            paragraph_spacing,
            block_spacing: self.block_spacing,
        };
        let cell_padding = self.table_block.padding;
        let cell_spacing = cell_padding.top + cell_padding.bottom;
        Arc::new(DocumentStyle {
            body: text(self.body, self.list_paragraph_spacing),
            table: text(self.table, cell_spacing),
            quoted_table: text(self.quoted_table, cell_spacing),
            cell_left_padding: cell_padding.left,
            cell_right_padding: cell_padding.right,
            code: text(self.code, 0.0),
            letter_height: f64::from(self.body.line_height),
            thematic_break_height: self.rule,
            text_size: 0,
            spacing: BlockValues {
                headings: self.heading_blocks.map(|block| block.spacing),
                code: self.code_block.spacing,
                math: self.formula_block.spacing,
                table: self.table_block.spacing,
                thematic_break: self.rule_block.spacing,
                other: self.block_spacing,
            },
            padding: BlockValues {
                headings: self.heading_blocks.map(|block| block.padding),
                code: self.code_padding(header),
                math: self.formula_block.padding,
                thematic_break: self.rule_block.padding,
                ..BlockValues::default()
            },
            has_background: BlockValues {
                headings: self.heading_boxes.map(|behind| behind.is_visible),
                code: true,
                math: self.formula_box.is_visible,
                ..BlockValues::default()
            },
            code_header_baseline: header.map(|header| header.baseline.round()),
            drawing_shift: DRAWING_SHIFT,
            point_length: self.density,
        })
    }
}
