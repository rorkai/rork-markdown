//! Which blocks a document lays out next.

use std::fmt::Write;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::{RecordKind, TextCounts};

use super::{App, LINE_HEIGHT, Lines, Page, assert_near, height, selection_of};
use crate::content::TextElement;
use crate::document::{
    CodeViewKind, DocumentLayoutChange, DocumentStyle, ElementRequest, FragmentId, FragmentMetrics,
    KeptFragments, LayoutElements, LayoutJob, RecentLayouts, TextSelection, VisibleAreaOptions,
};
use crate::script_sample::{SampledScript, ScriptSample};
use crate::table::{CellWidths, RowWidths, TableMeasures};

pub(super) const SCREEN: f64 = 600.0;

impl LayoutElements<Lines> for App {
    fn element(&mut self, element: &ElementRequest<'_>) -> (FragmentMetrics, Lines) {
        let lines = Lines::of(
            element.element.text.len(),
            element.block.width,
            self.line_height,
        );
        let height = height(lines.height(self.line_height));
        if self.has_lines {
            (height, lines)
        } else {
            (height, Lines::default())
        }
    }

    fn row(
        &mut self,
        row: &ElementRequest<'_>,
        table: &Arc<TableMeasures>,
        minimum_height: f64,
    ) -> (FragmentMetrics, Lines) {
        self.row_columns.push(table.columns().clone());
        let lines = self
            .row_lines
            .map_or_else(Lines::default, |lines| lines(row.block.width));
        let row_height = lines.height(self.line_height).max(LINE_HEIGHT);
        (height(row_height.max(minimum_height)), lines)
    }

    fn row_widths(&mut self, row: &ElementRequest<'_>) -> Option<RowWidths> {
        let records = row.element.records.iter();
        let cells = records.filter(|record| record.kind == RecordKind::Cell);
        let widths = cells.enumerate().map(|(column, cell)| {
            #[expect(clippy::cast_precision_loss, reason = "the cells are short")]
            let text = (cell.end - cell.start) as f32 * 7.0;
            CellWidths {
                column,
                text,
                word: text,
                piece: 0.0,
            }
        });
        Some(RowWidths {
            cells: widths.collect(),
            direction: None,
        })
    }

    fn cell_widths(&mut self, row: &ElementRequest<'_>, column: usize) -> Option<CellWidths> {
        self.row_widths(row)?.cells.get(column).copied()
    }

    fn has_room(&mut self, _: &ElementRequest<'_>, _: &TableMeasures) -> bool {
        true
    }

    fn sample(
        &mut self,
        script: SampledScript,
        _: &Arc<TextElement>,
        _: &Arc<DocumentStyle>,
    ) -> Option<Arc<ScriptSample>> {
        self.sampled.push(script);
        Some(Arc::new(ScriptSample::of_letters(12.0, LINE_HEIGHT)))
    }

    fn should_continue(&mut self) -> bool {
        self.time = self.time.saturating_sub(1);
        self.time > 0
    }
}

impl Page {
    /// Shows a document in which a view drew the top while the rest waits for a job.
    pub(super) fn drawn(text: &str) -> Self {
        let mut page = Self::of(text);
        page.layout.set_visible_area(0.0, SCREEN);
        page.show(0.0);
        page.layout.did_draw();
        page
    }

    /// Lays out the visible area that starts at a height, as a view does before it draws.
    pub(super) fn show(&mut self, top: f64) -> DocumentLayoutChange {
        self.show_area(top..top + SCREEN)
    }

    pub(super) fn show_area(&mut self, visible: Range<f64>) -> DocumentLayoutChange {
        let height = visible.end - visible.start;
        self.layout.set_visible_area(visible.start, height);
        let options = VisibleAreaOptions {
            follows_anchor: true,
            ..VisibleAreaOptions::default()
        };
        self.layout.layout_visible(visible, options, &mut self.app)
    }

