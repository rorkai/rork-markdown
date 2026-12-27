//! Lays out inputs of a few paragraphs in a font whose tables the tests write by hand, and checks
//! where the lines lie and what their text draws besides its glyphs.
//!
//! The font has 1,000 units to the em and is laid out at 10 points, so 100 units are a point. Its
//! lines reach 8 points above the baseline and 2 points below it.

use std::collections::HashMap;

use rork_markdown_layout::analysis::{Analysis, Analyzer};
use rork_markdown_layout::display_list::{LineGroup, LineGroupContents, RectangleKind};
use rork_markdown_layout::font::{Font, TableData};
use rork_markdown_layout::fragment::{
    GlyphInkCache, LayoutFragment, LayoutInput, Paragraph, Rectangle, RowCell, RowMetrics, Shape,
    TextExtent, TextRun, TextWidths, layout, layout_row,
};
use rork_markdown_layout::math::{FormulaLayout, FormulaPiece, MathGlyph};
use rork_markdown_layout::shape::{FontInstance, FontMatrix, FontMetrics};
use rork_markdown_layout::table::{CellAlignment, MeasuredWords};
use rork_markdown_layout::typesetter::{
    InlineFormula, InlineObject, ParagraphStyle, StyleRun, Typesetter,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The characters of the font, in order, with the heights of their ink in font units.
///
/// Each glyph is 5 points wide, and its ink is a rectangle from 1 to 2 points right of its origin.
const INK: [(char, Option<(i16, i16)>); 5] = [
    (' ', None),
    ('T', Some((0, 1200))),
    ('a', Some((0, 500))),
    ('p', Some((-300, 500))),
    ('\u{2022}', None),
];

/// Returns the font, whose underline is 1 point thick with its center 1.5 points below the
/// baseline, and whose lowercase letters are 5 points high.
fn font() -> Result<FontInstance> {
    font_with(None)
}

/// Returns the font of [`font`] with one more table.
fn font_with(table: Option<([u8; 4], Vec<u8>)>) -> Result<FontInstance> {
    let count = u16::try_from(INK.len() + 1)?;
    let mut cmap = [0_u16, 1, 3, 10].map(u16::to_be_bytes).concat();
    cmap.extend(12_u32.to_be_bytes());
    cmap.extend([12_u16, 0].map(u16::to_be_bytes).concat());
    let groups = u32::try_from(INK.len())?;
    cmap.extend([16 + 12 * groups, 0, groups].map(u32::to_be_bytes).concat());
    let mut glyf = Vec::new();
    let mut loca = [0_u32, 0].map(u32::to_be_bytes).concat();
    for ((character, ink), glyph) in INK.into_iter().zip(1_u32..) {
        let character = u32::from(character);
        cmap.extend([character, character, glyph].map(u32::to_be_bytes).concat());
        if let Some((bottom, top)) = ink {
            let height = top - bottom;
            glyf.extend([1, 100, bottom, 200, top].map(i16::to_be_bytes).concat());
            glyf.extend([3_u16, 0].map(u16::to_be_bytes).concat());
            glyf.extend([1; 4]);
            glyf.extend([100, 0, 100, 0].map(i16::to_be_bytes).concat());
            glyf.extend([bottom, height, 0, -height].map(i16::to_be_bytes).concat());
        }
        loca.extend(u32::try_from(glyf.len())?.to_be_bytes());
    }
    let mut head = vec![0_u8; 54];
    head[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5_u32.to_be_bytes());
    head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
    head[36..44].copy_from_slice(&[0, -300, 500, 1200].map(i16::to_be_bytes).concat());
    head[50..52].copy_from_slice(&1_i16.to_be_bytes());
    let mut hhea = vec![0_u8; 36];
    hhea[..4].copy_from_slice(&0x0001_0000_u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&800_i16.to_be_bytes());
    hhea[6..8].copy_from_slice(&(-200_i16).to_be_bytes());
    hhea[34..36].copy_from_slice(&count.to_be_bytes());
    let mut maxp = 0x0000_5000_u32.to_be_bytes().to_vec();
    maxp.extend(count.to_be_bytes());
    let hmtx = (0..count)
        .flat_map(|_| [500_u16, 100].map(u16::to_be_bytes).concat())
        .collect();
    let tables: HashMap<[u8; 4], TableData> = [
        (*b"cmap", cmap),
        (*b"glyf", glyf),
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"hmtx", hmtx),
        (*b"loca", loca),
        (*b"maxp", maxp),
    ]
    .into_iter()
    .chain(table)
    .map(|(tag, data)| (tag, TableData::from_owner(data)))
    .collect();
    let font = Font::from_tables(move |tag| tables.get(&tag).cloned())?;
    Ok(FontInstance {
        metrics: Some(FontMetrics {
            ascent: 8.0,
            descent: 2.0,
            leading: 0.0,
            background_ascent: 8.0,
            background_descent: 2.0,
            x_height: 5.0,
            underline_position: -1.5,
            underline_thickness: 1.0,
        }),
        ..FontInstance::with_point_size(font, 10.0)
    })
}

