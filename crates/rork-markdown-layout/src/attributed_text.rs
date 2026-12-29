//! The text of an element before the typesetter lays it out.
//!
//! The paragraphs of an element share one text, in which each of them holds the separator that ends
//! it. [`TextRun`]s tell the attributes of the text, and the [typesetter](crate::typesetter) takes
//! one paragraph at a time with nothing but its fonts. This module turns the one into the other.
//! [`paragraphs`] cuts the text, [`typesetter_text`] replaces the characters that the typesetter
//! would read in another way, and [`fonts`] finds the fonts of a paragraph.
//!
//! A font can join letters with different attributes in one glyph. [`split_glyphs`] finds such
//! glyphs in the lines, and [`divide`] keeps the typesetter from joining the letters. [`text_runs`]
//! then gives the runs that [`fragment::layout`](crate::fragment::layout) takes.
//!
//! Offsets count UTF-16 code units, from the start of the element's text unless their docs say
//! otherwise.

use std::borrow::Cow;
use std::ops::Range;

use crate::analysis::grapheme_cluster_ends;
use crate::display_list::{LineGroupContents, WritingDirection};
use crate::fragment::{Shape, TextRun};
use crate::typesetter::{ParagraphStyle, StyleRun, TabStop};

/// The most code units of a text that several paragraphs share.
///
/// The typesetter holds the glyphs of a whole text at once while it lays it out.
const LONGEST_SHARED_TEXT: u32 = 4_096;

/// The most tabs that the typesetter places on one line, after which a tab lays out as a space.
const MAX_TABS: usize = 256;

/// The most code units on each side of a glyph that [`word_around`] gives with it.
const MAX_CONTEXT: u32 = 16;

/// A stretch of an element's text whose paragraphs have one style.
#[derive(Clone, Copy, Debug)]
pub struct StyledParagraphs<'a> {
    /// The offset where the stretch ends. It starts where the one before it ends.
    pub end: u32,
    /// The style of the paragraphs.
    pub style: ParagraphStyle<'a>,
}

/// A part of an element's text that the typesetter lays out on its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paragraph {
    /// The offsets of the text, with the separator that ends it.
    pub range: Range<u32>,
    /// The index of the [`StyledParagraphs`] that give its style.
    pub style: usize,
}

/// The font of a stretch of text, which starts where the one before it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextFont {
    /// The offset where the stretch ends.
    pub end: u32,
    /// The index of the font.
    pub font: u16,
}

/// A glyph whose characters differ in attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitGlyph {
    /// The offset of a change of attributes inside the glyph.
    pub change: u32,
    /// The offsets of the glyph's characters.
    pub range: Range<u32>,
    /// The index of the font that draws the glyph.
    pub font: u16,
}

/// A shape that the host draws over a stretch of text.
#[derive(Clone, Debug, PartialEq)]
pub struct TextShape {
    /// The offsets of the text.
    pub range: Range<u32>,
    /// The heights of the shape.
    pub shape: Shape,
}

/// Returns whether a code unit ends a paragraph.
///
/// Other line breaks inside a paragraph are U+2028, which does not end it.
const fn ends_paragraph(unit: u16) -> bool {
    matches!(unit, 0x0A | 0x2029)
}

/// Returns whether a code unit ends a line.
pub(crate) const fn ends_line(unit: u16) -> bool {
    matches!(unit, 0x0A | 0x0C | 0x0D | 0x85 | 0x2028 | 0x2029)
}

/// Returns whether an offset of valid UTF-16 does not lie inside a surrogate pair.
#[must_use]
pub fn is_boundary(text: &[u16], offset: u32) -> bool {
    usize::try_from(offset)
        .ok()
        .and_then(|offset| text.get(offset))
        .is_none_or(|unit| !(0xDC00..0xE000).contains(unit))
}

