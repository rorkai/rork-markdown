//! The links and the boxes of tasks that a touch finds.

use std::sync::Arc;

use rork_markdown_core::TextCounts;

use super::{Page, height};
use crate::block_text::Link;
use crate::document::touch::LinkPart;
use crate::document::{
    BlockLayoutResult, CardContent, CardInsets, DocumentLayout, Fragment, FragmentMetrics, Frame,
    PlacedCard, TaskBox, TaskReach, TouchTargets, Touchable,
};
use crate::fragment::{FragmentLines, LineStart};

/// The width of the text of a line, which starts at the left edge of the document.
const TEXT_WIDTH: f64 = 100.0;

const REACH: TaskReach = TaskReach {
    shortest_side: 44.0,
    past_left: 8.0,
    past_right: 8.0,
};

impl FragmentLines for TouchTargets {
    fn line_starts(&self) -> impl Iterator<Item = LineStart> {
        std::iter::empty()
    }
}

impl Touchable for TouchTargets {
    fn touch_targets(&self) -> &TouchTargets {
        self
    }
}

/// Lays out a document whose fragments, from top to bottom, have some sizes and targets.
fn document(
    markdown: &str,
    fragments: &[(FragmentMetrics, TouchTargets)],
) -> DocumentLayout<TouchTargets> {
    let mut page = Page::new();
    let _ = page.parser.push(markdown.as_bytes());
    let change = page.content.update(&mut page.parser);
    let mut layout = DocumentLayout::new(300.0, Arc::clone(&page.layout.style));
    layout.apply(&page.content, &change, true, true, &mut page.app);
    let mut fragments = fragments.iter();
    let results = layout.blocks.iter().map(|block| BlockLayoutResult {
        block: block.id,
        version: block.version,
        revision: block.revision,
        earlier_revision: block.shown_revision,
        first: 0,
        fragments: (block.elements.items().iter().zip(&mut fragments))
            .map(|(element, (metrics, targets))| Fragment {
                element: Arc::clone(element),
                metrics: metrics.clone(),
                value: Some(targets.clone()),
            })
            .collect(),
        table: None,
        card_insets: CardInsets::default(),
        keeps_fragments_after: false,
        is_complete: true,
        sample: None,
    });
    let results = results.collect();
    let generation = layout.generation();
    layout.install(results, generation, &mut page.app);
    assert_eq!(fragments.next(), None, "{markdown:?} has fewer fragments");
    layout
}

/// Returns a line of 20 points that starts at a height.
fn line(top: f64) -> Frame {
    Frame {
        left: 0.0,
        top,
        right: TEXT_WIDTH,
        bottom: top + 20.0,
    }
}

/// Returns the targets of a text whose only link covers some frames, each on a line of its own.
fn linked(frames: &[Frame]) -> TouchTargets {
    let parts = frames.iter().enumerate();
    TouchTargets {
        lines: frames.iter().map(|frame| line(frame.top)).collect(),
        links: Box::new([Link {
            range: 0..4,
            destination: 0,
        }]),
        link_parts: parts
            .map(|(line, frame)| LinkPart {
                link: 0,
                line,
                frame: *frame,
            })
            .collect(),
        ..TouchTargets::default()
    }
}

/// Returns the targets of a line without links.
fn plain() -> TouchTargets {
    TouchTargets {
        lines: Box::new([line(0.0)]),
        ..TouchTargets::default()
    }
}

/// Returns the sizes of a line whose ink reaches past its box.
fn inked(top: f64, bottom: f64) -> FragmentMetrics {
    FragmentMetrics {
        ink: Some((top, bottom)),
        clear_ink: None,
        ..height(20.0)
    }
}

fn destination(
    layout: &DocumentLayout<TouchTargets>,
    x: f64,
    y: f64,
    cards: &[PlacedCard],
) -> Option<String> {
    let link = layout.link_at(x, y, 0.0, cards)?;
    Some(link.destination.to_owned())
}