    pub(super) fn take_job(&mut self) -> Option<LayoutJob> {
        self.layout.take_job(&mut self.app)
    }

    fn finish(&mut self, job: &LayoutJob) -> DocumentLayoutChange {
        self.app.time = usize::MAX;
        let results = job.run(&mut self.app);
        self.app.time = 0;
        self.layout
            .install(results, job.generation(), &mut self.app)
    }

    pub(super) fn finish_taken(&mut self, job: Option<&LayoutJob>) {
        if let Some(job) = job {
            self.finish(job);
        }
    }

    pub(super) fn finish_every_job(&mut self) {
        while let Some(job) = self.take_job() {
            self.finish(&job);
        }
    }

    fn has_layout_at(&self, top: f64) -> bool {
        self.layout.has_current_layout(top..top + 1.0)
    }
}

/// Returns paragraphs that each take more than one line.
fn paragraphs(count: usize) -> String {
    (0..count).fold(String::new(), |mut text, number| {
        let _ = write!(text, "Paragraph {number} {}\n\n", "words ".repeat(20));
        text
    })
}

fn block_count(job: Option<LayoutJob>) -> usize {
    job.map_or(0, |job| job.blocks().len())
}

#[test]
fn blocks_near_the_visible_area_come_first_and_do_not_hold_the_others_back() {
    let mut page = Page::drawn(&paragraphs(150));
    page.finish_every_job();
    page.set_width(200.0, KeptFragments::All);
    let first = page.layout.height() / 2.0;
    page.layout.set_visible_area(first, SCREEN);

    let near = block_count(page.take_job());
    assert!((1..60).contains(&near), "{near} blocks");
    page.layout.images_changed(None, &mut page.app);
    page.push(&paragraphs(1));
    let others = block_count(page.take_job());
    assert_eq!(near + others, 151);
    assert!(!page.layout.needs_job());
}

#[test]
fn a_scroll_lays_out_only_what_it_shows_and_keeps_the_text_there() {
    let mut page = Page::drawn(&paragraphs(300));
    let top = page.layout.height() / 2.0;
    assert!(page.layout.needs_layout(top..top + SCREEN));
    page.show(top);
    let top = page.layout.anchor();
    assert!(page.has_layout_at(top) && page.has_layout_at(top + SCREEN - 1.0));
    assert!(!page.has_layout_at(top - 2.0 * SCREEN) && !page.has_layout_at(top + 2.0 * SCREEN));

    let change = page.show(top - 100.0);
    let shift = change.anchor_shift.unwrap_or(0.0);
    assert_near(page.layout.anchor(), top - 100.0 + shift);
    assert!(page.has_layout_at(top - 100.0 + shift));
}

#[test]
fn a_frame_at_the_end_fills_the_screen_if_the_text_is_shorter_than_its_estimate() {
    let item = format!("- {}\n", "words ".repeat(30));
    let table = format!("| a | b |\n|---|---|\n{}", "| c | d |\n".repeat(200));
    let list = format!("{}\n{}", paragraphs(9), item.repeat(9));
    for text in [paragraphs(100), item.repeat(100), table, list] {
        let mut page = Page::of(&text);
        page.app.line_height = LINE_HEIGHT * 0.7;
        page.app.row_lines = Some(|_| Lines::default());
        let end = page.layout.height();
        page.show(end - SCREEN);
        let raised = page.layout.height();
        assert!(raised < end - LINE_HEIGHT, "{raised} after {end}");
        assert!(page.layout.has_current_layout(raised - SCREEN..raised));
    }
}

#[test]
fn blocks_have_their_places_after_a_raised_end_brings_the_start_into_view() {
    let mut page = Page::of(&paragraphs(30));
    page.app.line_height = LINE_HEIGHT * 0.7;
    let end = page.layout.height();
    page.show_area(end - 10.0..end);
    let visible = page.tops()[3] + 10.0..page.layout.height();
    let options = VisibleAreaOptions::default();
    page.layout.layout_visible(visible, options, &mut page.app);
    assert!(page.has_layout_at(0.0));
    let places = page.tops();
    page.layout.restack(0);
    assert_eq!(page.tops(), places);
}