/// Cuts the text of an element into the parts that the typesetter lays out, or returns `None` when
/// `styles` do not cover the text in order.
///
/// Each paragraph takes the style of its first character. Text that ends with a separator has no
/// paragraph after it, because the typesetter gives the empty line that shows there.
///
/// Paragraphs of one style share a part of up to 4,096 code units when the style gives them a
/// direction and no space between them, as that of code does. They lay out alike either way, and
/// one part for 32 lines takes about 600 bytes a line less than a part for each. The part can grow
/// past that length only by empty lines at its end. A paragraph with a formula shares no part,
/// because a display formula can fill it. Neither does an empty paragraph after one, because an
/// empty line at the start of a longer part has other line spacing.
///
/// `formulas` hold the offsets of the formulas in order.
#[must_use]
pub fn paragraphs(
    text: &[u16],
    styles: &[StyledParagraphs<'_>],
    formulas: &[Range<u32>],
) -> Option<Vec<Paragraph>> {
    let length = u32::try_from(text.len()).ok()?;
    if styles.last().map_or(0, |last| last.end) != length
        || styles.windows(2).any(|pair| pair[1].end < pair[0].end)
    {
        return None;
    }
    let mut found: Vec<Paragraph> = Vec::new();
    let mut formulas = formulas.iter().peekable();
    let mut follows_formula = false;
    let mut style = 0;
    let mut start = 0;
    let mut add = |range: Range<u32>, is_empty: bool| {
        while styles[style].end <= range.start {
            style += 1;
        }
        let mut has_formula = false;
        while formulas
            .next_if(|formula| formula.start < range.end)
            .is_some()
        {
            has_formula = true;
        }
        let can_share = !has_formula && !follows_formula;
        follows_formula = has_formula || follows_formula && is_empty;
        let shares = |last: &&mut Paragraph| {
            let shared = &styles[style].style;
            can_share
                && last.style == style
                && shared.direction.is_some()
                && shared.paragraph_spacing_before == 0.0
                && shared.paragraph_spacing == 0.0
                && (is_empty || range.end - last.range.start <= LONGEST_SHARED_TEXT)
        };
        match found.last_mut().filter(shares) {
            Some(last) => last.range.end = range.end,
            None => found.push(Paragraph { range, style }),
        }
    };
    for (&unit, end) in text.iter().zip(1..) {
        if ends_paragraph(unit) {
            add(start..end, end - start == 1);
            start = end;
        }
    }
    if start < length {
        add(start..length, false);
    }
    Some(found)
}

/// Returns the text of a paragraph as the typesetter takes it, which has as many code units.
///
/// A formula has a line feed for each U+2028, because TeX reads a line feed as the end of a line. A
/// space takes the place of a vertical tab, where the typesetter would end a line, and of each tab
/// after the 256th of a line.
///
/// In plain text, a question mark also takes the place of a character that starts outside ASCII,
/// and U+200D that of each code unit after the first of a character, so that the character stays
/// whole.
///
/// `formulas` hold the offsets of the formulas from the start of the paragraph, in order.
#[must_use]
pub fn typesetter_text<'a>(
    text: &'a [u16],
    formulas: &[Range<u32>],
    is_plain: bool,
) -> Cow<'a, [u16]> {
    let mut replaced = Cow::Borrowed(text);
    if !is_plain && !text.iter().any(|unit| matches!(unit, 0x09 | 0x0B | 0x2028)) {
        return replaced;
    }
    let mut formulas = formulas.iter().peekable();
    let mut starts = is_plain
        .then(|| character_starts(text))
        .into_iter()
        .flatten()
        .peekable();
    let mut tab_count = 0;
    for ((index, &unit), offset) in text.iter().enumerate().zip(0_u32..) {
        let starts_character = starts.next_if_eq(&offset).is_some();
        if ends_paragraph(unit) {
            tab_count = 0;
        } else if unit == 0x09 {
            tab_count += 1;
        }
        while formulas.next_if(|formula| formula.end <= offset).is_some() {}
        let is_in_formula = formulas
            .peek()
            .is_some_and(|formula| formula.contains(&offset));
        let character = if unit == 0x0B || unit == 0x09 && tab_count > MAX_TABS {
            b' '
        } else if unit == 0x2028 && is_in_formula {
            b'\n'
        } else if !is_plain || matches!(unit, 0x09 | 0x20..=0x7E) && starts_character {
            continue;
        } else if ends_line(unit) {
            b'\n'
        } else if starts_character {
            b'?'
        } else {
            replaced.to_mut()[index] = 0x200D;
            continue;
        };
        replaced.to_mut()[index] = character.into();
    }
    replaced
}