/// Lays out paragraphs that end where a line feed ends them, all in one style.
fn fragment(text: &str, runs: &[TextRun], style: &ParagraphStyle) -> Result<LayoutFragment> {
    fragment_in(font()?, text, runs, style)
}

/// Lays out paragraphs as [`fragment`] does, in another font.
fn fragment_in(
    font: FontInstance,
    text: &str,
    runs: &[TextRun],
    style: &ParagraphStyle,
) -> Result<LayoutFragment> {
    with_fragment(font, text, runs, style, |input| {
        layout(input, &mut GlyphInkCache::default())
    })
}

/// Typesets paragraphs that end where a line feed ends them, and passes their input to `read`.
fn with_fragment<T>(
    font: FontInstance,
    text: &str,
    runs: &[TextRun],
    style: &ParagraphStyle,
    read: impl FnOnce(&LayoutInput<'_, [LineGroup<'_>]>) -> T,
) -> Result<T> {
    let fonts = [font];
    let mut typesetter = Typesetter::new();
    let mut texts = Vec::new();
    let mut bytes = Vec::new();
    for paragraph in text.split_inclusive('\n') {
        let end = u32::try_from(paragraph.len())?;
        let run = StyleRun {
            range: 0..end,
            font: 0,
            style: 0,
        };
        let mut groups = Vec::new();
        typesetter.layout(paragraph, &[run], &[], &fonts, style, &mut groups)?;
        let groups: std::result::Result<Vec<_>, _> =
            groups.iter().map(LineGroupContents::to_bytes).collect();
        bytes.push(groups?);
        texts.push(paragraph.encode_utf16().collect::<Vec<_>>());
    }
    let readers: std::result::Result<Vec<Vec<LineGroup<'_>>>, _> = bytes
        .iter()
        .map(|groups| groups.iter().map(|bytes| LineGroup::new(bytes)).collect())
        .collect();
    let readers = readers?;
    let paragraphs: Vec<_> = readers
        .iter()
        .zip(&texts)
        .map(|(line_groups, text)| Paragraph {
            line_groups: line_groups.as_slice(),
            text,
            style,
        })
        .collect();
    let input = LayoutInput {
        paragraphs: &paragraphs,
        runs,
        fonts: &fonts,
        scrolls_formulas: false,
    };
    Ok(read(&input))
}

/// A run of plain text up to an offset.
fn plain(end: u32) -> TextRun {
    TextRun {
        end,
        ..TextRun::default()
    }
}

/// Returns the top, the height and the baseline of each line.
fn boxes(fragment: &LayoutFragment) -> Vec<(f64, f64, f64)> {
    fragment
        .lines
        .iter()
        .map(|line| (line.top, line.height, line.baseline))
        .collect()
}

/// Returns the kind and the left, top, right and bottom edges of each rectangle.
fn edges(rectangles: &[Rectangle]) -> Vec<(RectangleKind, [f64; 4])> {
    rectangles
        .iter()
        .map(|it| (it.kind, [it.x, it.y, it.x + it.width, it.y + it.height]))
        .collect()
}

