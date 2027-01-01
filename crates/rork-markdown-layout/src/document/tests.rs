mod line;
mod lines;
mod next;
mod received;
mod samples;
mod touch;

use std::sync::Arc;

use rork_markdown_core::{MathDelimiters, Parser, TextCounts, TextMetrics};

use super::anchor::whole_shift;
use super::block::whole_share;
use super::{
    BlockLayoutResult, BlockPlace, BlockValues, CardInsets, CodeEvent, CodeViewKind,
    DocumentLayout, DocumentLayoutChange, DocumentStyle, Fragment, FragmentId, FragmentMetrics,
    Host, KeptFragments, TextElement, TextPosition, TextSelection,
};
use crate::block_text::ImageRequest;
use crate::collection::Extent;
use crate::content::{DocumentContent, DocumentContentChange};
use crate::fragment::{FragmentLines, LineStart};
use crate::script_sample::SampledScript;
use crate::table::TableColumns;

const LINE_HEIGHT: f64 = 20.0;
const SPACING: f64 = 10.0;

/// Selects text of one fragment.
fn selection_of(fragment: FragmentId) -> TextSelection {
    let place = TextPosition {
        fragment,
        offset: 0,
    };
    (place..place).into()
}

/// The lines of a fragment.
#[derive(Clone, Debug, Default)]
struct Lines(Vec<LineStart>);

impl Lines {
    /// Breaks a text of letters that are 8 wide.
    fn of(length: usize, width: f64, line_height: f64) -> Self {
        let line_of = |letter: u32| (f64::from(letter) * 8.0 / width).floor();
        let letters = 0..u32::try_from(length).unwrap_or(u32::MAX);
        let starts = letters.filter(|&letter| letter == 0 || line_of(letter) > line_of(letter - 1));
        let lines = starts.map(|letter| LineStart {
            top: line_of(letter) * line_height,
            text_start: letter,
        });
        Self(lines.collect())
    }

    fn height(&self, line_height: f64) -> f64 {
        let lines = self.0.iter().filter(|line| line.top < 1_000.0);
        lines.fold(line_height, |height, line| {
            height.max(line.top + line_height)
        })
    }
}

impl FragmentLines for Lines {
    fn line_starts(&self) -> impl Iterator<Item = LineStart> {
        self.0.iter().copied()
    }
}

struct App {
    view: Option<CodeViewKind>,
    /// The size of every image, or `None` to show its alternative text.
    image: Option<(f64, f64)>,
    line_height: f64,
    /// Returns the lines of every table row at a width.
    row_lines: Option<fn(f64) -> Lines>,
    /// Whether fragments say where their lines start.
    has_lines: bool,
    /// How many more questions a layout asks before the app stops it.
    time: usize,
    /// The columns of every table row that the app laid out.
    row_columns: Vec<TableColumns>,
    /// The scripts whose sentences the document asked for.
    sampled: Vec<SampledScript>,
}

impl Host for App {
    fn card_insets(
        &mut self,
        element: &Arc<TextElement>,
        _: &Arc<DocumentStyle>,
        _: f64,
    ) -> Vec<f64> {
        element.card_containers.iter().map(|_| 24.0).collect()
    }

    fn image_size(&mut self, _: &Arc<TextElement>, _: &ImageRequest, _: u32) -> Option<(f64, f64)> {
        self.image
    }

    fn has_code_views(&self) -> bool {
        self.view.is_some()
    }

    fn code_view(&mut self, language: Option<&str>) -> Option<CodeViewKind> {
        self.view.filter(|_| language != Some("text"))
    }
}

/// A document whose fragments have the heights that a test chooses.
struct Page {
    parser: Parser,
    content: DocumentContent,
    layout: DocumentLayout<Lines>,
    app: App,
}

