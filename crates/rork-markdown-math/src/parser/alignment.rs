//! The environments that build alignments, such as `matrix`, `cases` and `aligned`.

use std::ops::Range;

use super::{Context, End, Font, Parser, RowTag, push_atom};
use crate::Class;
use crate::Mode;
use crate::limits::{self, Limit};
use crate::list::{
    Alignment, AlignmentKind, Column, ColumnAlignment, Delimited, Dimension, Item, ItemKind,
    MathList, Nucleus, Row, Rule, Style, Tag,
};

/// LaTeX's own `\arraystretch`, a factor of 1 in units of 1/65,536.
pub(super) const ARRAY_STRETCH: i32 = 65_536;

/// The `\arraystretch` that amsmath's `cases` sets, 1.2 in units of 1/65,536 as TeX reads it.
const CASES_ARRAY_STRETCH: i32 = 78_643;

/// What an environment builds.
struct Environment {
    kind: AlignmentKind,
    style: Style,
    left: Option<char>,
    right: Option<char>,
    delimited: bool,
}

/// Returns what the environment with the given name builds, or `None` for an environment that
/// this crate does not define.
fn environment(name: &str) -> Option<Environment> {
    let matrix = |left, right| Environment {
        kind: AlignmentKind::Matrix,
        style: Style::Text,
        left,
        right,
        delimited: true,
    };
    let plain = |kind, style| Environment {
        kind,
        style,
        left: None,
        right: None,
        delimited: false,
    };
    Some(match name {
        "matrix" => plain(AlignmentKind::Matrix, Style::Text),
        "smallmatrix" => plain(AlignmentKind::SmallMatrix, Style::Script),
        "subarray" => plain(AlignmentKind::Subarray, Style::Script),
        "pmatrix" => matrix(Some('('), Some(')')),
        "bmatrix" => matrix(Some('['), Some(']')),
        "Bmatrix" => matrix(Some('{'), Some('}')),
        "vmatrix" => matrix(Some('|'), Some('|')),
        "Vmatrix" => matrix(Some('‖'), Some('‖')),
        "cases" => Environment {
            kind: AlignmentKind::Cases,
            style: Style::Text,
            left: Some('{'),
            right: None,
            delimited: true,
        },
        "dcases" | "rcases" | "drcases" => Environment {
            kind: AlignmentKind::MathtoolsCases,
            style: if name == "rcases" {
                Style::Text
            } else {
                Style::Display
            },
            left: (name == "dcases").then_some('{'),
            right: (name != "dcases").then_some('}'),
            delimited: true,
        },
        "array" => plain(AlignmentKind::Array, Style::Text),
        "aligned" | "align" | "align*" | "split" => plain(AlignmentKind::Aligned, Style::Display),
        "alignat" | "alignat*" | "alignedat" => plain(AlignmentKind::AlignedAt, Style::Display),
        "gathered" | "gather" | "gather*" => plain(AlignmentKind::Gathered, Style::Display),
        "equation" | "equation*" => plain(AlignmentKind::Equation, Style::Display),
        _ => return None,
    })
}