#[test]
fn the_first_screen_of_an_awaited_text_shows_in_one_frame() {
    let mut page = Page::new();
    let text = paragraphs(300);
    page.layout.set_visible_area(0.0, SCREEN);
    let _ = page
        .layout
        .wait_for_blocks(TextCounts::from_bytes(text.as_bytes()), &mut page.app);
    page.push(&text);
    let job = page.layout.take_first_screen_job(&mut page.app);
    let Some(job) = job else {
        panic!("the blocks arrive without a job for the first screen");
    };
    assert!(job.blocks().len() < 60, "{} blocks", job.blocks().len());
    assert!(page.layout.waits_for_first_screen());
    assert!(!page.layout.needs_layout(0.0..SCREEN));

    page.app.time = usize::MAX;
    let results = job.run(&mut page.app);
    let generation = job.generation();
    page.layout
        .install_first_screen(results, generation, &mut page.app);
    assert!(!page.layout.waits_for_first_screen());
    assert!(page.layout.has_current_layout(0.0..SCREEN));

    let end = page.layout.height() - SCREEN;
    page.show(end);
    assert!(page.layout.take_first_screen_job(&mut page.app).is_some());
    page.layout.did_show_first_screen(generation);
    assert!(page.layout.waits_for_first_screen());
}

#[test]
fn a_second_view_of_a_text_takes_the_layouts_of_the_first_one() {
    let text = paragraphs(40);
    let mut recent = RecentLayouts::new();
    let (mut first, mut second) = (Page::of(&text), Page::of(&text));
    first.app.time = 11;
    first
        .layout
        .layout_from_top(Some(&mut recent), &mut first.app);
    second
        .layout
        .layout_from_top(Some(&mut recent), &mut second.app);
    let layout_count = |page: &Page| {
        let blocks = page.blocks().into_iter();
        blocks.filter(|block| block.fragment_count > 0).count()
    };
    assert_eq!(layout_count(&first), 10);
    assert_eq!(layout_count(&second), 10);
    assert_near(first.layout.height(), second.layout.height());
    assert!(first.layout.needs_first_layout());

    let mut other = Page::of(&text);
    other.change_style(KeptFragments::All, |style| style.letter_height = 14.0);
    other
        .layout
        .layout_from_top(Some(&mut recent), &mut other.app);
    assert_eq!(layout_count(&other), 0);
}

#[test]
fn a_document_shares_no_layout_in_an_earlier_style() {
    let text = paragraphs(4);
    let mut page = Page::drawn(&text);
    page.finish_every_job();
    page.change_style(KeptFragments::All, |style| style.body.line_height *= 2.0);
    let job = page.layout.take_job(&mut page.app);
    assert!(job.is_some() && !page.layout.has_waiting_blocks());
    let mut recent = RecentLayouts::new();
    page.layout.share_blocks(&mut recent, &mut page.app);

    let mut other = Page::of(&text);
    other.change_style(KeptFragments::All, |style| style.body.line_height *= 2.0);
    other
        .layout
        .layout_from_top(Some(&mut recent), &mut other.app);
    assert!(other.blocks().iter().all(|block| block.fragment_count == 0));
}

