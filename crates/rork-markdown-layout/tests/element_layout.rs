//! Lays out the elements of documents in a font whose tables the tests write by hand.
//!
//! The document is 100 points wide unless a test says otherwise.

mod written_font;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use rork_markdown_core::{MathDelimiters, Parser, TextMetrics};
use rork_markdown_layout::block_text::{self, Bounds, ImageRequest, MeasuredLine};
use rork_markdown_layout::collection::Extent;
use rork_markdown_layout::content::DocumentContent;
use rork_markdown_layout::document::{
    BlockValues, DocumentLayout, DocumentStyle, ElementRequest, Fragment, FragmentMetrics, Frame,
    LayoutElements, LayoutJob, TaskReach, TouchTargets, Touchable,
};
use rork_markdown_layout::element_layout::{
    ElementHost, ElementLayouts, LaidOutElement, Simplification, TextSources,
};
use rork_markdown_layout::font_state::{self, CellPlacement, FontState, FormulaFonts};
use rork_markdown_layout::fragment::{FragmentLines, LineStart, RowMetrics};
use rork_markdown_layout::style::{
    CodeSpanStyle, FontTraits, LIST_LEVELS, LayoutStyle, LineHeight, LinkStyle, ListStyle, Padding,
    QuoteStyle, StyleFont, TextStyle,
};
use rork_markdown_layout::table::{
    AvailableTableWidth, CellMetrics, CellWidths, MeasureCells, RowWidths, TableMeasures,
    TableOptions,
};

use written_font::{Result, font_with};

/// The index of a font that no state holds, whose text every state refuses.
const MISSING: u16 = 99;

const BODY: TextStyle = TextStyle {
    font: 0,
    point_size: 10.0,
    x_height: 5.0,
    color: 0,
    line_height: LineHeight::Natural,
};

const LIST: ListStyle = ListStyle {
    indent: None,
    marker_spacing: 4.0,
    paragraph_spacing: 6.0,
    number_color: 0,
    bullet_size: None,
    task_box_size: 10.0,
};

const NO_PADDING: Padding = Padding {
    top: 0.0,
    left: 0.0,
    bottom: 0.0,
    right: 0.0,
};

const STYLE: LayoutStyle = LayoutStyle {
    body: BODY,
    quote: QuoteStyle {
        text: BODY,
        indent: 10.0,
        paragraph_spacing: 6.0,
        rule_width: 3.0,
    },
    bulleted_lists: [LIST; LIST_LEVELS],
    ordered_lists: [LIST; LIST_LEVELS],
    hidden_color: 0,
    code: BODY,
    code_line_width: None,
    thematic_break: BODY,
    headings: [BODY; 6],
    table: BODY,
    table_header: BODY,
    is_table_header_bold: false,
    code_span: CodeSpanStyle {
        font: None,
        color: None,
        background: None,
    },
    link: LinkStyle {
        color: None,
        is_underlined: false,
    },
    inline_formula_color: None,
    formula_font: None,
    formula_color: None,
    heading_padding: [NO_PADDING; 6],
    code_padding: NO_PADDING,
    formula_padding: NO_PADDING,
    thematic_break_padding: NO_PADDING,
    code_tab_interval: 20.0,
    tab_interval: 30.0,
    thematic_break_height: 2.0,
    point_length: 1.0,
};

/// The fonts of the style, which are all the one font of the state.
struct Fonts {
    state: Arc<FontState>,
    is_refused: bool,
    /// Whether the platform fails to answer.
    fails: bool,
    /// The number of runs that asked for their font.
    requests: usize,
    /// The number of formulas that asked for theirs.
    formula_requests: usize,
}

impl block_text::Host for Fonts {
    fn font(&mut self, _: u32, _: FontTraits) -> Option<StyleFont> {
        self.requests += 1;
        if self.fails {
            resume_unwind(Box::new(NoAnswer));
        }
        let index = if self.is_refused { MISSING } else { 0 };
        Some(StyleFont::with_metrics(index, 8.0, 2.0, 0.0))
    }

    fn formula_fonts(&mut self, _: u32) -> Option<FormulaFonts> {
        self.formula_requests += 1;
        None
    }

    fn image_size(&mut self, _: &ImageRequest) -> Option<(f64, f64)> {
        None
    }

    fn measure(&mut self, text: &str, font: u16) -> Option<MeasuredLine> {
        self.state.measure(text, font)
    }

    fn bullet_bounds(&mut self, _: u32) -> Bounds {
        Bounds {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 3.0,
        }
    }
}

/// The panic of a platform that fails to answer.
struct NoAnswer;

