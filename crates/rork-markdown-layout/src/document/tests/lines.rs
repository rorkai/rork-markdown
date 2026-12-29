//! The lines that a document lets go of and lays out again.

use std::ops::Range;

use rork_markdown_core::TextCounts;

use super::next::SCREEN;
use super::{Lines, Page, selection_of};
use crate::document::{FragmentId, KeptFragments, VisibleAreaOptions};
use crate::fragment::LineStart;

/// Text with a block of every kind, more than a screen of it before the end.
fn document() -> String {
    let words = "Words that fill a few lines at every width of the test. ".repeat(4);
    let part = format!(
        "# Title\n\n{words}\n\n- {words}\n- Two\n  1. {words}\n\n> {words}\n\n```\nlet a = 1\nlet b = 2\n```\n\n| a | b |\n|---|---|\n| {words} | c |\n| d | e |\n\n"
    );
    part.repeat(4)
}

/// What happens to a document while no view shows it.
type Change = fn(&mut Page);

/// A fragment with its place and its lines, or without lines.
type Shown = (FragmentId, f64, f64, Option<Vec<LineStart>>);

impl Page {
    /// Shows a document whose every line is laid out.
    fn laid_out() -> Self {
        let mut page = Self::new();
        page.app.row_lines = Some(|width| Lines::of(40, width, 20.0));
        page.push(&document());
        page.show(0.0);
        page.layout.did_draw();
        page.finish_every_job();
        page
    }

    fn shown(&self, heights: Range<f64>) -> Vec<Shown> {
        let places = self.layout.fragments_drawing_in(heights);
        places
            .map(|place| {
                let lines = place.fragment.value.as_ref();
                let height = place.fragment.metrics.height;
                let lines = lines.map(|lines| lines.0.clone());
                (place.id, place.top, height, lines)
            })
            .collect()
    }

    fn everything(&self) -> Vec<Shown> {
        self.shown(f64::NEG_INFINITY..f64::INFINITY)
    }

    /// Returns how many fragments have their lines.
    fn line_count(&self) -> usize {
        let everything = self.everything();
        everything
            .iter()
            .filter(|(.., lines)| lines.is_some())
            .count()
    }

    /// Lets go of the lines as a host does that then frees them.
    fn discard(&mut self) {
        self.layout.discard_lines();
        let _ = self.layout.take_dropped();
    }
}

/// Each change reaches a document that has its lines and one that discarded them. The next frame
/// and the end must be the same in both.
#[test]
fn a_document_without_lines_comes_back_as_one_that_kept_them() {
    let changes: [(&str, Change); 6] = [
        ("nothing", |_| {}),
        ("more text", |page| {
            page.push("\nMore words after the table.\n\n- And a list\n");
        }),
        ("another end", |page| {
            let text = document();
            page.replace(&format!("{}\n\nAn end", &text[..text.len() - 40]));
        }),
        ("an edit near the start", |page| {
            page.replace(&document().replacen("- Two", "- Two and more", 1));
        }),
        ("a new width", |page| {
            page.set_width(180.0, KeptFragments::SelectedOrLong);
        }),
        ("a new width that keeps what shows", |page| {
            page.set_width(180.0, KeptFragments::All);
        }),
    ];
    for (name, change) in changes {
        for part in [0.0, 0.3, 0.7] {
            let mut kept = Page::laid_out();
            let mut discarded = Page::laid_out();
            let top = (kept.layout.height() * part).round();
            for page in [&mut kept, &mut discarded] {
                page.show(top);
            }
            discarded.discard();
            assert_eq!(discarded.line_count(), 0);
            for page in [&mut kept, &mut discarded] {
                change(page);
                page.show(page.layout.anchor());
            }
            let anchor = kept.layout.anchor();
            assert_eq!(discarded.layout.anchor(), anchor, "{name} at {top}");
            let area = anchor..anchor + SCREEN;
            let first_frame = discarded.shown(area.clone());
            assert_eq!(first_frame, kept.shown(area), "{name} at {top}");
            for page in [&mut kept, &mut discarded] {
                page.finish_every_job();
            }
            assert_eq!(discarded.layout.anchor(), kept.layout.anchor(), "{name}");
            assert_eq!(discarded.everything(), kept.everything(), "{name} at {top}");
        }
    }
}