/// Returns the offsets in some text where its grapheme clusters start.
fn character_starts(text: &[u16]) -> Vec<u32> {
    let text = String::from_utf16_lossy(text);
    let mut starts = vec![0];
    let mut offset = 0;
    let mut start = 0;
    for end in grapheme_cluster_ends(&text) {
        offset += text[start..end].encode_utf16().map(|_| 1).sum::<u32>();
        start = end;
        starts.push(offset);
    }
    starts
}

/// Finds the UTF-8 offsets of increasing UTF-16 offsets in a text.
#[derive(Clone, Debug)]
pub struct Utf8Offsets<'a> {
    rest: std::slice::Iter<'a, u16>,
    utf16: u32,
    utf8: u32,
}

impl<'a> Utf8Offsets<'a> {
    /// Starts at the first character of a text.
    #[must_use]
    pub fn new(text: &'a [u16]) -> Self {
        Self {
            rest: text.iter(),
            utf16: 0,
            utf8: 0,
        }
    }

    /// Returns the UTF-8 offset of a UTF-16 offset, which is not less than the one asked for
    /// before. An offset past the end of the text gives the end.
    pub fn at(&mut self, offset: u32) -> u32 {
        while self.utf16 < offset
            && let Some(&unit) = self.rest.next()
        {
            self.utf16 += 1;
            self.utf8 += match unit {
                0..0x80 => 1,
                0x80..0x800 | 0xD800..0xE000 => 2,
                _ => 3,
            };
        }
        self.utf8
    }
}

/// Returns the offsets inside an element's text where its attributes apart from the font change, in
/// order.
#[must_use]
pub fn attribute_changes(runs: &[TextRun]) -> Vec<u32> {
    let run = |run: &TextRun| {
        (
            run.color,
            run.background,
            run.link,
            run.is_struck,
            run.is_underlined,
        )
    };
    runs.windows(2)
        .filter(|pair| run(&pair[0]) != run(&pair[1]))
        .map(|pair| pair[0].end)
        .collect()
}

/// Returns the fonts of a part of an element's text, which differ from their neighbors.
///
/// `replacements` give some stretches of the text another font than that of its runs. They come in
/// order and do not overlap.
#[must_use]
pub fn fonts(
    runs: &[TextRun],
    replacements: &[(Range<u32>, u16)],
    part: &Range<u32>,
) -> Vec<TextFont> {
    let mut found: Vec<TextFont> = Vec::new();
    let mut add = |end: u32, font: u16| match found.last_mut() {
        Some(last) if last.font == font => last.end = end,
        _ => found.push(TextFont { end, font }),
    };
    let first = replacements.partition_point(|(range, _)| range.end <= part.start);
    let mut replacements = replacements[first..].iter().peekable();
    let mut start = part.start;
    for run in &runs[runs.partition_point(|run| run.end <= part.start)..] {
        let run_end = run.end.min(part.end);
        while start < run_end {
            while replacements
                .next_if(|(range, _)| range.end <= start)
                .is_some()
            {}
            let (end, font) = match replacements.peek() {
                Some((range, font)) if range.contains(&start) => (range.end, *font),
                Some((range, _)) => (range.start, run.font),
                None => (run_end, run.font),
            };
            start = end.min(run_end);
            add(start, font);
        }
        if start >= part.end {
            break;
        }
    }
    found
}

