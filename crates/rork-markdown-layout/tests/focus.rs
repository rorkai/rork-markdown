//! Checks where the arrow keys move the focus of a keyboard.
//!
//! Each text is drawn with one letter for each part that takes the focus, which is repeated as far
//! as the part reaches. A dot is other text. A part on two lines has its letter on both.

use rork_markdown_layout::document::Frame;
use rork_markdown_layout::focus::{ArrowKey, next_part};

const WIDTH: f64 = 10.0;
const HEIGHT: f64 = 20.0;

/// A text with the part that has the focus and the lines that the screen shows.
struct Page {
    letters: Vec<char>,
    parts: Vec<Vec<Frame>>,
    screen: Frame,
}

impl Page {
    /// Creates a page whose screen shows some lines of the text.
    fn new(lines: &[&str], first: usize, count: usize) -> Self {
        let mut page = Self {
            letters: Vec::new(),
            parts: Vec::new(),
            screen: Frame {
                left: 0.0,
                top: at(first, HEIGHT),
                right: 1_000.0,
                bottom: at(first + count, HEIGHT),
            },
        };
        for (row, line) in lines.iter().enumerate() {
            let mut letters: Vec<char> = line.chars().filter(char::is_ascii_lowercase).collect();
            letters.dedup();
            for letter in letters {
                let start = line.find(letter).unwrap_or(0);
                let end = line.rfind(letter).map_or(start, |last| last + 1);
                let frame = Frame {
                    left: at(start, WIDTH),
                    top: at(row, HEIGHT),
                    right: at(end, WIDTH),
                    bottom: at(row + 1, HEIGHT),
                };
                if let Some(index) = page.letters.iter().position(|known| *known == letter) {
                    page.parts[index].push(frame);
                } else {
                    page.letters.push(letter);
                    page.parts.push(vec![frame]);
                }
            }
        }
        page
    }

    /// Returns where a key goes from a part, or `None` when it goes nowhere.
    fn next(&self, from: Option<char>, key: ArrowKey) -> Option<char> {
        let from = from.and_then(|from| self.letters.iter().position(|letter| *letter == from));
        next_part(&self.parts, from, key, &self.screen).map(|index| self.letters[index])
    }
}

fn at(count: usize, size: f64) -> f64 {
    size * f64::from(u32::try_from(count).unwrap_or(0))
}

/// Checks where each key goes from a part of a text whose lines all show. A space is nowhere.
fn check(lines: &[&str], cases: &[(char, ArrowKey, char)]) {
    let page = Page::new(lines, 0, lines.len());
    for &(from, key, to) in cases {
        let to = Some(to).filter(|to| *to != ' ');
        assert_eq!(page.next(Some(from), key), to, "{key:?} from {from}");
    }
}

use ArrowKey::{Down, Left, Right, Up};

#[test]
fn up_and_down_go_to_the_closest_line_with_a_part() {
    check(
        &["aa..bb", "......", "cc....", "dd...."],
        &[
            ('a', Down, 'c'),
            ('b', Down, 'c'),
            ('c', Down, 'd'),
            ('d', Down, ' '),
            ('d', Up, 'c'),
            ('a', Up, ' '),
        ],
    );
}

#[test]
fn a_line_with_several_parts_gives_the_one_at_the_same_side() {
    check(
        &["..aa......bb", "cc..dd..eeee"],
        &[
            ('a', Down, 'c'),
            ('b', Down, 'e'),
            ('c', Up, 'a'),
            ('d', Up, 'a'),
            ('e', Up, 'b'),
        ],
    );
    check(&["....aa....", "bbb.ccccc."], &[('a', Down, 'c')]);
}

#[test]
fn left_and_right_stay_on_the_line() {
    check(
        &["aa..bb..cc", "dd........"],
        &[
            ('a', Right, 'b'),
            ('b', Right, 'c'),
            ('c', Right, ' '),
            ('c', Left, 'b'),
            ('a', Left, ' '),
            ('d', Right, ' '),
        ],
    );
}

#[test]
fn a_part_on_two_lines_has_neighbors_on_both() {
    check(
        &["aa......bb", "bbb..cc...", "dd........"],
        &[
            ('b', Left, 'a'),
            ('b', Right, 'c'),
            ('b', Down, 'd'),
            ('b', Up, ' '),
            ('a', Right, 'b'),
            ('a', Down, 'b'),
            ('c', Left, 'b'),
            ('c', Up, 'b'),
            ('d', Up, 'b'),
        ],
    );
}

#[test]
fn a_tall_part_has_the_parts_beside_it_on_its_line() {
    let page = Page {
        letters: vec!['z', 'a', 'b', 'c'],
        parts: vec![
            vec![frame(0.0, -40.0, 40.0, -20.0)],
            vec![frame(0.0, 0.0, 100.0, 200.0)],
            vec![frame(110.0, 180.0, 150.0, 200.0)],
            vec![frame(0.0, 220.0, 40.0, 240.0)],
        ],
        screen: frame(0.0, 0.0, 300.0, 600.0),
    };
    assert_eq!(page.next(Some('a'), Right), Some('b'));
    assert_eq!(page.next(Some('b'), Left), Some('a'));
    for beside in ['a', 'b'] {
        assert_eq!(page.next(Some(beside), Down), Some('c'));
        assert_eq!(page.next(Some(beside), Up), Some('z'));
    }
    assert_eq!(page.next(None, Down), Some('a'));
}

fn frame(left: f64, top: f64, right: f64, bottom: f64) -> Frame {
    Frame {
        left,
        top,
        right,
        bottom,
    }
}

#[test]
fn a_part_more_than_half_a_screen_away_is_too_far() {
    let lines = ["aa", "..", "..", "..", "..", "..", "bb", "..", "cc"];
    let next = |first, from, key| Page::new(&lines, first, 4).next(Some(from), key);
    assert_eq!(next(0, 'a', Down), None);
    assert_eq!(next(3, 'b', Up), None);
    assert_eq!(next(3, 'b', Down), Some('c'));
    assert_eq!(next(5, 'c', Up), Some('b'));
    assert_eq!(Page::new(&lines, 0, 5).next(Some('a'), Down), Some('b'));
}

#[test]
fn a_reader_who_scrolled_away_goes_on_from_the_screen() {
    let lines = ["aa", "..", "..", "bb.cc", "..", "dd.ee", "..", "..", "ff"];
    let page = Page::new(&lines, 2, 5);
    for from in [None, Some('a'), Some('f')] {
        assert_eq!(page.next(from, Down), Some('b'), "from {from:?}");
        assert_eq!(page.next(from, Up), Some('e'), "from {from:?}");
        assert_eq!(page.next(from, Right), None, "from {from:?}");
    }
}

#[test]
fn a_text_without_parts_has_nowhere_to_go() {
    let page = Page::new(&["....", "...."], 0, 2);
    for key in [Up, Down, Left, Right] {
        assert_eq!(page.next(None, key), None);
    }
    assert_eq!(next_part(&[Vec::new()], Some(3), Down, &page.screen), None);
}
