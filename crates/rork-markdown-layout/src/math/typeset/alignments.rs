//! Alignments, which LaTeX's `array` and the environments of amsmath build.
//!
//! The lengths are those of LaTeX in a 10 point document with a 12 point `\baselineskip`, in ems
//! of the text size, because TeX sets the cells of an alignment as lists of their own at full
//! size even inside a script.

use std::ops::Range;

use read_fonts::tables::math::MathConstant;
use rork_markdown_math::{Alignment, AlignmentKind, ColumnAlignment, Rule, Style, Tag};

use super::{BASELINE_SKIP, LINE_SKIP, MathStyle, Typesetter};
use crate::math::boxes::MathBox;
use crate::math::{Error, MathSize};

/// LaTeX's `\arraycolsep`, the space on each side of a column of an `array`, 5 points.
const COLUMN_SPACE: f64 = 0.5;

/// LaTeX's `\arrayrulewidth`, the thickness of the rules of an `array`, 0.4 points.
const RULE_THICKNESS: f64 = 0.04;

/// LaTeX's `\doublerulesep`, the distance from one rule to the next of a pair, 2 points.
const DOUBLE_RULE_SPACE: f64 = 0.2;

/// arydshln's `\dashlinedash`, the length of each dash of a dashed rule, 4 points.
const DASH: f64 = 0.4;

/// arydshln's `\dashlinegap`, the space between two dashes of a dashed rule, 4 points.
const DASH_GAP: f64 = 0.4;

/// How far in ems the room of a dashed rule may fall short of another whole dash and still hold
/// it. The math list rounds each length to a scaled point of its unit, so a rule that its source
/// makes an exact number of dashes long can come out a few scaled points short.
const DASH_ROUNDING: f64 = 1.0 / 1024.0;

/// The height and depth of LaTeX's strut, 0.7 and 0.3 of a 12 point `\baselineskip`, which
/// amsmath's alignments of lines and mathtools' cases use as it is and an `array` scales by its
/// `\arraystretch`.
const STRUT: (f64, f64) = (0.84, 0.36);

/// amsmath's `\minalignsep`, the space before each pair of columns of `aligned` after the first,
/// 10 points.
const PAIR_SPACE: f64 = 1.0;

/// The `\quad` between the two columns of `cases` and of mathtools' cases.
const QUAD: f64 = 1.0;

/// amsmath's `\thickspace` in text, the space between the columns of `smallmatrix`.
const THICK_SPACE: f64 = 0.2777;

/// How far in ems the room between two rows may fall short of `\lineskiplimit` and still reach
/// it, because lengths in points carry rounding that TeX's whole scaled points do not.
const ROUNDING: f64 = 1.0 / 65_536.0;

/// The glue between the rows of an alignment, which TeX puts between boxes in a vertical list
/// from its `\baselineskip`, `\lineskip` and `\lineskiplimit`.
#[derive(Clone, Copy)]
struct LineSpacing {
    baseline_skip: f64,
    line_skip: f64,
    line_skip_limit: f64,
    rounding: f64,
}

impl LineSpacing {
    /// Returns the glue between a row of `depth` and the row of `height` below it.
    fn glue(self, depth: f64, height: f64) -> f64 {
        let glue = self.baseline_skip - depth - height;
        if glue >= self.line_skip_limit - self.rounding {
            glue
        } else {
            self.line_skip
        }
    }
}