/// Answers of a platform that has no other fonts.
struct NoOtherFonts;

impl font_state::Host for NoOtherFonts {
    fn sized_font(&self, _: u16, _: f32) -> Option<u16> {
        None
    }

    fn splits_ligature(&self, _: u16, _: &[u16], _: usize) -> bool {
        false
    }
}

struct Platform {
    state: Arc<FontState>,
    style: LayoutStyle,
    fonts: Fonts,
    /// The number of styles whose text the state refuses, from the one without a simplification on.
    refused: usize,
    /// The places of the cells in tables that do not put them into their columns.
    cells: Option<Arc<[CellPlacement]>>,
}

impl Platform {
    fn new() -> Result<Self> {
        let state = FontState::new();
        state.add_font(font_with(None)?);
        let state = Arc::new(state);
        Ok(Self {
            state: Arc::clone(&state),
            style: STYLE,
            fonts: Fonts {
                state,
                is_refused: false,
                fails: false,
                requests: 0,
                formula_requests: 0,
            },
            refused: 0,
            cells: None,
        })
    }
}

/// What a test keeps for an element.
struct Shown(Option<LaidOutElement>, TouchTargets);

impl Touchable for Shown {
    fn touch_targets(&self) -> &TouchTargets {
        &self.1
    }
}

impl FragmentLines for Shown {
    fn line_starts(&self) -> impl Iterator<Item = LineStart> {
        let laid_out = self.0.as_ref();
        laid_out
            .into_iter()
            .flat_map(|laid_out| laid_out.layout.fragment.line_starts())
    }
}

impl ElementHost for Platform {
    type Fragment = Shown;

    fn sources(
        &mut self,
        _: &ElementRequest<'_>,
        simplification: Simplification,
    ) -> Option<TextSources<'_>> {
        self.fonts.is_refused = match simplification {
            Simplification::None => self.refused > 0,
            Simplification::SystemFonts => self.refused > 1,
            Simplification::PlainText => self.refused > 2,
        };
        Some(TextSources {
            fonts: &self.state,
            style: &self.style,
            code_colors: &[],
            shows_images: false,
            text: &mut self.fonts,
            layout: &NoOtherFonts,
        })
    }

    fn shows_images_in_cells(&self) -> bool {
        false
    }

    fn row_metrics(&self, _: &ElementRequest<'_>, _: &TableMeasures) -> RowMetrics {
        RowMetrics {
            top_padding: 3.0,
            bottom_padding: 4.0,
            border_width: 1.0,
            is_right_to_left: false,
            drawing_shift: 0.0,
        }
    }

    fn cell_places(
        &mut self,
        _: &ElementRequest<'_>,
        _: &TableMeasures,
    ) -> Option<Arc<[CellPlacement]>> {
        self.cells.clone()
    }

    fn fragment(
        &mut self,
        _: &ElementRequest<'_>,
        _: Option<&Arc<TableMeasures>>,
        laid_out: Option<LaidOutElement>,
        _: &FragmentMetrics,
    ) -> Shown {
        let targets = laid_out
            .as_ref()
            .map(|laid_out| TouchTargets::from_layout(&laid_out.text, &laid_out.layout));
        Shown(laid_out, targets.unwrap_or_default())
    }

    fn ends_layout(panic: &(dyn Any + Send)) -> bool {
        panic.is::<NoAnswer>()
    }
}

/// Returns a document that is not laid out.
fn document(platform: &mut Platform, markdown: &str) -> DocumentLayout<Shown> {
    let text = TextMetrics {
        point_size: 10.0,
        line_height: 10.0,
        paragraph_spacing: 6.0,
        block_spacing: 6.0,
    };
    let style = DocumentStyle {
        body: text,
        table: text,
        quoted_table: text,
        cell_left_padding: 5.0,
        cell_right_padding: 5.0,
        code: text,
        letter_height: 8.0,
        thematic_break_height: 2.0,
        text_size: 0,
        spacing: BlockValues::default(),
        padding: BlockValues::default(),
        has_background: BlockValues::default(),
        code_header_baseline: None,
        drawing_shift: 0.0,
        point_length: 1.0,
    };
    let mut parser = Parser::with_math(MathDelimiters::ALL);
    let _ = parser.push(markdown.as_bytes());
    let mut content = DocumentContent::new();
    let change = content.update(&mut parser);
    let mut layout = DocumentLayout::new(100.0, Arc::new(style));
    layout.apply(
        &content,
        &change,
        false,
        true,
        &mut ElementLayouts::new(platform),
    );
    layout
}