impl Page {
    fn new() -> Self {
        let text = TextMetrics {
            point_size: 16.0,
            line_height: LINE_HEIGHT,
            paragraph_spacing: SPACING,
            block_spacing: SPACING,
        };
        let style = DocumentStyle {
            body: text,
            table: text,
            quoted_table: text,
            cell_left_padding: 8.0,
            cell_right_padding: 8.0,
            code: text,
            letter_height: 12.0,
            thematic_break_height: 1.0,
            text_size: 0,
            spacing: BlockValues {
                headings: [SPACING; 6],
                code: SPACING,
                math: SPACING,
                table: SPACING,
                thematic_break: SPACING,
                other: SPACING,
            },
            padding: BlockValues::default(),
            has_background: BlockValues::default(),
            code_header_baseline: Some(17.0),
            drawing_shift: 0.5,
            point_length: 1.0,
        };
        Self {
            parser: Parser::with_math(MathDelimiters::ALL),
            content: DocumentContent::new(),
            layout: DocumentLayout::new(300.0, Arc::new(style)),
            app: App {
                view: None,
                image: None,
                line_height: LINE_HEIGHT,
                row_lines: None,
                has_lines: true,
                time: 0,
                row_columns: Vec::new(),
                sampled: Vec::new(),
            },
        }
    }

    fn of(text: &str) -> Self {
        let mut page = Self::new();
        page.push(text);
        page
    }

    fn set_width(&mut self, width: f64, kept: KeptFragments) -> DocumentLayoutChange {
        let style = Arc::clone(&self.layout.style);
        self.layout
            .set_width_and_style(width, style, kept, &mut self.app)
    }

    /// Shows the document in a style that differs from the one before.
    fn change_style(
        &mut self,
        kept: KeptFragments,
        change: impl FnOnce(&mut DocumentStyle),
    ) -> DocumentLayoutChange {
        let mut style = DocumentStyle::clone(&self.layout.style);
        change(&mut style);
        let width = self.layout.width();
        self.layout
            .set_width_and_style(width, Arc::new(style), kept, &mut self.app)
    }

    fn push(&mut self, text: &str) -> DocumentLayoutChange {
        let _ = self.parser.push(text.as_bytes());
        self.update(false)
    }

    /// Shows other text in place of the text so far without saying so.
    fn replace(&mut self, text: &str) -> DocumentLayoutChange {
        self.parser = Parser::with_math(MathDelimiters::ALL);
        self.push(text)
    }

    fn update(&mut self, is_complete: bool) -> DocumentLayoutChange {
        let change = self.content.update(&mut self.parser);
        self.layout
            .apply(&self.content, &change, false, is_complete, &mut self.app)
    }

    /// Lays out every element of a block with the same sizes.
    fn install(&mut self, index: usize, metrics: &FragmentMetrics) -> DocumentLayoutChange {
        let result = self.result(index, metrics);
        let generation = self.layout.generation();
        self.layout.install(vec![result], generation, &mut self.app)
    }

    fn result(&self, index: usize, metrics: &FragmentMetrics) -> BlockLayoutResult<Lines> {
        let block = &self.layout.blocks[index];
        let elements = block.elements.items().iter();
        BlockLayoutResult {
            block: block.id,
            version: block.version,
            revision: block.revision,
            earlier_revision: block.shown_revision,
            first: 0,
            fragments: elements
                .map(|element| Fragment {
                    element: Arc::clone(element),
                    metrics: metrics.clone(),
                    value: Some(Lines::default()),
                })
                .collect(),
            table: None,
            card_insets: CardInsets::default(),
            keeps_fragments_after: false,
            is_complete: true,
            sample: None,
        }
    }

    fn install_all(&mut self) {
        for index in 0..self.layout.blocks.len() {
            self.install(index, &height(LINE_HEIGHT));
        }
    }

    fn blocks(&self) -> Vec<BlockPlace> {
        self.layout.blocks().collect()
    }

    fn tops(&self) -> Vec<f64> {
        self.layout.blocks().map(|block| block.top).collect()
    }
}

fn height(height: f64) -> FragmentMetrics {
    FragmentMetrics {
        height,
        advance: height,
        ink: Some((2.0, height - 2.0)),
        clear_ink: Some((2.0, height - 2.0)),
        can_overflow: true,
        first_baseline: Some(15.0),
        ..FragmentMetrics::default()
    }
}