impl Typesetter<'_> {
    /// Returns the spacing of the rows of an alignment of `kind`, in points of `em`.
    ///
    /// LaTeX's `array` sets `\baselineskip` and `\lineskip` to zero, so its rows touch. amsmath
    /// spreads its alignments of lines by `\jot`, 3 points, as mathtools spreads its cases, which
    /// makes their `\baselineskip` 15 points, their `\lineskip` 4 and their `\lineskiplimit` 3.
    /// `smallmatrix` sets a `\baselineskip` of 6 points and a `\lineskip` and `\lineskiplimit` of
    /// 1.5. `subarray` puts its baselines as far apart as the two parts of `\atop` in script style
    /// and sets its `\lineskip` and `\lineskiplimit` to the least gap between them, which amsmath
    /// reads from the `StackTopShiftUp`, `StackBottomShiftDown` and `StackGapMin` of an OpenType
    /// font in script style.
    fn line_spacing(&self, kind: AlignmentKind, em: f64) -> LineSpacing {
        let (baseline_skip, line_skip, line_skip_limit) = match kind {
            AlignmentKind::Matrix | AlignmentKind::Array | AlignmentKind::Cases => (0.0, 0.0, 0.0),
            AlignmentKind::SmallMatrix => (0.6 * em, 0.15 * em, 0.15 * em),
            AlignmentKind::Subarray => {
                let script = MathStyle {
                    style: Style::Script,
                    cramped: false,
                };
                let gap = self.length(MathConstant::StackGapMin, script);
                let baseline_skip = self.length(MathConstant::StackTopShiftUp, script)
                    + self.length(MathConstant::StackBottomShiftDown, script);
                (baseline_skip, gap, gap)
            }
            AlignmentKind::Aligned
            | AlignmentKind::AlignedAt
            | AlignmentKind::Gathered
            | AlignmentKind::Equation
            | AlignmentKind::MathtoolsCases => (1.5 * em, 0.4 * em, 0.3 * em),
        };
        LineSpacing {
            baseline_skip,
            line_skip,
            line_skip_limit,
            rounding: ROUNDING * em,
        }
    }

    /// Typesets an alignment centered on the math axis of `style`, as LaTeX's `\vcenter` sets it.
    ///
    /// Each cell is a list of its own in the alignment's style, and each column is as wide as its
    /// widest cell. The alignment is never narrower than nothing, because `\vcenter` packs it as a
    /// vertical box, and its height and depth are those of the stacked rows, so a cell that a
    /// negative length after `\\` moves past an edge reaches out of the box, as in TeX. The rules
    /// come before the cells, row by row, each row's horizontal rules before its vertical ones,
    /// and a dashed rule comes as its dashes in order. Each rule counts once against the formula's
    /// bound before the rows stack, and the further dashes of a dashed rule count once its length
    /// is known. `smallmatrix` has a thin space of `style` on each side, as amsmath's `\,` puts it
    /// there.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] with the range of the first tag for an alignment with a
    /// tagged row, any error of typesetting a cell, and [`Error::TooLarge`] when its cells and
    /// rules would pass the formula's bound.
    pub(super) fn alignment(
        &mut self,
        alignment: &Alignment,
        style: MathStyle,
    ) -> Result<MathBox, Error> {
        if let Some(tag) = first_tag(alignment) {
            return Err(Error::Unsupported(tag.range.clone()));
        }
        Ok(self.stacked_rows(alignment, &[], style)?.0)
    }

    /// Typesets an alignment that is the whole of a display formula and has a tagged row, and
    /// returns its rows with the boxes of their tags beside its box.
    ///
    /// amsmath puts a strut in the box of a row's tag, and the tag counts for the height and the
    /// depth of its row.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] with the range of the first tag when the alignment is not
    /// one of lines or holds a horizontal rule, and otherwise the errors of [`Self::alignment`].
    pub(super) fn tagged_alignment(
        &mut self,
        alignment: &Alignment,
        style: MathStyle,
    ) -> Result<(MathBox, Vec<TaggedRow>), Error> {
        let of_lines = matches!(
            alignment.kind,
            AlignmentKind::Aligned | AlignmentKind::AlignedAt | AlignmentKind::Gathered
        );
        let has_rules = !alignment.rules_after_rows.is_empty()
            || alignment
                .rows
                .iter()
                .any(|row| !row.rules_before.is_empty());
        if let Some(tag) = first_tag(alignment).filter(|_| !of_lines || has_rules) {
            return Err(Error::Unsupported(tag.range.clone()));
        }
        let em = self.points(MathSize::Text);
        let mut tags = Vec::with_capacity(alignment.rows.len());
        for row in &alignment.rows {
            let mut tag = row.tag.as_ref().map(|tag| self.tag(tag)).transpose()?;
            if let Some(tag) = &mut tag {
                tag.height = tag.height.max(STRUT.0 * em);
                tag.depth = tag.depth.max(STRUT.1 * em);
            }
            tags.push(tag);
        }
        let (table, mut rows) = self.stacked_rows(alignment, &tags, style)?;
        for (row, tag) in rows.iter_mut().zip(tags) {
            row.tag = tag;
        }
        Ok((table, rows))
    }

    /// Typesets an alignment as [`Self::alignment`] describes, with the box of each row's tag in
    /// `tags`, which is empty for an alignment without a tag. Returns the alignment's box and the
    /// places of its rows without their tags, which are empty when `tags` is.
    fn stacked_rows(
        &mut self,
        alignment: &Alignment,
        tags: &[Option<MathBox>],
        style: MathStyle,
    ) -> Result<(MathBox, Vec<TaggedRow>), Error> {
        let em = self.points(MathSize::Text);
        let cell_style = MathStyle {
            style: alignment.style,
            cramped: false,
        };
        self.produce(
            alignment
                .rows
                .iter()
                .map(|row| row.cells.len())
                .fold(0, usize::saturating_add),
        )?;
        let mut rows = Vec::with_capacity(alignment.rows.len());
        for row in &alignment.rows {
            let mut cells = Vec::with_capacity(row.cells.len());
            for cell in &row.cells {
                cells.push(self.items(&cell.items, cell_style)?);
            }
            rows.push(cells);
        }
        let columns = Columns::of(alignment, &rows, em);
        let horizontal: usize = alignment
            .rows
            .iter()
            .map(|row| row.rules_before.len())
            .fold(0, usize::saturating_add)
            .saturating_add(alignment.rules_after_rows.len());
        let vertical = rows
            .iter()
            .map(|cells| columns.rules_of(cells.len()).len())
            .fold(0_usize, usize::saturating_add);
        self.produce(vertical.saturating_add(horizontal))?;
        let text = MathStyle {
            style: Style::Text,
            cramped: false,
        };
        let lengths: Vec<f64> = alignment
            .rows
            .iter()
            .map(|row| self.space(row.space_after, text))
            .collect();
        let spacing = self.line_spacing(alignment.kind, em);
        let stack = Stack::of(alignment, (&rows, tags), &lengths, &columns, spacing, em);
        let top = stack.height / 2.0 + self.length(MathConstant::AxisHeight, style);
        let x_height = self.length(MathConstant::AccentBaseHeight, cell_style);
        let mut table = MathBox::kern(columns.width.max(0.0));
        self.add_lines(&mut table, &stack.rules, top)?;
        let mut placed = Vec::with_capacity(tags.len());
        for (index, (cells, baseline)) in rows.into_iter().zip(stack.baselines).enumerate() {
            let first = (table.glyphs.len(), table.rules.len());
            let mut row = TaggedRow {
                centers: alignment.kind == AlignmentKind::Gathered && columns.widths.len() == 1,
                baseline: baseline - top,
                shift: stack.shifts.get(index).copied().unwrap_or(0.0),
                ..TaggedRow::default()
            };
            for (column, cell) in cells.into_iter().enumerate() {
                let room = columns.widths[column] - cell.width;
                let offset = match column_alignment(alignment, column) {
                    ColumnAlignment::Left => 0.0,
                    ColumnAlignment::Center => room / 2.0,
                    ColumnAlignment::Right => room,
                };
                let left = columns.lefts[column] + offset;
                row.depth = row.depth.max(cell.depth);
                if row.centers {
                    row.left = left;
                    row.right = left + cell.width.max(0.0);
                } else if cell.width > 0.0 {
                    row.right = (left + cell.width).max(0.0);
                }
                if index == 0 {
                    table.place(cell, left, baseline - top);
                } else {
                    table.place_lower_row(cell, left, baseline - top, x_height);
                }
            }
            if !tags.is_empty() {
                row.glyphs = first.0..table.glyphs.len();
                row.rules = first.1..table.rules.len();
                placed.push(row);
            }
        }
        table.height = top;
        table.depth = stack.height - top;
        if alignment.kind != AlignmentKind::SmallMatrix {
            return Ok((table, placed));
        }
        let thin = self.mu(3, style);
        let mut spaced = MathBox::kern(table.width + 2.0 * thin);
        spaced.place(table, thin, 0.0);
        Ok((spaced, placed))
    }

    /// Adds the rules of an alignment, which count from its top edge, to its box, whose baseline
    /// lies `top` below that edge, and draws a dashed rule as its dashes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TooLarge`] when the dashes would pass the formula's bound.
    fn add_lines(&mut self, table: &mut MathBox, lines: &[Line], top: f64) -> Result<(), Error> {
        let em = self.points(MathSize::Text);
        for line in lines {
            let [left, line_top, width, height] = line.bounds;
            let line_top = line_top - top;
            if line.rule == Rule::Solid || width <= 0.0 || height <= 0.0 {
                table.add_rule(left, line_top, width, height);
                continue;
            }
            let (start, length) = if line.vertical {
                (line_top, height)
            } else {
                (left, width)
            };
            let pieces = dashes(start, length, em, self.items_left.saturating_add(1))
                .ok_or(Error::TooLarge)?;
            self.produce(pieces.len().saturating_sub(1))?;
            for (piece_start, piece_length) in pieces {
                if line.vertical {
                    table.add_rule(left, piece_start, width, piece_length);
                } else {
                    table.add_rule(piece_start, line_top, piece_length, height);
                }
            }
        }
        Ok(())
    }
}