/// Returns the targets of a task whose box lies left of its text, or right of it.
fn task(marker_start: u32, is_right_to_left: bool) -> TouchTargets {
    let (left, text_edge) = if is_right_to_left {
        (280.0, 270.0)
    } else {
        (5.0, 30.0)
    };
    let (start, end) = if is_right_to_left {
        (200.0, 295.0)
    } else {
        (5.0, TEXT_WIDTH)
    };
    TouchTargets {
        lines: Box::new([Frame {
            left: start,
            right: end,
            ..line(0.0)
        }]),
        task_boxes: Box::new([(
            0,
            TaskBox {
                marker_start,
                is_checked: false,
                frame: Frame {
                    left,
                    top: 3.0,
                    right: left + 15.0,
                    bottom: 18.0,
                },
                text_edge,
                is_right_to_left,
            },
        )]),
        ..TouchTargets::default()
    }
}

fn marker_at(
    layout: &DocumentLayout<TouchTargets>,
    x: f64,
    y: f64,
    cards: &[PlacedCard],
) -> Option<u32> {
    let found = layout.task_box_at(x, y, &REACH, cards)?;
    Some(found.task_box.marker_start)
}

#[test]
fn a_point_between_two_fragments_that_touch_opens_the_lower_link() {
    let layout = document(
        "- [a](/a)\n- [b](/b)\n",
        &[
            (height(20.0), linked(&[line(0.0)])),
            (height(20.0), linked(&[line(0.0)])),
        ],
    );
    let at = |x, y| destination(&layout, x, y, &[]);
    assert_eq!(at(0.0, 0.0).as_deref(), Some("/a"));
    assert_eq!(at(50.0, 19.9).as_deref(), Some("/a"));
    assert_eq!(at(50.0, 20.0).as_deref(), Some("/b"));
    assert_eq!(at(50.0, 40.0), None);
    assert_eq!(at(TEXT_WIDTH, 10.0), None);
    assert_eq!(at(50.0, f64::NAN), None);
}

#[test]
fn ink_that_rises_into_a_link_above_does_not_open_it() {
    let markdown = "- [a](/a)\n- [b](/b)\n";
    let above = (inked(2.0, 12.0), linked(&[line(0.0)]));
    let rising = Frame {
        top: -8.0,
        ..line(0.0)
    };
    let linked_below = [above.clone(), (inked(-8.0, 18.0), linked(&[rising]))];
    let layout = document(markdown, &linked_below);
    assert_eq!(destination(&layout, 50.0, 11.0, &[]).as_deref(), Some("/a"));
    for y in [12.0, 13.0] {
        assert_eq!(destination(&layout, 50.0, y, &[]).as_deref(), Some("/b"));
    }

    let layout = document(markdown, &[above, (inked(-8.0, 18.0), plain())]);
    assert_eq!(destination(&layout, 50.0, 13.0, &[]), None);
    assert!(layout.link_at(50.0, 13.0, 5.0, &[]).is_none());
}

#[test]
fn where_the_ink_of_two_fragments_overlaps_the_links_of_both_open() {
    let markdown = "- [a](/a)\n- [b](/b)\n";
    let half = |left: f64, top: f64| Frame {
        left,
        top,
        right: left + 50.0,
        bottom: 20.0,
    };
    let layout = document(
        markdown,
        &[
            (inked(2.0, 24.0), linked(&[half(0.0, 0.0)])),
            (inked(-8.0, 18.0), linked(&[half(50.0, -8.0)])),
        ],
    );
    assert_eq!(destination(&layout, 25.0, 15.0, &[]).as_deref(), Some("/a"));
    assert_eq!(destination(&layout, 75.0, 15.0, &[]).as_deref(), Some("/b"));
}

#[test]
fn a_link_moves_with_its_card_and_is_gone_where_the_card_hides_it() {
    let layout = document(
        "| [a](/a) |\n|---|\n",
        &[(height(40.0), linked(&[line(0.0), line(20.0)]))],
    );
    let place = layout.fragments(0.0..40.0).next().unwrap().id;
    let card = |content| PlacedCard {
        content,
        frame: Frame {
            left: 10.0,
            right: 90.0,
            top: 0.0,
            bottom: 40.0,
        },
        columns: 11.0..89.0,
        offset: 60.0,
    };
    let of_block = [card(CardContent::Block(place.block))];
    let at = |x, y, cards: &[PlacedCard]| destination(&layout, x, y, cards).is_some();
    assert!(at(12.0, 10.0, &of_block));
    assert!(!at(10.5, 10.0, &of_block));
    assert!(!at(41.0, 10.0, &of_block));
    let link = layout.link_at(12.0, 10.0, 0.0, &of_block).unwrap();
    assert_eq!(
        link.frames,
        [0.0, 20.0].map(|top| Frame {
            left: 11.0,
            right: 40.0,
            ..line(top)
        })
    );

    let of_line = [card(CardContent::Line {
        fragment: place,
        line: 1,
    })];
    assert!(at(80.0, 10.0, &of_line));
    assert!(!at(80.0, 30.0, &of_line));
    assert!(at(30.0, 30.0, &of_line));
    let of_another = [card(CardContent::Block(place.block + 1))];
    assert!(at(80.0, 10.0, &of_another));
}