#[track_caller]
fn assert_near(value: f64, expected: f64) {
    assert!((value - expected).abs() < 1e-9, "{value} is not {expected}");
}

#[test]
fn a_highlighter_gets_the_lines_that_have_ended() {
    let lines = |page: &Page, count| -> Vec<String> {
        let lines = page.layout.first_lines(page.layout.blocks[0].id, count);
        let lines = lines.unwrap().lines();
        lines
            .iter()
            .map(|line| String::from_utf16_lossy(line))
            .collect()
    };
    let count = |page: &Page| page.layout.ended_line_count(page.layout.blocks[0].id);
    let mut page = Page::of("```swift\n");
    assert_eq!(count(&page), Some(0));
    page.push("let a = 1\nlet");
    assert_eq!(count(&page), Some(1));
    assert_eq!(lines(&page, 1), ["let a = 1"]);
    let _ = page.parser.finish();
    page.update(true);
    assert_eq!(count(&page), Some(2));
    assert_eq!(lines(&page, 2), ["let a = 1", "let"]);

    let mut page = Page::of(&format!("```\n{}", "a\n".repeat(40)));
    assert_eq!(count(&page), Some(40));
    assert_eq!(lines(&page, 33).len(), 33);
    page.push("```\n\nText");
    assert_eq!(count(&page), Some(40));
    assert_eq!(page.layout.ended_line_count(page.layout.blocks[1].id), None);
}

#[test]
fn text_that_waits_for_its_layout_takes_the_width_when_it_wraps() {
    let mut page = Page::of("One\n\nTwo\n");
    let lines = Extent {
        left: 0.0,
        right: 30.0,
    };
    let metrics = FragmentMetrics {
        extent: Some(lines),
        ..height(LINE_HEIGHT)
    };
    page.install(0, &metrics);
    assert_eq!(page.layout.extent(), Some(lines));
    page.layout.blocks[1].set_estimate(LINE_HEIGHT + SPACING);
    assert_eq!(page.layout.extent(), Some(lines));
    page.layout.blocks[1].set_estimate(2.0 * LINE_HEIGHT);
    assert_eq!(page.layout.extent(), None);
    page.install(1, &metrics);
    assert_eq!(page.layout.extent(), Some(lines));
    page.set_width(200.0, KeptFragments::All);
    assert_eq!(page.layout.extent(), None);
    page.install(0, &metrics);
    page.install(1, &metrics);
    assert_eq!(page.layout.extent(), Some(lines));
    page.layout
        .wait_for_blocks(TextCounts::default(), &mut page.app);
    assert_eq!(page.layout.extent(), None);
}

#[test]
fn blocks_with_a_background_take_the_width_before_their_first_layout_too() {
    let mut page = Page::of("One\n\n```\ntwo\n```\n");
    let lines = Extent {
        left: 0.0,
        right: 30.0,
    };
    let metrics = FragmentMetrics {
        extent: Some(lines),
        ..height(LINE_HEIGHT)
    };
    page.install(0, &metrics);
    page.layout.blocks[1].set_estimate(LINE_HEIGHT);
    assert_eq!(page.layout.extent(), None);

    let mut page = Page::of("# One\n\nTwo\n");
    page.install(0, &metrics);
    page.install(1, &metrics);
    assert_eq!(page.layout.extent(), Some(lines));
    page.change_style(KeptFragments::All, |style| {
        style.has_background.headings[0] = true;
    });
    page.install(0, &metrics);
    page.install(1, &metrics);
    assert_eq!(page.layout.extent(), None);
}

#[test]
fn the_text_at_the_anchor_stays_while_blocks_above_it_get_their_heights() {
    let mut page = Page::of("One\n\nTwo\n\nThree\n\nFour\n");
    page.install(2, &height(50.0));
    let anchor = page.tops()[2] + 5.0;
    page.layout.set_visible_area(anchor, 100.0);
    let earlier_height = page.layout.height();
    let growth = 77.0 - page.blocks()[0].height;
    let change = page.install(0, &height(77.0));
    assert_near(page.layout.anchor(), page.tops()[2] + 5.0);
    assert_eq!(change.anchor_shift, Some(growth));
    assert_eq!(change.earlier_height, Some(earlier_height));
    assert_near(page.layout.pixel_origin(), growth);
}