/// A row of a display formula with a tag, from the left edge of the formula's box and its
/// baseline, whose fields are those of [`FormulaRow`](crate::math::FormulaRow) in `f64`.
#[derive(Default)]
pub(super) struct TaggedRow {
    pub(super) glyphs: Range<usize>,
    pub(super) rules: Range<usize>,
    pub(super) left: f64,
    pub(super) right: f64,
    pub(super) baseline: f64,
    /// The depth of the row's cells, without the strut and the tag.
    pub(super) depth: f64,
    pub(super) centers: bool,
    /// How far the rows below move down when the tag moves below the row.
    pub(super) shift: f64,
    pub(super) tag: Option<MathBox>,
}

/// Returns the first tag among the rows of an alignment.
fn first_tag(alignment: &Alignment) -> Option<&Tag> {
    alignment.rows.iter().find_map(|row| row.tag.as_ref())
}

/// Returns the y of a tag's baseline below that of its row when the tag moves below the row,
/// whose depth is `depth`, as TeX's interline glue with LaTeX's `\normalbaselines` sets a tag of
/// `height` there, in points of `em`.
pub(super) fn shifted_baseline(depth: f64, height: f64, em: f64) -> f64 {
    let reach = depth + height;
    if reach <= BASELINE_SKIP * em {
        BASELINE_SKIP * em
    } else {
        reach + LINE_SKIP * em
    }
}

