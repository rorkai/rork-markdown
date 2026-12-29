//! The style of a document, made from the sizes that the Kotlin class `DocumentStyle` writes.
//!
//! The style names a color by what it is for, so a document that turns dark needs no new layout.

use std::sync::Arc;

use rork_markdown_core::TextMetrics;
use rork_markdown_layout::document::{BlockValues, DocumentStyle};
use rork_markdown_layout::style::{
    CodeSpanStyle, LayoutStyle, LineHeight, LinkStyle, ListStyle, Padding, QuoteStyle, TextStyle,
};

/// The most in pixels that drawing can move the ink of a line down.
///
/// The top of a fragment and the baseline in it each go to the nearest whole pixel, which can take
/// half a pixel each.
pub const DRAWING_SHIFT: f64 = 1.0;

/// What a color is for, by the number that the Kotlin class `ColorRole` gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Text,
    QuotedText,
    Code,
    Link,
    CodeSpanBackground,
    /// The numbers and the bullets of lists, and the outline of an open task.
    Marker,
    /// The box of a done task.
    TaskBox,
    CheckMark,
    QuoteRule,
    /// Thematic breaks.
    Rule,
    /// The background of code blocks and of the header rows of tables.
    Card,
    /// The border of code blocks and tables, and the lines in a table.
    CardBorder,
    /// Characters that draw nothing, because a shape stands in their place.
    Hidden,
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

/// The size, the weight and the line height of some text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextSizes {
    /// The size of the font.
    pub size: f32,
    /// The weight from 1 to 1000, where 400 is regular and 700 is bold.
    pub weight: f32,
    /// The distance between two baselines.
    line_height: f32,
}

/// The sizes of a document in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Sizes {
    pub body: TextSizes,
    pub headings: [TextSizes; 6],
    pub code: TextSizes,
    pub code_span: TextSizes,
    /// The weight of strong text, unless the text around it is bolder.
    pub bold_weight: f32,
    /// The space between two blocks.
    block_spacing: f64,
    /// The space between two items of a loose list and between two blocks in an item or a quote.
    paragraph_spacing: f64,
    tab_interval: f64,
    /// The space between the marker of a list item and its text.
    marker_spacing: f64,
    task_box: f64,
    pub task_box_radius: f64,
    /// The width of the outline of an open task.
    pub task_line: f64,
    quote_indent: f64,
    pub quote_rule: f64,
    /// The height of thematic breaks.
    pub rule: f64,
    thematic_break_padding: f64,
    code_padding: Padding,
    /// The space above and below a display formula.
    formula_padding: f64,
    /// The radius of the corners of a code block.
    pub card_radius: f64,
    pub table_radius: f64,
    /// The width of the border of a code block or a table, and of the lines in a table.
    pub card_border: f64,
    pub cell_padding: Padding,
    /// The number of pixels in a density-independent pixel (dp).
    pub density: f64,
}

impl Sizes {
    /// Reads the numbers in the order in which `DocumentStyle` writes them, or returns `None` when
    /// some are missing, left over, negative or not finite, or when the density is 0.
    pub fn read(numbers: &[f32]) -> Option<Self> {
        let mut numbers = numbers.iter().copied();
        let mut next = || {
            let number = numbers.next()?;
            (number.is_finite() && number >= 0.0).then_some(number)
        };
        let mut text = || {
            Some(TextSizes {
                size: next()?,
                weight: next()?,
                line_height: next()?,
            })
        };
        let body = text()?;
        let mut headings = [body; 6];
        for heading in &mut headings {
            *heading = text()?;
        }
        let (code, code_span) = (text()?, text()?);
        let bold_weight = next()?;
        let mut length = || next().map(f64::from);
        let mut sizes = Self {
            body,
            headings,
            code,
            code_span,
            bold_weight,
            block_spacing: length()?,
            paragraph_spacing: length()?,
            tab_interval: length()?,
            marker_spacing: length()?,
            task_box: length()?,
            task_box_radius: length()?,
            task_line: length()?,
            quote_indent: length()?,
            quote_rule: length()?,
            rule: length()?,
            thematic_break_padding: length()?,
            code_padding: Padding::default(),
            formula_padding: length()?,
            card_radius: length()?,
            table_radius: length()?,
            card_border: length()?,
            cell_padding: Padding::default(),
            density: 1.0,
        };
        for padding in [&mut sizes.code_padding, &mut sizes.cell_padding] {
            let (vertical, horizontal) = (length()?, length()?);
            *padding = Padding {
                top: vertical,
                left: horizontal,
                bottom: vertical,
                right: horizontal,
            };
        }
        sizes.density = length().filter(|density| *density > 0.0)?;
        numbers.next().is_none().then_some(sizes)
    }