#[test]
fn paragraphs_stack_with_the_spacing_of_their_style() -> Result {
    let style = ParagraphStyle {
        line_spacing: 2.0,
        paragraph_spacing_before: 3.0,
        paragraph_spacing: 4.0,
        ..ParagraphStyle::default()
    };
    let fragment = fragment("a\u{2028}a\na", &[plain(5)], &style)?;
    assert_eq!(
        boxes(&fragment),
        [(0.0, 12.0, 8.0), (12.0, 16.0, 20.0), (31.0, 16.0, 39.0)]
    );
    assert_eq!((fragment.height, fragment.advance), (47.0, 45.0));
    let starts: Vec<_> = fragment.lines.iter().map(|line| line.text_start).collect();
    assert_eq!(starts, [0, 2, 4]);
    Ok(())
}

#[test]
fn an_empty_paragraph_holds_the_line_spacing_at_its_bottom() -> Result {
    let style = ParagraphStyle {
        line_spacing: 2.0,
        ..ParagraphStyle::default()
    };
    let fragment = fragment("a\n\na", &[plain(4)], &style)?;
    assert_eq!(
        boxes(&fragment),
        [(0.0, 10.0, 8.0), (10.0, 14.0, 18.0), (24.0, 12.0, 32.0)]
    );
    Ok(())
}

#[test]
fn the_empty_line_after_the_last_separator_lies_below_the_paragraph_spacing() -> Result {
    let style = ParagraphStyle {
        paragraph_spacing: 4.0,
        ..ParagraphStyle::default()
    };
    let fragment = fragment("a\na\n", &[plain(4)], &style)?;
    assert_eq!(
        boxes(&fragment),
        [(0.0, 14.0, 8.0), (14.0, 14.0, 22.0), (28.0, 14.0, 36.0)]
    );
    assert_eq!(fragment.lines[2].paragraph, 1);
    assert_eq!(fragment.lines[2].text_start, 4);
    Ok(())
}

#[test]
fn a_line_grows_by_whole_points_where_its_ink_reaches_into_an_earlier_paragraph() -> Result {
    let style = ParagraphStyle::default();
    let fragment = fragment("p\nT", &[plain(3)], &style)?;
    assert_eq!(fragment.lines[0].ink, Some((3.0, 11.0)));
    assert_eq!(boxes(&fragment), [(0.0, 10.0, 8.0), (10.0, 15.0, 23.0)]);
    assert_eq!(fragment.lines[1].ink, Some((11.0, 23.0)));
    assert_eq!(fragment.lines[0].held, (0.0, 11.0));
    assert_eq!(fragment.lines[1].held, (11.0, 25.0));
    assert_eq!(fragment.clear_ink, Some((3.0, 23.0)));
    Ok(())
}

#[test]
fn a_line_grows_where_its_background_reaches_into_the_ink_above() -> Result {
    let style = ParagraphStyle::default();
    let mark = TextRun {
        background: Some(7),
        ..plain(3)
    };
    let fragment = fragment("p\na", &[plain(2), mark], &style)?;
    assert_eq!(boxes(&fragment), [(0.0, 10.0, 8.0), (10.0, 11.0, 19.0)]);
    assert_eq!(
        edges(&fragment.backgrounds),
        [(RectangleKind::Background, [0.0, 11.0, 5.0, 21.0])]
    );
    assert_eq!(fragment.backgrounds[0].color, 7);
    assert_eq!(fragment.lines[1].painted, Some((11.0, 21.0)));
    Ok(())
}

#[test]
fn an_underline_breaks_around_descenders_and_a_strikethrough_does_not() -> Result {
    let run = TextRun {
        is_struck: true,
        is_underlined: true,
        ..plain(3)
    };
    let fragment = fragment("apa", &[run], &ParagraphStyle::default())?;
    assert!(fragment.is_decorated());
    let drawn = edges(&fragment.decorations(0..1, 1.0));
    let [struck, first, second] = drawn.as_slice() else {
        return Err(format!("{drawn:?} are not a strikethrough and an underline in two").into());
    };
    assert_eq!(struck.0, RectangleKind::Strikethrough);
    assert_eq!((struck.1[0], struck.1[2]), (0.0, 15.0));
    assert_eq!(*first, (RectangleKind::Underline, [0.0, 9.0, 5.0, 10.0]));
    assert_eq!(*second, (RectangleKind::Underline, [8.0, 9.0, 15.0, 10.0]));
    Ok(())
}

#[test]
fn an_underline_breaks_around_the_descenders_of_every_run_of_a_formula() -> Result {
    assert_breaks_around_the_last_glyph_of_a_formula(4, 0.0)
}