/// The columns of an alignment and its vertical rules, from its left edge.
struct Columns {
    /// The width of each column, which is that of its widest cell.
    widths: Vec<f64>,
    /// The left of each column's cells.
    lefts: Vec<f64>,
    /// The vertical rules, from left to right.
    rules: Vec<VerticalRule>,
    /// The left and right ends of a horizontal rule.
    across: (f64, f64),
    /// The width of the alignment.
    width: f64,
}

/// A vertical rule of an `array`.
struct VerticalRule {
    /// The x of the rule's middle.
    center: f64,
    /// The column whose template LaTeX's preamble puts the rule in, which is the first column for
    /// a rule before it and the column before the rule otherwise.
    column: usize,
    /// Whether the rule is solid or dashed.
    rule: Rule,
}

impl Columns {
    /// Places the columns of an alignment whose cells, row by row, are `rows`, in points of `em`.
    ///
    /// The columns sit as far apart as the environment's preamble puts them. A vertical rule sits
    /// on the middle of the space between two columns and takes no width, and a second rule sits
    /// `\doublerulesep` past the first. A horizontal rule spans the alignment, and in a matrix
    /// other than `smallmatrix` it also spans the `\arraycolsep` at each outer edge. amsmath builds
    /// those matrices as an `array`, whose rule spans that space, and takes the space back outside
    /// the `array` with `\hskip -\arraycolsep`, so the rule reaches past the matrix's box.
    fn of(alignment: &Alignment, rows: &[Vec<MathBox>], em: f64) -> Self {
        let mut widths: Vec<f64> = Vec::new();
        for cells in rows {
            for (column, cell) in cells.iter().enumerate() {
                match widths.get_mut(column) {
                    Some(width) => *width = width.max(cell.width),
                    None => widths.push(cell.width),
                }
            }
        }
        let count = widths.len();
        let array = alignment.kind == AlignmentKind::Array;
        let mut lefts = Vec::with_capacity(count);
        let mut rules = Vec::new();
        let mut x = 0.0;
        if array {
            let first = alignment
                .columns
                .first()
                .map_or(&[][..], |column| &column.rules_before);
            x = vertical_rules(&mut rules, x, first, 0, em);
        }
        for (column, width) in widths.iter().enumerate() {
            let (before, after) = column_spaces(alignment.kind, column, count);
            lefts.push(x + before * em);
            x += before * em + width + after * em;
            if array {
                x = vertical_rules(&mut rules, x, alignment.rules_after(column), column, em);
            }
        }
        let outer = if alignment.kind == AlignmentKind::Matrix {
            COLUMN_SPACE * em
        } else {
            0.0
        };
        Self {
            widths,
            lefts,
            rules,
            across: (-outer, x + outer),
            width: x,
        }
    }

