//! The spoken form of a formula, as tokens that a platform turns into words.

use crate::list::{
    Alignment, AlignmentKind, Atom, Fraction, Item, ItemKind, Limits, MathList, Nucleus, Position,
    Symbol, Tag, Text, TextRun,
};
use crate::{Class, Formula};

/// One token of the spoken form of a formula.
///
/// The tokens follow MathSpeak, whose words name the structure of a formula, such as
/// `StartFraction`, "Over" and `EndFraction` around the two parts of a fraction. A platform turns
/// each token into words of the reader's language, so the crate holds no words of its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Spoken {
    /// A character that the platform names, such as `+`, `x` or `α`.
    Symbol(char),
    /// A number, read as one number.
    Number(String),
    /// An operator name in upright letters, such as `sin` or `lim`, read as a word.
    Name(String),
    /// Text from `\text`, or source that the crate could not read, read as written.
    Text(String),
    /// The negation that `\not` puts on the next symbol, which MathSpeak reads as "not".
    Not,
    /// The start of a fraction, MathSpeak's `StartFraction`.
    StartFraction,
    /// The bar of a fraction between its numerator and denominator, MathSpeak's "Over".
    Over,
    /// The end of a fraction, MathSpeak's `EndFraction`.
    EndFraction,
    /// The start of a binomial coefficient, MathSpeak's `StartBinomialOrMatrix`.
    StartBinomial,
    /// The point between the two parts of a binomial coefficient, MathSpeak's "Choose".
    Choose,
    /// The end of a binomial coefficient, MathSpeak's `EndBinomialOrMatrix`.
    EndBinomial,
    /// The index of a root, which comes before the root, MathSpeak's `RootIndex`.
    RootIndex,
    /// The start of a root, MathSpeak's `StartRoot`.
    StartRoot,
    /// The end of a root, MathSpeak's `EndRoot`.
    EndRoot,
    /// The start of a superscript, MathSpeak's "Superscript".
    Superscript,
    /// The start of a subscript, MathSpeak's "Subscript".
    Subscript,
    /// The return from a script to the level of its base, MathSpeak's "Baseline".
    Baseline,
    /// The start of what sits below a base, MathSpeak's "Underscript".
    Underscript,
    /// The start of what sits above a base, MathSpeak's "Overscript".
    Overscript,
    /// The end of what sits above or below a base, MathSpeak's "Endscripts".
    Endscripts,
    /// The start of a base that carries an accent above it, MathSpeak's `ModifyingAbove`.
    ModifyingAbove,
    /// The start of a base that carries an accent below it, MathSpeak's `ModifyingBelow`.
    ModifyingBelow,
    /// The point between a base and its accent, MathSpeak's "With".
    With,
    /// The start of a matrix of the given size, MathSpeak's `Start 2 By 3 Matrix`.
    StartMatrix {
        /// The number of rows.
        rows: usize,
        /// The number of columns.
        columns: usize,
    },
    /// The end of a matrix, MathSpeak's `EndMatrix`.
    EndMatrix,
    /// The start of a set of aligned lines, such as `aligned` or `cases`, MathSpeak's
    /// `StartLayout`.
    StartLayout,
    /// The end of a set of aligned lines, MathSpeak's `EndLayout`.
    EndLayout,
    /// The start of a row of a matrix or a line of a layout, counted from 1, MathSpeak's
    /// `1st Row`.
    Row(usize),
    /// The start of a cell of a matrix or of cases, counted from 1, MathSpeak's `1st Column`.
    Column(usize),
}

/// Returns the spoken form of a formula, followed by its tag.
pub(crate) fn spoken_form(formula: &Formula) -> Vec<Spoken> {
    let mut reader = Reader {
        source: formula.source(),
        tokens: Vec::new(),
    };
    reader.list(formula.list());
    if let Some(tag) = formula.tag() {
        reader.tag(tag);
    }
    reader.tokens
}

/// Collects the tokens of one formula.
struct Reader<'a> {
    source: &'a str,
    tokens: Vec<Spoken>,
}