#[test]
fn a_new_style_drops_the_fragments_that_the_host_does_not_keep() {
    let kept_blocks = |kept, has_ends: [bool; 2]| {
        let mut page = Page::drawn(&paragraphs(4));
        page.finish_every_job();
        let second = page.layout.fragments(0.0..f64::INFINITY).nth(1);
        let second = second.map(|place| selection_of(place.id));
        page.layout
            .set_selection(second.map(|second| TextSelection {
                start: second.start.filter(|_| has_ends[0]),
                end: second.end.filter(|_| has_ends[1]),
            }));
        let earlier_height = page.blocks()[0].height;
        page.change_style(kept, |style| style.body.line_height *= 2.0);
        let blocks = page.blocks().into_iter().enumerate();
        let kept = blocks.filter(|(_, block)| {
            let is_kept = block.fragment_count > 0;
            let growth = block.height - earlier_height;
            assert_eq!(growth > 0.0, !is_kept, "{block:?}");
            is_kept
        });
        kept.map(|(index, _)| index).collect::<Vec<_>>()
    };
    let selected = KeptFragments::SelectedOrLong;
    assert_eq!(kept_blocks(KeptFragments::All, [true, true]), [0, 1, 2, 3]);
    assert_eq!(kept_blocks(selected, [true, true]), [1]);
    assert_eq!(kept_blocks(selected, [false, true]), [0, 1]);
    assert_eq!(kept_blocks(selected, [true, false]), [1, 2, 3]);
    assert_eq!(kept_blocks(selected, [false, false]), [0, 1, 2, 3]);
    assert_eq!(kept_blocks(KeptFragments::None, [false, false]), [0; 0]);
}

#[test]
fn fragments_of_an_earlier_width_and_style_leave_their_own_height_behind() {
    let mut page = Page::drawn(&paragraphs(4));
    page.finish_every_job();
    let heights = |page: &Page| page.blocks().iter().map(|block| block.height).collect();
    let earlier: Vec<f64> = heights(&page);
    let style = Arc::clone(&page.layout.style);
    page.set_width(150.0, KeptFragments::All);
    page.change_style(KeptFragments::All, |style| style.body.line_height *= 2.0);
    assert_eq!(heights(&page), earlier);
    let kept = KeptFragments::None;
    let _ = page
        .layout
        .set_width_and_style(300.0, style, kept, &mut page.app);
    assert_eq!(page.blocks()[0].fragment_count, 0);
    assert_eq!(heights(&page), earlier);
}

#[test]
fn a_height_that_a_block_keeps_off_screen_belongs_to_the_width_of_its_fragments() {
    let mut page = Page::drawn(&paragraphs(300));
    page.finish_every_job();
    let earlier_height = page.layout.height();
    page.set_width(150.0, KeptFragments::All);
    page.layout.keep_heights_off_screen();
    page.set_width(300.0, KeptFragments::None);
    page.layout.update_heights_off_screen(&mut page.app);
    assert_eq!(page.blocks()[200].fragment_count, 0);
    assert_near(page.layout.height(), earlier_height);
}

#[test]
fn a_document_awaits_its_heights_until_every_block_has_the_current_width_and_style() {
    let table = format!("| a | b |\n|---|---|\n{}", "| c | d |\n".repeat(200));
    for text in [paragraphs(40), "- Item\n".repeat(400), table] {
        let mut page = Page::of(&text);
        page.show(page.layout.height() - SCREEN);
        assert!(page.layout.awaits_heights_for_width());
        page.finish_every_job();
        assert!(!page.layout.awaits_heights_for_width());

        page.set_width(200.0, KeptFragments::All);
        assert!(page.layout.awaits_heights_for_width());
        page.finish_every_job();
        page.change_style(KeptFragments::All, |style| style.spacing.other += 4.0);
        assert!(page.layout.awaits_heights_for_width());
        page.finish_every_job();
        assert!(!page.layout.awaits_heights_for_width());

        page.push("\nMore text");
        page.show(0.0);
        page.finish_every_job();
        page.layout.keep_heights_off_screen();
        assert!(page.layout.awaits_heights_for_width());
        page.layout.update_heights_off_screen(&mut page.app);
        assert!(!page.layout.awaits_heights_for_width());
    }
}

#[test]
fn a_document_does_not_await_the_height_of_a_view_of_the_app() {
    let mut page = Page::new();
    page.app.view = Some(CodeViewKind::Live);
    page.push("```\ncode\n```\n\nText\n");
    page.finish_every_job();
    assert!(page.layout.is_height_estimated(&mut page.app));
    assert!(!page.layout.awaits_heights_for_width());
    let _ = page
        .layout
        .wait_for_blocks(TextCounts::from_bytes(b"Text"), &mut page.app);
    assert!(page.layout.awaits_heights_for_width());
}