    /// Returns the vertical rules that a row of `cells` cells draws, which are those in the
    /// templates of its cells.
    fn rules_of(&self, cells: usize) -> &[VerticalRule] {
        &self.rules[..self.rules.partition_point(|rule| rule.column < cells)]
    }
}

/// The rows of an alignment and its rules, from its top edge down.
struct Stack {
    /// The baseline of each row.
    baselines: Vec<f64>,
    /// How far the rows below each row move down when the row's tag moves below it, or nothing
    /// for an alignment without a tag.
    shifts: Vec<f64>,
    /// The rules, in the order that the box holds them.
    rules: Vec<Line>,
    /// The height and depth of the alignment together.
    height: f64,
}

impl Stack {
    /// Stacks the rows of an alignment whose cells, row by row, are `rows` and whose tags are
    /// `tags`, with the glue that `spacing` puts between them, in points of `em`. `tags` is empty
    /// for an alignment without a tag, and `lengths` holds the length in points after the `\\` that
    /// ends each row.
    ///
    /// The rows stack as TeX stacks boxes with the environment's spacing, each at least as tall
    /// and as deep as its strut. A positive length makes a row of an `array`, of `cases` or of a
    /// matrix other than `smallmatrix` at least as deep as its strut and the length together, as
    /// LaTeX's `array` puts a rule that deep in the row. Any other length is space below the row,
    /// as amsmath's `\\` always puts it. TeX adds that space apart from the glue between the rows,
    /// which it works out from the rows alone, as if the length were not there.
    ///
    /// A horizontal rule from `\hline` or `\hdashline` takes its thickness of room between two rows
    /// and spans as far as [`Columns::of`] says. TeX puts no glue between rows next to a rule, but
    /// the space from the length after the `\\` before it still comes first. Each row's vertical
    /// rules span the row, so a dashed one starts and ends with half a dash, which joins the half
    /// of the next row into a whole dash where the rows touch. arydshln dashes such a rule down all
    /// the rows at once instead, so its dashes fall elsewhere along the rule.
    fn of(
        alignment: &Alignment,
        (rows, tags): (&[Vec<MathBox>], &[Option<MathBox>]),
        lengths: &[f64],
        columns: &Columns,
        spacing: LineSpacing,
        em: f64,
    ) -> Self {
        let (strut_height, strut_depth) = strut(alignment);
        let thickness = RULE_THICKNESS * em;
        let mut rules = Vec::new();
        let mut baselines = Vec::with_capacity(rows.len());
        let mut shifts: Vec<f64> = Vec::with_capacity(tags.len());
        let mut y = 0.0;
        let mut previous_depth = None;
        let mut depth_with_tag_below = None;
        for (index, ((row, cells), &space)) in
            alignment.rows.iter().zip(rows).zip(lengths).enumerate()
        {
            let tag = tags.get(index).and_then(Option::as_ref);
            y = horizontal_rules(&mut rules, y, &row.rules_before, columns.across, em);
            if !row.rules_before.is_empty() {
                previous_depth = None;
            }
            let height = cells
                .iter()
                .chain(tag)
                .map(|cell| cell.height)
                .fold(strut_height * em, f64::max);
            let mut depth = cells
                .iter()
                .chain(tag)
                .map(|cell| cell.depth)
                .fold(strut_depth * em, f64::max);
            let glue_below = match alignment.kind {
                AlignmentKind::Matrix | AlignmentKind::Array | AlignmentKind::Cases
                    if space > 0.0 =>
                {
                    depth = depth.max(strut_depth * em + space);
                    0.0
                }
                _ => space,
            };
            if let Some(previous) = previous_depth {
                let glue = spacing.glue(previous, height);
                if let (Some(below), Some(shift)) = (depth_with_tag_below, shifts.last_mut()) {
                    *shift = below + spacing.glue(below, height) - previous - glue;
                }
                y += glue;
            }
            rules.extend(columns.rules_of(cells.len()).iter().map(|rule| Line {
                bounds: [rule.center - thickness / 2.0, y, thickness, height + depth],
                vertical: true,
                rule: rule.rule,
            }));
            baselines.push(y + height);
            y += height + depth + glue_below;
            previous_depth = Some(depth);
            depth_with_tag_below = tag.map(|tag| {
                let cells = cells.iter().map(|cell| cell.depth).fold(0.0, f64::max);
                depth.max(shifted_baseline(cells, tag.height, em) + tag.depth)
            });
            if !tags.is_empty() {
                shifts.push(0.0);
            }
        }
        let height = horizontal_rules(
            &mut rules,
            y,
            &alignment.rules_after_rows,
            columns.across,
            em,
        );
        Self {
            baselines,
            shifts,
            rules,
            height,
        }
    }
}

