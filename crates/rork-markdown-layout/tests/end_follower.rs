//! Plays lists of events to a scrolling view and checks where its reader ends up, and how evenly
//! they get there.

use rork_markdown_layout::end_follower::{EndDistance, EndFollower, ScrollEvent, Units};

use ScrollEvent::{
    DocumentReplaced, Flung, LetGo, Resized, RowOpened, Scrolled, SentToEnd, TextFinished,
    TextGrew, TextSelected, Touched,
};

const HEIGHT: f64 = 800.0;
const FRAME: f64 = 1.0 / 60.0;
const UNITS: Units = Units {
    point: 1.0,
    pixel: 0.5,
};

/// What happens to a scrolling view.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// The follower hears of an event.
    Event(ScrollEvent),
    /// A text gets longer by a height.
    Text(f64),
    /// Content that is no text comes in below, or a row with a finished text.
    Content(f64),
    /// The reader or the app scrolls down, or up by a negative distance.
    Scroll(f64),
    /// The view scrolls on by itself by such a distance.
    Fling(f64),
    /// The window draws one frame.
    Frame,
    /// The window draws frames until nothing moves.
    Rest,
}

use Step::{Content, Event, Fling, Frame, Rest, Scroll, Text};

/// A scrolling view, for which only the distance to its end counts.
struct Screen {
    follower: EndFollower,
    distance: f64,
    /// How much of the distance a row that opens at the end does not take yet.
    closed_height: f64,
    is_exact: bool,
    /// How far the view scrolled in each frame.
    moves: Vec<f64>,
}

impl Screen {
    fn new(distance: f64) -> Self {
        let mut screen = Self {
            follower: EndFollower::new(UNITS),
            distance,
            closed_height: 0.0,
            is_exact: true,
            moves: Vec::new(),
        };
        screen.show_frame(FRAME);
        screen
    }

    fn show_frame(&mut self, seconds: f64) {
        let end = EndDistance {
            reachable_height: (self.distance - self.closed_height).max(0.0),
            is_exact: self.is_exact,
            ..EndDistance::exact(self.distance)
        };
        let distance = self.follower.step(end, HEIGHT, seconds);
        self.distance -= distance;
        self.moves.push(distance);
    }

    fn play(&mut self, step: Step) {
        match step {
            Event(event) => self.follower.handle(event),
            Text(height) => {
                self.follower.handle(TextGrew);
                self.distance += height;
            }
            Content(height) => self.distance += height,
            Scroll(distance) => {
                self.follower.handle(Scrolled(distance));
                self.distance = (self.distance - distance).max(0.0);
            }
            Fling(distance) => {
                self.follower.handle(Flung(distance));
                self.distance = (self.distance - distance).max(0.0);
            }
            Frame => self.show_frame(FRAME),
            Rest => {
                self.show_frame(FRAME);
                let mut frames = 0;
                while self.follower.needs_frame() {
                    self.show_frame(FRAME);
                    frames += 1;
                    assert!(frames < 600, "The content never comes to rest.");
                }
            }
        }
    }
}

/// A rule with the distance to the end at which the reader begins, what happens, and the distance
/// afterwards.
type Rule<'a> = (&'a str, f64, &'a [Step], f64);

