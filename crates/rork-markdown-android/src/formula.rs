//! The parts of formulas that are wider than their line and scroll sideways on cards of their own.

use rork_markdown_layout::font_state::{CheckedLineGroups, ElementLayout};
use rork_markdown_layout::fragment::{Line, Rectangle};
use rork_markdown_layout::geometry::LineGroups;

use crate::card::{Card, CardId};
use crate::drawing::{self, Drawing, Frame};
use crate::style::DRAWING_SHIFT;

/// How far past the ink of a line its pixels can reach to a side.
const REACH: f64 = 2.0;

/// The name of a part of a formula that no line can break.
///
/// It stays the same while the text grows and when the width changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FormulaPart {
    /// The UTF-16 offset of the formula's opening delimiter in the source text.
    pub formula: u32,
    /// The UTF-16 offset of the part in the text of the formula.
    pub offset: u32,
}

/// A line that holds only a part of a formula, which is wider than the line.
#[derive(Clone)]
pub struct WideFormula {
    pub part: FormulaPart,
    /// The index of the line in its element.
    pub line: usize,
    /// The part of the element in which the formula shows.
    pub frame: Frame,
    /// How far the formula can move to the left.
    pub farthest: f64,
    pub drawing: Drawing,
}

impl WideFormula {
    /// Returns the wide formulas of an element in the order of their lines, without their drawings.
    ///
    /// `groups` are the line groups of the element's paragraphs.
    pub fn all_in(layout: &ElementLayout, groups: &[CheckedLineGroups<'_>]) -> Box<[Self]> {
        let lines = layout.fragment.lines.iter().enumerate();
        let wide = lines.filter(|(_, line)| line.has_wide_formula);
        wide.filter_map(|(index, line)| Self::on(line, index, &groups[line.paragraph]))
            .collect()
    }

    /// The frame starts left of the line where the ink does, such as that of an italic f, and holds
    /// an underline below the formula.
    fn on(line: &Line, index: usize, groups: &CheckedLineGroups<'_>) -> Option<Self> {
        let inline_box = drawing::parts(line).find_map(|(group, index)| {
            let group = groups.group(group)?;
            let part = group.line(index)?;
            group.inline_boxes_of(&part).find(|part| part.scrolls)
        })?;
        let (left, right) = (line.left, line.left + line.width);
        let (ink_left, ink_right) = line.drawn.unwrap_or((left, right));
        let left = left.min(ink_left - REACH).floor();
        let right = right.floor().max(left);
        let bottom = line
            .painted
            .map_or(line.held.1, |(_, bottom)| bottom.max(line.held.1));
        Some(Self {
            part: FormulaPart {
                formula: inline_box.object_id,
                offset: inline_box
                    .text_start
                    .saturating_sub(inline_box.object_text_start),
            },
            line: index,
            frame: Frame {
                left,
                top: line.held.0.floor(),
                right,
                bottom: (bottom + DRAWING_SHIFT).ceil(),
            },
            farthest: ((ink_right + REACH).ceil() - right).max(0.0),
            drawing: Drawing::default(),
        })
    }

    /// Returns the card of the formula in an element that starts at a height of the document.
    pub fn card(&self, block: u64, top: f64) -> Card {
        let frame = Frame {
            top: top + self.frame.top,
            bottom: top + self.frame.bottom,
            ..self.frame
        };
        Card {
            id: CardId {
                block,
                formula: Some(self.part),
            },
            outside: frame,
            frame,
            radius: 0.0,
            top_radius: 0.0,
            offsets: 0.0..self.farthest,
            lacks_lines: false,
            columns: Vec::new(),
        }
    }
}

/// Returns the drawing that holds a line, which is that of its wide formula or else that of the text.
pub fn drawing_of<'a>(
    line: usize,
    text: &'a mut Drawing,
    formulas: &'a mut [WideFormula],
) -> &'a mut Drawing {
    match formulas.binary_search_by_key(&line, |formula| formula.line) {
        Ok(index) => &mut formulas[index].drawing,
        Err(_) => text,
    }
}

/// Adds a rule of a formula, such as a fraction bar.
///
/// Android moves each glyph to a whole pixel. The bar of a radical moves as far as its sign, so that
/// the two meet.
pub fn draw_rule(drawing: &mut Drawing, rule: &Rectangle, lines: &[Line]) {
    let baseline = lines.get(rule.line).map_or(0.0, |line| line.baseline);
    let shift = baseline.round() - baseline;
    let sign = rule.sign_baseline.map_or(0.0, |sign| sign + shift);
    let top = rule.y + shift + sign.round() - sign;
    let frame = Frame {
        left: rule.x,
        top,
        right: rule.x + rule.width,
        bottom: top + rule.height,
    };
    drawing.fill(rule.color, 0.0, frame);
}