#[test]
fn an_underline_breaks_around_a_subscript_without_descenders() -> Result {
    assert_breaks_around_the_last_glyph_of_a_formula(3, 2.0)
}

/// Asserts that the underline of a formula and the letter after it breaks around the formula's last
/// glyph, which lies `y` points below the baseline in a smaller font, whichever of the two fonts
/// comes first.
///
/// The indent makes the letter start a rounding error before the end of the formula.
fn assert_breaks_around_the_last_glyph_of_a_formula(id: u16, y: f32) -> Result {
    let first = MathGlyph {
        id: 3,
        point_size: 10.0,
        advance: 5.0,
        ..MathGlyph::default()
    };
    let last = MathGlyph {
        id,
        point_size: 9.0,
        x: 5.0,
        y,
        advance: 5.0,
        ..MathGlyph::default()
    };
    let formula = FormulaLayout {
        width: 10.0,
        height: 5.0,
        depth: 3.0,
        glyphs: vec![first, last],
        rules: Vec::new(),
        pieces: vec![FormulaPiece {
            glyphs: 0..2,
            right: 10.0,
            height: 5.0,
            depth: 3.0,
            ..FormulaPiece::default()
        }],
        rows: Vec::new(),
    };
    let text = "\u{2066}x\u{2069}a";
    let script = FontInstance {
        point_size: 9.0,
        ..font()?
    };
    let orders = [
        ([font()?, script.clone()], [0, 1]),
        ([script, font()?], [1, 0]),
    ];
    for (fonts, glyph_fonts) in orders {
        let object = InlineObject::Formula(InlineFormula {
            range: 0..7,
            closed: true,
            identity: 1,
            layout: &formula,
            glyph_fonts: &glyph_fonts,
            style: 0,
            error_style: 0,
            rule_color: 0,
        });
        let run = StyleRun {
            range: 0..8,
            font: glyph_fonts[0],
            style: 0,
        };
        let style = ParagraphStyle {
            first_line_head_indent: 5.03,
            ..ParagraphStyle::default()
        };
        let mut groups = Vec::new();
        Typesetter::new().layout(text, &[run], &[object], &fonts, &style, &mut groups)?;
        let bytes = groups[0].to_bytes()?;
        let paragraph = Paragraph {
            line_groups: &[LineGroup::new(&bytes)?][..],
            text: &text.encode_utf16().collect::<Vec<_>>(),
            style: &style,
        };
        let text_run = TextRun {
            font: glyph_fonts[0],
            is_underlined: true,
            ..plain(4)
        };
        let input = LayoutInput {
            paragraphs: &[paragraph],
            runs: &[text_run],
            fonts: &fonts,
            scrolls_formulas: false,
        };
        let fragment = layout(&input, &mut GlyphInkCache::default());
        let drawn = edges(&fragment.decorations(0..1, 1.0));
        let [(_, [.., end, _]), (_, [start, ..])] = drawn.as_slice() else {
            return Err(format!("{drawn:?} is not an underline in two").into());
        };
        assert!(*end < 11.0 && 12.0 < *start, "{glyph_fonts:?}");
    }
    Ok(())
}

#[test]
fn decorations_of_some_lines_leave_out_the_others() -> Result {
    let run = TextRun {
        is_struck: true,
        ..plain(6)
    };
    let fragment = fragment("a\na\na\n", &[run], &ParagraphStyle::default())?;
    let lines = |lines| {
        let drawn = fragment.decorations(lines, 1.0);
        drawn.iter().map(|it| it.line).collect::<Vec<_>>()
    };
    assert_eq!(lines(0..4), [0, 1, 2]);
    assert_eq!(lines(1..2), [1]);
    assert_eq!(lines(3..usize::MAX), [0; 0]);
    Ok(())
}

#[test]
fn a_strikethrough_narrower_than_its_thickness_draws() -> Result {
    let mut font = font()?;
    if let Some(metrics) = &mut font.metrics {
        metrics.underline_thickness = 8.0;
    }
    let run = TextRun {
        is_struck: true,
        ..plain(1)
    };
    let fragment = fragment_in(font, "a", &[run], &ParagraphStyle::default())?;
    let drawn = edges(&fragment.decorations(0..1, 1.0));
    let [(RectangleKind::Strikethrough, [left, _, right, _])] = drawn.as_slice() else {
        return Err(format!("{drawn:?} is not one strikethrough").into());
    };
    assert_eq!((*left, *right), (0.0, 5.0));
    Ok(())
}