fn check(rules: &[Rule<'_>]) {
    for (rule, distance, steps, expected) in rules {
        let mut screen = Screen::new(*distance);
        for step in *steps {
            screen.play(*step);
        }
        assert!(
            (screen.distance - expected).abs() < 0.001,
            "{rule}: {}",
            screen.distance
        );
    }
}

#[test]
fn content_that_grows_moves_a_reader_at_the_end() {
    check(&[
        ("at the end, a text grows", 0.0, &[Text(24.0), Rest], 0.0),
        ("almost at the end", 1.0, &[Text(24.0), Rest], 0.0),
        ("above the end", 300.0, &[Text(24.0), Rest], 324.0),
        (
            "the text and the buttons below it",
            0.0,
            &[Text(24.0), Rest, Event(TextFinished), Content(44.0), Rest],
            0.0,
        ),
        (
            "buttons after a touch",
            0.0,
            &[
                Text(24.0),
                Rest,
                Event(Touched),
                Event(LetGo),
                Content(44.0),
                Rest,
            ],
            44.0,
        ),
        (
            "finished rows without a text that grew",
            0.0,
            &[Content(1_900.0), Rest],
            1_900.0,
        ),
        (
            "a finished row that opens slowly",
            0.0,
            &[Content(1.0), Frame, Rest, Content(1.0), Rest],
            2.0,
        ),
        (
            "a text that grows after such rows",
            0.0,
            &[Content(1_000.0), Rest, Text(24.0), Rest],
            0.0,
        ),
        (
            "a scroll that gets nowhere below such rows, and then a text",
            0.0,
            &[Content(1_900.0), Rest, Scroll(0.0), Text(24.0), Rest],
            0.0,
        ),
        (
            "a scroll within such rows, and then a text",
            0.0,
            &[Content(1_900.0), Rest, Scroll(500.0), Text(24.0), Rest],
            1_424.0,
        ),
        (
            "a scroll within such rows as a text grows",
            0.0,
            &[Content(1_900.0), Rest, Text(24.0), Scroll(500.0), Rest],
            1_424.0,
        ),
        (
            "a scroll into such rows in their first frame",
            0.0,
            &[Content(1_000.0), Scroll(500.0), Frame, Text(24.0), Rest],
            524.0,
        ),
        (
            "finished rows after a text that grew",
            0.0,
            &[Text(24.0), Rest, Content(1_000.0), Rest],
            0.0,
        ),
    ]);
}

#[test]
fn the_reader_can_hold_the_text() {
    check(&[
        (
            "a finger that rests",
            0.0,
            &[Text(24.0), Frame, Event(Touched), Text(24.0), Rest],
            48.0,
        ),
        (
            "a finger that rests and lifts",
            0.0,
            &[Event(Touched), Text(24.0), Rest, Event(LetGo), Rest],
            0.0,
        ),
        (
            "a finger that comes down in the frame of a text",
            0.0,
            &[Text(24.0), Event(Touched), Rest, Event(LetGo), Rest],
            0.0,
        ),
    ]);
}

#[test]
fn a_scroll_up_ends_the_following() {
    check(&[
        (
            "a scroll up",
            0.0,
            &[Text(24.0), Rest, Scroll(-3.0), Text(24.0), Rest],
            27.0,
        ),
        (
            "a scroll up and back",
            0.0,
            &[
                Scroll(-300.0),
                Text(24.0),
                Rest,
                Scroll(324.0),
                Text(24.0),
                Rest,
            ],
            0.0,
        ),
        (
            "a scroll up, down again and not to the end",
            0.0,
            &[Scroll(-300.0), Rest, Scroll(200.0), Text(24.0), Rest],
            124.0,
        ),
        (
            "a scroll up that the app animates",
            0.0,
            &[Text(24.0), Rest, Fling(-30.0), Frame, Text(24.0), Rest],
            54.0,
        ),
        (
            "such a scroll up right after a text that was too long for a glide",
            0.0,
            &[Text(5_000.0), Frame, Fling(-30.0), Frame, Text(24.0), Rest],
            54.0,
        ),
        (
            "a fling to the end, and later such a scroll up",
            300.0,
            &[
                Fling(300.0),
                Text(100.0),
                Rest,
                Fling(-30.0),
                Frame,
                Text(24.0),
                Rest,
            ],
            54.0,
        ),
        (
            "a scroll to the end as a text grows",
            100.0,
            &[Text(24.0), Scroll(100.0), Rest],
            0.0,
        ),
        (
            "a scroll past the earlier end as a text grows",
            100.0,
            &[Text(200.0), Scroll(150.0), Rest],
            150.0,
        ),
    ]);
}

#[test]
fn selected_text_ends_the_following() {
    check(&[
        (
            "a selection",
            0.0,
            &[Event(TextSelected(true)), Text(24.0), Rest],
            24.0,
        ),
        (
            "text after a selection",
            0.0,
            &[
                Event(TextSelected(true)),
                Text(24.0),
                Rest,
                Event(TextSelected(false)),
                Text(24.0),
                Rest,
            ],
            48.0,
        ),
        (
            "a selection that ends at the end",
            0.0,
            &[
                Event(TextSelected(true)),
                Frame,
                Event(TextSelected(false)),
                Text(24.0),
                Rest,
            ],
            0.0,
        ),
    ]);
}

#[test]
fn a_fling_to_the_earlier_end_is_a_scroll_to_the_end() {
    let grow = [Fling(100.0), Text(24.0), Frame];
    let grow_twice = [grow, grow].concat();
    let add_rows = [Fling(100.0), Frame, Content(1_000.0), Fling(100.0), Frame];
    check(&[
        (
            "a text that grows meanwhile",
            300.0,
            &[&grow_twice[..], &[Fling(100.0), Rest]].concat(),
            0.0,
        ),
        (
            "a text that grows after it",
            200.0,
            &[Fling(100.0), Frame, Fling(100.0), Text(24.0), Rest],
            0.0,
        ),
        (
            "a text that grows in the frame before it",
            300.0,
            &[Text(24.0), Frame, Fling(300.0), Rest],
            0.0,
        ),
        (
            "a stop above the earlier end",
            300.0,
            &[&grow_twice[..], &[Fling(90.0), Rest]].concat(),
            58.0,
        ),
        (
            "a finger that scrolls on to the earlier end",
            300.0,
            &[&grow_twice[..], &[Scroll(100.0), Rest]].concat(),
            48.0,
        ),
        (
            "finished rows that come in meanwhile",
            200.0,
            &[&add_rows[..], &[Rest]].concat(),
            1_000.0,
        ),
        (
            "a text that grows after such rows",
            200.0,
            &[&add_rows[..], &[Rest, Text(24.0), Rest]].concat(),
            0.0,
        ),
        (
            "a text that the reader selects meanwhile",
            200.0,
            &[
                &grow[..],
                &[Event(TextSelected(true)), Fling(100.0), Rest],
                &[Event(TextSelected(false)), Rest],
            ]
            .concat(),
            24.0,
        ),
    ]);
}

#[test]
fn a_fling_to_another_place_leaves_the_reader_there() {
    let grow = [Fling(100.0), Text(24.0), Frame];
    let pause = [Frame; 13];
    check(&[
        (
            "a stop above the earlier end, and a later fling past it",
            300.0,
            &[&grow[..], &pause, &[Fling(210.0), Frame, Rest]].concat(),
            14.0,
        ),
        (
            "a finger that lands, and a later fling past the earlier end",
            300.0,
            &[
                &grow[..],
                &[Frame, Event(Touched), Event(LetGo), Fling(210.0), Frame],
                &[Text(24.0), Rest],
            ]
            .concat(),
            38.0,
        ),
        (
            "a second fling, up, before the first one has ended",
            300.0,
            &[&grow[..], &[Fling(-50.0), Text(24.0), Frame, Rest]].concat(),
            298.0,
        ),
        (
            "a second fling, up, after the first one got to the earlier end",
            100.0,
            &[
                &grow[..],
                &[Fling(-50.0), Frame, Fling(-50.0), Text(24.0), Rest],
            ]
            .concat(),
            148.0,
        ),
        (
            "a fling within finished rows that came in the frame before",
            0.0,
            &[
                Content(1_900.0),
                Frame,
                Fling(500.0),
                Frame,
                Text(24.0),
                Rest,
            ],
            1_424.0,
        ),
        (
            "a third fling, down again, that stops above the end",
            300.0,
            &[&grow[..], &[Fling(-50.0), Frame, Fling(260.0), Rest]].concat(),
            14.0,
        ),
        (
            "a second fling to the new end before the first one has ended",
            300.0,
            &[
                &grow[..],
                &[Fling(200.0), Text(24.0), Frame, Fling(24.0), Rest],
            ]
            .concat(),
            0.0,
        ),
    ]);
}

#[test]
fn a_fling_to_a_last_row_that_had_no_layout_can_stop_above_it() {
    let far = HEIGHT / 4.0 + 10.0;
    let text_later = [&[Fling(150.0)][..], &[Frame; 13], &[Text(24.0)]].concat();
    for (rule, steps, expected) in [
        (
            "a text that grows",
            &[Text(24.0), Frame, Fling(150.0)][..],
            0.0,
        ),
        ("a text that grows later", &[Fling(150.0), Text(24.0)], 0.0),
        (
            "a stop far above",
            &[Text(24.0), Frame, Fling(300.0 - far)],
            24.0 + far,
        ),
        ("a text that grows long after it", &text_later, 174.0),
    ] {
        let mut screen = Screen::new(1_000.0);
        screen.is_exact = false;
        for step in [Frame, Fling(500.0), Frame] {
            screen.play(step);
        }
        screen.is_exact = true;
        for step in [Fling(200.0), Frame]
            .iter()
            .chain(steps)
            .chain(&[Frame, Rest])
        {
            screen.play(*step);
        }
        assert_eq!(screen.distance, expected, "{rule}");
    }
}

#[test]
fn a_fling_can_begin_after_a_long_time_without_a_frame() {
    let mut screen = Screen::new(200.0);
    screen.play(Fling(50.0));
    screen.play(Text(24.0));
    screen.show_frame(2.0);
    for step in [Text(24.0), Frame, Fling(150.0), Rest] {
        screen.play(step);
    }
    assert_eq!(screen.distance, 0.0);
}

#[test]
fn a_fling_does_not_go_on_after_a_rest_without_a_frame() {
    let mut screen = Screen::new(300.0);
    for step in [Fling(100.0), Text(24.0), Frame, Fling(210.0)] {
        screen.play(step);
    }
    screen.show_frame(2.0);
    screen.play(Text(24.0));
    screen.play(Rest);
    assert_eq!(screen.distance, 38.0);
}

#[test]
fn a_fling_after_a_rest_begins_at_the_new_end() {
    let mut screen = Screen::new(100.0);
    screen.play(Text(200.0));
    screen.play(Frame);
    screen.play(Fling(100.0));
    screen.show_frame(2.0);
    screen.play(Text(24.0));
    screen.play(Rest);
    assert_eq!(screen.distance, 224.0);
}

#[test]
fn a_text_can_grow_right_before_a_fling() {
    for steps in [
        &[Text(24.0), Fling(500.0)][..],
        &[Fling(500.0), Text(24.0)],
        &[Text(24.0), Frame, Fling(500.0)],
    ] {
        let mut screen = Screen::new(1_000.0);
        screen.is_exact = false;
        for step in [Frame].iter().chain(steps).chain(&[Frame]) {
            screen.play(*step);
        }
        screen.is_exact = true;
        for step in [Fling(200.0), Frame, Fling(200.0), Rest] {
            screen.play(step);
        }
        assert_eq!(screen.distance, 0.0, "{steps:?}");
    }
}

/// The follower learns of a scroll in a list only when a text comes into view, and the next frame can
/// be late.
#[test]
fn a_late_frame_is_no_rest_before_a_fling() {
    let mut screen = Screen::new(140.0);
    screen.is_exact = false;
    screen.play(Text(24.0));
    screen.play(Frame);
    screen.is_exact = true;
    screen.play(Fling(140.0));
    screen.show_frame(0.9);
    screen.play(Rest);
    assert_eq!(screen.distance, 0.0);
}

#[test]
fn a_text_that_grew_long_before_a_fling_does_not_count() {
    let mut screen = Screen::new(1_000.0);
    screen.is_exact = false;
    for step in [Frame, Text(24.0), Frame, Fling(500.0)] {
        screen.play(step);
    }
    screen.show_frame(2.0);
    screen.is_exact = true;
    for step in [Fling(200.0), Frame, Fling(200.0), Rest] {
        screen.play(step);
    }
    assert_eq!(screen.distance, 124.0);
}

#[test]
fn a_fling_does_not_end_a_selection() {
    let mut screen = Screen::new(100.0);
    for step in [Event(TextSelected(true)), Fling(50.0), Text(24.0), Frame] {
        screen.play(step);
    }
    screen.play(Fling(50.0));
    screen.play(Frame);
    assert!(!screen.follower.follows_end());
}

/// The moves of a `ScrollView` on Android 16 in each frame of a fling to the end, with the growth of
/// the text in it. The end is 46 below the screen when the fling begins. The view goes past it by 64
/// and settles back there.
const FLING_PAST_THE_END: [(f64, f64); 31] = [
    (23.0, 0.0),
    (20.0, 0.0),
    (16.0, 13.0),
    (8.0, 53.0),
    (7.0, 0.0),
    (5.0, 0.0),
    (6.0, 0.0),
    (5.0, 0.0),
    (5.0, 0.0),
    (3.0, 0.0),
    (4.0, 0.0),
    (3.0, 0.0),
    (2.0, 0.0),
    (2.0, 0.0),
    (1.0, 0.0),
    (0.0, 0.0),
    (0.0, 66.0),
    (-3.0, 0.0),
    (-3.0, 0.0),
    (-4.0, 0.0),
    (-5.0, 0.0),
    (-5.0, 0.0),
    (-7.0, 0.0),
    (-6.0, 0.0),
    (-6.0, 0.0),
    (-6.0, 0.0),
    (-6.0, 0.0),
    (-5.0, 0.0),
    (-4.0, 66.0),
    (-3.0, 0.0),
    (-2.0, 0.0),
];

#[test]
fn a_fling_that_settles_back_is_no_scroll_up_but_a_finger_is() {
    for is_finger in [false, true] {
        let mut screen = Screen::new(0.0);
        screen.play(Text(46.0));
        screen.play(Frame);
        for (distance, growth) in FLING_PAST_THE_END {
            if growth > 0.0 {
                screen.play(Text(growth));
            }
            screen.play(if is_finger {
                Scroll(distance)
            } else {
                Fling(distance)
            });
            screen.play(Frame);
        }
        screen.play(Rest);
        assert_eq!(screen.distance == 0.0, !is_finger, "{}", screen.distance);
    }
}

#[test]
fn a_fling_can_take_the_glide_back() {
    let mut screen = Screen::new(0.0);
    for step in [Text(40.0), Frame, Fling(60.0), Frame, Text(100.0)] {
        screen.play(step);
    }
    let frames = screen.moves.len();
    for _ in 0..10 {
        screen.play(Frame);
    }
    let glided: f64 = screen.moves[frames..].iter().sum();
    assert!(glided > 2.0);
    screen.play(Fling(-20.0 - glided));
    screen.play(Rest);
    assert_eq!(screen.distance, 0.0);
}

#[test]
fn a_reader_stays_with_a_row_that_they_opened() {
    check(&[
        (
            "a text below the row",
            0.0,
            &[
                Text(24.0),
                Rest,
                Event(RowOpened),
                Content(200.0),
                Rest,
                Text(24.0),
                Rest,
            ],
            224.0,
        ),
        (
            "a text after the row closed",
            0.0,
            &[
                Event(RowOpened),
                Content(200.0),
                Rest,
                Content(-200.0),
                Rest,
                Text(24.0),
                Rest,
            ],
            0.0,
        ),
        (
            "a text after a scroll to the end of the row",
            0.0,
            &[
                Event(RowOpened),
                Content(200.0),
                Rest,
                Scroll(200.0),
                Rest,
                Text(24.0),
                Rest,
            ],
            0.0,
        ),
    ]);
}

#[test]
fn a_document_or_a_size_can_change() {
    check(&[
        (
            "another document",
            0.0,
            &[
                Event(DocumentReplaced),
                Content(500.0),
                Rest,
                Text(24.0),
                Rest,
            ],
            524.0,
        ),
        (
            "a new width at the end",
            0.0,
            &[Text(24.0), Rest, Event(Resized), Content(500.0), Frame],
            0.0,
        ),
        (
            "a new width at an end that the reader scrolled to",
            300.0,
            &[Scroll(300.0), Rest, Event(Resized), Content(500.0), Frame],
            0.0,
        ),
        (
            "a new width for content that fit on the screen",
            0.0,
            &[
                Event(Touched),
                Event(LetGo),
                Event(Resized),
                Content(500.0),
                Rest,
            ],
            500.0,
        ),
        (
            "a text after a new width for content that fit on the screen",
            0.0,
            &[Event(Resized), Content(500.0), Rest, Text(24.0), Rest],
            0.0,
        ),
        (
            "a new width in the frame of a scroll",
            0.0,
            &[Event(Resized), Content(500.0), Scroll(4.0), Frame, Frame],
            0.0,
        ),
        (
            "a line after a new width at whose end the app scrolls there",
            0.0,
            &[
                Event(Resized),
                Content(500.0),
                Scroll(500.0),
                Frame,
                Text(24.0),
                Frame,
            ],
            24.0,
        ),
        (
            "a new width above the end",
            300.0,
            &[Event(Resized), Content(500.0), Rest],
            800.0,
        ),
        ("an end that is far away", 0.0, &[Text(5_000.0), Frame], 0.0),
    ]);
}

/// Returns a screen after 10 seconds of a text, with the most by which the move of one frame
/// differs from that of the frame before.
fn stream(characters: f64, frames: u32) -> (Screen, f64) {
    const LINE: f64 = 45.0;
    let mut screen = Screen::new(0.0);
    let mut lines = 0.0;
    let seconds = 1.0 / f64::from(frames);
    for frame in 1..=10 * frames {
        let read = (f64::from(frame) * seconds * characters / LINE).floor();
        if read > lines {
            screen.play(Text((read - lines) * 24.0));
            lines = read;
        }
        screen.show_frame(seconds);
        assert!(screen.distance >= 0.0);
    }
    let changes = screen
        .moves
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs());
    let change = changes.fold(0.0, f64::max);
    (screen, change)
}