#[test]
fn a_streamed_text_places_its_blocks_as_the_whole_text_does() {
    let text = "Before\n\n1. One\n   ```\n   code\n   ```\n   below\n2. Two\n\n| a | b |\n|---|---|\n\
                | c | d |\n\n> Quote\n>\n> | e |\n> |---|\n\nAfter\n";
    let mut whole = Page::of(text);
    whole.install_all();
    let mut streamed = Page::new();
    for character in text.chars() {
        streamed.push(character.encode_utf8(&mut [0; 4]));
        streamed.install_all();
    }
    assert_eq!(streamed.tops(), whole.tops());
    assert_near(streamed.layout.height(), whole.layout.height());
}

#[test]
fn a_new_width_keeps_the_anchor_at_the_same_part_of_its_element() {
    let mut page = Page::new();
    page.push(&format!("Above\n\n{}\n\nBelow\n", "word ".repeat(100)));
    page.install(0, &height(LINE_HEIGHT));
    page.install(1, &height(400.0));
    page.layout.did_draw();
    page.layout.set_visible_area(page.tops()[1] + 100.0, 300.0);
    page.set_width(150.0, KeptFragments::SelectedOrLong);
    let block = page.blocks()[1];
    assert!(block.height > 700.0, "{block:?}");
    let quarter = (block.top + block.height / 4.0).round();
    assert_near(page.layout.anchor(), quarter);
    page.install(0, &height(60.0));
    page.install(1, &height(1_000.0));
    assert_near(page.layout.anchor(), page.tops()[1] + 250.0);
}

#[test]
fn an_anchor_half_a_point_from_its_place_moves_there_once() {
    let shift = whole_shift(0.5, -10.0..11.0);
    assert_near(shift, 1.0);
    assert_near(whole_shift(0.5 - shift, -11.0..10.0), 0.0);
}

#[test]
fn the_last_estimated_element_ends_at_the_bottom_of_its_block() {
    assert_near(whole_share(29.0, 50.0, 50.0), 29.0);
}

#[test]
fn the_blocks_of_an_awaited_text_have_its_estimated_height() {
    let text = "# Title\n\nSome words\n\n- One\n- Two\n\n```\ncode\n```\n";
    let mut page = Page::new();
    let counts = TextCounts::from_bytes(text.as_bytes());
    page.layout.wait_for_blocks(counts, &mut page.app);
    let height = page.layout.height();
    assert!(height > 0.0);
    page.push(text);
    assert_eq!(page.blocks().len(), 4);
    assert_near(page.layout.height(), height);
}

#[test]
fn an_image_adds_to_an_estimated_height_only_with_a_positive_and_finite_size() {
    let height = |image| {
        let mut page = Page::new();
        page.app.image = image;
        page.push("![Rain](rain.png)\n");
        page.layout.height()
    };
    let without_size = height(None);
    assert_near(
        height(Some((40.0, LINE_HEIGHT + 30.0))),
        without_size + 30.0,
    );
    for (width, height_of_box) in [(40.0, f64::INFINITY), (f64::NAN, 50.0), (0.0, 50.0)] {
        assert_near(height(Some((width, height_of_box))), without_size);
    }
}