impl Parser<'_> {
    /// Reads an environment whose `\begin` the parser has read, through its `\end`.
    pub(super) fn environment(&mut self, items: &mut Vec<Item>, range: &Range<usize>, font: Font) {
        let Some(name) = self.raw_argument() else {
            super::misplaced(items, range.clone());
            return;
        };
        let name = self.source.get(name).unwrap_or_default().trim();
        let Some(environment) = environment(name) else {
            push_atom(
                items,
                Class::Ord,
                Nucleus::Undefined(range.start..self.position),
                range.start..self.position,
            );
            return;
        };
        let (columns, rules_after_columns) = match name {
            "array" => self.column_specification(),
            "subarray" => (vec![self.subarray_column()], Vec::new()),
            "alignat" | "alignat*" | "alignedat" => {
                let _ = self.raw_argument();
                (Vec::new(), Vec::new())
            }
            _ => (Vec::new(), Vec::new()),
        };
        if !self.enter() {
            return;
        }
        let outer = std::mem::replace(&mut self.environment, name);
        let array_stretch = if environment.kind == AlignmentKind::Cases {
            CASES_ARRAY_STRETCH
        } else {
            self.array_stretch
        };
        let outer_stretch = std::mem::replace(&mut self.array_stretch, array_stretch);
        let context = if environment.kind == AlignmentKind::Subarray {
            Context::SubarrayRow
        } else {
            Context::Cell
        };
        let mut rows = self.rows(environment.kind, context, font);
        self.environment = outer;
        self.array_stretch = outer_stretch;
        self.leave();
        let kind = match environment.kind {
            AlignmentKind::Equation if !is_one_line(&rows) => AlignmentKind::Gathered,
            kind => kind,
        };
        let rules_after_rows = drop_blank_row(&mut rows);
        let alignment = Alignment {
            kind,
            style: environment.style,
            columns,
            rules_after_columns,
            rows,
            rules_after_rows,
            array_stretch,
        };
        let nucleus = Nucleus::Alignment(Box::new(alignment));
        let range = range.start..self.position;
        if kind == AlignmentKind::Equation && self.context == Context::Top {
            self.top_equation = Some(range.clone());
        }
        if environment.delimited {
            let inner = MathList {
                items: vec![Item {
                    kind: ItemKind::Atom(super::Atom {
                        class: Class::Ord,
                        nucleus,
                        superscript: None,
                        subscript: None,
                        limits: super::Limits::Display,
                    }),
                    range: range.clone(),
                }],
            };
            push_atom(
                items,
                Class::Inner,
                Nucleus::Delimited(Box::new(Delimited {
                    left: environment.left,
                    list: inner,
                    right: environment.right,
                })),
                range,
            );
        } else {
            push_atom(items, Class::Ord, nucleus, range);
        }
    }

    /// Reads the column specification of an `array`, such as `{l|c:r}`, and returns its columns
    /// and the rules after the last one. A comment runs from `%` to the end of its line, and a
    /// backslash escapes the character after it, as elsewhere in TeX. A column past the limit ends
    /// the specification, so the rules after the last column are those before it.
    fn column_specification(&mut self) -> (Vec<Column>, Vec<Rule>) {
        let Some(specification) = self.raw_argument() else {
            return (Vec::new(), Vec::new());
        };
        let mut columns = Vec::new();
        let mut rules = Vec::new();
        let mut skipping = 0_usize;
        let mut characters = self.source.get(specification).unwrap_or_default().chars();
        while let Some(character) = characters.next() {
            match character {
                '%' => {
                    let _ = characters.find(|&character| matches!(character, '\n' | '\r'));
                }
                '\\' => {
                    let _ = characters.next();
                }
                '{' => skipping += 1,
                '}' => skipping = skipping.saturating_sub(1),
                _ if skipping > 0 => {}
                '|' => rules.push(Rule::Solid),
                ':' => rules.push(Rule::Dashed),
                'l' | 'c' | 'r' if columns.len() < limits::COLUMNS => {
                    columns.push(Column {
                        alignment: match character {
                            'l' => ColumnAlignment::Left,
                            'r' => ColumnAlignment::Right,
                            _ => ColumnAlignment::Center,
                        },
                        rules_before: std::mem::take(&mut rules),
                    });
                }
                'l' | 'c' | 'r' => break,
                _ => {}
            }
        }
        (columns, rules)
    }

    /// Reads the rows of an alignment, whose cells are lists in `context`, until its `\end`, the
    /// closing brace of the argument of `\substack` or the end of the source, including the blank
    /// row after a final `\\`.
    ///
    /// The second cell of each pair in an `aligned` or `alignedat` alignment starts with an empty
    /// ord atom, as amsmath's `{}` does, so that a relation or binary operator at its start keeps
    /// its space.
    fn rows(&mut self, kind: AlignmentKind, context: Context, font: Font) -> Vec<Row> {
        let outer_tag = std::mem::take(&mut self.row_tag);
        let mut rows: Vec<Row> = Vec::new();
        let mut finished = false;
        while !finished {
            let mut row = Row {
                rules_before: self.horizontal_rules(),
                ..Row::default()
            };
            self.row_tag = RowTag::Untagged;
            loop {
                self.cells += 1;
                if self.cells > limits::CELLS {
                    self.fail(Limit::Cells);
                }
                if row.cells.len() >= limits::COLUMNS {
                    self.fail(Limit::Columns);
                }
                let mut start = Vec::new();
                if matches!(kind, AlignmentKind::Aligned | AlignmentKind::AlignedAt)
                    && !row.cells.len().is_multiple_of(2)
                {
                    push_atom(
                        &mut start,
                        Class::Ord,
                        Nucleus::List(MathList::default()),
                        self.position..self.position,
                    );
                }
                let (cell, end) = self.list_after(start, context, font);
                row.cells.push(cell);
                match end {
                    End::Tab => {}
                    End::Row(space) => {
                        row.space_after = space;
                        break;
                    }
                    End::Environment => {
                        let _ = self.raw_argument();
                        finished = true;
                        break;
                    }
                    _ => {
                        finished = true;
                        break;
                    }
                }
            }
            row.tag = std::mem::take(&mut self.row_tag).into_tag();
            rows.push(row);
            if rows.len() > limits::ROWS && !(finished && rows.last().is_some_and(is_blank)) {
                self.fail(Limit::Rows);
            }
        }
        self.row_tag = outer_tag;
        rows
    }

    /// Reads the argument of `subarray` and returns its one column, which is centered for `c` and
    /// aligned to the left for anything else, as amsmath's `\ifx c#1` decides once TeX has dropped
    /// the comments.
    fn subarray_column(&mut self) -> Column {
        let centered = self
            .raw_argument()
            .and_then(|argument| self.source.get(argument))
            .is_some_and(|argument| {
                argument
                    .split(['\n', '\r'])
                    .map(|line| line.split_once('%').map_or(line, |(code, _)| code))
                    .collect::<String>()
                    .trim()
                    == "c"
            });
        Column {
            alignment: if centered {
                ColumnAlignment::Center
            } else {
                ColumnAlignment::Left
            },
            rules_before: Vec::new(),
        }
    }

    /// Reads `\substack`, whose `\` the parser has read, and its argument as the rows of a
    /// `subarray` with a centered column, as amsmath defines it. An argument that is not in braces
    /// is one row.
    pub(super) fn substack(&mut self, items: &mut Vec<Item>, range: &Range<usize>, font: Font) {
        self.skip_spaces();
        let mut rows = if self.peek() == Some('{') {
            self.bump();
            if !self.enter() {
                return;
            }
            let rows = self.rows(AlignmentKind::Subarray, Context::SubstackRow, font);
            self.leave();
            rows
        } else {
            vec![Row {
                cells: vec![self.argument(font)],
                ..Row::default()
            }]
        };
        let rules_after_rows = drop_blank_row(&mut rows);
        let alignment = Alignment {
            kind: AlignmentKind::Subarray,
            style: Style::Script,
            columns: vec![Column {
                alignment: ColumnAlignment::Center,
                rules_before: Vec::new(),
            }],
            rules_after_columns: Vec::new(),
            rows,
            rules_after_rows,
            array_stretch: self.array_stretch,
        };
        push_atom(
            items,
            Class::Ord,
            Nucleus::Alignment(Box::new(alignment)),
            range.start..self.position,
        );
    }

    /// Reads the `\hline` and `\hdashline` commands at the start of a row and returns their
    /// rules in order.
    fn horizontal_rules(&mut self) -> Vec<Rule> {
        let mut rules = Vec::new();
        loop {
            self.skip_spaces();
            let rest = self.rest();
            let found = [("\\hline", Rule::Solid), ("\\hdashline", Rule::Dashed)]
                .into_iter()
                .find(|(command, _)| {
                    rest.starts_with(command)
                        && !rest
                            .as_bytes()
                            .get(command.len())
                            .is_some_and(u8::is_ascii_alphabetic)
                });
            let Some((command, rule)) = found else {
                return rules;
            };
            self.position += command.len();
            rules.push(rule);
        }
    }

    /// Gives `tag` to the row of the alignment being read, or to the whole formula outside any
    /// alignment, and returns `false` when that row or formula already has a tag.
    pub(super) fn place_tag(&mut self, tag: Tag) -> bool {
        match self.row_tag {
            RowTag::Outside if self.tag.is_none() => self.tag = Some(tag),
            RowTag::Untagged => self.row_tag = RowTag::Tagged(tag),
            RowTag::Outside | RowTag::Tagged(_) => return false,
        }
        true
    }
}

