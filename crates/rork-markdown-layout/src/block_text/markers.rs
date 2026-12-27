//! The markers of list items and the room that they need before the text.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use crate::display_list::LineGroupContents;

/// The fewest digits that a list keeps room for.
///
/// It does so from its first item, so its text stays in place when the tenth item streams in.
pub(super) const MIN_DIGITS: u32 = 2;

/// The most digits that a marker is found for.
///
/// Markdown starts a list at a number of at most 9 digits, so a list that starts at 999,999,999
/// reaches 10 digits with its second item.
const MAX_DIGITS: usize = 10;

/// The most fonts whose numbers a set keeps, counting each delimiter apart, and the most fonts
/// whose bullets it keeps.
const MAX_FONTS: usize = 64;

/// The most widths that a set keeps of single markers, counting each font apart.
const MAX_WIDTHS: usize = 512;

/// The character after the number of an item in an ordered list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Delimiter {
    /// A period, as in `1.`.
    Period,
    /// A closing parenthesis, as in `1)`.
    Parenthesis,
}

impl Delimiter {
    /// Returns the delimiter as text.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Period => ".",
            Self::Parenthesis => ")",
        }
    }
}

/// The shape of a bullet, which repeats after three levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bullet {
    /// A filled circle, at the first level.
    Disc,
    /// The outline of a circle, at the second level.
    Circle,
    /// A filled square, at the third level.
    Square,
}

impl Bullet {
    /// Returns the bullet of a list at a level, which is 1 for a list in no other list.
    pub(super) const fn of_level(level: u32) -> Self {
        match level.saturating_sub(1) % 3 {
            0 => Self::Disc,
            1 => Self::Circle,
            _ => Self::Square,
        }
    }

    /// Returns the character that the text holds for the bullet.
    pub(super) const fn character(self) -> &'static str {
        match self {
            Self::Disc => "\u{2022}",
            Self::Circle => "\u{25E6}",
            Self::Square => "\u{25AA}\u{FE0E}",
        }
    }

    /// Returns the width of the shape as a multiple of the disc's.
    ///
    /// A circle is a tenth wider than the disc, as that of the system font is, which gives its line
    /// room for the disc's area around the hole. A square has the area of the disc.
    fn relative_width(self) -> f64 {
        match self {
            Self::Disc => 1.0,
            Self::Circle => 1.1,
            Self::Square => std::f64::consts::PI.sqrt() / 2.0,
        }
    }

    /// Returns where the shape lies from the origin of the bullet's character, at the height of the
    /// font's own bullet.
    ///
    /// `size` is the width of a disc, or `None` for that of the font's own bullet, which `disc`
    /// holds.
    pub(super) fn bounds(self, size: Option<f64>, disc: Bounds) -> Bounds {
        let size = size.unwrap_or_else(|| disc.width.max(disc.height));
        let width = size * self.relative_width();
        Bounds {
            x: 0.0,
            y: disc.y + disc.height / 2.0 - width / 2.0,
            width,
            height: width,
        }
    }
}

/// A rectangle from the origin of a character on the baseline, with the y axis pointing up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    /// The left edge.
    pub x: f64,
    /// The bottom edge.
    pub y: f64,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// Where one line of text places its glyphs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeasuredLine {
    /// For each code unit of the text, the distance from the left edge of the line to the glyph
    /// that starts there, or `None` where no glyph starts.
    pub positions: Vec<Option<f64>>,
    /// The width of the line.
    pub width: f64,
}

impl MeasuredLine {
    /// Reads the line of a paragraph that the typesetter laid out without wrapping its lines.
    ///
    /// `length` is the number of UTF-16 code units of the text.
    #[must_use]
    pub fn new(line_groups: &[LineGroupContents], length: usize) -> Self {
        let runs = || line_groups.iter().flat_map(|group| &group.runs);
        let left = runs().map(|run| run.x).fold(f32::INFINITY, f32::min);
        let right = runs()
            .map(|run| run.x + run.advance)
            .fold(f32::NEG_INFINITY, f32::max);
        let mut positions = vec![None; length];
        if left > right {
            return Self {
                positions,
                width: 0.0,
            };
        }
        for group in line_groups {
            let mut glyphs = group.glyphs.iter();
            for run in &group.runs {
                for glyph in glyphs.by_ref().take(run.glyph_count as usize) {
                    let offset = run.text_start as usize + usize::from(glyph.cluster);
                    let x = f64::from(run.x + glyph.x - left);
                    if let Some(position) = positions.get_mut(offset) {
                        *position = Some(position.map_or(x, |known: f64| known.min(x)));
                    }
                }
            }
        }
        Self {
            positions,
            width: f64::from(right - left),
        }
    }
}