/// A frame lays out at most 256 cells of a table.
#[test]
fn lines_of_a_table_with_too_many_cells_for_a_frame_stay() {
    for (columns, rows, stays) in [(20, 10, false), (20, 20, true), (300, 1, true)] {
        let row = |text: &str| format!("|{}\n", format!("{text}|").repeat(columns));
        let table = row("a") + &row("-") + &row("b").repeat(rows);
        let mut page = Page::of(&table);
        page.finish_every_job();
        page.discard();
        let count = if stays { rows + 1 } else { 0 };
        assert_eq!(page.line_count(), count, "{columns} columns");
    }
}

/// A frame lays out no element of more than 2,048 code units.
#[test]
fn lines_that_a_frame_cannot_bring_back_or_that_are_selected_stay() {
    let long = "Words ".repeat(400);
    let mut page = Page::of(&format!("One\n\n{long}\n\nThree\n\nFour\n"));
    page.finish_every_job();
    let selected = page.everything()[2].0;
    page.layout.set_selection(Some(selection_of(selected)));
    page.discard();
    let has_lines = page
        .everything()
        .into_iter()
        .map(|(.., lines)| lines.is_some());
    assert_eq!(has_lines.collect::<Vec<_>>(), [false, true, true, false]);
    let first = page.layout.fragment_below(None).map(|place| place.id);
    let last = page.layout.fragment_above(None).map(|place| place.id);
    assert_eq!(first, Some(page.everything()[1].0));
    assert_eq!(last, Some(selected));
    assert!(page.layout.fragment_below(last).is_none());
}

/// A row that scrolls out of a list can discard its lines while its first layout still runs.
#[test]
fn a_job_leaves_no_lines_behind_after_they_are_discarded() {
    let mut page = Page::of("One\n\nTwo\n");
    let job = page.take_job();
    page.discard();
    page.finish_taken(job.as_ref());
    assert_eq!((page.everything().len(), page.line_count()), (2, 0));
    assert!(!page.layout.is_height_estimated(&mut page.app));
    page.layout.restore_lines();
    let job = page.take_job();
    page.discard();
    page.finish_taken(job.as_ref());
    assert_eq!(page.line_count(), 0);
}

/// The job of the first screen estimates the columns of a long table without its rows far down. It
/// can end after the job that measured every row.
#[test]
fn lines_in_the_columns_of_an_estimate_do_not_come_back() {
    let rows = "| a | b |\n".repeat(2_100);
    let mut page = Page::new();
    let counts = TextCounts::from_bytes(rows.as_bytes());
    page.layout.set_visible_area(0.0, SCREEN);
    page.layout.wait_for_blocks(counts, &mut page.app);
    page.push(&format!(
        "| a | b |\n|---|---|\n{rows}| {} | c |\n",
        "wide ".repeat(9)
    ));
    let job = page.take_job();
    let first_screen = page.layout.take_first_screen_job(&mut page.app);
    page.finish_taken(job.as_ref());
    assert!(page.line_count() > 0);
    page.discard();
    page.layout.restore_lines();
    let Some(first_screen) = first_screen else {
        panic!("the first screen has no job");
    };
    page.app.time = usize::MAX;
    let results = first_screen.run(&mut page.app);
    assert!(!results[0].fragments.is_empty());
    let generation = first_screen.generation();
    page.layout
        .install_first_screen(results, generation, &mut page.app);
    assert_eq!(page.line_count(), 0);
}

#[test]
fn a_job_brings_lines_back_before_a_view_shows_them() {
    let mut page = Page::laid_out();
    let everything = page.everything();
    page.discard();
    page.layout.restore_lines();
    assert!(!page.layout.is_height_estimated(&mut page.app));
    page.finish_every_job();
    assert_eq!(page.everything(), everything);
    assert!(!page.layout.needs_layout(0.0..SCREEN));
}

/// Text above the anchor comes back lower than it was, as an image does that the app now draws in
/// another size. The view then scrolls up to keep the text at the anchor in place.
#[test]
fn a_frame_has_the_lines_that_a_change_of_size_moves_into_view() {
    let mut page = Page::of(&"Words\n\n".repeat(100));
    page.finish_every_job();
    page.layout.did_draw();
    page.layout.set_visible_area(1_500.0, 400.0);
    page.discard();
    page.app.line_height = 10.0;
    let options = VisibleAreaOptions {
        follows_anchor: true,
        ..VisibleAreaOptions::default()
    };
    page.layout
        .layout_visible(1_300.0..1_900.0, options, &mut page.app);
    let anchor = page.layout.anchor();
    assert!(anchor < 1_500.0, "nothing moved");
    assert!(!page.layout.needs_layout(anchor - 200.0..anchor + 400.0));
}