#[test]
fn the_content_moves_evenly_at_every_speed_of_the_text() {
    for characters in [60.0, 200.0, 600.0] {
        let (screen, change) = stream(characters, 60);
        assert!(change <= 1.5, "{characters}: {change}");
        assert!(screen.distance <= 60.0, "{characters}: {}", screen.distance);
        let moves = &screen.moves[120..];
        let still = moves.iter().filter(|distance| **distance == 0.0).count();
        assert!(still * 3 <= moves.len(), "{characters}: {still}");
    }
}

#[test]
fn a_faster_screen_shows_the_same_motion() {
    let (slow, _) = stream(200.0, 60);
    let (fast, _) = stream(200.0, 120);
    assert!((slow.distance - fast.distance).abs() <= 2.0);
}

#[test]
fn a_line_after_a_far_end_moves_as_after_a_rest() {
    let first_moves = [24.0, 5_000.0].map(|height| {
        let mut screen = Screen::new(0.0);
        screen.play(Text(height));
        screen.play(Rest);
        let frames = screen.moves.len();
        screen.play(Text(24.0));
        for _ in 0..20 {
            screen.play(Frame);
        }
        screen.moves.split_off(frames)
    });
    assert_eq!(first_moves[0], first_moves[1]);
}

#[test]
fn a_late_frame_does_not_jump() {
    let mut screen = Screen::new(0.0);
    screen.play(Text(200.0));
    for _ in 0..20 {
        screen.play(Frame);
    }
    let latest = screen.moves[screen.moves.len() - 1];
    screen.show_frame(0.5);
    let late = screen.moves[screen.moves.len() - 1];
    assert!(late <= latest * 2.5, "{latest} {late}");
}