/// Returns the style of a paragraph that runs right to left, with its indents and tab stops
/// mirrored to the other side.
///
/// The styles of an element with natural direction measure indents from the left edge. The
/// typesetter keeps the head indent of such a paragraph on the left even when the paragraph's first
/// strong character makes it run right to left, so the markers and the text of nested items would
/// all start at the right edge. An explicit direction moves the head indent to the right, and the
/// element's padding stays on the side it was on. The tab stops of such a paragraph count from
/// where each line starts, plus its tail indent. The markers sit on the first line, so each stop
/// moves by where that line starts and by the tail indent.
///
/// `padding` is the space on the left and on the right of the element's text that the indents hold,
/// and `tab_stops` keeps the mirrored stops.
#[must_use]
pub fn right_to_left<'a>(
    style: &ParagraphStyle<'a>,
    padding: (f64, f64),
    tab_stops: &'a mut Vec<TabStop>,
) -> ParagraphStyle<'a> {
    let shift = padding.1 - padding.0;
    let tail_indent = style.tail_indent + shift;
    tab_stops.clear();
    tab_stops.extend(style.tab_stops.iter().map(|stop| TabStop {
        location: stop.location - style.first_line_head_indent - tail_indent,
        ..*stop
    }));
    ParagraphStyle {
        direction: Some(WritingDirection::RightToLeft),
        first_line_head_indent: style.first_line_head_indent + shift,
        head_indent: style.head_indent + shift,
        tail_indent,
        tab_stops,
        ..*style
    }
}

/// Finds the glyphs of a paragraph that changes of attributes lie inside, in the order of the
/// changes.
///
/// `start` is the offset of the paragraph, and `changes` hold the offsets of the changes in order.
#[must_use]
pub fn split_glyphs(
    line_groups: &[LineGroupContents],
    start: u32,
    changes: &[u32],
) -> Vec<SplitGlyph> {
    let mut found = vec![None; changes.len()];
    let mut glyph_starts = Vec::new();
    for group in line_groups {
        for run in &group.runs {
            let run_start = start + run.text_start;
            let run_end = run_start + u32::from(run.text_length);
            let first = changes.partition_point(|&change| change <= run_start);
            let inside = (first..).zip(&changes[first..]);
            for (index, &change) in inside.take_while(|(_, change)| **change < run_end) {
                if index == first {
                    let glyph = usize::try_from(run.first_glyph).unwrap_or(usize::MAX);
                    let count = usize::try_from(run.glyph_count).unwrap_or(usize::MAX);
                    let glyphs = group.glyphs.iter().skip(glyph).take(count);
                    glyph_starts.clear();
                    glyph_starts.extend(glyphs.map(|glyph| run_start + u32::from(glyph.cluster)));
                    glyph_starts.sort_unstable();
                }
                let next = glyph_starts.partition_point(|&glyph| glyph <= change);
                let glyph_start = next
                    .checked_sub(1)
                    .map_or(run_start, |glyph| glyph_starts[glyph]);
                if glyph_start < change {
                    let glyph_end = glyph_starts.get(next).copied().unwrap_or(run_end);
                    found[index] = Some(SplitGlyph {
                        change,
                        range: glyph_start..glyph_end,
                        font: run.font,
                    });
                }
            }
        }
    }
    found.into_iter().flatten().collect()
}

/// Returns the offsets of a glyph's characters and of the letters around them, up to a space, the
/// end of a line or 16 code units on each side, without half of a surrogate pair.
///
/// The form of an Arabic ligature can depend on those letters.
#[must_use]
pub fn word_around(text: &[u16], glyph: &Range<u32>) -> Range<u32> {
    let is_in_word = |offset: u32| {
        usize::try_from(offset)
            .ok()
            .and_then(|offset| text.get(offset))
            .is_some_and(|&unit| unit != 0x20 && !ends_line(unit))
    };
    let mut start = glyph.start;
    while start > glyph.start.saturating_sub(MAX_CONTEXT) && is_in_word(start - 1) {
        start -= 1;
    }
    let mut end = glyph.end;
    while end < glyph.end.saturating_add(MAX_CONTEXT) && is_in_word(end) {
        end += 1;
    }
    if start < glyph.start && !is_boundary(text, start) {
        start += 1;
    }
    if end > glyph.end && !is_boundary(text, end) {
        end -= 1;
    }
    start..end
}