/// Returns the job that lays out a whole document.
fn job(platform: &mut Platform, markdown: &str) -> Result<LayoutJob> {
    let mut layout = document(platform, markdown);
    let job = layout.take_job(&mut ElementLayouts::new(platform));
    Ok(job.ok_or_else(|| format!("{markdown:?} needs no job"))?)
}

/// Lays out a whole document.
fn fragments(platform: &mut Platform, markdown: &str) -> Result<Vec<Fragment<Shown>>> {
    let job = job(platform, markdown)?;
    let results = job.run(&mut ElementLayouts::new(platform));
    let fragments = results.into_iter().flat_map(|result| result.fragments);
    Ok(fragments.collect())
}

/// Lays out a whole document and returns its only fragment.
fn fragment(platform: &mut Platform, markdown: &str) -> Result<Fragment<Shown>> {
    let mut fragments = fragments(platform, markdown)?.into_iter();
    let first = fragments.next().ok_or("the document has no element")?;
    assert!(fragments.next().is_none(), "{markdown:?} has two elements");
    Ok(first)
}

/// Returns the top and the text start of each line of a fragment.
fn lines(fragment: &Fragment<Shown>) -> Vec<(f64, u32)> {
    let starts = fragment.value.iter().flat_map(Shown::line_starts);
    starts.map(|line| (line.top, line.text_start)).collect()
}

#[test]
fn an_element_has_the_sizes_of_its_lines() -> Result {
    let fragment = fragment(&mut Platform::new()?, "ap aaaaaaaaaaaaaaaaaaa T")?;
    assert_eq!(lines(&fragment), [(0.0, 0), (10.0, 3), (20.0, 23)]);
    assert_eq!(
        fragment.metrics,
        FragmentMetrics {
            height: 32.0,
            advance: 32.0,
            leading_spacing: 0.0,
            ink: Some((3.0, 30.0)),
            clear_ink: Some((3.0, 30.0)),
            can_overflow: true,
            first_baseline: Some(8.0),
            extent: Some(Extent {
                left: 0.0,
                right: 95.0,
            }),
            is_wide: false,
            open_formulas: Box::default(),
        }
    );
    Ok(())
}

#[test]
fn a_platform_that_fails_to_answer_gets_no_further_question() -> Result {
    for (markdown, fails_in_job) in [
        ("Text", true),
        ("| a |\n| - |\n| b |", true),
        ("1. ```\n   code", false),
    ] {
        let mut platform = Platform::new()?;
        platform.fonts.fails = !fails_in_job;
        let layout = catch_unwind(AssertUnwindSafe(|| {
            let job = job(&mut platform, markdown).ok()?;
            platform.fonts.fails = true;
            Some(job.run(&mut ElementLayouts::new(&mut platform)))
        }));
        let panic = layout.err().ok_or("the layout goes on")?;
        assert!(panic.is::<NoAnswer>(), "{markdown:?}");
        assert_eq!(platform.fonts.requests, 1, "{markdown:?}");
    }
    Ok(())
}

