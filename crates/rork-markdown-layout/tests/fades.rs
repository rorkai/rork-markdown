//! Checks what fades in while whole documents grow, when each word starts and where it lies.
//!
//! Every character is 5 points wide and every line 10 points high, in a document that is 100 points
//! wide.

mod written_font;
mod written_platform;

use std::ops::Range;
use std::sync::Arc;

use rork_markdown_layout::block_text::BlockText;
use rork_markdown_layout::document::{
    DocumentLayout, FADE_DURATION, FadeArea, Fades, FadingAreas, FadingLines, FadingTexts,
    FragmentId, Frame,
};
use rork_markdown_layout::element_layout::{ElementLayouts, Simplification};

use written_font::Result;
use written_platform::{Platform, Shown, WrittenDocument, document_style, lay_out};

/// A place past everything that a fragment draws.
const FAR: f64 = 1_000_000.0;

/// The texts of a document that shows its images.
struct Texts<'a> {
    layout: &'a DocumentLayout<Shown>,
    platform: Platform,
}

impl FadingTexts for Texts<'_> {
    fn text(&mut self, element: FragmentId) -> Option<Arc<BlockText>> {
        let element = self.layout.element(element)?;
        let mut layouts = ElementLayouts::new(&mut self.platform);
        let width = self.layout.width();
        let text = layouts.text(element, &document_style(), width, Simplification::None)?;
        Some(Arc::new(text))
    }

    fn lines(&mut self, element: FragmentId) -> Option<Arc<dyn FadingLines>> {
        let shown = self.layout.fragment(element)?.fragment.value.as_ref()?;
        let laid_out = Arc::clone(shown.0.as_ref()?);
        Some(laid_out)
    }
}

/// A document that a view shows from its start to its end while its text arrives.
struct Streamed {
    document: WrittenDocument,
    fades: Fades,
    now: f64,
}

impl Streamed {
    fn new(markdown: &str) -> Result<Self> {
        let mut document = WrittenDocument::new(None)?;
        document.is_complete = false;
        let mut streamed = Self {
            document,
            fades: Fades::default(),
            now: 100.0,
        };
        streamed.push(markdown)?;
        Ok(streamed)
    }

    /// Adds text and shows it at once.
    fn push(&mut self, markdown: &str) -> Result<bool> {
        self.document.push(markdown, false);
        let height = self.document.layout.height();
        self.show(0.0..height)
    }

    /// Shows some heights of the document.
    fn show(&mut self, heights: Range<f64>) -> Result<bool> {
        let layout = &self.document.layout;
        let platform = Platform::new(None)?;
        let mut texts = Texts { layout, platform };
        Ok(self.fades.update(layout, heights, &mut texts, self.now))
    }

    /// Returns when the card or the background of each block starts to fade in.
    fn starts(&self) -> Vec<Option<f64>> {
        let layout = &self.document.layout;
        let start = |id| self.fades.start_of_block(layout, id, self.now);
        layout.blocks().map(|block| start(block.id)).collect()
    }

    /// Returns what fades in, fragment by fragment.
    fn areas(&mut self) -> Result<Vec<(FragmentId, FadingAreas)>> {
        let layout = &self.document.layout;
        let heights = 0.0..layout.height();
        let platform = Platform::new(None)?;
        let mut texts = Texts { layout, platform };
        let fragments = layout.fragments_drawing_in(heights.clone());
        Ok(fragments
            .map(|place| {
                let fading = &mut self.fades;
                let areas = fading.areas(layout, place.id, &heights, &mut texts, self.now);
                (place.id, areas)
            })
            .collect())
    }

    /// Returns the text that fades in without the characters that have no width, and with a line feed
    /// between two fragments.
    fn fading_text(&mut self) -> Result<String> {
        let areas = self.areas()?;
        let platform = Platform::new(None)?;
        let layout = &self.document.layout;
        let mut texts = Texts { layout, platform };
        let mut fading = Vec::new();
        for (id, found) in areas {
            let units = &texts.text(id).ok_or("no text")?.text;
            let lines = texts.lines(id).ok_or("no lines")?;
            let mut shown = Vec::new();
            for index in 0..lines.count() {
                let line = lines.line(index);
                let middle = f64::midpoint(line.top, line.bottom);
                for (text, columns) in lines.clusters(index) {
                    let center = f64::midpoint(columns.start, columns.end);
                    let holds = |area: &FadeArea| {
                        let Frame {
                            left,
                            top,
                            right,
                            bottom,
                        } = area.frame;
                        left < center && center < right && top < middle && middle < bottom
                    };
                    let is_fading = found.rest.is_some() || found.areas.iter().any(holds);
                    if is_fading && columns.start < columns.end {
                        shown.extend(&units[text.start as usize..text.end as usize]);
                    }
                }
            }
            if !shown.is_empty() {
                fading.push(String::from_utf16_lossy(&shown));
            }
        }
        Ok(fading.join("\n"))
    }