#[test]
fn a_scroll_wins_over_the_content_in_the_same_frame() {
    for scroll in [-4.0, 4.0] {
        let mut screen = Screen::new(0.0);
        screen.play(Text(200.0));
        for _ in 0..20 {
            screen.play(Frame);
        }
        let distance = screen.distance;
        screen.play(Scroll(scroll));
        screen.play(Frame);
        assert_eq!(screen.distance, distance - scroll);
        assert_eq!(screen.follower.needs_frame(), scroll > 0.0);
    }
}

/// The text can also pause without an end, while the content is still ahead of what it trails.
#[test]
fn the_content_comes_to_rest_softly_after_a_fast_text() {
    for is_finished in [true, false] {
        let (mut screen, _) = stream(1_200.0, 60);
        let frames = screen.moves.len();
        if is_finished {
            screen.play(Event(TextFinished));
        }
        screen.play(Rest);
        assert_eq!(screen.distance, 0.0);
        let mut last = screen.moves.split_off(frames);
        last.push(0.0);
        let changes = last.windows(2).map(|pair| (pair[1] - pair[0]).abs());
        assert!(changes.fold(0.0, f64::max) <= 3.5, "{last:?}");
    }
}

/// Plays a list that lays out each new row of 60 points once it comes up, and returns how far it
/// scrolled in each frame until the end of the last one. `height` is that of the last row with a
/// layout, as far as it is below the screen.
fn show_rows_without_a_layout(
    rows: u32,
    height: f64,
    glides: bool,
    event: ScrollEvent,
) -> Vec<f64> {
    let mut screen = Screen::new(0.0);
    screen.play(Text(0.0));
    screen.play(Frame);
    screen.distance = height;
    screen.follower.set_glides(glides);
    screen.follower.handle(event);
    screen.is_exact = false;
    screen.moves.clear();
    let mut hidden = f64::from(rows) * 60.0;
    while screen.follower.needs_frame() || screen.moves.is_empty() {
        screen.show_frame(FRAME);
        while screen.distance < 0.0 && hidden > 0.0 {
            screen.distance += 60.0;
            hidden -= 60.0;
        }
        screen.is_exact = hidden == 0.0;
        screen.distance = screen.distance.max(0.0);
        assert!(screen.moves.len() < 600);
    }
    assert_eq!((screen.distance, hidden), (0.0, 0.0));
    screen.moves
}

