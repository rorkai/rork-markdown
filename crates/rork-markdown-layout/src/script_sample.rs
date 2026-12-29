//! How text of a script fills its lines, which estimates the height of text that is not laid out.
//!
//! The letters of each script have another width, the font that the platform falls back to for them
//! can make lines taller, and a line ends at a word before it is full. A [`ScriptSample`] measures
//! all of that in one sentence of the script.

use rork_markdown_core::TextCounts;

use crate::display_list::LineGroupContents;

/// A script that has a sentence to measure.
///
/// The estimates of text in any other script take half an em for each character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SampledScript {
    /// Latin letters, with and without marks.
    Latin,
    /// Cyrillic letters.
    Cyrillic,
    /// Arabic letters.
    Arabic,
    /// The letters of Hindi and of other languages of India and Nepal.
    Devanagari,
    /// Thai letters.
    Thai,
    /// Burmese letters.
    Burmese,
    /// Korean letters.
    Hangul,
    /// Chinese characters with the kana of Japanese.
    Japanese,
    /// Chinese characters alone.
    Chinese,
}

impl SampledScript {
    /// The number of scripts.
    pub(crate) const COUNT: usize = 9;

    /// Every script, in the order of their numbers.
    const ALL: [Self; Self::COUNT] = [
        Self::Latin,
        Self::Cyrillic,
        Self::Arabic,
        Self::Devanagari,
        Self::Thai,
        Self::Burmese,
        Self::Hangul,
        Self::Japanese,
        Self::Chinese,
    ];

    /// Returns a sentence of the script.
    ///
    /// Each one comes from the official translation of the Universal Declaration of Human Rights.
    /// Their letters and words are about as wide as those of longer texts.
    pub(crate) const fn sentence(self) -> &'static str {
        match self {
            Self::Latin => {
                "All are equal before the law and are entitled without any discrimination to equal protection of the law."
            }
            Self::Cyrillic => {
                "Брак может быть заключен только при свободном и полном согласии обеих вступающих в брак сторон."
            }
            Self::Arabic => "وقد وهبوا عقلاً وضميرًا وعليهم أن يعامل بعضهم بعضًا بروح الإخاء.",
            Self::Devanagari => {
                "प्रत्येक व्यक्ति को अपने देश की सरकारी नौकरियों को प्राप्त करने का समान अधिकार है ।"
            }
            Self::Thai => "การสมรส จะกระทำกันก็แต่ด้วยความยินยอมโดยอิสระและเต็มที่ของผู้ที่เจตนาจะเป็นคู่สมรส",
            Self::Burmese => "လူတိုင်းတွင် ခွဲခြားခြင်းမခံရစေဘဲ၊ တူညီသော အလုပ်အတွက် တူညီသော အခကြေးငွေ ရနိုင်ခွင့်ရှိသည်။",
            Self::Hangul => {
                "모든 사람은 직접 또는 자유로이 선출된 대표를 통하여 자국의 정부에 참여할 권리를 가진다."
            }
            Self::Japanese => {
                "すべて人は、労働し、職業を自由に選択し、公平かつ有利な労働条件を確保し、及び失業に対する保護を受ける権利を有する。"
            }
            Self::Chinese => "教育的目的在于充分发展人的个性并加强对人权和基本自由的尊重。",
        }
    }
}

/// The scripts of a few characters of a text.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ScriptVotes {
    /// The number of letters of each script, and then that of letters of any other script.
    letters: [u8; SampledScript::COUNT + 1],
}

impl ScriptVotes {
    /// The number of letters that stand for a text of any length.
    pub(crate) const COUNT: usize = 8;

    /// The most code units that a vote looks at, because a digit or a space has no script.
    const REACH: usize = 4;

    const OTHER: u8 = SampledScript::Chinese as u8 + 1;

    /// Counts the first letter from an offset of a text on, if one is near.
    pub(crate) fn add(&mut self, text: &[u16], offset: usize) {
        let end = text.len().min(offset + Self::REACH);
        for &unit in &text[offset.min(end)..end] {
            let script = SCRIPTS[usize::from(unit >> 7)];
            let is_letter = match unit {
                0..0x80 => (unit | 0x20).wrapping_sub(0x61) < 26,
                0x3000..=0x3040 => false,
                _ => script != NO_SCRIPT,
            };
            if is_letter {
                self.letters[usize::from(script)] += 1;
                return;
            }
        }
    }

    /// Returns the script of most of the letters, which is Latin for a text without letters, or
    /// `None` when most of them belong to a script without a sentence.
    ///
    /// Chinese characters count as Japanese as soon as one of the letters is a kana.
    pub(crate) fn script(mut self) -> Option<SampledScript> {
        let (japanese, chinese) = (
            SampledScript::Japanese as usize,
            SampledScript::Chinese as usize,
        );
        if self.letters[japanese] > 0 {
            self.letters[japanese] += std::mem::take(&mut self.letters[chinese]);
        }
        let mut most = 0;
        for (script, &letters) in self.letters.iter().enumerate() {
            if letters > self.letters[most] {
                most = script;
            }
        }
        SampledScript::ALL.get(most).copied()
    }
}