#[test]
fn a_frame_lays_out_an_element_as_long_as_the_host_allows() {
    let mut page = Page::of(&"word ".repeat(1_000));
    page.show(0.0);
    assert!(!page.has_layout_at(0.0));
    let options = VisibleAreaOptions {
        longest_element: 5_000,
        ..VisibleAreaOptions::default()
    };
    page.layout
        .layout_visible(0.0..SCREEN, options, &mut page.app);
    assert!(page.has_layout_at(0.0));
}

#[test]
fn rows_that_a_frame_with_more_time_adds_to_a_table_take_its_columns() {
    let rows = "| a | b |\n".repeat(40);
    let long = "| a word of 26 letters in all | b |\n";
    let mut page = Page::of(&format!("| a | b |\n|---|---|\n{rows}{long}"));
    for (longest_element, bottom) in [(20, 100.0), (2_048, 300.0)] {
        let options = VisibleAreaOptions {
            longest_element,
            ..VisibleAreaOptions::default()
        };
        page.layout
            .layout_visible(0.0..bottom, options, &mut page.app);
    }
    let columns = &page.app.row_columns;
    assert_eq!((columns.len(), page.blocks()[0].fragment_count), (15, 15));
    assert!(columns.iter().all(|other| *other == columns[0]));

    page.finish_every_job();
    let columns = &page.app.row_columns[15..];
    assert_eq!(columns.len(), 42);
    assert_ne!(columns[0], page.app.row_columns[0]);
}

#[test]
fn blocks_off_screen_keep_their_heights_at_a_new_width_until_the_host_says_so() {
    let mut page = Page::drawn(&paragraphs(300));
    page.finish_every_job();
    let earlier_height = page.layout.height();
    page.layout.keep_heights_off_screen();
    let kept = KeptFragments::SelectedOrLong;
    let told = page.layout.height_at_width(150.0, kept, &mut page.app);
    page.set_width(150.0, kept);
    assert_near(page.layout.height(), told);
    assert!(told < earlier_height * 1.1);

    page.show(0.0);
    page.finish_every_job();
    assert!(page.has_layout_at(0.0) && !page.has_layout_at(told / 2.0));
    assert!(!page.layout.needs_job());

    page.layout.update_heights_off_screen(&mut page.app);
    assert!(page.layout.height() > earlier_height * 1.5);
    page.finish_every_job();
    let everything = 0.0..page.layout.height();
    assert!(page.layout.has_current_layout(everything));
}

#[test]
fn a_shorter_result_leaves_the_fragments_after_it_in_place() {
    let mut page = Page::of(&"- An item\n".repeat(200));
    let part = |count| {
        let mut result = page.result(0, &height(LINE_HEIGHT));
        result.fragments.truncate(count);
        result.is_complete = false;
        result
    };
    let (longer, shorter) = (part(3), part(1));
    let generation = page.layout.generation();
    page.layout.install(vec![longer], generation, &mut page.app);
    let expected = page.layout.height();
    page.layout
        .install(vec![shorter], generation, &mut page.app);
    assert_near(page.layout.height(), expected);
    assert_eq!(page.blocks()[0].fragment_count, 3);
}

#[test]
fn blocks_of_a_first_screen_that_the_host_did_not_take_still_get_a_layout() {
    let mut page = Page::new();
    let text = paragraphs(300);
    page.layout.set_visible_area(0.0, SCREEN);
    let _ = page
        .layout
        .wait_for_blocks(TextCounts::from_bytes(text.as_bytes()), &mut page.app);
    page.push(&text);
    let job = page.layout.take_first_screen_job(&mut page.app);
    let generation = job.map_or(0, |job| job.generation());
    page.layout
        .install_first_screen(Vec::new(), generation, &mut page.app);

    page.show(page.layout.height() / 2.0);
    page.show(page.layout.height() - SCREEN);
    while let Some(job) = page.layout.take_first_screen_job(&mut page.app) {
        page.finish(&job);
    }
    page.finish_every_job();
    let middle = page.layout.height() / 2.0;
    assert!(page.layout.has_current_layout(middle..middle + SCREEN));
}

