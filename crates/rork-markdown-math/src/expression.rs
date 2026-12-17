//! The tree that iOS turns into an `AXMathExpression`.

use crate::list::{
    Alignment, Atom, Fraction, ItemKind, Limits, MathList, Nucleus, Position, Symbol, Tag, Text,
    TextRun,
};
use crate::{Class, Formula};

/// One node of the tree that iOS turns into an `AXMathExpression`.
///
/// Each variant matches one subclass of `AXMathExpression` and holds what its initializer takes,
/// so the platform builds the tree without deciding anything. Where an initializer requires a
/// part that the formula lacks, the tree already holds what stands for it, which is an empty
/// [`MathExpression::Row`] for a missing script, limit or argument and the index `2` for a square
/// root.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MathExpression {
    /// A number, for `AXMathExpressionNumber`.
    Number(String),
    /// An identifier such as a letter, for `AXMathExpressionIdentifier`.
    Identifier(String),
    /// An operator, a delimiter or an accent, for `AXMathExpressionOperator`.
    Operator(String),
    /// Text, from `\text` or from source that the crate could not read, for
    /// `AXMathExpressionText`.
    Text(String),
    /// A row of expressions, for `AXMathExpressionRow`.
    Row(Vec<MathExpression>),
    /// Expressions between two delimiters, for `AXMathExpressionFenced`. A null delimiter is an
    /// empty string.
    Fenced {
        /// The expressions between the delimiters.
        expressions: Vec<MathExpression>,
        /// The opening delimiter.
        open: String,
        /// The closing delimiter.
        close: String,
    },
    /// A fraction, for `AXMathExpressionFraction`.
    Fraction {
        /// The numerator.
        numerator: Box<MathExpression>,
        /// The denominator.
        denominator: Box<MathExpression>,
    },
    /// A root, for `AXMathExpressionRoot`.
    Root {
        /// The expressions under the radical sign.
        radicand: Vec<MathExpression>,
        /// The index, which is `2` for a square root.
        index: Box<MathExpression>,
    },
    /// A base with scripts to its right, for `AXMathExpressionSubSuperscript`.
    SubSuperscript {
        /// The base.
        base: Vec<MathExpression>,
        /// The subscript.
        subscript: Vec<MathExpression>,
        /// The superscript.
        superscript: Vec<MathExpression>,
    },
    /// A base with limits or an accent above and below it, for `AXMathExpressionUnderOver`.
    UnderOver {
        /// The base.
        base: Box<MathExpression>,
        /// What sits below the base.
        under: Box<MathExpression>,
        /// What sits above the base.
        over: Box<MathExpression>,
    },
    /// A table, for `AXMathExpressionTable`, whose rows are `AXMathExpressionTableRow` and whose
    /// cells are `AXMathExpressionTableCell`.
    Table {
        /// The rows, each a list of cells, each a list of expressions.
        rows: Vec<Vec<Vec<MathExpression>>>,
    },
}

/// Returns the tree of a formula, a row of its expressions followed by its tag.
pub(crate) fn expression(formula: &Formula) -> MathExpression {
    let reader = Reader {
        source: formula.source(),
    };
    let mut expressions = reader.list(formula.list());
    if let Some(tag) = formula.tag() {
        expressions.push(reader.tag(tag));
    }
    MathExpression::Row(expressions)
}

/// Turns the parts of one formula into expressions.
struct Reader<'a> {
    source: &'a str,
}