#[test]
fn a_link_beside_a_touch_opens_up_to_its_reach() {
    let part = |left, right, top| Frame {
        left,
        right,
        ..line(top)
    };
    let layout = document(
        "[a](/a)\n\n[b](/b)\n",
        &[
            (height(20.0), linked(&[part(20.0, 40.0, 0.0)])),
            (height(20.0), linked(&[part(60.0, 80.0, 0.0)])),
        ],
    );
    let below = layout.fragments(0.0..100.0).last().unwrap();
    let (top, block) = (below.top, below.id.block);
    let near = |x, y, reach, cards: &[PlacedCard]| {
        let link = layout.link_at(x, y, reach, cards);
        link.map(|link| link.destination.to_owned())
    };
    let at = |x, y| near(x, y, 5.0, &[]);
    assert_eq!(at(15.1, 10.0).as_deref(), Some("/a"));
    assert_eq!((at(15.0, 10.0), at(45.0, 10.0)), (None, None));
    assert_eq!(at(16.0, -2.9).as_deref(), Some("/a"));
    assert_eq!(at(16.0, -3.0), None);
    assert_eq!(at(70.0, top + 24.9).as_deref(), Some("/b"));
    assert_eq!(at(70.0, top + 25.0), None);
    assert_eq!(near(40.0, 10.0, 0.0, &[]), None);

    let between = f64::midpoint(20.0, top);
    let wide = |y| near(50.0, y, 20.0, &[]);
    assert_eq!(wide(between - 1.0).as_deref(), Some("/a"));
    assert_eq!(wide(between + 1.0).as_deref(), Some("/b"));

    let card = |content| PlacedCard {
        content,
        frame: Frame {
            left: 0.0,
            top: top - 4.0,
            right: 300.0,
            bottom: top + 24.0,
        },
        columns: 1.0..299.0,
        offset: -30.0,
    };
    let of_block = [card(CardContent::Block(block))];
    assert_eq!(near(87.0, top + 5.0, 5.0, &of_block).as_deref(), Some("/b"));
    assert_eq!(near(57.0, top + 5.0, 5.0, &of_block), None);
    assert_eq!(near(41.0, top - 3.0, 9.0, &of_block), None);
    let of_view = [card(CardContent::Block(block + 1))];
    assert_eq!(near(57.0, top + 5.0, 5.0, &of_view), None);
}

#[test]
fn a_touch_means_the_closest_box_and_none_on_text() {
    let layout = document(
        "- [ ] one\n- [ ] two\n\nText\n",
        &[
            (height(20.0), task(2, false)),
            (height(20.0), task(12, false)),
            (height(20.0), plain()),
        ],
    );
    let at = |x, y| marker_at(&layout, x, y, &[]);
    assert_eq!(at(12.0, 10.0), Some(2));
    assert_eq!(at(12.0, 30.0), Some(12));
    assert_eq!((at(12.0, 20.4), at(12.0, 20.6)), (Some(2), Some(12)));
    assert_eq!((at(29.9, 10.0), at(30.0, 10.0)), (Some(2), None));
    assert_eq!((at(-8.0, 10.0), at(-8.1, 10.0)), (Some(2), None));
    assert_eq!((at(12.0, -11.5), at(12.0, -11.6)), (Some(2), None));
    let text = layout.fragments(0.0..100.0).last().unwrap().top;
    assert!(text < 30.5 + 22.0);
    assert_eq!((at(12.0, text - 1.0), at(12.0, text)), (Some(12), None));
    let found = layout.task_box_at(12.0, 30.0, &REACH, &[]).unwrap();
    assert_eq!(found.frame.top, 23.0);
    assert_eq!(
        found.touch_area,
        Frame {
            left: -8.0,
            top: 8.5,
            right: 30.0,
            bottom: 52.5
        }
    );
}