#[test]
fn rows_without_a_layout_never_make_the_content_go_back_or_stop() {
    let moves = show_rows_without_a_layout(5, 0.0, true, TextGrew);
    assert_eq!(moves.iter().sum::<f64>(), 300.0);
    assert!(moves.iter().all(|distance| *distance >= 0.0));
    let changes = moves.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    assert!(changes.fold(0.0, f64::max) <= 1.0);
}

/// A list lays out two rows of 24 points every 9 frames only once they come up.
#[test]
fn the_content_keeps_up_with_rows_without_a_layout() {
    let mut screen = Screen::new(0.0);
    screen.follower.handle(TextGrew);
    let mut hidden = 0.0;
    for frame in 0..600 {
        if frame % 9 == 0 {
            hidden += 48.0;
        }
        screen.is_exact = hidden == 0.0;
        screen.show_frame(FRAME);
        while screen.distance < 0.0 && hidden > 0.0 {
            screen.distance += 24.0;
            hidden -= 24.0;
        }
        screen.distance = screen.distance.max(0.0);
        assert!(screen.distance + hidden <= 200.0, "{frame}: {hidden}");
    }
}

#[test]
fn a_reader_who_goes_to_the_end_at_once_goes_past_rows_without_a_layout() {
    let is_resized = show_rows_without_a_layout(25, 0.0, true, Resized);
    assert_eq!(is_resized, [HEIGHT, HEIGHT + 40.0, 0.0]);
    let has_no_animations = show_rows_without_a_layout(25, 0.0, false, TextGrew);
    assert_eq!(has_no_animations, [HEIGHT, HEIGHT + 40.0, 0.0]);
    let is_far = show_rows_without_a_layout(25, 2_000.0, true, TextGrew);
    assert_eq!(is_far, [2_000.0 + HEIGHT, HEIGHT + 40.0, 0.0]);
}