/// Turns the first line of a display formula, which ended at `\\` with `space` after it, and the
/// lines after it into a `gathered` alignment with one row per line.
pub(super) fn gathered_lines(
    parser: &mut Parser<'_>,
    first: MathList,
    space: Dimension,
    start: usize,
) -> MathList {
    let mut rows = vec![Row {
        cells: vec![first],
        tag: parser.tag.take(),
        rules_before: Vec::new(),
        space_after: space,
    }];
    parser.cells += 1;
    loop {
        parser.row_tag = RowTag::Untagged;
        parser.cells += 1;
        if parser.cells > limits::CELLS {
            parser.fail(Limit::Cells);
        }
        let (line, end) = parser.list(Context::Top, Font::default());
        let space = match end {
            End::Row(space) => Some(space),
            _ => None,
        };
        rows.push(Row {
            cells: vec![line],
            tag: std::mem::take(&mut parser.row_tag).into_tag(),
            rules_before: Vec::new(),
            space_after: space.unwrap_or_default(),
        });
        if rows.len() > limits::ROWS && !(space.is_none() && rows.last().is_some_and(is_blank)) {
            parser.fail(Limit::Rows);
        }
        if space.is_none() {
            break;
        }
    }
    if rows.last().is_some_and(is_blank) {
        rows.pop();
    }
    let alignment = Alignment {
        kind: AlignmentKind::Gathered,
        style: Style::Display,
        columns: Vec::new(),
        rules_after_columns: Vec::new(),
        rows,
        rules_after_rows: Vec::new(),
        array_stretch: parser.array_stretch,
    };
    let mut items = Vec::new();
    push_atom(
        &mut items,
        Class::Ord,
        Nucleus::Alignment(Box::new(alignment)),
        start..parser.position,
    );
    MathList { items }
}