#[test]
fn a_font_that_draws_upside_down_has_ink() -> Result {
    let font = FontInstance {
        matrix: FontMatrix {
            d: -1.0,
            ..FontMatrix::IDENTITY
        },
        ..font()?
    };
    let fragment = fragment_in(font, "p", &[plain(1)], &ParagraphStyle::default())?;
    assert_eq!(fragment.glyph_ink.drawn, Some((1.0, 2.0)));
    let ink = fragment.lines[0].ink.map(|(top, bottom)| bottom - top);
    assert_eq!(ink, Some(8.0));
    Ok(())
}

#[test]
fn a_glyph_that_draws_a_document_has_the_ink_of_its_fonts_bounding_box() -> Result {
    let document = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
    let mut svg = [0_u16, 0, 10, 0, 0, 1, 1, 1, 0, 14, 0]
        .map(u16::to_be_bytes)
        .concat();
    svg.extend(u16::try_from(document.len())?.to_be_bytes());
    svg.extend(document);
    let font = font_with(Some((*b"SVG ", svg)))?;
    let fragment = fragment_in(font, " a", &[plain(2)], &ParagraphStyle::default())?;
    assert_eq!(fragment.glyph_ink.drawn, Some((0.0, 12.0)));
    let ink = fragment.lines[0].ink.map(|(top, bottom)| bottom - top);
    assert_eq!(ink, Some(15.0));
    Ok(())
}

#[test]
fn a_background_lies_behind_upside_down_text_without_metrics() -> Result {
    let font = FontInstance {
        matrix: FontMatrix {
            d: -1.0,
            ..FontMatrix::IDENTITY
        },
        metrics: None,
        ..font()?
    };
    let run = TextRun {
        background: Some(0),
        ..plain(1)
    };
    let fragment = fragment_in(font, "a", &[run], &ParagraphStyle::default())?;
    let heights: Vec<_> = fragment.backgrounds.iter().map(|it| it.height).collect();
    assert_eq!(heights, [10.0]);
    Ok(())
}

#[test]
fn a_link_lies_on_each_of_its_lines_without_the_line_break() -> Result {
    let link = TextRun {
        link: Some(3),
        ..plain(4)
    };
    let fragment = fragment(
        "aa\u{2028}a a",
        &[plain(1), link, plain(6)],
        &ParagraphStyle::default(),
    )?;
    let extent = |line, left, right| TextExtent {
        source: 3,
        line,
        left,
        right,
    };
    assert_eq!(fragment.links, [extent(0, 5.0, 10.0), extent(1, 0.0, 5.0)]);
    Ok(())
}

#[test]
fn the_lines_around_a_shape_stay_clear_of_it() -> Result {
    let bullet = TextRun {
        shape: Some(Shape {
            ascent: 8.4,
            height: 4.0,
            is_aligned: true,
        }),
        ..plain(3)
    };
    let fragment = fragment(
        "p\n\u{2022}a",
        &[plain(2), bullet, plain(4)],
        &ParagraphStyle::default(),
    )?;
    let extent = TextExtent {
        source: 1,
        line: 1,
        left: 0.0,
        right: 5.0,
    };
    assert_eq!(fragment.shapes, [extent]);
    assert_eq!(boxes(&fragment), [(0.0, 10.0, 8.0), (10.0, 11.0, 19.0)]);
    assert_eq!(fragment.lines[1].painted, Some((11.0, 15.0)));
    Ok(())
}

#[test]
fn a_fragment_without_text_has_no_lines() -> Result {
    let fragment = fragment("", &[], &ParagraphStyle::default())?;
    assert_eq!(fragment.lines.len(), 0);
    assert_eq!((fragment.height, fragment.advance), (0.0, 0.0));
    assert_eq!(fragment.glyph_ink.drawn, None);
    Ok(())
}