#[test]
fn text_that_the_state_refuses_takes_the_first_simpler_style_that_it_accepts() -> Result {
    let styles = [
        Some(Simplification::None),
        Some(Simplification::SystemFonts),
        Some(Simplification::PlainText),
        None,
    ];
    for markdown in ["a", "- a", "|a|\n|-|\n|p|\n", "```\na\n```"] {
        for (refused, expected) in styles.into_iter().enumerate() {
            let mut platform = Platform {
                refused,
                ..Platform::new()?
            };
            for fragment in fragments(&mut platform, markdown)? {
                let laid_out = fragment.value.as_ref().and_then(|shown| shown.0.as_ref());
                let shown = laid_out.map(|laid_out| laid_out.simplification);
                assert_eq!(shown, expected, "{markdown:?} after {refused} styles");
                let is_empty = fragment.metrics.height == 0.0;
                assert_eq!(is_empty, expected.is_none(), "{markdown:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn quote_rules_and_the_rule_of_a_thematic_break_count_as_ink() -> Result {
    let mut platform = Platform::new()?;
    let quote = fragment(&mut platform, "> a\\\n> a")?;
    assert_eq!(quote.metrics.ink, Some((0.0, 20.0)));
    platform.style.quote.rule_width = 0.0;
    let quote = fragment(&mut platform, "> a\\\n> a")?;
    assert_eq!(quote.metrics.ink, Some((3.0, 18.0)));
    platform.style.thematic_break_height = 20.0;
    let rule = fragment(&mut platform, "---\n")?;
    assert_eq!(rule.metrics.ink, Some((-5.0, 15.0)));
    Ok(())
}

#[test]
fn lines_of_code_wrap_only_at_the_width_that_the_style_gives_them() -> Result {
    let code = "```\naaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n```\n";
    let mut platform = Platform::new()?;
    assert_eq!(lines(&fragment(&mut platform, code)?).len(), 2);
    platform.style.code_line_width = Some(1000.0);
    assert_eq!(lines(&fragment(&mut platform, code)?).len(), 1);
    assert_eq!(lines(&fragment(&mut platform, &"a".repeat(30))?).len(), 2);
    Ok(())
}

#[test]
fn an_open_formula_that_shows_its_source_is_named_by_its_start() -> Result {
    let mut platform = Platform::new()?;
    for (markdown, expected) in [
        ("$$\na", &[0][..]),
        ("$$\na\n$$\n", &[]),
        ("|\u{1f9ed}|T|\n|-|-|\n|$a$|\\(T", &[18]),
    ] {
        let fragments = fragments(&mut platform, markdown)?;
        let last = fragments.last().ok_or("the document has no element")?;
        assert_eq!(&*last.metrics.open_formulas, expected, "{markdown:?}");
    }
    Ok(())
}

#[test]
fn a_formula_asks_for_its_fonts_only_while_the_text_keeps_its_style() -> Result {
    let mut platform = Platform {
        refused: 2,
        ..Platform::new()?
    };
    let fragment = fragment(&mut platform, "$a$")?;
    let laid_out = fragment.value.and_then(|shown| shown.0);
    let laid_out = laid_out.ok_or("the state refuses the text")?;
    assert_eq!(laid_out.simplification, Simplification::PlainText);
    assert_eq!(platform.fonts.formula_requests, 1);
    Ok(())
}

#[test]
fn a_row_keeps_the_lines_that_it_was_measured_on() -> Result {
    let markdown = "|a|p|\n|-|-|\n|aa|T|\n";
    let mut platform = Platform::new()?;
    let rows = fragments(&mut platform, markdown)?;
    let starts: Vec<_> = rows.iter().map(lines).collect();
    assert_eq!(starts, [[(3.0, 0), (3.0, 2)], [(5.0, 0), (5.0, 3)]]);
    let heights: Vec<_> = rows.iter().map(|row| row.metrics.height).collect();
    assert_eq!(heights, [17.0, 19.0]);
    assert_eq!(platform.fonts.requests, 2);

    let mut platform = Platform {
        refused: 1,
        ..Platform::new()?
    };
    let _ = fragments(&mut platform, markdown)?;
    assert_eq!(platform.fonts.requests, 8, "rows in a simpler style");
    Ok(())
}

/// Gives every cell the widths of a text of 10 points.
struct SameWidths;

impl MeasureCells for SameWidths {
    fn row(&mut self, _: usize) -> Option<RowWidths> {
        Some(RowWidths {
            cells: vec![self.cell(0, 0)?],
            direction: None,
        })
    }

    fn cell(&mut self, _: usize, column: usize) -> Option<CellWidths> {
        Some(CellWidths {
            column,
            text: 10.0,
            word: 10.0,
            piece: 0.0,
        })
    }

    fn should_continue(&mut self) -> bool {
        true
    }
}

#[test]
fn estimated_columns_narrower_than_2_em_have_room_only_for_text_on_one_line() -> Result {
    let mut platform = Platform::new()?;
    let job = job(&mut platform, "|aa|\n|-|\n|a|\n|aa aa aa|\n")?;
    let block = job.blocks().first().ok_or("the job has no block")?;
    let results = job.run(&mut ElementLayouts::new(&mut platform));
    let fragments = results.into_iter().flat_map(|result| result.fragments);
    let elements: Vec<_> = fragments.map(|fragment| fragment.element).collect();
    let rows: Vec<_> = elements.iter().map(Arc::as_ref).collect();
    let options = TableOptions {
        earlier: None,
        changed_rows: None,
        room: AvailableTableWidth {
            left: 0.0,
            right: 100.0,
            direction: None,
        },
        metrics: CellMetrics {
            point_size: 10.0,
            ..CellMetrics::default()
        },
        longest_row: None,
        shown_rows: None,
    };
    let table = TableMeasures::new(&rows, &options, &mut SameWidths).ok_or("no columns")?;
    let row = |index| ElementRequest {
        block,
        index,
        element: &elements[index],
    };

    platform.fonts.requests = 0;
    let mut layouts = ElementLayouts::new(&mut platform);
    assert!(layouts.has_room(&row(1), &table));
    let (_, placed) = layouts.row(&row(1), &table, 0.0);
    assert_eq!(placed.line_starts().count(), 1);
    assert!(!layouts.has_room(&row(2), &table));
    assert_eq!(platform.fonts.requests, 2, "a row takes the lines that fit");

    let place = CellPlacement {
        left: 7.0,
        width: 30.0,
        text_width: f64::INFINITY,
    };
    platform.cells = Some([place].into());
    let mut layouts = ElementLayouts::new(&mut platform);
    assert!(layouts.has_room(&row(2), &table));
    let (_, placed) = layouts.row(&row(2), &table, 0.0);
    assert_eq!(placed.line_starts().count(), 2);
    let cells = placed.0.ok_or("the row is refused")?.cells;
    assert_eq!(&*cells, [place]);
    Ok(())
}

/// The letters and the spaces are 5 points wide. The text of an item starts 19 points from its edge,
/// 4 points after a box of 10 points.
#[test]
fn a_document_finds_the_links_and_the_boxes_in_its_text() -> Result {
    let mut platform = Platform::new()?;
    let markdown = "- [ ] a [aaa aaaaaaaaaaaaaaa](/a\\_b)\n- [x] \u{5D0}\n";
    let mut layout = document(&mut platform, markdown);
    let mut elements = ElementLayouts::new(&mut platform);
    let job = layout.take_job(&mut elements).ok_or("no job")?;
    let generation = job.generation();
    layout.install(job.run(&mut elements), generation, &mut elements);

    let link = layout.link_at(35.0, 5.0, 0.0, &[]).ok_or("no link")?;
    assert_eq!(link.destination, "/a_b");
    let frames = [(29.0, 0.0, 49.0), (19.0, 10.0, 94.0)];
    let frames = frames.map(|(left, top, right)| Frame {
        left,
        top,
        right,
        bottom: top + 10.0,
    });
    assert_eq!(link.frames, frames);
    assert_eq!(layout.link_at(28.0, 5.0, 0.0, &[]), None);
    assert_eq!(layout.link_at(18.0, 15.0, 0.0, &[]), None);

    let reach = TaskReach {
        shortest_side: 20.0,
        ..TaskReach::default()
    };
    let open = layout.task_box_at(10.0, 5.0, &reach, &[]).ok_or("no box")?;
    assert_eq!(
        (open.task_box.marker_start, open.task_box.is_checked),
        (2, false)
    );
    assert_eq!((open.frame.left, open.frame.right), (5.0, 15.0));
    assert_eq!((open.frame.top, open.frame.bottom), (1.0, 11.0));
    let last = layout.fragments(0.0..100.0).last().ok_or("no item")?.top;
    let done = layout
        .task_box_at(90.0, last + 5.0, &reach, &[])
        .ok_or("no box")?;
    let marker = markdown.find("[x]").ok_or("no marker")?;
    assert_eq!(usize::try_from(done.task_box.marker_start)?, marker);
    assert!(done.task_box.is_checked && done.task_box.is_right_to_left);
    assert_eq!((done.frame.left, done.frame.right), (85.0, 95.0));
    assert_eq!(done.task_box.text_edge, 81.0);
    Ok(())
}

#[test]
fn a_task_reacts_on_all_of_its_box_and_not_on_ink_above_a_line() -> Result {
    let mut platform = Platform::new()?;
    let mut layout = document(&mut platform, "- [ ] a\n\nT\n");
    let mut elements = ElementLayouts::new(&mut platform);
    let job = layout.take_job(&mut elements).ok_or("no job")?;
    let generation = job.generation();
    layout.install(job.run(&mut elements), generation, &mut elements);
    let below = layout.fragments(0.0..100.0).last().ok_or("no text")?.top;

    let small = TaskReach::default();
    assert!(layout.task_box_at(10.0, 10.9, &small, &[]).is_some());
    assert!(layout.task_box_at(10.0, 11.0, &small, &[]).is_none());
    let large = TaskReach {
        shortest_side: 40.0,
        past_left: 40.0,
        past_right: 0.0,
    };
    let at = |x, y| layout.task_box_at(x, y, &large, &[]).is_some();
    assert!(at(2.0, below - 4.1) && !at(2.0, below - 4.0));
    assert!(at(-1.0, below - 4.0));

    let mut layout = document(&mut platform, "- [ ] a\n\naaa\n");
    let mut elements = ElementLayouts::new(&mut platform);
    let job = layout.take_job(&mut elements).ok_or("no job")?;
    let generation = job.generation();
    layout.install(job.run(&mut elements), generation, &mut elements);
    let below = layout.fragments(0.0..100.0).last().ok_or("no text")?.top;
    assert_eq!(below, 10.0);
    assert!(layout.task_box_at(10.0, 10.5, &small, &[]).is_some());
    Ok(())
}