    /// Returns when the text at an offset in the source starts to fade in.
    fn start(&self, offset: usize) -> Result<Option<f64>> {
        Ok(self
            .fades
            .start_of_formula(u32::try_from(offset)?, self.now))
    }
}

#[test]
fn only_the_text_that_an_update_adds_fades_in() -> Result {
    let growths = [
        ("The **long", "** string swings", "string swings"),
        ("See [the notes](https://exam", "ple.com/notes) now", "now"),
        (
            "See [the",
            " notes](https://example.com) now",
            "the notes now",
        ),
        (
            "> [the",
            " notes](https://example.com) now",
            "the notes now",
        ),
        ("[a](https://example.com)\u{301} swing", " grows", "grows"),
        ("The period of a swing", "\n---\n\nIt grows", "It grows"),
        ("- Saturday\n- Sun", "day\n- Monday", "day\n•\tMonday"),
        ("- [ ] ", "Saturday", "Saturday"),
        ("The period\r\nof a sw", "ing\r\ngrows", "inggrows"),
        ("A cafe", "\u{301} opens", "opens"),
        ("| Day |\n| --- |\n| Saturday<br>", "Sunday |", "Sunday"),
        ("It is $x$ and \\(y", "^2\\) here", "here"),
        ("- $5", "\n- a day", "$5\n•\ta day"),
        ("Fish &amp; chips", " &amp; peas", "& peas"),
        ("  ```\n\tlet width = 1\n\tlet h", "eight = 2", "eight = 2"),
        (
            "```\nlet width = 1\n\nlet h",
            "eight = 2\nlet area = 2\n```",
            "eight = 2let area = 2",
        ),
    ];
    for (text, added, new) in growths {
        let mut streamed = Streamed::new(text)?;
        assert_eq!(
            streamed.fading_text()?,
            "",
            "the first text of {text:?} fades"
        );
        streamed.push(added)?;
        assert_eq!(streamed.fading_text()?, new, "{text:?} with {added:?}");
    }
    Ok(())
}

#[test]
fn words_start_in_order_and_within_a_quarter_of_a_second() -> Result {
    let updates: [Vec<(f64, usize)>; 4] = [
        vec![(0.016, 1); 120],
        vec![(0.1, 5); 40],
        [
            (0.0, 3),
            (0.02, 400),
            (0.02, 1),
            (0.02, 1),
            (0.02, 200),
            (0.3, 1),
            (0.0, 2),
            (0.0, 2),
        ]
        .to_vec(),
        (0..60)
            .map(|index| (if index % 7 == 0 { 0.4 } else { 0.03 }, index % 13))
            .collect(),
    ];
    for updates in updates {
        let mut streamed = Streamed::new("")?;
        let mut starts: Vec<f64> = Vec::new();
        for (delay, words) in updates {
            streamed.now += delay;
            let first = starts.len();
            streamed.push(&"swing ".repeat(words))?;
            for (word, start) in starts.iter().enumerate() {
                let is_running = start + FADE_DURATION > streamed.now;
                assert_eq!(streamed.start(6 * word)?, is_running.then_some(*start));
            }
            for word in first..first + words {
                let start = streamed
                    .start(6 * word)?
                    .ok_or("a new word shows at once")?;
                assert!(
                    (streamed.now..=streamed.now + 0.25).contains(&start),
                    "{start}"
                );
                starts.push(start);
            }
        }
        assert!(starts.is_sorted(), "{starts:?}");
    }
    Ok(())
}

#[test]
fn a_new_line_fades_in_from_side_to_side() -> Result {
    let mut streamed = Streamed::new("The period of")?;
    streamed.push(" a swing grows")?;
    let areas = streamed.areas()?;
    let [(_, FadingAreas { areas, rest: None })] = &areas[..] else {
        return Err(format!("{areas:?}").into());
    };
    let columns: Vec<(f64, f64)> = areas
        .iter()
        .map(|area| (area.frame.left, area.frame.right))
        .collect();
    assert_eq!(columns, [(70.0, 80.0), (-FAR, 30.0), (30.0, FAR)]);
    let line_above = areas[0].frame.bottom;
    assert!(areas[1..].iter().all(|area| area.frame.top <= line_above));
    assert!(areas.windows(2).all(|pair| pair[0].start < pair[1].start));

    streamed.now += 1.0;
    assert_eq!(streamed.fading_text()?, "");
    Ok(())
}