/// Returns the line of an `equation` that is the whole of a display formula, whose list `list`
/// is, and gives the line's tag to the formula, or gives `list` back for any other formula.
///
/// amsmath's `equation` is a display of its own, so its line is the display's list, as if the
/// environment were not there. Anywhere else LaTeX rejects the environment, even as the argument
/// of a command such as `\mathbf` that joins its argument to the list around it, so only an
/// `equation` that the parser read at the top level unwraps. An `equation` whose tag the formula
/// already has stays the alignment of its line too.
pub(super) fn whole_equation(parser: &mut Parser<'_>, mut list: MathList) -> MathList {
    if parser.mode == Mode::Display
        && let [
            Item {
                kind: ItemKind::Atom(atom),
                range,
            },
        ] = list.items.as_mut_slice()
        && parser.top_equation.as_ref() == Some(range)
        && !atom.has_scripts()
        && let Nucleus::Alignment(alignment) = &mut atom.nucleus
        && alignment.kind == AlignmentKind::Equation
        && let [row] = alignment.rows.as_mut_slice()
        && (row.tag.is_none() || parser.tag.is_none())
        && let Some(line) = row.cells.pop()
    {
        if let Some(tag) = row.tag.take() {
            parser.tag = Some(tag);
        }
        return line;
    }
    list
}

/// Returns whether the rows of an `equation`, before its blank row after a final `\\` is
/// dropped, are one line, which no `\\`, `&` or rule splits.
fn is_one_line(rows: &[Row]) -> bool {
    matches!(rows, [row] if row.cells.len() == 1 && row.rules_before.is_empty())
}

/// Drops the blank row after a final `\\` and returns the horizontal rules before it, which
/// come after the last row of the alignment.
fn drop_blank_row(rows: &mut Vec<Row>) -> Vec<Rule> {
    if rows.len() > 1
        && let Some(last) = rows.pop_if(|last| is_blank(last))
    {
        return last.rules_before;
    }
    Vec::new()
}

/// Returns whether a row holds one empty cell and no tag, as the row after a final `\\` does,
/// which the alignment drops.
fn is_blank(row: &Row) -> bool {
    row.tag.is_none() && matches!(row.cells.as_slice(), [cell] if cell.items.is_empty())
}