#[test]
fn a_text_that_grows_asks_for_one_frame() {
    for height in [0.0, 1_000.0] {
        let mut screen = Screen::new(0.0);
        screen.play(Content(height));
        screen.play(Rest);
        assert!(!screen.follower.needs_frame());
        screen.play(Event(TextGrew));
        assert!(screen.follower.needs_frame());
        screen.play(Frame);
        assert_eq!(screen.follower.needs_frame(), height > 0.0);
    }
}

#[test]
fn a_text_that_grows_right_after_a_selection_asks_for_a_frame() {
    let mut screen = Screen::new(0.0);
    screen.play(Event(TextSelected(true)));
    screen.play(Frame);
    screen.play(Event(TextSelected(false)));
    screen.play(Event(TextGrew));
    assert!(screen.follower.needs_frame());
}

#[test]
fn a_reader_at_the_end_only_because_of_the_size_is_back_at_the_earlier_one() {
    check(&[
        (
            "the earlier width after one that brought the reader to the end",
            40.0,
            &[
                Event(Resized),
                Content(-40.0),
                Rest,
                Event(Resized),
                Content(40.0),
                Rest,
            ],
            40.0,
        ),
        (
            "the earlier height after one that showed all of a new row",
            0.0,
            &[
                Text(24.0),
                Rest,
                Event(Touched),
                Event(LetGo),
                Content(60.0),
                Rest,
                Event(Resized),
                Content(-60.0),
                Rest,
                Event(Resized),
                Content(60.0),
                Rest,
            ],
            60.0,
        ),
        (
            "the earlier width after a text at the end of the other one",
            40.0,
            &[
                Event(Resized),
                Content(-40.0),
                Rest,
                Text(24.0),
                Rest,
                Event(Resized),
                Content(40.0),
                Frame,
            ],
            0.0,
        ),
        (
            "the earlier width after a scroll to the end in the frame of the other one",
            40.0,
            &[
                Event(Resized),
                Scroll(40.0),
                Rest,
                Event(Resized),
                Content(40.0),
                Frame,
            ],
            0.0,
        ),
    ]);
}

#[test]
fn a_new_size_above_the_end_keeps_the_text_that_grew_before() {
    check(&[
        (
            "a fling to the end that the content had before a text",
            300.0,
            &[
                Fling(100.0),
                Frame,
                Text(24.0),
                Frame,
                Event(Resized),
                Frame,
                Fling(200.0),
                Rest,
            ],
            0.0,
        ),
        (
            "rows below the reader that go away, and buttons there",
            300.0,
            &[
                Text(24.0),
                Rest,
                Event(Resized),
                Rest,
                Content(-324.0),
                Rest,
                Content(44.0),
                Rest,
            ],
            0.0,
        ),
        (
            "a scroll of the app to the end, and buttons there",
            300.0,
            &[
                Text(24.0),
                Rest,
                Event(Resized),
                Rest,
                Scroll(324.0),
                Rest,
                Content(44.0),
                Rest,
            ],
            0.0,
        ),
    ]);
}

#[test]
fn a_reader_who_returns_to_the_end_is_there_whatever_came_in_before() {
    let mut screen = Screen::new(0.0);
    screen.play(Event(Touched));
    screen.play(Event(LetGo));
    screen.play(Event(Scrolled(40.0)));
    screen.follower.return_to_end();
    screen.is_exact = false;
    screen.play(Frame);
    screen.distance = 200.0;
    screen.is_exact = true;
    screen.play(Frame);
    assert_eq!(screen.distance, 0.0);
}

