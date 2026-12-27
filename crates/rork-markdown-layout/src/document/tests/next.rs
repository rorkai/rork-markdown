//! Which blocks a document lays out next.

use std::fmt::Write;
use std::ops::Range;
use std::sync::Arc;

use rork_markdown_core::TextCounts;

use super::{App, LINE_HEIGHT, Page, assert_near, height};
use crate::document::{
    DocumentLayoutChange, DocumentOptions, DocumentStyle, ElementRequest, FragmentMetrics,
    LayoutElements, LayoutJob, RecentLayouts, VisibleAreaOptions,
};
use crate::table::{CellWidths, RowWidths, TableMeasures};

const SCREEN: f64 = 600.0;

impl LayoutElements<()> for App {
    fn element(&mut self, element: &ElementRequest<'_>) -> (FragmentMetrics, ()) {
        #[expect(clippy::cast_precision_loss, reason = "the texts are short")]
        let width = element.element.text.len() as f64 * 8.0;
        let lines = (width / element.block.width).ceil().max(1.0);
        (height(lines * LINE_HEIGHT), ())
    }

    fn row(
        &mut self,
        _: &ElementRequest<'_>,
        _: &TableMeasures,
        minimum_height: f64,
    ) -> (FragmentMetrics, ()) {
        (height(LINE_HEIGHT.max(minimum_height)), ())
    }

    fn row_widths(&mut self, _: &ElementRequest<'_>) -> Option<RowWidths> {
        None
    }

    fn cell_widths(&mut self, _: &ElementRequest<'_>, _: usize) -> Option<CellWidths> {
        None
    }

    fn has_room(&mut self, _: &ElementRequest<'_>, _: &TableMeasures) -> bool {
        true
    }

    fn goes_on(&mut self) -> bool {
        self.time = self.time.saturating_sub(1);
        self.time > 0
    }
}

impl Page {
    /// Shows a document in which a view drew the top while the rest waits for a job.
    fn drawn(text: &str, options: DocumentOptions) -> Self {
        let mut page = Self::new(options);
        page.push(text);
        page.layout.set_visible_area(0.0, SCREEN);
        page.show(0.0);
        page.layout.did_draw();
        page
    }

    /// Lays out the visible area that starts at a height, as a view does before it draws.
    fn show(&mut self, top: f64) -> DocumentLayoutChange {
        self.show_area(top..top + SCREEN)
    }

    fn show_area(&mut self, visible: Range<f64>) -> DocumentLayoutChange {
        let height = visible.end - visible.start;
        self.layout.set_visible_area(visible.start, height);
        let options = VisibleAreaOptions {
            follows_anchor: true,
            is_shared: false,
        };
        self.layout.layout_visible(visible, options, &mut self.app)
    }

    fn take_job(&mut self) -> Option<LayoutJob> {
        self.layout.take_job(&mut self.app)
    }

    fn finish(&mut self, job: &LayoutJob) -> DocumentLayoutChange {
        self.app.time = usize::MAX;
        let results = job.run(&mut self.app);
        self.app.time = 0;
        self.layout
            .install(results, job.generation(), &mut self.app)
    }

    fn finish_taken(&mut self, job: Option<&LayoutJob>) {
        if let Some(job) = job {
            self.finish(job);
        }
    }

    fn finish_every_job(&mut self) {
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
    let mut page = Page::drawn(&paragraphs(150), DocumentOptions::default());
    page.finish_every_job();
    page.layout.set_width(200.0, &mut page.app);
    let first = page.layout.height() / 2.0;
    page.layout.set_visible_area(first, SCREEN);

    let near = block_count(page.take_job());
    assert!((1..60).contains(&near), "{near} blocks");
    page.layout.images_changed(&mut page.app);
    page.push(&paragraphs(1));
    let others = block_count(page.take_job());
    assert_eq!(near + others, 151);
    assert!(!page.layout.needs_job());
}

#[test]
fn a_scroll_lays_out_only_what_it_shows_and_keeps_the_text_there() {
    let mut page = Page::drawn(&paragraphs(300), DocumentOptions::default());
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
fn the_first_screen_of_an_awaited_text_shows_in_one_frame() {
    let mut page = Page::new(DocumentOptions::default());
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
    let style = DocumentStyle {
        letter_height: 14.0,
        ..DocumentStyle::clone(&other.layout.style)
    };
    let _ = other.layout.set_style(Arc::new(style), &mut other.app);
    other
        .layout
        .layout_from_top(Some(&mut recent), &mut other.app);
    assert_eq!(layout_count(&other), 0);
}

#[test]
fn blocks_off_screen_keep_their_heights_at_a_new_width_until_the_host_says_so() {
    let options = DocumentOptions {
        estimates_new_widths: true,
        ..DocumentOptions::default()
    };
    let mut page = Page::drawn(&paragraphs(300), options);
    page.finish_every_job();
    let earlier_height = page.layout.height();
    page.layout.keep_heights_off_screen();
    let told = page.layout.height_at_width(150.0, &mut page.app);
    page.layout.set_width(150.0, &mut page.app);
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
    let mut page = Page::new(DocumentOptions::default());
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
        let mut page = Page::new(DocumentOptions::default());
        let mut style = DocumentStyle::clone(&page.layout.style);
        style.body.paragraph_spacing = -25.0;
        let _ = page.layout.set_style(Arc::new(style), &mut page.app);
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
fn an_edit_shows_if_an_older_job_ends_before_that_of_the_first_screen() {
    let above = paragraphs(100);
    let text = |first: &str, second: &str| format!("{above}\n- {first}\n- {second}\n- end\n");
    let mut page = Page::new(DocumentOptions::default());
    page.layout.set_visible_area(0.0, SCREEN);
    let counts = TextCounts::from_bytes(text("one", "two").as_bytes());
    let _ = page.layout.wait_for_blocks(counts, &mut page.app);
    page.push(&text("one", "two"));
    let top = page.layout.take_first_screen_job(&mut page.app);
    page.finish_taken(top.as_ref());
    let near = page.take_job();
    page.finish_taken(near.as_ref());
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