/// The reader reads on below a box that is partly out of view, and can scroll before it changes.
#[test]
fn the_text_below_a_box_across_the_anchor_stays_when_the_box_changes() {
    let mut page = Page::of("One\n\n![](image)\n\nTwo\n");
    page.install(0, &height(LINE_HEIGHT));
    page.install(2, &height(LINE_HEIGHT));
    let install_image = |page: &mut Page, box_height: f64| {
        let mut result = page.result(1, &height(box_height));
        result.fragments[0].value = Some(Lines::of(1, 300.0, box_height));
        let generation = page.layout.generation();
        page.layout.install(vec![result], generation, &mut page.app)
    };
    install_image(&mut page, 200.0);
    for new_height in [900.0, 20.0] {
        page.layout.set_visible_area(page.tops()[2] - 50.0, 300.0);
        page.layout.images_changed(None, &mut page.app);
        page.layout
            .set_visible_area(page.layout.anchor() + 10.0, 300.0);
        install_image(&mut page, new_height);
        assert_near(page.blocks()[1].height, new_height);
        assert_near(page.tops()[2] - page.layout.anchor(), 40.0);
    }
}

#[test]
fn ink_below_a_line_moves_the_next_block_down_by_whole_points() {
    let mut page = Page::of("One\n\nTwo\n");
    let reaches = |bottom: f64| FragmentMetrics {
        ink: Some((2.0, bottom)),
        clear_ink: Some((2.0, bottom)),
        ..height(LINE_HEIGHT)
    };
    page.install_all();
    assert_eq!(page.tops(), [0.0, 30.0]);
    page.replace("One.\n\nTwo\n");
    page.install(0, &reaches(32.0));
    assert_eq!(page.tops(), [0.0, 30.0]);
    page.replace("One\n\nTwo\n");
    page.install(0, &reaches(34.7));
    assert_eq!(page.tops(), [0.0, 33.0]);
}

#[test]
fn room_below_ink_moves_the_next_block_down_but_does_not_make_the_document_higher() {
    let mut page = Page::of("One\n\nTwo\n");
    page.install_all();
    let document_height = page.layout.height();
    let with_room = FragmentMetrics {
        clear_ink: Some((2.0, 34.7)),
        ..height(LINE_HEIGHT)
    };
    page.replace("One\n\nTwo.\n");
    page.install(1, &with_room);
    assert_eq!(page.layout.height(), document_height);
    page.replace("One.\n\nTwo.\n");
    page.install(0, &with_room);
    assert_eq!(page.tops(), [0.0, 33.0]);
}

#[test]
fn markers_share_the_baseline_of_the_card_beside_them() {
    let mut page = Page::of("1. ```swift\n   code\n   ```\n");
    page.install_all();
    let [marker, card] = page.blocks()[..] else {
        panic!("The list has a part for its marker and one for its code.");
    };
    let fragments: Vec<_> = page.layout.fragments(0.0..100.0).collect();
    assert_near(fragments[0].top + 15.0, card.top - card.top_padding + 17.0);
    assert_near(marker.top, card.top - card.top_padding);
}

#[test]
fn a_space_between_blocks_has_only_the_neighbors_around_it() {
    let mut page = Page::of("One\n\nTwo\n\nThree\n\nFour\n");
    page.install_all();
    let blocks = page.blocks();
    let space = blocks[1].top + blocks[1].height + 1.0..blocks[2].top - 1.0;
    let around = |neighbors| -> Vec<_> {
        let blocks = page.layout.blocks_around(space.clone(), neighbors);
        blocks.collect()
    };
    assert_eq!(around(0), []);
    assert_eq!(around(1), blocks[1..3]);
    assert_eq!(around(usize::MAX), blocks);
}

#[test]
fn a_block_without_height_counts_with_its_padding() {
    let mut page = Page::of("One\n\n");
    page.change_style(KeptFragments::None, |style| {
        style.padding.code.top = 6.0;
    });
    page.install_all();
    page.push("```\nTwo\n```\n");
    let code = page.blocks()[1];
    assert_eq!((code.height, code.top), (0.0, page.layout.height()));
    let blocks_above = |height: f64| page.layout.blocks_in(0.0..height).count();
    assert_eq!(blocks_above(code.top - 5.0), 2);
    assert_eq!(blocks_above(code.top - 7.0), 1);
}