#[test]
fn a_reader_stays_at_an_end_that_is_not_exact_unless_the_app_scrolls() {
    let mut screen = Screen::new(0.0);
    screen.is_exact = false;
    screen.play(Event(Resized));
    screen.follower.return_to_end();
    let end = EndDistance {
        is_exact: false,
        ..EndDistance::exact(0.0)
    };
    assert!(screen.follower.step(end, HEIGHT, FRAME) > 0.0);
    assert!(screen.follower.stays_at_end());

    screen.play(Event(Scrolled(4.0)));
    assert_eq!(screen.follower.step(end, HEIGHT, FRAME), 0.0);
    assert!(!screen.follower.stays_at_end());

    screen.play(Event(Scrolled(4.0)));
    screen.follower.return_to_end();
    assert!(screen.follower.step(end, HEIGHT, FRAME) > 0.0);
    let end = EndDistance::exact(0.0);
    let _distance = screen.follower.step(end, HEIGHT, FRAME);
    assert!(!screen.follower.stays_at_end());
}

#[test]
fn a_reader_whom_the_app_sends_to_the_end_follows_it_from_then_on() {
    let mut screen = Screen::new(500.0);
    screen.play(Event(TextSelected(true)));
    screen.play(Event(SentToEnd));
    for _ in 0..4 {
        screen.play(Frame);
        screen.play(Content(20.0));
    }
    assert!(screen.distance > 0.0);
    screen.play(Rest);
    assert_eq!(screen.distance, 0.0);
    assert!(screen.follower.follows_end());

    screen.play(Content(300.0));
    screen.play(Rest);
    assert_eq!(screen.distance, 300.0);
    screen.play(Event(SentToEnd));
    screen.play(Text(40.0));
    screen.play(Rest);
    assert_eq!(screen.distance, 0.0);
}

#[test]
fn a_reader_goes_to_the_end_with_a_row_that_opens_there() {
    for goes_at_once in [true, false] {
        let mut screen = Screen::new(0.0);
        screen.play(Event(Scrolled(-10.0)));
        screen.play(Event(Scrolled(10.0)));
        screen.play(Content(80.0));
        screen.closed_height = 80.0;
        screen.play(Event(SentToEnd));
        if goes_at_once {
            screen.follower.return_to_end();
        }
        for frame in 0..50 {
            screen.play(Frame);
            if goes_at_once {
                assert_eq!(screen.distance, screen.closed_height);
            }
            if frame == 20 {
                screen.play(Content(20.0));
                screen.closed_height += 20.0;
            }
            screen.closed_height = (screen.closed_height - 2.0).max(0.0);
        }
        screen.play(Rest);
        assert_eq!(screen.distance, 0.0, "{goes_at_once}");
        assert!(screen.follower.follows_end());

        screen.play(Content(300.0));
        screen.play(Rest);
        assert_eq!(screen.distance, 300.0);
    }
}

#[test]
fn a_reader_far_from_the_end_sees_the_last_two_screens_glide() {
    for is_exact in [true, false] {
        let mut screen = Screen::new(20_000.0);
        screen.play(Event(SentToEnd));
        screen.is_exact = is_exact;
        screen.play(Frame);
        assert_eq!(screen.distance, 2.0 * HEIGHT);
        screen.is_exact = true;
        screen.play(Frame);
        assert!(screen.distance > HEIGHT);
        screen.play(Rest);
        assert_eq!(screen.distance, 0.0);
    }

    let mut screen = Screen::new(20_000.0);
    screen.follower.set_glides(false);
    screen.play(Event(SentToEnd));
    screen.play(Frame);
    assert_eq!(screen.distance, 0.0);
}

#[test]
fn a_scroll_up_ends_the_way_to_the_end() {
    let mut screen = Screen::new(500.0);
    screen.play(Event(SentToEnd));
    screen.play(Frame);
    screen.play(Scroll(-10.0));
    let distance = screen.distance;
    screen.play(Rest);
    assert_eq!(screen.distance, distance);
}

#[test]
fn an_item_and_the_end_are_reached_with_the_same_motion() {
    for distance in [20_000.0, 1_000.0, 300.0, 4.0] {
        let mut to_end = Screen::new(distance);
        to_end.play(Event(SentToEnd));
        to_end.play(Rest);
        for direction in [1.0, -1.0] {
            let mut follower = EndFollower::new(UNITS);
            follower.handle(RowOpened);
            let mut left = direction * distance;
            for frame in &to_end.moves[1..] {
                let step = follower.step_to_item(left, HEIGHT, FRAME);
                assert_eq!(step.abs(), *frame);
                left -= step;
                assert_eq!(follower.step(end_below(left), HEIGHT, FRAME), 0.0);
            }
            assert_eq!(left, 0.0);
        }
    }
}