/// The widths of the markers in the fonts of a font state, which every text in the state can share.
///
/// The text of a list starts after the widest number that can stand before it. That changes only
/// when the last number gains or loses a digit past [`MIN_DIGITS`], so the items that a streamed
/// list adds line up with those before them. A set keeps the widths, because each element of a
/// document is laid out apart and finding a width lays out a line of text. Several threads can use
/// a set at the same time, and it holds no lock while it asks the host for a line or a bullet.
#[derive(Default)]
pub struct MarkerWidths {
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    numbers: HashMap<(u16, Delimiter), Numbers>,
    widths: HashMap<(u16, Box<str>), f64>,
    discs: HashMap<u16, Bounds>,
}

/// The widest number of each count of digits from 1 to [`MAX_DIGITS`], with the width of its
/// marker once a list asked for it.
#[derive(Clone)]
struct Numbers {
    numbers: Vec<String>,
    widths: [Option<f64>; MAX_DIGITS],
}

/// Prints none of the kept widths, which say nothing on their own.
impl fmt::Debug for MarkerWidths {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MarkerWidths")
            .finish_non_exhaustive()
    }
}

/// Lays out a text on one line, or returns `None` when the typesetter refuses it.
pub(super) type Measure<'a> = &'a mut dyn FnMut(&str) -> Option<MeasuredLine>;

impl MarkerWidths {
    /// Creates a set without any width.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the width of the widest marker with a number of digits in a font.
    ///
    /// The widest marker is the number followed by the delimiter that lays out widest among the
    /// numbers of that many digits, where only a number of one digit starts with 0. The width of a
    /// number adds up how far each of its digits moves the next, which depends on the kerning
    /// between the two, so `measure` lays out each pair of digits and each digit before the
    /// delimiter once. When it places no glyph where a digit starts, as in a font that joins two
    /// digits into one glyph, the widest marker is the widest of the numbers that repeat one digit.
    ///
    /// A font that changes the shape of a digit by the digits around it can make another number
    /// wider, so in such a font the width is no upper bound. On the iOS 27.2 simulator
    /// (2026-12-21), Zapfino at 17 points made `20.` 0.51 points wider than `44.`, and `400000.`
    /// 3.6 points wider than the number of six digits found.
    pub(super) fn widest(
        &self,
        digits: u32,
        delimiter: Delimiter,
        font: u16,
        measure: Measure<'_>,
    ) -> Option<f64> {
        let index = (digits as usize).clamp(1, MAX_DIGITS) - 1;
        let key = (font, delimiter);
        let found = self.with_known(|known| known.numbers.get(&key).cloned());
        if let Some(width) = found.as_ref().and_then(|numbers| numbers.widths[index]) {
            return Some(width);
        }
        let mut numbers = match found {
            Some(numbers) => numbers,
            None => Numbers {
                numbers: match widest_numbers(&measure(&digit_pairs(delimiter))?.positions) {
                    Some(numbers) => numbers,
                    None => repeated_digits(delimiter, measure)?,
                },
                widths: [None; MAX_DIGITS],
            },
        };
        let marker = format!("{}{}", numbers.numbers.get(index)?, delimiter.as_str());
        let width = measure(&marker)?.width;
        numbers.widths[index] = Some(width);
        self.with_known(|known| {
            if known.numbers.len() >= MAX_FONTS && !known.numbers.contains_key(&key) {
                known.numbers.clear();
            }
            let kept = known.numbers.entry(key).or_insert(numbers);
            kept.widths[index] = Some(width);
        });
        Some(width)
    }