    /// Returns the family, the weight and the size of a font of the style, by its number.
    pub fn font(&self, number: u32) -> (&'static str, f32, f32) {
        const SANS: &str = "sans-serif";
        const MONOSPACE: &str = "monospace";
        let (family, text) = match number {
            FIRST_HEADING..CODE => (SANS, self.headings[(number - FIRST_HEADING) as usize]),
            CODE => (MONOSPACE, self.code),
            CODE_SPAN => (MONOSPACE, self.code_span),
            THEMATIC_BREAK => (SANS, self.thematic_break()),
            _ => (SANS, self.body),
        };
        (family, text.weight, text.size)
    }

    /// Returns the text on the line that holds a thematic break.
    ///
    /// The line is as high as the rule, so that the padding of the break is all the space around
    /// it. The font is half that size, because a line is never lower than its font.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Kotlin wrote the height as a number of 32 bits."
    )]
    fn thematic_break(&self) -> TextSizes {
        TextSizes {
            size: self.rule as f32 / 2.0,
            weight: self.body.weight,
            line_height: self.rule as f32,
        }
    }

    /// Makes the style of the text in the elements of a document.
    ///
    /// `x_height` returns the height of a lowercase x in a font of the style.
    pub fn layout_style(
        &self,
        code_tab_interval: f64,
        mut x_height: impl FnMut(u32) -> f64,
    ) -> LayoutStyle {
        let mut text = |font: u32, sizes: TextSizes, color: Color| TextStyle {
            font,
            point_size: f64::from(sizes.size),
            x_height: x_height(font),
            color: color.number(),
            line_height: LineHeight::Exact(f64::from(sizes.line_height)),
        };
        let body = text(BODY, self.body, Color::Text);
        let mut headings = [body; 6];
        for ((heading, sizes), font) in headings.iter_mut().zip(self.headings).zip(FIRST_HEADING..)
        {
            *heading = text(font, sizes, Color::Text);
        }
        let list = ListStyle {
            indent: None,
            marker_spacing: self.marker_spacing,
            paragraph_spacing: self.paragraph_spacing,
            number_color: Color::Marker.number(),
            bullet_size: None,
            task_box_size: self.task_box,
        };
        LayoutStyle {
            body,
            headings,
            code: text(CODE, self.code, Color::Code),
            thematic_break: text(THEMATIC_BREAK, self.thematic_break(), Color::Hidden),
            table: body,
            table_header: body,
            is_table_header_bold: true,
            code_span: CodeSpanStyle {
                font: Some(CODE_SPAN),
                color: None,
                background: Some(Color::CodeSpanBackground.number()),
            },
            link: LinkStyle {
                color: Some(Color::Link.number()),
                is_underlined: true,
            },
            quote: QuoteStyle {
                text: TextStyle {
                    color: Color::QuotedText.number(),
                    ..body
                },
                indent: self.quote_indent,
                paragraph_spacing: self.paragraph_spacing,
                rule_width: self.quote_rule,
            },
            bulleted_lists: [list; _],
            ordered_lists: [list; _],
            hidden_color: Color::Hidden.number(),
            inline_formula_color: None,
            formula_font: None,
            formula_color: None,
            heading_padding: [Padding::default(); 6],
            code_padding: self.code_padding,
            code_line_width: None,
            formula_padding: self.formula_padding(),
            thematic_break_padding: self.thematic_break_padding(),
            code_tab_interval,
            tab_interval: self.tab_interval,
            thematic_break_height: self.rule,
            point_length: self.density,
        }
    }

    /// Makes the distances that place the blocks of a document and estimate their heights.
    pub fn document_style(&self) -> Arc<DocumentStyle> {
        let text = |sizes: TextSizes, paragraph_spacing: f64| TextMetrics {
            point_size: f64::from(sizes.size),
            line_height: f64::from(sizes.line_height),
            paragraph_spacing,
            block_spacing: self.block_spacing,
        };
        let table = text(self.body, self.cell_padding.top + self.cell_padding.bottom);
        Arc::new(DocumentStyle {
            body: text(self.body, self.paragraph_spacing),
            table,
            quoted_table: table,
            cell_left_padding: self.cell_padding.left,
            cell_right_padding: self.cell_padding.right,
            code: text(self.code, 0.0),
            letter_height: f64::from(self.body.line_height),
            thematic_break_height: self.rule,
            text_size: 0,
            spacing: BlockValues {
                headings: [self.block_spacing; 6],
                code: self.block_spacing,
                math: self.block_spacing,
                table: self.block_spacing,
                thematic_break: self.block_spacing,
                other: self.block_spacing,
            },
            padding: BlockValues {
                code: self.code_padding,
                math: self.formula_padding(),
                thematic_break: self.thematic_break_padding(),
                ..BlockValues::default()
            },
            has_background: BlockValues {
                code: true,
                ..BlockValues::default()
            },
            code_header_baseline: None,
            drawing_shift: DRAWING_SHIFT,
            point_length: self.density,
        })
    }

    fn formula_padding(&self) -> Padding {
        Padding {
            top: self.formula_padding,
            bottom: self.formula_padding,
            ..Padding::default()
        }
    }

    fn thematic_break_padding(&self) -> Padding {
        Padding {
            top: self.thematic_break_padding,
            bottom: self.thematic_break_padding,
            ..Padding::default()
        }
    }
}