#[test]
fn new_blocks_and_rows_fade_in_as_a_whole() -> Result {
    let mut streamed = Streamed::new("Swing\n\n| Day |\n| --- |\n| One |\n")?;
    streamed.push("| Two words |\n")?;
    let areas = streamed.areas()?;
    let whole: Vec<bool> = areas
        .iter()
        .map(|(_, found)| found.rest.is_some())
        .collect();
    assert_eq!(whole, [false, false, false, true]);
    assert!(
        areas.iter().all(|(_, found)| found.areas.is_empty()),
        "{areas:?}"
    );

    streamed.now += 1.0;
    streamed.push("\n```\nlet width = 1\n")?;
    let layout = &streamed.document.layout;
    let code = layout.blocks().last().ok_or("no code")?.id;
    let start = streamed.fades.start_of_block(layout, code, streamed.now);
    assert_eq!(start, Some(streamed.now));
    assert_eq!(
        streamed.fading_text()?,
        "",
        "The code fades apart from its card."
    );
    Ok(())
}

#[test]
fn a_background_fades_in_with_the_first_word_of_its_block() -> Result {
    let mut streamed = Streamed::new("One")?;
    streamed.push("\n\n# Two and three")?;
    let heading = streamed.now;
    assert_eq!(streamed.starts(), [None, Some(heading)]);
    streamed.now += 0.1;
    streamed.push(" words\n\nDay | Length")?;
    let starts = streamed.starts();
    assert_eq!(starts[..2], [None, Some(heading)]);
    assert!(starts[2].is_some(), "The paragraph shows at once.");
    streamed.now += 0.1;
    streamed.push("\n--- | ---")?;
    assert_eq!(streamed.starts(), starts, "The table is no longer new.");
    Ok(())
}

#[test]
fn the_first_text_after_a_reset_fades_in() -> Result {
    let mut streamed = Streamed::new("One")?;
    let document = &mut streamed.document;
    let _ = document.parser.reset(2, b"")?;
    let change = document.content.update(&mut document.parser);
    let mut platform = Platform::new(None)?;
    let mut elements = ElementLayouts::new(&mut platform);
    document
        .layout
        .apply(&document.content, &change, true, false, &mut elements);
    streamed.show(0.0..0.0)?;
    streamed.push("Two")?;
    assert_eq!(streamed.fading_text()?, "Two");
    Ok(())
}

#[test]
fn the_first_code_fades_in_on_a_card_that_shows_already() -> Result {
    let mut streamed = Streamed::new("Swing\n\n")?;
    streamed.push("```swift\n")?;
    let card = streamed.now;
    streamed.now += 0.1;
    streamed.push("let width = 1")?;
    assert_eq!(streamed.fading_text()?, "let width = 1");
    assert_eq!(
        streamed.starts().last(),
        Some(&Some(card)),
        "The card fades in again."
    );
    streamed.now = card + 0.3;
    streamed.push(" + 2")?;
    assert_eq!(
        streamed.starts().last(),
        Some(&None),
        "The card fades in twice."
    );
    assert_eq!(streamed.fading_text()?, "let width = 1 + 2");
    Ok(())
}

#[test]
fn what_the_view_did_not_show_as_it_arrived_does_not_fade_in() -> Result {
    let mut streamed = Streamed::new("One")?;
    streamed.document.push("\n\nTwo", false);
    streamed.show(0.0..5.0)?;
    let height = streamed.document.layout.height();
    streamed.show(0.0..height)?;
    assert_eq!(streamed.fading_text()?, "");

    streamed.push(" words")?;
    assert_eq!(streamed.fading_text()?, "words");
    streamed.fades.forget();
    streamed.push(" more")?;
    assert_eq!(
        streamed.fading_text()?,
        "",
        "Text of an earlier view fades in."
    );

    streamed.push(" again")?;
    assert_eq!(streamed.fading_text()?, "again");

    let mut streamed = Streamed::new("")?;
    streamed.document.layout = lay_out("A text that is complete", true, None)?;
    streamed.show(0.0..100.0)?;
    assert_eq!(streamed.fading_text()?, "");
    Ok(())
}