#[test]
fn a_block_has_no_fragments_until_it_is_laid_out() {
    let mut page = Page::of("One\n\n- Two\n- Three\n\nFour\n");
    let list = page.blocks()[1].id;
    assert_eq!(page.layout.fragments_of(list).count(), 0);
    page.install(1, &height(LINE_HEIGHT));
    let fragments: Vec<_> = page.layout.fragments_of(list).collect();
    assert_eq!(fragments.len(), 2);
    assert!(fragments[0].top < fragments[1].top);
    assert_eq!(page.layout.fragments_of(u64::MAX).count(), 0);
}

#[test]
fn an_open_formula_that_showed_its_source_keeps_it_once_it_closes() {
    let mut page = Page::of("$a$ $b");
    let metrics = FragmentMetrics {
        open_formulas: Box::from([4]),
        ..height(LINE_HEIGHT)
    };
    page.install(0, &metrics);
    page.push("$ c");
    let job = page.layout.take_job(&mut page.app);
    let source_formulas = job.map(|job| job.blocks()[0].source_formulas.to_vec());
    assert_eq!(source_formulas, Some(vec![4]));
}

#[test]
fn results_for_an_earlier_text_or_width_change_nothing() {
    let mut page = Page::of("- One\n- Two\n");
    let earlier = page.result(0, &height(90.0));
    let generation = page.layout.generation();
    page.push("- Three\n");
    page.install(0, &height(LINE_HEIGHT));
    let places = page.blocks();
    page.layout
        .install(vec![earlier], generation, &mut page.app);
    assert_eq!(page.blocks(), places);
    let earlier = page.result(0, &height(90.0));
    page.set_width(200.0, KeptFragments::All);
    let places = page.blocks();
    page.layout
        .install(vec![earlier], generation, &mut page.app);
    assert_eq!(page.blocks(), places);
    assert!(!page.layout.take_dropped().is_empty());
}

#[test]
fn a_text_in_place_of_another_keeps_the_blocks_around_a_part_that_is_gone() {
    let mut page = Page::of("- One\n  ```\n  code\n  ```\n\nTwo\n");
    page.install_all();
    let [_, _, last] = page.blocks()[..] else {
        panic!("The list has a part for its text and one for its code.");
    };
    page.replace("- One\n\nTwo\n");
    let blocks = page.blocks();
    assert_eq!(blocks.len(), 2);
    assert_eq!((blocks[1].id, blocks[1].version), (last.id, last.version));
    assert_eq!(blocks[1].fragment_count, 1);
    assert_near(blocks[1].top, 30.0);
}

#[test]
fn a_view_of_an_app_shows_closed_code_until_its_text_changes() {
    let mut page = Page::new();
    page.app.view = Some(CodeViewKind::WhenClosed);
    page.push("```swift\na\n```\n");
    assert_eq!(page.layout.take_events(), []);
    page.push("\nText\n");
    let events = page.layout.take_events();
    let [CodeEvent::ViewAdded { block, serial, .. }] = events[..] else {
        panic!("The block below the code closes it: {events:?}");
    };
    page.install_all();
    page.layout.view_is_ready(block, serial);
    assert!(page.blocks()[0].card.is_some());
    let first = page.layout.element_beside(None, true);
    let below = page.blocks()[1].id;
    assert_eq!(first.map(|first| first.block), Some(below));
    page.layout
        .set_view_heights(&[(block, 64.0)], &mut page.app);
    let code = page.blocks()[0];
    assert_eq!(
        (code.height, code.card, code.fragment_count),
        (64.0, None, 0)
    );
    page.replace("```swift\nb\n");
    assert_eq!(
        page.layout.take_events(),
        [CodeEvent::ViewRemoved { block, serial }]
    );
    assert!(page.blocks()[0].card.is_some());
}