/// Divides the runs of a paragraph at some UTF-8 offsets, so that no ligature joins the letters
/// around one.
///
/// The typesetter shapes two runs of one font apart when their text styles differ, so the text
/// takes another style after each offset. An offset can also lie between two runs, whose letters a
/// fallback font can join. `offsets` come in order.
#[must_use]
pub fn divide(runs: &[StyleRun], offsets: &[u32]) -> Vec<StyleRun> {
    let mut parts = Vec::with_capacity(runs.len() + offsets.len());
    let mut offsets = offsets.iter().copied().peekable();
    let mut style = 0;
    for run in runs {
        let mut start = run.range.start;
        let mut add = |end: u32, style: u16| {
            if start < end {
                parts.push(StyleRun {
                    range: start..end,
                    font: run.font,
                    style,
                });
            }
            start = end;
        };
        while let Some(offset) = offsets.next_if(|&offset| offset < run.range.end) {
            add(offset, style);
            style = 1 - style;
        }
        add(run.range.end, style);
    }
    parts
}

/// Returns the runs that tell the attributes of an element's text to
/// [`fragment::layout`](crate::fragment::layout), and the indices of the runs under each shape.
///
/// The runs end wherever the attributes or the font changes and at the edges of formulas and
/// shapes. A run under several shapes keeps clear of all of them.
///
/// A glyph has the color of its first character. A link that holds that character and ends inside
/// the glyph therefore covers the rest of the glyph too, up to the next link in it.
///
/// `runs` and `fonts` cover the text, and `formulas`, `shapes` and `split_glyphs` come in its
/// order.
#[must_use]
pub fn text_runs(
    runs: &[TextRun],
    fonts: &[TextFont],
    formulas: &[Range<u32>],
    shapes: &[TextShape],
    split_glyphs: &[SplitGlyph],
) -> (Vec<TextRun>, Vec<Range<u32>>) {
    let mut found = Vec::with_capacity(runs.len() + 2 * (formulas.len() + shapes.len()));
    let mut shape_runs: Vec<Range<u32>> = Vec::with_capacity(shapes.len());
    let mut open_shapes: Vec<usize> = Vec::new();
    let mut fonts = fonts.iter().peekable();
    let mut formulas = formulas.iter().peekable();
    let mut link: Option<Link> = None;
    let mut start = 0;
    for run in runs {
        if let Some(number) = run.link {
            let first = link
                .filter(|link| link.number == number && link.text_end == start)
                .map_or(start, |link| link.start);
            let glyph = split_glyphs.partition_point(|glyph| glyph.change < run.end);
            let glyph_end = split_glyphs
                .get(glyph)
                .filter(|glyph| glyph.change == run.end && glyph.range.start >= first)
                .map_or(run.end, |glyph| glyph.range.end);
            link = Some(Link {
                number,
                start: first,
                text_end: run.end,
                end: glyph_end,
            });
        }
        while start < run.end {
            let mut end = run.end;
            let mut part = TextRun {
                is_formula: false,
                shape: None,
                ..*run
            };
            while fonts.next_if(|font| font.end <= start).is_some() {}
            if let Some(font) = fonts.peek() {
                part.font = font.font;
                end = end.min(font.end);
            }
            if let Some(link) = link.filter(|link| run.link.is_none() && link.end > start) {
                part.link = Some(link.number);
                end = end.min(link.end);
            }
            while formulas.next_if(|formula| formula.end <= start).is_some() {}
            if let Some(formula) = formulas.peek() {
                part.is_formula = formula.start <= start;
                end = end.min(if part.is_formula {
                    formula.end
                } else {
                    formula.start
                });
            }
            let index = u32::try_from(found.len()).unwrap_or(u32::MAX);
            open_shapes.retain(|&shape| shapes[shape].range.end > start);
            while let Some(shape) = shapes.get(shape_runs.len()) {
                if shape.range.start > start {
                    end = end.min(shape.range.start);
                    break;
                }
                open_shapes.push(shape_runs.len());
                shape_runs.push(index..index);
            }
            for &open in &open_shapes {
                let TextShape { range, shape } = &shapes[open];
                end = end.min(range.end);
                part.shape = Some(part.shape.map_or(*shape, |held| held.joined(*shape)));
                shape_runs[open].end = index.saturating_add(1);
            }
            part.end = end;
            found.push(part);
            start = end;
        }
    }
    (found, shape_runs)
}

/// The link that the text up to an offset belongs to.
#[derive(Clone, Copy)]
struct Link {
    number: u32,
    start: u32,
    /// The offset where the link's own text ends.
    text_end: u32,
    /// The offset where the last glyph of that text ends.
    end: u32,
}
