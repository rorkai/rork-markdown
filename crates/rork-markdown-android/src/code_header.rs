//! The row above the code of a code block, which names the language and has a button that copies the
//! code.

use rork_markdown_layout::attributed_text::StyledParagraphs;
use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::code_header::{
    CodeHeader, CodeHeaderPlace, NameFont, fitted_name, language_name,
};
use rork_markdown_layout::content::TextElement;
use rork_markdown_layout::font_state::{ElementLayout, ElementText};
use rork_markdown_layout::fragment::TextRun;
use rork_markdown_layout::style::StyleFont;
use rork_markdown_layout::typesetter::ParagraphStyle;

use crate::drawing::{self, Drawing, Frame};
use crate::font_state::FontState;
use crate::style::{Color, Sizes};

/// The shortest side of the area of a button in density-independent pixels, which Android asks of
/// all controls.
pub const SHORTEST_SIDE: f64 = 48.0;

/// The row above code in a style, with the font of the name.
#[derive(Clone, Copy)]
pub struct HeaderStyle {
    pub header: CodeHeader,
    font: u16,
}

/// What the first element of a code block keeps for the row above it.
#[derive(Clone)]
pub struct HeaderText {
    /// The name of the language from its left edge, with its baseline at 0.
    name: Drawing,
    width: f64,
    /// Whether the block has code, which a line then divides from the row.
    has_code: bool,
}

impl HeaderStyle {
    /// Measures the row for the font of the name.
    pub fn new(font: &StyleFont, sizes: &Sizes, size: f32) -> Self {
        let name = NameFont {
            size: size.into(),
            line_height: font.ascent() + font.descent() + font.leading(),
            ascent: font.ascent(),
        };
        Self {
            header: CodeHeader::new(&name, sizes.density),
            font: font.index(),
        }
    }

    /// Returns where the name and the button lie in a card of some width.
    ///
    /// The area of the button is as wide as Android asks of controls.
    pub fn place(&self, width: f64, sizes: &Sizes) -> CodeHeaderPlace {
        let shortest_side = SHORTEST_SIDE * sizes.density;
        let padding = sizes.code_padding(None);
        let header = &self.header;
        header.place(width, &padding, sizes.is_right_to_left, shortest_side)
    }

    /// Lays out the name of a language, cut to its room in a card of some width.
    pub fn text(
        &self,
        element: &TextElement,
        fonts: &FontState,
        sizes: &Sizes,
        width: f64,
    ) -> HeaderText {
        let word = element.code_language().unwrap_or_default();
        let name = language_name(word).unwrap_or(word);
        let measure = |text: &str| {
            let line = fonts.state.measure(text, self.font);
            line.map_or(0.0, |line| line.width)
        };
        let room = self.place(width, sizes).name;
        let name = fitted_name(name, room.right - room.left, measure);
        let (name, width) = draw_name(fonts, &name, self.font).unwrap_or_default();
        HeaderText {
            name,
            width,
            has_code: element.records.len() > 1,
        }
    }

    /// Draws the name of the language and the line below the row on a card.
    pub fn draw(&self, drawing: &mut Drawing, text: &HeaderText, card: Frame, sizes: &Sizes) {
        let place = self.place(card.width(), sizes).name;
        let left = if sizes.is_right_to_left {
            place.right - text.width
        } else {
            place.left
        };
        let baseline = card.top + self.header.baseline.round();
        drawing.add_moved(&text.name, card.left + left, baseline);
        let border = sizes.code_header.map_or(0.0, |header| header.border);
        if text.has_code && border > 0.0 {
            let bottom = card.top + self.header.height;
            let line = Frame {
                left: card.left + sizes.code_border,
                top: (bottom - border).max(card.top),
                right: card.right - sizes.code_border,
                bottom,
            };
            drawing.fill(Color::CodeHeaderBorder.number(), 0.0, line);
        }
    }

    /// Returns the side of the square around a symbol, which is a little wider than the symbols of
    /// its font size are high.
    pub fn symbol_side(&self) -> f64 {
        (self.header.symbol_size * 15.0 / 11.0).round()
    }
}

/// Lays out a text on one line in a font.
pub fn line_of(
    fonts: &FontState,
    text: &str,
    font: u16,
    color: Color,
) -> (BlockText, ElementLayout) {
    let text: Vec<u16> = text.encode_utf16().collect();
    let end = u32::try_from(text.len()).unwrap_or(0);
    let runs = vec![TextRun {
        end,
        font,
        color: color.number(),
        ..TextRun::default()
    }];
    let styles = [StyledParagraphs {
        end,
        style: ParagraphStyle {
            width: f64::INFINITY,
            ..ParagraphStyle::default()
        },
    }];
    let input = ElementText {
        text: &text,
        runs: &runs,
        styles: &styles,
        ..ElementText::default()
    };
    let layout = fonts.state.layout_element(&input, &*fonts.fonts);
    let mut text = BlockText::default();
    text.runs = runs;
    (text, layout.unwrap_or_default())
}

/// Returns a drawing of a name from its left edge with its baseline at 0, and the width of it.
fn draw_name(fonts: &FontState, name: &str, font: u16) -> Option<(Drawing, f64)> {
    let (text, layout) = line_of(fonts, name, font, Color::CodeHeader);
    let line = layout.fragment.lines.first()?;
    let groups = drawing::line_groups(&layout);
    let mut glyphs = Drawing::default();
    drawing::add_glyphs(&mut glyphs, line, &text, 0, groups.first()?);
    let mut drawing = Drawing::default();
    drawing.add_moved(&glyphs, -line.left, -line.baseline.round());
    Some((drawing, line.width))
}

/// Returns the symbol of a copy, which is two sheets of paper of which one hides a part of the
/// other, in a square with a side.
pub fn copy_symbol(side: f64) -> Drawing {
    let width = side * 0.1;
    let (start, end) = (width / 2.0, side - width / 2.0);
    let sheet = side * 0.64;
    let radius = side * 0.15;
    let front = end - sheet;
    let back = start + sheet;
    let corner = |x: f64, y: f64, first: f64| {
        (0..=4).map(move |step| {
            let angle = (first + 22.5 * f64::from(step)).to_radians();
            (x + radius * angle.cos(), y + radius * angle.sin())
        })
    };
    let mut points = vec![(front, back)];
    points.extend(corner(start + radius, back - radius, 90.0));
    points.extend(corner(start + radius, start + radius, 180.0));
    points.extend(corner(back - radius, start + radius, 270.0));
    points.push((back, front));
    let color = Color::CodeHeader.number();
    let mut drawing = Drawing::default();
    drawing.line(color, width, &points);
    let sheet = Frame {
        left: front - width / 2.0,
        top: front - width / 2.0,
        right: side,
        bottom: side,
    };
    drawing.outline(color, radius + width / 2.0, width, sheet);
    drawing
}

/// Returns the check mark that takes the place of the [`copy_symbol`] after a copy.
pub fn copied_symbol(side: f64) -> Drawing {
    let points = [(0.12, 0.54), (0.38, 0.8), (0.88, 0.2)];
    let points = points.map(|(x, y)| (side * x, side * y));
    let mut drawing = Drawing::default();
    drawing.line(Color::CodeHeader.number(), side * 0.12, &points);
    drawing
}