impl Reader<'_> {
    /// Appends the tokens of the items of a list in order.
    fn list(&mut self, list: &MathList) {
        let mut index = 0;
        while let Some(item) = list.items.get(index) {
            match &item.kind {
                ItemKind::Atom(atom) => {
                    let length = list.number_length(index);
                    if length > 0 {
                        let (digits, scripted) =
                            list.number(index, length, Symbol::accessible_character);
                        self.tokens.push(Spoken::Number(digits));
                        if let Some(atom) = scripted {
                            self.scripts(atom);
                        }
                        index += length;
                        continue;
                    }
                    self.nucleus(atom);
                    self.scripts(atom);
                }
                ItemKind::Middle(Some(delimiter)) => self.tokens.push(Spoken::Symbol(*delimiter)),
                ItemKind::Misplaced => self.source_text(&item.range),
                ItemKind::Middle(None) | ItemKind::Style(_) | ItemKind::Space(_) => {}
            }
            index += 1;
        }
    }

    /// Appends the tokens of the scripts of an atom.
    ///
    /// A superscript of primes alone reads as the primes, as MathSpeak reads "x prime", and the
    /// limits of an op atom read as limits in every style.
    fn scripts(&mut self, atom: &Atom) {
        if atom.subscript.is_none()
            && let Some(superscript) = &atom.superscript
            && !superscript.items.is_empty()
            && superscript.items.iter().all(Item::is_prime)
        {
            self.list(superscript);
            return;
        }
        let above = match atom.limits {
            Limits::Limits => true,
            Limits::NoLimits => false,
            Limits::Display => atom.class == Class::Op,
        };
        let (under, over, end) = if above {
            (Spoken::Underscript, Spoken::Overscript, Spoken::Endscripts)
        } else {
            (Spoken::Subscript, Spoken::Superscript, Spoken::Baseline)
        };
        if !atom.has_scripts() {
            return;
        }
        if let Some(subscript) = &atom.subscript {
            self.tokens.push(under);
            self.list(subscript);
        }
        if let Some(superscript) = &atom.superscript {
            self.tokens.push(over);
            self.list(superscript);
        }
        self.tokens.push(end);
    }

    /// Appends the tokens of the nucleus of an atom.
    fn nucleus(&mut self, atom: &Atom) {
        match &atom.nucleus {
            Nucleus::Symbol(symbol) => self.symbol(*symbol),
            Nucleus::List(list) | Nucleus::Boxed(list) => self.list(list),
            Nucleus::Operator(list) => match list.operator_name() {
                Some(name) => self.tokens.push(Spoken::Name(name)),
                None => self.list(list),
            },
            Nucleus::Fraction(fraction) => self.fraction(fraction),
            Nucleus::Radical(radical) => {
                if let Some(degree) = &radical.degree {
                    self.tokens.push(Spoken::RootIndex);
                    self.list(degree);
                }
                self.tokens.push(Spoken::StartRoot);
                self.list(&radical.radicand);
                self.tokens.push(Spoken::EndRoot);
            }
            Nucleus::Accent(accent) => {
                if accent.base.items.is_empty() {
                    self.tokens.push(Spoken::Symbol(accent.character));
                } else {
                    self.accent(&accent.base, accent.position, accent.character);
                }
            }
            Nucleus::Overline(list) => self.accent(list, Position::Over, '\u{203E}'),
            Nucleus::Underline(list) => self.accent(list, Position::Under, '_'),
            Nucleus::Delimited(delimited) => {
                if let Some(left) = delimited.left {
                    self.tokens.push(Spoken::Symbol(left));
                }
                self.list(&delimited.list);
                if let Some(right) = delimited.right {
                    self.tokens.push(Spoken::Symbol(right));
                }
            }
            Nucleus::BigDelimiter(big) => {
                if let Some(character) = big.character {
                    self.tokens.push(Spoken::Symbol(character));
                }
            }
            Nucleus::Text(text) => self.text(text),
            Nucleus::Phantom(_) => {}
            Nucleus::Alignment(alignment) => self.alignment(alignment),
            Nucleus::Undefined(range) => self.source_text(range),
        }
    }

    /// Appends the tokens of a symbol.
    fn symbol(&mut self, symbol: Symbol) {
        if symbol.negated {
            self.tokens.push(Spoken::Not);
        }
        self.tokens
            .push(Spoken::Symbol(symbol.accessible_character()));
    }

    /// Appends the tokens of a base with an accent above or below it.
    fn accent(&mut self, base: &MathList, position: Position, character: char) {
        self.tokens.push(match position {
            Position::Over => Spoken::ModifyingAbove,
            Position::Under => Spoken::ModifyingBelow,
        });
        self.list(base);
        self.tokens.push(Spoken::With);
        self.tokens.push(Spoken::Symbol(character));
    }

    /// Appends the tokens of a fraction. A binomial coefficient reads as one, and any other
    /// fraction without a bar reads as a layout of two lines.
    fn fraction(&mut self, fraction: &Fraction) {
        let barless = fraction
            .thickness
            .is_some_and(|thickness| thickness.scaled == 0);
        if barless && fraction.left == Some('(') && fraction.right == Some(')') {
            self.tokens.push(Spoken::StartBinomial);
            self.list(&fraction.numerator);
            self.tokens.push(Spoken::Choose);
            self.list(&fraction.denominator);
            self.tokens.push(Spoken::EndBinomial);
            return;
        }
        if let Some(left) = fraction.left {
            self.tokens.push(Spoken::Symbol(left));
        }
        if barless {
            self.tokens.push(Spoken::StartLayout);
            self.tokens.push(Spoken::Row(1));
            self.list(&fraction.numerator);
            self.tokens.push(Spoken::Row(2));
            self.list(&fraction.denominator);
            self.tokens.push(Spoken::EndLayout);
        } else {
            self.tokens.push(Spoken::StartFraction);
            self.list(&fraction.numerator);
            self.tokens.push(Spoken::Over);
            self.list(&fraction.denominator);
            self.tokens.push(Spoken::EndFraction);
        }
        if let Some(right) = fraction.right {
            self.tokens.push(Spoken::Symbol(right));
        }
    }

    /// Appends the tokens of text, with the characters of runs in different styles that follow
    /// one another in one token, so a word that changes style partway reads as one word.
    fn text(&mut self, text: &Text) {
        let mut follows_characters = false;
        for run in &text.runs {
            match run {
                TextRun::Characters { text, .. } => match self.tokens.last_mut() {
                    Some(Spoken::Text(spoken)) if follows_characters => spoken.push_str(text),
                    _ => self.tokens.push(Spoken::Text(text.clone())),
                },
                TextRun::Math(list) => self.list(list),
                TextRun::Undefined(range) => self.source_text(range),
            }
            follows_characters = matches!(run, TextRun::Characters { .. });
        }
    }

    /// Appends the tokens of a tag, with the parentheses that `\tag` shows.
    fn tag(&mut self, tag: &Tag) {
        if tag.parenthesized {
            self.tokens.push(Spoken::Symbol('('));
        }
        self.text(&tag.text);
        if tag.parenthesized {
            self.tokens.push(Spoken::Symbol(')'));
        }
    }

    /// Appends the tokens of an alignment. A matrix or an array reads row by row and cell by
    /// cell, and so do cases once a row holds a value and its condition. The lines of any other
    /// alignment read one after another.
    fn alignment(&mut self, alignment: &Alignment) {
        let matrix = matches!(
            alignment.kind,
            AlignmentKind::Matrix | AlignmentKind::SmallMatrix | AlignmentKind::Array
        );
        let columns = alignment
            .rows
            .iter()
            .map(|row| row.cells.len())
            .max()
            .unwrap_or(0);
        let cells = matrix
            || columns > 1
                && matches!(
                    alignment.kind,
                    AlignmentKind::Cases | AlignmentKind::MathtoolsCases
                );
        self.tokens.push(if matrix {
            Spoken::StartMatrix {
                rows: alignment.rows.len(),
                columns,
            }
        } else {
            Spoken::StartLayout
        });
        for (row_index, row) in alignment.rows.iter().enumerate() {
            self.tokens.push(Spoken::Row(row_index + 1));
            for (column_index, cell) in row.cells.iter().enumerate() {
                if cells {
                    self.tokens.push(Spoken::Column(column_index + 1));
                }
                self.list(cell);
            }
            if let Some(tag) = &row.tag {
                self.tag(tag);
            }
        }
        self.tokens.push(if matrix {
            Spoken::EndMatrix
        } else {
            Spoken::EndLayout
        });
    }

    /// Appends the source of a range as text.
    fn source_text(&mut self, range: &std::ops::Range<usize>) {
        let text = self.source.get(range.clone()).unwrap_or_default();
        self.tokens.push(Spoken::Text(text.to_owned()));
    }
}