impl Reader<'_> {
    /// Returns the expressions of the items of a list in order.
    fn list(&self, list: &MathList) -> Vec<MathExpression> {
        let mut expressions = Vec::new();
        let mut index = 0;
        while let Some(item) = list.items.get(index) {
            match &item.kind {
                ItemKind::Atom(atom) => {
                    let length = list.number_length(index);
                    if length > 1 {
                        let (digits, scripted) =
                            list.number(index, length, Symbol::accessible_character);
                        let number = MathExpression::Number(digits);
                        expressions.push(match scripted {
                            Some(atom) => self.scripts(atom, number),
                            None => number,
                        });
                        index += length;
                        continue;
                    }
                    if let Some(expression) = self.atom(atom) {
                        expressions.push(expression);
                    }
                }
                ItemKind::Middle(Some(delimiter)) => {
                    expressions.push(MathExpression::Operator(delimiter.to_string()));
                }
                ItemKind::Misplaced => expressions.push(self.source_text(&item.range)),
                ItemKind::Middle(None) | ItemKind::Style(_) | ItemKind::Space(_) => {}
            }
            index += 1;
        }
        expressions
    }

    /// Returns the one expression of a list, which is a row unless the list makes exactly one.
    fn one(&self, list: &MathList) -> MathExpression {
        let mut expressions = self.list(list);
        if expressions.len() == 1
            && let Some(only) = expressions.pop()
        {
            only
        } else {
            MathExpression::Row(expressions)
        }
    }

    /// Returns the expressions of a list, or an empty row in their place when it makes none.
    fn filled(&self, list: Option<&MathList>) -> Vec<MathExpression> {
        let expressions = list.map_or_else(Vec::new, |list| self.list(list));
        if expressions.is_empty() {
            vec![empty()]
        } else {
            expressions
        }
    }

    /// Returns the expression of an atom with its scripts, or `None` for an atom that shows
    /// nothing, such as a phantom.
    fn atom(&self, atom: &Atom) -> Option<MathExpression> {
        let base = self.nucleus(atom);
        if atom.has_scripts() {
            Some(self.scripts(atom, base.unwrap_or_else(empty)))
        } else {
            base
        }
    }

    /// Returns the expression of the scripts of an atom around `base`.
    ///
    /// The limits of an op atom sit above and below its base here in every style, because they
    /// are limits whatever their place.
    fn scripts(&self, atom: &Atom, base: MathExpression) -> MathExpression {
        let above = match atom.limits {
            Limits::Limits => true,
            Limits::NoLimits => false,
            Limits::Display => atom.class == Class::Op,
        };
        if above {
            let part =
                |list: Option<&MathList>| Box::new(list.map_or_else(empty, |list| self.one(list)));
            MathExpression::UnderOver {
                base: Box::new(base),
                under: part(atom.subscript.as_ref()),
                over: part(atom.superscript.as_ref()),
            }
        } else {
            MathExpression::SubSuperscript {
                base: vec![base],
                subscript: self.filled(atom.subscript.as_ref()),
                superscript: self.filled(atom.superscript.as_ref()),
            }
        }
    }

    /// Returns the expression of the nucleus of an atom, or `None` for one that shows nothing.
    fn nucleus(&self, atom: &Atom) -> Option<MathExpression> {
        Some(match &atom.nucleus {
            Nucleus::Symbol(symbol) => symbol_expression(*symbol, atom.class),
            Nucleus::List(list) if list.items.is_empty() => return None,
            Nucleus::List(list) => match list.single_symbol() {
                Some(symbol) => symbol_expression(symbol, atom.class),
                None => self.one(list),
            },
            Nucleus::Operator(list) => match list.operator_name() {
                Some(name) if atom.is_function() => MathExpression::Identifier(name),
                Some(name) => MathExpression::Operator(name),
                None => self.one(list),
            },
            Nucleus::Fraction(fraction) => self.fraction(fraction),
            Nucleus::Radical(radical) => MathExpression::Root {
                radicand: self.filled(Some(&radical.radicand)),
                index: Box::new(radical.degree.as_ref().map_or_else(
                    || MathExpression::Number("2".to_owned()),
                    |degree| self.one(degree),
                )),
            },
            Nucleus::Accent(accent) => {
                let mark = MathExpression::Operator(accent.character.to_string());
                if accent.base.items.is_empty() {
                    mark
                } else {
                    let (under, over) = match accent.position {
                        Position::Over => (empty(), mark),
                        Position::Under => (mark, empty()),
                    };
                    MathExpression::UnderOver {
                        base: Box::new(self.one(&accent.base)),
                        under: Box::new(under),
                        over: Box::new(over),
                    }
                }
            }
            Nucleus::Overline(list) => MathExpression::UnderOver {
                base: Box::new(self.one(list)),
                under: Box::new(empty()),
                over: Box::new(MathExpression::Operator("\u{203E}".to_owned())),
            },
            Nucleus::Underline(list) => MathExpression::UnderOver {
                base: Box::new(self.one(list)),
                under: Box::new(MathExpression::Operator("_".to_owned())),
                over: Box::new(empty()),
            },
            Nucleus::Delimited(delimited) => MathExpression::Fenced {
                expressions: self.list(&delimited.list),
                open: delimited.left.map_or_else(String::new, String::from),
                close: delimited.right.map_or_else(String::new, String::from),
            },
            Nucleus::BigDelimiter(big) => MathExpression::Operator(big.character?.to_string()),
            Nucleus::Text(text) => self.text(text),
            Nucleus::Boxed(list) => self.one(list),
            Nucleus::Phantom(_) => return None,
            Nucleus::Alignment(alignment) => self.alignment(alignment),
            Nucleus::Undefined(range) => self.source_text(range),
        })
    }

    /// Returns the expression of a fraction. A fraction without a bar, such as a binomial, is a
    /// table of one column and two rows, and delimiters fence what they surround.
    fn fraction(&self, fraction: &Fraction) -> MathExpression {
        let barless = fraction
            .thickness
            .is_some_and(|thickness| thickness.scaled == 0);
        let inner = if barless {
            MathExpression::Table {
                rows: vec![
                    vec![self.list(&fraction.numerator)],
                    vec![self.list(&fraction.denominator)],
                ],
            }
        } else {
            MathExpression::Fraction {
                numerator: Box::new(self.one(&fraction.numerator)),
                denominator: Box::new(self.one(&fraction.denominator)),
            }
        };
        if fraction.left.is_none() && fraction.right.is_none() {
            inner
        } else {
            MathExpression::Fenced {
                expressions: vec![inner],
                open: fraction.left.map_or_else(String::new, String::from),
                close: fraction.right.map_or_else(String::new, String::from),
            }
        }
    }

    /// Returns the expression of text, a row when it holds more than one run.
    fn text(&self, text: &Text) -> MathExpression {
        let mut runs: Vec<MathExpression> = text
            .runs
            .iter()
            .map(|run| match run {
                TextRun::Characters { text, .. } => MathExpression::Text(text.clone()),
                TextRun::Math(list) => self.one(list),
                TextRun::Undefined(range) => self.source_text(range),
            })
            .collect();
        if runs.len() == 1
            && let Some(only) = runs.pop()
        {
            only
        } else {
            MathExpression::Row(runs)
        }
    }

    /// Returns the expression of a tag, with the parentheses that `\tag` shows.
    fn tag(&self, tag: &Tag) -> MathExpression {
        let text = self.text(&tag.text);
        if tag.parenthesized {
            MathExpression::Row(vec![
                MathExpression::Text("(".to_owned()),
                text,
                MathExpression::Text(")".to_owned()),
            ])
        } else {
            text
        }
    }

    /// Returns the table of an alignment, with the tag of a row in a cell after its others.
    fn alignment(&self, alignment: &Alignment) -> MathExpression {
        let rows = alignment
            .rows
            .iter()
            .map(|row| {
                let mut cells: Vec<Vec<MathExpression>> =
                    row.cells.iter().map(|cell| self.list(cell)).collect();
                if let Some(tag) = &row.tag {
                    cells.push(vec![self.tag(tag)]);
                }
                cells
            })
            .collect();
        MathExpression::Table { rows }
    }

    /// Returns the source of a range as text.
    fn source_text(&self, range: &std::ops::Range<usize>) -> MathExpression {
        MathExpression::Text(
            self.source
                .get(range.clone())
                .unwrap_or_default()
                .to_owned(),
        )
    }
}

/// Returns the expression of a symbol of the given class.
fn symbol_expression(symbol: Symbol, class: Class) -> MathExpression {
    let mut content = String::from(symbol.accessible_character());
    if symbol.negated {
        content.push('\u{338}');
    }
    if symbol.is_operator(class) {
        MathExpression::Operator(content)
    } else if symbol.character.is_ascii_digit() {
        MathExpression::Number(content)
    } else {
        MathExpression::Identifier(content)
    }
}

/// Returns an empty row, which stands for a part that the formula lacks.
fn empty() -> MathExpression {
    MathExpression::Row(Vec::new())
}