#[test]
fn a_scroll_up_ends_when_the_estimated_places_of_elements_overlap() {
    let long = format!("- {}\n", "a".repeat(55));
    let text = format!("{}- a\n{}", long.repeat(4), long.repeat(3));
    for top in 0..150 {
        let mut page = Page::new();
        page.change_style(KeptFragments::All, |style| {
            style.body.paragraph_spacing = -25.0;
        });
        page.push(&text);
        let top = f64::from(top);
        page.show_area(top..top + 1.0);
        let first = page.layout.fragments(0.0..f64::INFINITY).next();
        let shown = first.map_or(top, |first| first.top);
        page.show_area(shown..shown + 100.0);
        assert!(page.has_layout_at(shown), "{shown} after {top}");
    }
}

#[test]
fn elements_without_a_layout_have_neighbors_in_their_block() {
    let mut page = Page::of(&format!("Above\n\n{}\nBelow\n", "- Item\n".repeat(200)));
    page.show(page.layout.height() / 2.0);
    let block = page.blocks()[1];
    let shown: Vec<_> = page.layout.fragments_of(block.id).collect();
    let (first, last) = (shown[0].id, shown[shown.len() - 1].id);
    assert!(
        first.element > 1 && last.element < 198,
        "{first:?} {last:?}"
    );

    let element = |element| Some(FragmentId { element, ..first });
    let above = |id| page.layout.fragment_above(id).map(|place| place.id);
    let below = |id| page.layout.fragment_below(id).map(|place| place.id);
    assert_eq!(above(element(199)), Some(last));
    assert_eq!(above(element(last.element + 1)), Some(last));
    assert_eq!(above(element(0)), None);
    assert_eq!(above(Some(first)), None);
    assert_eq!(below(element(0)), Some(first));
    assert_eq!(below(element(first.element - 1)), Some(first));
    assert_eq!(below(element(199)), None);
    assert_eq!(below(Some(last)), None);
}

#[test]
fn an_edit_shows_if_an_older_job_ends_before_that_of_the_first_screen() {
    let above = paragraphs(100);
    let text = |first: &str, second: &str| format!("{above}\n- {first}\n- {second}\n- end\n");
    let mut page = Page::new();
    page.layout.set_visible_area(0.0, SCREEN);
    let counts = TextCounts::from_bytes(text("one", "two").as_bytes());
    let _ = page.layout.wait_for_blocks(counts, &mut page.app);
    page.push(&text("one", "two"));
    let top = page.layout.take_first_screen_job(&mut page.app);
    page.finish_taken(top.as_ref());
    let older = page.take_job();
    page.replace(&text("new one", "two"));
    page.show(page.layout.height() - SCREEN);
    let first_screen = page.layout.take_first_screen_job(&mut page.app);
    let list = page.layout.blocks.len() - 1;
    let id = page.layout.blocks[list].id;
    for job in [&older, &first_screen] {
        let blocks = job.as_ref().map_or(&[][..], LayoutJob::blocks);
        assert!(blocks.iter().any(|block| block.block == id));
    }

    page.finish_taken(older.as_ref());
    page.replace(&text("new one", "new two"));
    let newer = page.take_job();
    page.finish_taken(newer.as_ref());
    page.finish_taken(first_screen.as_ref());
    page.finish_every_job();
    let block = &page.layout.blocks[list];
    let shown = block
        .fragments
        .iter()
        .map(|placed| &placed.fragment.element.text);
    let latest = block.elements.items().iter().map(|element| &element.text);
    assert!(shown.eq(latest));
}