#[test]
fn a_first_word_counts_with_the_text_before_it_on_its_line() -> Result {
    let text = format!("{}aa a", "\t".repeat(13));
    let mut analysis = Analysis::new();
    Analyzer::new().analyze(&text, None, &mut analysis)?;
    let widths = |measured: MeasuredWords| {
        let style = ParagraphStyle::default();
        let words = measured.ranges(&text, &analysis);
        with_fragment(font()?, &text, &[plain(17)], &style, |input| {
            let fragment = layout(input, &mut GlyphInkCache::default());
            TextWidths::measure(input, &fragment.lines, &words, measured)
        })
    };
    let first = widths(MeasuredWords::First)?;
    assert_eq!((first.text, first.word), (336.0, 38.0));
    assert_eq!(widths(MeasuredWords::Every)?.word, 10.0);
    Ok(())
}

/// Lays out a row whose cells hold one or two letters, in columns that start at 10 and at 60 points
/// and are 20 points wide.
fn row(is_right_to_left: bool, second: CellAlignment) -> Result<LayoutFragment> {
    let style = ParagraphStyle::default();
    let run = TextRun {
        background: Some(1),
        link: Some(0),
        is_underlined: true,
        ..plain(2)
    };
    let metrics = RowMetrics {
        top_padding: 2.0,
        bottom_padding: 6.0,
        border_width: 1.0,
        is_right_to_left,
        drawing_shift: 0.5,
    };
    with_fragment(font()?, "a\u{2028}p", &[plain(3)], &style, |first| {
        with_fragment(font()?, "T ", &[run], &style, |other| {
            let mut cache = GlyphInkCache::default();
            let fragments = [layout(first, &mut cache), layout(other, &mut cache)];
            let cell = |fragment, paragraphs, range, alignment, left| RowCell {
                fragment,
                paragraphs,
                range,
                alignment,
                left,
                width: 20.0,
            };
            let start = CellAlignment::Start;
            let cells = [
                cell(&fragments[0], first.paragraphs, 0..3, start, 10.0),
                cell(&fragments[1], other.paragraphs, 4..6, second, 60.0),
            ];
            layout_row(&cells, &metrics)
        })
    })?
}

#[test]
fn the_cells_of_a_row_share_a_baseline_and_their_ink_lies_in_the_row() -> Result {
    let row = row(false, CellAlignment::Left)?;
    let line = (5.0, 10.0, 13.0);
    assert_eq!(boxes(&row), [line, (15.0, 10.0, 23.0), line]);
    assert_eq!(row.lines[2].ink, Some((1.0, 13.0)));
    assert_eq!((row.height, row.advance), (31.0, 31.0));
    assert_eq!(row.clear_ink, Some((0.0, 31.0)));
    let places: Vec<_> = row
        .lines
        .iter()
        .map(|line| (line.paragraph, line.text_start, line.y_offset))
        .collect();
    assert_eq!(places, [(0, 0, 5.0), (0, 2, 5.0), (1, 4, 5.0)]);
    Ok(())
}

#[test]
fn a_column_aligns_text_without_the_white_space_at_its_end() -> Result {
    for (is_right_to_left, alignment, first, second) in [
        (false, CellAlignment::Start, 10.0, 60.0),
        (true, CellAlignment::Start, 25.0, 75.0),
        (true, CellAlignment::Left, 25.0, 60.0),
        (false, CellAlignment::Center, 10.0, 67.5),
        (false, CellAlignment::Right, 10.0, 75.0),
    ] {
        let row = row(is_right_to_left, alignment)?;
        let lefts: Vec<_> = row.lines.iter().map(|line| line.left).collect();
        assert_eq!(lefts, [first, first, second]);
        assert_eq!(row.lines[2].x_offset, second);
        assert_eq!(row.lines[2].drawn, Some((second, second + 6.0)));
        let end = (second + 10.0).min(80.0);
        assert_eq!(
            edges(&row.backgrounds),
            [(RectangleKind::Background, [second, 5.0, end, 15.0])]
        );
        let link = TextExtent {
            source: 0,
            line: 2,
            left: second,
            right: end,
        };
        assert_eq!(row.links, [link]);
        assert_eq!(
            edges(&row.decorations(2..3, 1.0)),
            [(RectangleKind::Underline, [second, 14.0, second + 5.0, 15.0])]
        );
        assert_eq!(row.decorations(0..2, 1.0), []);
        let right = end.max(second + 6.0);
        assert_eq!(row.glyph_ink.drawn, Some((first + 1.0, right)));
    }
    Ok(())
}
