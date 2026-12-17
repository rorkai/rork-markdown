//! The environments that build alignments, such as `matrix`, `cases` and `aligned`.

use std::ops::Range;

use super::{Context, End, Font, Parser, RowTag, push_atom};
use crate::Class;
use crate::limits::{self, Limit};
use crate::list::{
    Alignment, AlignmentKind, Column, ColumnAlignment, Delimited, Item, ItemKind, MathList,
    Nucleus, Row, Style, Tag,
};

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
        "pmatrix" => matrix(Some('('), Some(')')),
        "bmatrix" => matrix(Some('['), Some(']')),
        "Bmatrix" => matrix(Some('{'), Some('}')),
        "vmatrix" => matrix(Some('|'), Some('|')),
        "Vmatrix" => matrix(Some('‖'), Some('‖')),
        "cases" | "dcases" | "rcases" => Environment {
            kind: AlignmentKind::Cases,
            style: if name == "dcases" {
                Style::Display
            } else {
                Style::Text
            },
            left: (name != "rcases").then_some('{'),
            right: (name == "rcases").then_some('}'),
            delimited: true,
        },
        "array" => plain(AlignmentKind::Array, Style::Text),
        "aligned" | "align" | "align*" | "split" => plain(AlignmentKind::Aligned, Style::Display),
        "alignat" | "alignat*" | "alignedat" => plain(AlignmentKind::AlignedAt, Style::Display),
        "gathered" | "gather" | "gather*" | "equation" | "equation*" => {
            plain(AlignmentKind::Gathered, Style::Display)
        }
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
            "alignat" | "alignat*" | "alignedat" => {
                let _ = self.raw_argument();
                (Vec::new(), 0)
            }
            _ => (Vec::new(), 0),
        };
        if !self.enter() {
            return;
        }
        let outer = std::mem::replace(&mut self.environment, name);
        let (rows, rules_after_rows) = self.rows(environment.kind, font);
        self.environment = outer;
        self.leave();
        let alignment = Alignment {
            kind: environment.kind,
            style: environment.style,
            columns,
            rules_after_columns,
            rows,
            rules_after_rows,
        };
        let nucleus = Nucleus::Alignment(Box::new(alignment));
        let range = range.start..self.position;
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

    /// Reads the column specification of an `array`, such as `{l|cr}`, and returns its columns
    /// and the rules after the last one.
    fn column_specification(&mut self) -> (Vec<Column>, usize) {
        let Some(specification) = self.raw_argument() else {
            return (Vec::new(), 0);
        };
        let mut columns = Vec::new();
        let mut rules = 0;
        let mut skipping = 0_usize;
        for character in self.source.get(specification).unwrap_or_default().chars() {
            match character {
                '{' => skipping += 1,
                '}' => skipping = skipping.saturating_sub(1),
                _ if skipping > 0 => {}
                '|' => rules += 1,
                'l' | 'c' | 'r' if columns.len() < limits::COLUMNS => {
                    columns.push(Column {
                        alignment: match character {
                            'l' => ColumnAlignment::Left,
                            'r' => ColumnAlignment::Right,
                            _ => ColumnAlignment::Center,
                        },
                        rules_before: rules,
                    });
                    rules = 0;
                }
                _ => {}
            }
        }
        (columns, rules)
    }

    /// Reads the rows of an alignment until its `\end` or the end of the source, and returns them
    /// with the rules after the last row.
    ///
    /// The second cell of each pair in an `aligned` or `alignedat` alignment starts with an empty
    /// ord atom, as amsmath's `{}` does, so that a relation or binary operator at its start keeps
    /// its space.
    fn rows(&mut self, kind: AlignmentKind, font: Font) -> (Vec<Row>, usize) {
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
                let (cell, end) = self.list_after(start, Context::Cell, font);
                row.cells.push(cell);
                match end {
                    End::Tab => {}
                    End::Row => break,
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
        let mut rules_after_rows = 0;
        if let Some(last) = rows.last()
            && rows.len() > 1
            && is_blank(last)
        {
            rules_after_rows = last.rules_before;
            rows.pop();
        }
        (rows, rules_after_rows)
    }

    /// Reads the `\hline` and `\hdashline` commands at the start of a row and returns how many
    /// there were.
    fn horizontal_rules(&mut self) -> usize {
        let mut rules = 0;
        loop {
            self.skip_spaces();
            let rest = self.rest();
            let length = ["\\hline", "\\hdashline"]
                .iter()
                .find(|command| {
                    rest.starts_with(**command)
                        && !rest
                            .as_bytes()
                            .get(command.len())
                            .is_some_and(u8::is_ascii_alphabetic)
                })
                .map(|command| command.len());
            let Some(length) = length else {
                return rules;
            };
            self.position += length;
            rules += 1;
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

/// Turns the first line of a display formula, which ended at `\\`, and the lines after it into a
/// `gathered` alignment with one row per line.
pub(super) fn gathered_lines(parser: &mut Parser<'_>, first: MathList, start: usize) -> MathList {
    let mut rows = vec![Row {
        cells: vec![first],
        tag: parser.tag.take(),
        rules_before: 0,
    }];
    parser.cells += 1;
    loop {
        parser.row_tag = RowTag::Untagged;
        parser.cells += 1;
        if parser.cells > limits::CELLS {
            parser.fail(Limit::Cells);
        }
        let (line, end) = parser.list(Context::Top, Font::default());
        rows.push(Row {
            cells: vec![line],
            tag: std::mem::take(&mut parser.row_tag).into_tag(),
            rules_before: 0,
        });
        if rows.len() > limits::ROWS && !(end != End::Row && rows.last().is_some_and(is_blank)) {
            parser.fail(Limit::Rows);
        }
        if end != End::Row {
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
        rules_after_columns: 0,
        rows,
        rules_after_rows: 0,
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

/// Returns whether a row holds one empty cell and no tag, as the row after a final `\\` does,
/// which the alignment drops.
fn is_blank(row: &Row) -> bool {
    row.tag.is_none() && matches!(row.cells.as_slice(), [cell] if cell.items.is_empty())
}