/// The content of a view can change, for example when a reader opens a part of a chart.
#[test]
fn another_height_of_a_view_drops_its_heights_at_other_widths() {
    let mut page = Page::new();
    page.app.view = Some(CodeViewKind::WhenClosed);
    page.push("```swift\na\n```\n\nText\n");
    let block = page.blocks()[0].id;
    let width = page.layout.width();
    let mut heights = Vec::new();
    for (width, height) in [
        (width, 64.0),
        (200.0, 80.0),
        (width, 64.0),
        (200.0, 80.0),
        (width, 90.0),
    ] {
        page.set_width(width, KeptFragments::All);
        let place = page.layout.card_place(block, &mut page.app);
        heights.push(place.is_some_and(|place| place.needs_height));
        page.layout
            .set_view_heights(&[(block, height)], &mut page.app);
    }
    page.set_width(200.0, KeptFragments::All);
    let place = page.layout.card_place(block, &mut page.app);
    heights.push(place.is_some_and(|place| place.needs_height));
    assert_eq!(heights, [true, true, false, false, false, true]);
}

#[test]
fn a_view_stays_when_a_checked_task_leaves_its_code_alone() {
    let mut page = Page::new();
    page.app.view = Some(CodeViewKind::WhenClosed);
    page.push("- [ ] Pack\n  ```md\n  - [ ] Coat\n  ```\n- [ ] Leave\n");
    let events = page.layout.take_events();
    let [CodeEvent::ViewAdded { block, serial, .. }] = events[..] else {
        panic!("The item below the code closes it: {events:?}");
    };
    page.layout.wait_for_edit();
    page.replace("- [x] Pack\n  ```md\n  - [ ] Coat\n  ```\n- [ ] Leave\n");
    assert_eq!(page.layout.take_events(), []);
    page.layout.wait_for_edit();
    page.replace("- [x] Pack\n  ```md\n  - [x] Coat\n  ```\n- [ ] Leave\n");
    let events = page.layout.take_events();
    assert_eq!(
        events.first(),
        Some(&CodeEvent::ViewRemoved { block, serial })
    );
    assert!(matches!(
        events.last(),
        Some(CodeEvent::ViewAdded { serial: next, .. }) if *next != serial
    ));
}

#[test]
fn a_live_view_goes_when_the_language_of_its_code_changes() {
    let mut page = Page::new();
    page.app.view = Some(CodeViewKind::Live);
    page.push("```swift\na\n");
    page.push("b");
    let events = page.layout.take_events();
    let [CodeEvent::ViewAdded { block, serial, .. }, changed] = events[..] else {
        panic!("The first line of code adds the view: {events:?}");
    };
    assert_eq!(changed, CodeEvent::CodeChanged { block, line: 1 });
    page.replace("```rust\na\n");
    let events = page.layout.take_events();
    assert!(events.contains(&CodeEvent::ViewRemoved { block, serial }));
    assert!(matches!(
        events.last(),
        Some(CodeEvent::ViewAdded { serial: next, .. }) if *next != serial
    ));
}

/// An app may keep what it made from finished code, so more code needs another view.
#[test]
fn a_live_view_goes_when_finished_code_goes_on() {
    for (more, stays) in [("\nb", false), ("\n```\n\nText", true)] {
        let mut page = Page::new();
        page.app.view = Some(CodeViewKind::Live);
        page.push("```swift\na");
        page.update(true);
        let events = page.layout.take_events();
        let [CodeEvent::ViewAdded { block, serial, .. }, closed] = events[..] else {
            panic!("The end of the text closes the code: {events:?}");
        };
        assert_eq!(closed, CodeEvent::Closed { block });

        page.layout.wait_for_growth();
        page.replace(&format!("```swift\na{more}"));
        let events = page.layout.take_events();
        if stays {
            assert_eq!(events, []);
            continue;
        }
        let [removed, CodeEvent::ViewAdded { serial: next, .. }] = events[..] else {
            panic!("The code that goes on is open again: {events:?}");
        };
        assert_eq!(removed, CodeEvent::ViewRemoved { block, serial });
        assert_ne!(next, serial);
    }
}

/// Finished code in `text`, which has no view here, can get another language from the letters that
/// follow it.
#[test]
fn code_that_gets_a_view_after_its_end_is_open_again() {
    for kind in [CodeViewKind::Live, CodeViewKind::WhenClosed] {
        let mut page = Page::new();
        page.app.view = Some(kind);
        page.push("```text");
        let _ = page.parser.finish();
        page.update(true);
        assert_eq!(page.blocks().len(), 1);
        assert_eq!(page.layout.take_events(), []);

        page.layout.wait_for_growth();
        page.replace("```textile\na");
        let events = page.layout.take_events();
        let expected = usize::from(kind == CodeViewKind::Live);
        assert_eq!(events.len(), expected, "{events:?}");
    }
}