#[test]
fn a_box_right_of_its_text_reacts_up_to_the_right_edge() {
    let layout = document("- [ ] one\n", &[(height(20.0), task(2, true))]);
    let at = |x, reach: &TaskReach| layout.task_box_at(x, 10.0, reach, &[]).is_some();
    assert!(!at(269.9, &REACH) && at(270.0, &REACH));
    assert!(at(307.9, &REACH) && !at(308.0, &REACH));
    let inside = TaskReach {
        shortest_side: 48.0,
        ..TaskReach::default()
    };
    assert!(at(299.9, &inside) && !at(300.0, &inside));
}

#[test]
fn a_number_beside_a_nested_box_is_not_part_of_the_box() {
    let mut targets = task(5, false);
    targets.task_boxes[0].1.frame = Frame {
        left: 25.0,
        right: 40.0,
        ..targets.task_boxes[0].1.frame
    };
    targets.task_boxes[0].1.text_edge = 50.0;
    let layout = document("1. - [ ] one\n", &[(height(20.0), targets)]);
    let at = |x| marker_at(&layout, x, 10.0, &[]);
    assert_eq!((at(6.0), at(24.9), at(25.0)), (None, None, Some(5)));
}

#[test]
fn no_box_reacts_on_a_link_or_on_a_card() {
    let below = Frame {
        top: -10.0,
        ..line(0.0)
    };
    let fragments = [
        (height(20.0), task(2, false)),
        (inked(-10.0, 18.0), linked(&[below])),
    ];
    let layout = document("- [ ] one\n- [a](/a)\n", &fragments);
    assert_eq!(marker_at(&layout, 12.0, 9.0, &[]), Some(2));
    assert_eq!(marker_at(&layout, 12.0, 19.0, &[]), None);

    let layout = document(
        "- [ ] one\n\n| a |\n|---|\n",
        &[(height(20.0), task(2, false)), (height(20.0), plain())],
    );
    let table = layout.fragments(0.0..100.0).last().unwrap();
    let card = PlacedCard {
        content: CardContent::Block(table.id.block),
        frame: Frame {
            left: 20.0,
            top: table.top - 5.0,
            right: 300.0,
            bottom: table.top + 20.0,
        },
        columns: 20.0..300.0,
        offset: 0.0,
    };
    let at = |x, y, cards: &[PlacedCard]| marker_at(&layout, x, y, cards);
    let cards = [card];
    assert_eq!(at(19.0, table.top - 1.0, &cards), Some(2));
    assert_eq!(at(19.0, table.top + 1.0, &cards), Some(2));
    assert_eq!(at(21.0, table.top - 1.0, &cards), None);
    assert_eq!(at(19.0, table.top + 1.0, &[]), None);
}

#[test]
fn a_document_knows_the_tasks_of_its_latest_text() {
    let markdown =
        "Intro\n\n- [ ] one\n  - [x] two\n- three\n\n1. [ ] four\n   ```\n   [ ]\n   ```\n";
    let mut page = Page::of(markdown);
    let marker = |text: &str| u32::try_from(markdown.find(text).unwrap()).unwrap();
    let tasks = ["[ ] one", "[x] two", "[ ] four"].map(marker);
    for start in 0..u32::try_from(markdown.len()).unwrap() {
        assert_eq!(
            page.layout.has_task(start),
            tasks.contains(&start),
            "{start}"
        );
    }
    page.replace("Intro\n\n- [ ] one\n  ---\n");
    assert!(!page.layout.has_task(tasks[0]));
}

#[test]
fn a_document_knows_the_addresses_of_its_blocks() {
    let mut page = Page::of("[b]: /b?x=1&amp;y\n\n[a](/a) and [b][b]\n");
    assert!(page.layout.has_link("/a") && page.layout.has_link("/b?x=1&y"));
    assert!(!page.layout.has_link("/b?x=1&amp;y") && !page.layout.has_link(""));
    page.replace("Text\n\n- [a](/a)\n- ![b](/b)\n");
    assert!(page.layout.has_link("/a"));
    assert!(!page.layout.has_link("/b"));
    page.layout.wait_for_growth();
    assert!(page.layout.has_link("/a"));
    page.layout
        .wait_for_blocks(TextCounts::default(), &mut page.app);
    assert!(!page.layout.has_link("/a"));
}