/// A rule of an alignment, whole even when it is dashed.
struct Line {
    /// The left, top, width and height of the rule.
    bounds: [f64; 4],
    /// Whether the rule runs down the alignment rather than across it.
    vertical: bool,
    /// Whether the rule is solid or dashed.
    rule: Rule,
}

/// Adds the vertical rules of `kinds` in the template of `column` from `x` on and returns the x
/// after them, as LaTeX's `|` lets each rule take no width and puts `\doublerulesep` between two
/// rules. arydshln's `:` does the same for a dashed rule.
fn vertical_rules(
    rules: &mut Vec<VerticalRule>,
    x: f64,
    kinds: &[Rule],
    column: usize,
    em: f64,
) -> f64 {
    let mut x = x;
    for (index, &rule) in kinds.iter().enumerate() {
        if index > 0 {
            x += DOUBLE_RULE_SPACE * em;
        }
        rules.push(VerticalRule {
            center: x,
            column,
            rule,
        });
    }
    x
}

/// Adds the horizontal rules of `kinds` from `y` down, each from the left to the right end of
/// `across`, and returns the y below them. LaTeX's `\hline` takes the rule's thickness of room, as
/// arydshln's `\hdashline` does, and a second rule starts `\doublerulesep` below the first.
fn horizontal_rules(
    rules: &mut Vec<Line>,
    y: f64,
    kinds: &[Rule],
    across: (f64, f64),
    em: f64,
) -> f64 {
    let (left, right) = across;
    let thickness = RULE_THICKNESS * em;
    let mut y = y;
    for (index, &rule) in kinds.iter().enumerate() {
        if index > 0 {
            y += DOUBLE_RULE_SPACE * em - thickness;
        }
        rules.push(Line {
            bounds: [left, y, right - left, thickness],
            vertical: false,
            rule,
        });
        y += thickness;
    }
    y
}

/// Returns the start and length of each dash of a dashed rule that starts at `start` and runs
/// `length`, in points of `em`, or `None` when the dashes would be more than `most`.
///
/// arydshln draws half a dash at each end and as many whole dashes between them as fit with a gap
/// on each side, and it spreads the room left over evenly before, between and after the whole
/// dashes, as TeX's `\xleaders` does. A rule too short for both halves and a gap draws the halves
/// alone, and one no longer than a dash draws as one piece. The lengths that decide how many pieces
/// there are round to whole scaled points of the em first, as TeX keeps every length in scaled
/// points, so a rule whose length is a sum of lengths in ems has as many dashes at every size,
/// unless a script's scale puts it on half a scaled point, where rounding can go either way. The
/// advances of glyphs round differently at each size, so a rule as long as some glyphs can gain or
/// lose a dash at the edge. A whole dash that misses its room by no more than [`DASH_ROUNDING`]
/// still fits.
fn dashes(start: f64, length: f64, em: f64, most: usize) -> Option<Vec<(f64, f64)>> {
    let scaled = |ems: f64| (ems * 65_536.0).round();
    let span = scaled(length / em);
    if span <= scaled(DASH) {
        return (most > 0).then(|| vec![(start, length)]);
    }
    let most = most.checked_sub(2)?;
    let room = span - scaled(DASH + DASH_GAP) + scaled(DASH_ROUNDING);
    let whole = if room < 0.0 {
        0
    } else {
        most_that_fit(most, |steps| {
            scaled(count(steps) * (DASH + DASH_GAP)) <= room
        })?
    };
    let dash = DASH * em;
    let gap = DASH_GAP * em;
    let half = dash / 2.0;
    let end = start + length;
    let left = length - dash - gap - count(whole) * (dash + gap);
    let share = left.max(0.0) / (count(whole) + 1.0);
    let mut pieces = Vec::with_capacity(whole + 2);
    pieces.push((start, half));
    let mut x = start + half + gap + share;
    for _ in 0..whole {
        pieces.push((x, dash));
        x += dash + gap + share;
    }
    pieces.push((end - half, half));
    Some(pieces)
}