/// The tree of a screen reader starts at that block, and goes over nothing above it.
#[test]
fn a_document_tells_which_blocks_stayed_as_they_were() {
    let mut page = Page::new();
    page.app.view = Some(CodeViewKind::Live);
    page.push("One\n\n```swift\na\n```\n\nTwo");
    page.install_all();
    let count = page.layout.change_count();
    assert_eq!(page.layout.unchanged_block_count(count), 3);
    page.push(" more");
    assert_eq!(page.layout.unchanged_block_count(count), 2);

    let count = page.layout.change_count();
    page.app.view = None;
    page.layout.code_views_changed(&mut page.app);
    assert_eq!(page.layout.unchanged_block_count(count), 1);

    page.app.view = Some(CodeViewKind::WhenClosed);
    page.layout.code_views_changed(&mut page.app);
    page.push("\n\n");
    let block = page.blocks()[1].id;
    page.layout.set_view_heights(&[(block, 0.0)], &mut page.app);
    page.layout.did_draw();
    let count = page.layout.change_count();
    page.set_width(200.0, KeptFragments::All);
    assert_eq!(page.layout.unchanged_block_count(count), 1);

    let count = page.layout.change_count();
    for _ in 0..12 {
        page.push("\n\nNext");
    }
    assert_eq!(page.layout.unchanged_block_count(count), 3);
    for _ in 0..40 {
        page.push("\n\nNext");
    }
    assert_eq!(page.layout.unchanged_block_count(count), 0);
}

#[test]
fn a_view_goes_with_its_block() {
    for starts_over in [false, true] {
        let mut page = Page::new();
        page.app.view = Some(CodeViewKind::Live);
        page.push("Text\n\n```swift\na\n```\n\nText\n");
        let events = page.layout.take_events();
        let [CodeEvent::ViewAdded { block, serial, .. }, closed] = events[..] else {
            panic!("A closed block gets its view as well: {events:?}");
        };
        assert_eq!(closed, CodeEvent::Closed { block });
        if starts_over {
            page.layout
                .wait_for_blocks(TextCounts::default(), &mut page.app);
        } else {
            page.replace("Text\n");
        }
        assert_eq!(
            page.layout.take_events(),
            [CodeEvent::ViewRemoved { block, serial }]
        );
    }
}

#[test]
fn a_result_past_the_last_element_is_dropped() {
    let mut page = Page::of("One\n\nTwo\n");
    let mut result = page.result(0, &height(LINE_HEIGHT));
    result.first = usize::MAX;
    let generation = page.layout.generation();
    page.layout.install(vec![result], generation, &mut page.app);
    assert_eq!(page.blocks()[0].fragment_count, 0);
    assert!(!page.layout.take_dropped().is_empty());
}

#[test]
fn markers_whose_cards_are_gone_stay_in_order() {
    let mut page = Page::of(&"- ```\n  a\n  ```\n".repeat(20_000));
    let blocks = page.blocks();
    let cards = blocks.iter().filter(|block| block.card.is_some());
    let change = DocumentContentChange {
        removed: cards.map(|card| card.id).collect(),
        ..DocumentContentChange::default()
    };
    page.layout
        .apply(&page.content, &change, false, false, &mut page.app);
    page.install(0, &height(LINE_HEIGHT));
    let tops = page.tops();
    assert_eq!(tops.len(), 20_000);
    assert!(tops.is_sorted());
}

#[test]
fn an_anchor_that_is_not_a_number_leaves_the_pixel_origin_alone() {
    let mut page = Page::of("One\n\nTwo\n\nThree\n");
    page.layout.set_visible_area(f64::NAN, 100.0);
    page.install(0, &FragmentMetrics::default());
    assert_eq!(page.layout.pixel_origin(), 0.0);
}