/// Stands for symbols, punctuation marks and halves of characters that take two code units.
const NO_SCRIPT: u8 = u8::MAX;

/// The script of each run of 128 code units, by its place in [`SampledScript::ALL`].
///
/// Digits and punctuation share the first run with letters, and so do those before the kana.
static SCRIPTS: [u8; 512] = {
    let mut scripts = [NO_SCRIPT; 512];
    let mut run = 0;
    while run < scripts.len() {
        scripts[run] = match run << 7 {
            0..0x250 | 0x1E00..0x1F00 => SampledScript::Latin as u8,
            0x400..0x530 => SampledScript::Cyrillic as u8,
            0x600..0x700 | 0x750..0x780 | 0x880..0x900 | 0xFB80..0xFE00 | 0xFE80..0xFF00 => {
                SampledScript::Arabic as u8
            }
            0x900..0x980 => SampledScript::Devanagari as u8,
            0xE00..0xE80 => SampledScript::Thai as u8,
            0x1000..0x1080 => SampledScript::Burmese as u8,
            0x1100..0x1200 | 0xAC00..0xD800 => SampledScript::Hangul as u8,
            0x3000..0x3100 => SampledScript::Japanese as u8,
            0x3400..0xA000 | 0xF900..0xFB00 => SampledScript::Chinese as u8,
            0x2000..0x2C00 | 0x3100..0x3400 | 0xD800..0xE000 | 0xFE00..0x1_0000 => NO_SCRIPT,
            _ => ScriptVotes::OTHER,
        };
        run += 1;
    }
    scripts
};

/// How the sentence of a script lays out in a style of text.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptSample {
    /// The width that the text of the script takes for each half em that [`TextCounts`] counts.
    half_em: f64,
    /// The distance between the tops of two lines.
    line_height: f64,
    /// The parts of the sentence between two places where a line can break, at least one.
    parts: Box<[Part]>,
    /// The width of all parts.
    width: f64,
}

/// A part of a sentence that stays on one line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    /// The width with the spaces at the end.
    width: f64,
    /// The width of the spaces at the end, which can hang past the end of a line.
    space: f64,
}

/// What text of a script takes when it wraps at one width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LineFill {
    /// The width of the text for each half em that [`TextCounts`] counts.
    pub(crate) half_em: f64,
    /// The width of the text that goes on one line on average.
    pub(crate) text_per_line: f64,
    /// The distance between the tops of two lines.
    pub(crate) line_height: f64,
}

impl ScriptSample {
    /// The width in ems at which the sentence wraps.
    ///
    /// Few letters of some scripts are tall enough to raise their line. The sentence therefore wraps
    /// like the text of a phone, so that its lines are as tall on average.
    pub(crate) const WIDTH: f64 = 16.0;

    const LONG_LINE: f64 = 1_000.0;

    /// Reads the lines of the sentence of a script.
    ///
    /// `breaks` holds the offsets in UTF-8 where a line can start, in ascending order, and
    /// `line_spacing` is the space between two lines. The result is `None` when nothing in the lines
    /// has a width.
    pub(crate) fn new(
        script: SampledScript,
        lines: &[LineGroupContents],
        breaks: &[usize],
        line_spacing: f64,
    ) -> Option<Self> {
        let sentence = script.sentence();
        let widths = widths(lines, sentence.encode_utf16().count());
        let mut parts = Vec::with_capacity(breaks.len() + 1);
        let (mut part, mut unit) = (Part::EMPTY, 0);
        let mut breaks = breaks.iter().copied().peekable();
        for (offset, character) in sentence.char_indices() {
            if breaks.next_if(|&at| at <= offset).is_some() && part.width > 0.0 {
                parts.push(std::mem::replace(&mut part, Part::EMPTY));
            }
            let end = unit + character.len_utf16();
            let width: f64 = widths[unit..end].iter().sum();
            part.width += width;
            part.space = if character == ' ' {
                part.space + width
            } else {
                0.0
            };
            unit = end;
        }
        if part.width > 0.0 {
            parts.push(part);
        }
        let width = parts.iter().map(|part| part.width).sum::<f64>();
        let half_ems = u32::try_from(TextCounts::from_bytes(sentence.as_bytes()).half_ems).ok()?;
        let heights = lines.iter().flat_map(|group| &group.lines);
        let heights: Vec<f64> = heights.map(|line| f64::from(line.height)).collect();
        let line_count = u32::try_from(heights.len()).ok()?;
        (width > 0.0 && line_count > 0).then(|| Self {
            half_em: width / f64::from(half_ems.max(1)),
            line_height: heights.iter().sum::<f64>() / f64::from(line_count) + line_spacing,
            parts: parts.into(),
            width,
        })
    }