/// Returns the largest count up to `most` that `fits`, or `None` when a larger one fits too. A count
/// fits only when every smaller one does.
fn most_that_fit(most: usize, fits: impl Fn(usize) -> bool) -> Option<usize> {
    if fits(most.saturating_add(1)) {
        return None;
    }
    let (mut low, mut high) = (0, most);
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        if fits(middle) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    Some(low)
}

/// Returns `steps` as a float, which is exact for any count that the formula's bound allows.
fn count(steps: usize) -> f64 {
    f64::from(u32::try_from(steps).unwrap_or(u32::MAX))
}

/// Returns the height and depth in ems of the strut in each row of `alignment`, which is none for
/// `smallmatrix` and `subarray`. The `\arraystretch` of the alignment scales the strut of an
/// `array` and of the environments that amsmath builds on one.
fn strut(alignment: &Alignment) -> (f64, f64) {
    match alignment.kind {
        AlignmentKind::SmallMatrix | AlignmentKind::Subarray => (0.0, 0.0),
        AlignmentKind::Matrix | AlignmentKind::Array | AlignmentKind::Cases => {
            let stretch = f64::from(alignment.array_stretch) / 65_536.0;
            (STRUT.0 * stretch, STRUT.1 * stretch)
        }
        AlignmentKind::Aligned
        | AlignmentKind::AlignedAt
        | AlignmentKind::Gathered
        | AlignmentKind::Equation
        | AlignmentKind::MathtoolsCases => STRUT,
    }
}

/// Returns the space in ems before and after the cells of a column.
///
/// An `array` puts `\arraycolsep` on each side of every column, and a matrix drops it at the outer
/// edges, as amsmath's negative `\arraycolsep` around the matrix does. `smallmatrix` puts
/// `\thickspace` before each column but the first, and `subarray` puts none beside its one column.
/// `cases` puts a quad after its first column, whose template holds it, so the quad stays when no
/// row has a second cell. mathtools' cases put the quad at the start of the second column's
/// template instead, so it comes only with a second column. `aligned` puts `\minalignsep` before
/// each pair of columns but the first, because amsmath takes the space after the last pair back,
/// and `alignedat` puts nothing between its pairs.
fn column_spaces(kind: AlignmentKind, column: usize, columns: usize) -> (f64, f64) {
    let first = column == 0;
    let last = column + 1 == columns;
    let inner = |edge: bool, space: f64| if edge { 0.0 } else { space };
    match kind {
        AlignmentKind::Matrix | AlignmentKind::Gathered | AlignmentKind::Equation => {
            (inner(first, COLUMN_SPACE), inner(last, COLUMN_SPACE))
        }
        AlignmentKind::SmallMatrix => (inner(first, THICK_SPACE), 0.0),
        AlignmentKind::Array => (COLUMN_SPACE, COLUMN_SPACE),
        AlignmentKind::Cases => (0.0, if first { QUAD } else { 0.0 }),
        AlignmentKind::MathtoolsCases => (if column == 1 { QUAD } else { 0.0 }, 0.0),
        AlignmentKind::Aligned if column.is_multiple_of(2) => (inner(first, PAIR_SPACE), 0.0),
        AlignmentKind::Subarray | AlignmentKind::Aligned | AlignmentKind::AlignedAt => (0.0, 0.0),
    }
}

/// Returns how the cells of a column align.
fn column_alignment(alignment: &Alignment, column: usize) -> ColumnAlignment {
    match alignment.kind {
        AlignmentKind::Matrix
        | AlignmentKind::SmallMatrix
        | AlignmentKind::Gathered
        | AlignmentKind::Equation => ColumnAlignment::Center,
        AlignmentKind::Array | AlignmentKind::Subarray => alignment
            .columns
            .get(column)
            .map_or(ColumnAlignment::Center, |column| column.alignment),
        AlignmentKind::Aligned | AlignmentKind::AlignedAt if column.is_multiple_of(2) => {
            ColumnAlignment::Right
        }
        AlignmentKind::Cases
        | AlignmentKind::MathtoolsCases
        | AlignmentKind::Aligned
        | AlignmentKind::AlignedAt => ColumnAlignment::Left,
    }
}