    /// Returns the width of the characters of a marker in a font.
    pub(super) fn width(&self, marker: &str, font: u16, measure: Measure<'_>) -> Option<f64> {
        let key = (font, Box::from(marker));
        if let Some(width) = self.with_known(|known| known.widths.get(&key).copied()) {
            return Some(width);
        }
        let width = measure(marker)?.width;
        self.with_known(|known| {
            if known.widths.len() >= MAX_WIDTHS {
                known.widths.clear();
            }
            known.widths.insert(key, width);
        });
        Some(width)
    }

    /// Returns where a font draws its own bullet, which `find` asks the host for once.
    pub(super) fn disc(&self, font: u16, find: impl FnOnce() -> Bounds) -> Bounds {
        if let Some(disc) = self.with_known(|known| known.discs.get(&font).copied()) {
            return disc;
        }
        let disc = find();
        self.with_known(|known| {
            if known.discs.len() >= MAX_FONTS {
                known.discs.clear();
            }
            known.discs.insert(font, disc);
        });
        disc
    }

    fn with_known<T>(&self, change: impl FnOnce(&mut Known) -> T) -> T {
        change(&mut self.known.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Returns a text with every pair of digits, each before a space, and then every digit before the
/// delimiter and a space.
fn digit_pairs(delimiter: Delimiter) -> String {
    let mut text = String::new();
    for tens in '0'..='9' {
        for ones in '0'..='9' {
            text.extend([tens, ones, ' ']);
        }
    }
    for digit in '0'..='9' {
        text.push(digit);
        text.push_str(delimiter.as_str());
        text.push(' ');
    }
    text
}

/// Returns the widest number of each count of digits from where the glyphs of [`digit_pairs`] lie,
/// or `None` when no glyph starts where a digit, or the space after a delimiter, does.
fn widest_numbers(positions: &[Option<f64>]) -> Option<Vec<String>> {
    let distance =
        |start: usize, end: usize| Some((*positions.get(end)?)? - (*positions.get(start)?)?);
    let mut steps = [[0.0; 10]; 10];
    for pair in 0..100 {
        steps[pair / 10][pair % 10] = distance(3 * pair, 3 * pair + 1)?;
    }
    let mut endings = [0.0; 10];
    for (digit, ending) in endings.iter_mut().enumerate() {
        let start = 300 + 3 * digit;
        *ending = distance(start, start + 2)?;
    }
    let mut numbers = vec![widest_index(&endings).to_string()];
    let mut widest: Vec<(f64, String)> = (0..10)
        .map(|digit| match digit {
            0 => (f64::NEG_INFINITY, String::new()),
            _ => (0.0, digit.to_string()),
        })
        .collect();
    for _ in 1..MAX_DIGITS {
        widest = (0..10)
            .map(|digit| {
                let widths: Vec<f64> = widest
                    .iter()
                    .zip(&steps)
                    .map(|((width, _), steps)| width + steps[digit])
                    .collect();
                let before = widest_index(&widths);
                (widths[before], format!("{}{digit}", widest[before].1))
            })
            .collect();
        let widths: Vec<f64> = widest
            .iter()
            .zip(&endings)
            .map(|((width, _), ending)| width + ending)
            .collect();
        numbers.push(widest[widest_index(&widths)].1.clone());
    }
    Some(numbers)
}

/// Returns, for each count of digits, the widest of the numbers that repeat one digit.
fn repeated_digits(delimiter: Delimiter, measure: Measure<'_>) -> Option<Vec<String>> {
    (1..=MAX_DIGITS)
        .map(|count| {
            let first = u32::from(count > 1);
            let mut numbers: Vec<String> = (first..10)
                .map(|digit| digit.to_string().repeat(count))
                .collect();
            let widths = numbers
                .iter()
                .map(|number| Some(measure(&format!("{number}{}", delimiter.as_str()))?.width))
                .collect::<Option<Vec<f64>>>()?;
            Some(numbers.swap_remove(widest_index(&widths)))
        })
        .collect()
}

/// Returns the first index of the largest width, or 0 without any.
fn widest_index(widths: &[f64]) -> usize {
    let mut widest = 0;
    for (index, width) in widths.iter().enumerate() {
        if *width > widths[widest] {
            widest = index;
        }
    }
    widest
}