    /// Creates the sample of a script whose letters all take the same width and can each start a line.
    #[cfg(test)]
    pub(crate) fn of_letters(half_em: f64, line_height: f64) -> Self {
        let letter = Part {
            width: half_em,
            space: 0.0,
        };
        Self {
            half_em,
            line_height,
            parts: Box::new([letter]),
            width: half_em,
        }
    }

    /// Returns what the text takes when it wraps at a width.
    pub(crate) fn fill(&self, width: f64) -> LineFill {
        LineFill {
            half_em: self.half_em,
            text_per_line: self.text_per_line(width),
            line_height: self.line_height,
        }
    }

    /// Returns the width of the text that goes on a line of a width on average.
    ///
    /// The end of a full line falls into any part of the text, so more often into a wide one, and
    /// that part starts the next line. Each part therefore starts one line, whose share grows with
    /// the width of the part. The line then takes the parts after it, over and over, until the next
    /// one does not fit.
    ///
    /// A line that holds [`LONG_LINE`](Self::LONG_LINE) sentences or more counts as full, because the
    /// room at its end is less than a thousandth of it.
    fn text_per_line(&self, width: f64) -> f64 {
        if width.is_nan() || width / self.width >= Self::LONG_LINE {
            return width;
        }
        let whole_sentences = ((width / self.width).floor() - 1.0).max(0.0) * self.width;
        let sum: f64 = (0..self.parts.len())
            .map(|start| {
                let mut taken = whole_sentences;
                let mut next = self.parts.iter().cycle().skip(start);
                while let Some(part) = next.next()
                    && taken + part.width - part.space <= width
                {
                    taken += part.width;
                }
                let taken = if taken > 0.0 { taken } else { width };
                taken * self.parts[start].width / self.width
            })
            .sum();
        sum.max(1.0)
    }
}

impl Part {
    const EMPTY: Self = Self {
        width: 0.0,
        space: 0.0,
    };
}

/// Returns the width of the glyphs that start at each code unit of a text.
fn widths(lines: &[LineGroupContents], length: usize) -> Vec<f64> {
    let mut widths = vec![0.0; length];
    for group in lines {
        let mut glyphs = group.glyphs.iter().zip(0..);
        let position = |glyph: usize, x: f32| group.pen_positions.get(glyph).copied().unwrap_or(x);
        for run in &group.runs {
            let mut own = glyphs
                .by_ref()
                .take(run.glyph_count as usize)
                .map(|(glyph, index)| (position(index, glyph.x), usize::from(glyph.cluster)))
                .peekable();
            while let Some((x, cluster)) = own.next() {
                let end = own.peek().map_or(run.advance, |(next, _)| *next);
                if let Some(width) = widths.get_mut(run.text_start as usize + cluster) {
                    *width += f64::from(end - x);
                }
            }
        }
    }
    widths
}

#[cfg(test)]
mod tests {
    use super::{Part, SampledScript, ScriptSample, ScriptVotes};

    fn script(text: &str) -> Option<SampledScript> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut votes = ScriptVotes::default();
        for vote in 0..ScriptVotes::COUNT {
            votes.add(&text, vote * text.len() / ScriptVotes::COUNT);
        }
        votes.script()
    }

    #[test]
    fn a_text_has_the_script_of_most_of_its_letters() {
        use SampledScript::{Burmese, Chinese, Cyrillic, Hangul, Japanese, Latin};
        for (text, expected) in [
            ("", Some(Latin)),
            ("2026-12-29", Some(Latin)),
            ("Größe, élan", Some(Latin)),
            ("Самолёт «Ил-2»", Some(Cyrillic)),
            ("새로운 API 키를 설정합니다", Some(Hangul)),
            ("人人生而自由，在尊严和权利上一律平等。", Some(Chinese)),
            ("東京都港区の会社", Some(Japanese)),
            ("လူတိုင်းသည်", Some(Burmese)),
            ("Όλοι οι άνθρωποι", None),
        ] {
            assert_eq!(script(text), expected, "{text}");
        }
    }

    #[test]
    fn a_line_takes_the_parts_that_fit_without_the_space_at_its_end() {
        let part = |width| Part { width, space: 2.0 };
        let sample = |parts: &[Part]| ScriptSample {
            half_em: 4.0,
            line_height: 20.0,
            parts: parts.into(),
            width: parts.iter().map(|part| part.width).sum(),
        };
        let even = sample(&[part(10.0), part(10.0), part(10.0)]);
        for (width, expected) in [
            (5.0, 5.0),
            (17.0, 10.0),
            (18.0, 20.0),
            (98.0, 100.0),
            (1e30, 1e30),
        ] {
            assert!(
                (even.text_per_line(width) - expected).abs() < 1e-9,
                "{width}"
            );
        }
        let uneven = sample(&[part(10.0), part(30.0)]);
        assert!((uneven.text_per_line(30.0) - 25.0).abs() < 1e-9);
    }
}