#[test]
fn a_way_of_two_screens_ends_although_their_height_is_no_sum_of_pixels() {
    let pixel = 1.0 / 3.0;
    let units = Units { point: 1.0, pixel };
    let height = 600.0 + pixel;
    let target = 5_297.0;
    for is_to_the_end in [true, false] {
        let mut follower = EndFollower::new(units);
        follower.handle(if is_to_the_end { SentToEnd } else { RowOpened });
        let mut offset = 0.0;
        let mut frames = 0;
        while target - offset > pixel / 2.0 {
            let end = EndDistance::exact(target - offset);
            offset += if is_to_the_end {
                follower.step(end, height, FRAME)
            } else {
                follower.step_to_item(target - offset, height, FRAME)
            };
            frames += 1;
            assert!(frames < 200, "{offset}");
        }
    }
}

#[test]
fn a_touch_and_a_change_of_direction_start_the_way_to_an_item_from_rest() {
    let mut follower = EndFollower::new(UNITS);
    let first = follower.step_to_item(600.0, HEIGHT, FRAME);
    follower.handle(TextGrew);
    assert!(follower.step_to_item(600.0, HEIGHT, FRAME) > first);
    assert_eq!(follower.step_to_item(-600.0, HEIGHT, FRAME), -first);
    assert!(follower.step_to_item(-600.0, HEIGHT, FRAME) < -first);
    follower.handle(Touched);
    assert_eq!(follower.step_to_item(-600.0, HEIGHT, FRAME), -first);

    follower.set_glides(false);
    assert_eq!(follower.step_to_item(-600.0, HEIGHT, FRAME), -600.0);
}

fn end_below(distance: f64) -> EndDistance {
    EndDistance::exact(5_000.0 + distance)
}

#[test]
fn a_new_size_can_bring_the_reader_to_the_end() {
    let mut screen = Screen::new(100.0);
    screen.play(Event(Resized));
    screen.distance = 0.0;
    screen.play(Frame);
    screen.play(Event(TextGrew));
    assert!(screen.follower.needs_frame());
}

#[test]
fn a_reader_at_the_end_is_there_again_in_another_view() {
    let mut screen = Screen::new(0.0);
    assert!(!screen.follower.follows_end());
    screen.play(Text(24.0));
    screen.play(Frame);
    assert!(screen.follower.follows_end());

    screen.follower = EndFollower::new(UNITS);
    screen.play(Event(TextSelected(true)));
    screen.follower.return_to_end();
    screen.distance = 500.0;
    screen.play(Frame);
    assert_eq!(screen.distance, 500.0);

    screen.follower = EndFollower::new(UNITS);
    screen.follower.return_to_end();
    screen.play(Frame);
    assert_eq!(screen.distance, 0.0);
    assert!(screen.follower.follows_end());
}

#[test]
fn other_content_moves_the_reader_while_a_text_grows_and_until_a_touch_after_it() {
    let mut screen = Screen::new(0.0);
    screen.play(Frame);
    assert!(!screen.follower.follows_other_content());
    screen.play(Text(24.0));
    screen.play(Frame);
    assert!(screen.follower.follows_other_content());
    screen.play(Event(Touched));
    assert!(!screen.follower.follows_other_content());
    screen.play(Event(LetGo));
    assert!(screen.follower.follows_other_content());
    screen.play(Event(TextFinished));
    assert!(screen.follower.follows_other_content());
    screen.play(Event(Touched));
    screen.play(Event(LetGo));
    screen.play(Frame);
    assert!(!screen.follower.follows_other_content());
    assert!(screen.follower.follows_end());
    screen.play(Text(24.0));
    assert!(screen.follower.follows_other_content());
    screen.play(Event(Scrolled(-200.0)));
    assert!(!screen.follower.follows_other_content());
}

#[test]
fn a_reader_stays_at_the_end_while_something_covers_all_of_the_view() {
    let mut screen = Screen::new(0.0);
    screen.play(Text(40.0));
    screen.play(Rest);
    screen.follower.handle(Resized);
    assert_eq!(
        screen.follower.step(EndDistance::exact(700.0), 0.0, FRAME),
        700.0
    );
    assert!(!screen.follower.needs_frame());
    assert_eq!(
        screen.follower.step(EndDistance::exact(0.0), HEIGHT, FRAME),
        0.0
    );
    assert!(screen.follower.follows_end());

    let mut unseen = EndFollower::new(UNITS);
    unseen.handle(TextGrew);
    assert_eq!(unseen.step(EndDistance::exact(700.0), 0.0, FRAME), 0.0);
}

#[test]
fn a_view_without_a_height_asks_for_no_frames() {
    let mut screen = Screen::new(0.0);
    let end = EndDistance {
        is_exact: false,
        ..EndDistance::exact(0.0)
    };
    screen.play(Event(Resized));
    screen.play(Event(TextGrew));
    assert_eq!(screen.follower.step(end, 0.0, FRAME), 0.0);
    assert!(!screen.follower.needs_frame());
    assert_eq!(screen.follower.step(end, HEIGHT, FRAME), HEIGHT);
}

#[test]
fn a_part_of_a_pixel_does_not_count() {
    let mut screen = Screen::new(0.0);
    screen.play(Text(0.3));
    screen.play(Frame);
    assert_eq!(screen.distance, 0.3);
    assert!(!screen.follower.needs_frame());

    let end = EndDistance {
        is_exact: false,
        ..EndDistance::exact(0.0)
    };
    screen.follower.set_glides(false);
    assert_eq!(screen.follower.step(end, HEIGHT + 0.2, FRAME), HEIGHT);
}
