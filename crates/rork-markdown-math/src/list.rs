//! The math list of Appendix G of The `TeXbook`, which a parse of TeX builds.
//!
//! Every range in a list counts bytes of the formula's source, so errors, selection and copy map
//! back to the TeX that made each item.

use std::ops::Range;

use crate::{Class, Variant};

/// A math list, the sequence of items that TeX typesets as one formula or one part of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MathList {
    /// The items in the order of the source.
    pub items: Vec<Item>,
}

/// One item of a math list, with the range of the source that made it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Item {
    /// What the item is.
    pub kind: ItemKind,
    /// The range of the source, in bytes, from the first byte of the item to the end of its last
    /// argument.
    pub range: Range<usize>,
}

/// What an item of a math list is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    /// An atom, which carries a class, a nucleus and optional scripts.
    Atom(Atom),
    /// A change to the style of the rest of the list, as `\displaystyle` makes.
    Style(Style),
    /// Space of a fixed width, as `\,` or `\quad` makes.
    Space(Dimension),
    /// A delimiter that `\middle` puts between two parts of a list that `\left` and `\right` bound.
    /// `None` stands for the null delimiter `.`.
    Middle(Option<char>),
    /// A token that cannot stand where it is, such as `&` outside an alignment or `}` without its
    /// `{`. Layout shows its source in the error color and places the rest of the list as if it
    /// were absent.
    Misplaced,
}

/// An atom of a math list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Atom {
    /// The class, which decides the space around the atom.
    pub class: Class,
    /// What the atom shows.
    pub nucleus: Nucleus,
    /// The superscript, if any. An empty list stands for a superscript that was written as `{}` or
    /// whose argument has not arrived.
    pub superscript: Option<MathList>,
    /// The subscript, if any, under the same rules as the superscript.
    pub subscript: Option<MathList>,
    /// Where the scripts go.
    pub limits: Limits,
}

/// Where the scripts of an atom go.
///
/// TeX applies `\limits` and `\nolimits` only to op atoms. This crate also uses
/// [`Limits::Limits`] for the atoms that `\overset`, `\underset`, `\stackrel`, the extensible
/// arrows and the horizontal braces build, whose scripts always sit above and below.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Limits {
    /// The scripts sit above and below in display style and to the right in other styles, as
    /// `\displaylimits` asks. This is the default.
    #[default]
    Display,
    /// The scripts sit above and below, as `\limits` asks.
    Limits,
    /// The scripts sit to the right, as `\nolimits` asks.
    NoLimits,
}

/// What an atom shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Nucleus {
    /// A single character.
    Symbol(Symbol),
    /// A subformula, such as a group in braces.
    List(MathList),
    /// The name of an operator in upright letters, such as `sin` or the argument of
    /// `\operatorname`.
    Operator(MathList),
    /// A generalized fraction, which also covers binomials.
    Fraction(Box<Fraction>),
    /// A radical, from `\sqrt`.
    Radical(Box<Radical>),
    /// An accent over or under a subformula, which covers wide accents, arrows over and under
    /// content and horizontal braces.
    Accent(Box<Accent>),
    /// A subformula with a rule over it, from `\overline`.
    Overline(MathList),
    /// A subformula with a rule under it, from `\underline`.
    Underline(MathList),
    /// A subformula between delimiters that grow with it, from `\left` and `\right`.
    Delimited(Box<Delimited>),
    /// A delimiter of a fixed size, from `\big`, `\Big`, `\bigg` and `\Bigg`.
    BigDelimiter(BigDelimiter),
    /// Text, from `\text` and its relatives.
    Text(Text),
    /// A subformula in a frame, from `\boxed`, which typesets it in display style.
    Boxed(MathList),
    /// A subformula that takes up space but does not show, from `\phantom` and its relatives.
    Phantom(Box<Phantom>),
    /// An alignment, from an environment such as `matrix` or `aligned`.
    Alignment(Box<Alignment>),
    /// A command that this crate does not define, whose source the range gives in bytes. Layout
    /// shows that source in the error color.
    Undefined(Range<usize>),
}

/// A single character of a formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Symbol {
    /// The character as the source names it, before any alphabet applies, such as `x` for both
    /// `x` and `\mathbf{x}`.
    pub character: char,
    /// The alphabet that a command such as `\mathbf` chose, or `None` for TeX's default, which sets
    /// Latin letters and lowercase Greek letters in italic and everything else upright.
    pub variant: Option<Variant>,
    /// Whether `\not` crossed the character out and Unicode has no single character for the
    /// result. The character then draws with U+0338 COMBINING LONG SOLIDUS OVERLAY after it.
    pub negated: bool,
}

/// A generalized fraction, the result of `\frac`, `\binom`, `\over` and their relatives.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Fraction {
    /// The numerator.
    pub numerator: MathList,
    /// The denominator.
    pub denominator: MathList,
    /// The thickness of the fraction bar, or `None` for the default thickness. A binomial has a
    /// thickness of zero.
    pub thickness: Option<Dimension>,
    /// The delimiter to the left of the fraction, as `\binom` adds `(`.
    pub left: Option<char>,
    /// The delimiter to the right of the fraction.
    pub right: Option<char>,
    /// The style that `\dfrac`, `\tfrac`, `\cfrac` and their relatives set for the fraction, or
    /// `None` when it follows the style around it.
    pub style: Option<Style>,
}

/// A radical, the result of `\sqrt`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Radical {
    /// The degree that `\sqrt[n]` gives, or `None` for a square root.
    pub degree: Option<MathList>,
    /// The subformula under the radical sign.
    pub radicand: MathList,
}

/// An accent over or under a subformula.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Accent {
    /// The accent character, such as U+005E for `\hat` or U+2192 for `\overrightarrow`. It is a
    /// combining mark where Unicode has no spacing form, such as U+20D7 for `\vec`, and for a wide
    /// accent, such as U+0302 for `\widehat`, whose combining mark math fonts give wider variants.
    pub character: char,
    /// The subformula that carries the accent.
    pub base: MathList,
    /// Whether the accent sits over or under the base.
    pub position: Position,
    /// Whether the accent stretches to the width of its base, as for `\widehat`,
    /// `\overrightarrow` and `\overbrace`.
    pub stretchy: bool,
}

/// Whether something sits over or under what it belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Position {
    /// Over it.
    #[default]
    Over,
    /// Under it.
    Under,
}

/// A subformula between delimiters that grow with it.
///
/// Its list may hold [`ItemKind::Middle`] items, which `\middle` puts between its parts.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Delimited {
    /// The delimiter that `\left` names, or `None` for the null delimiter `.`.
    pub left: Option<char>,
    /// The subformula.
    pub list: MathList,
    /// The delimiter that `\right` names, or `None` for the null delimiter or a `\right` that has
    /// not arrived.
    pub right: Option<char>,
}

/// A delimiter of a fixed size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BigDelimiter {
    /// The delimiter, or `None` for the null delimiter `.`.
    pub character: Option<char>,
    /// The size, from 1 for `\big` through 2 for `\Big` and 3 for `\bigg` to 4 for `\Bigg`.
    pub size: u8,
}

/// Text inside a formula.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Text {
    /// The runs of the text in order.
    pub runs: Vec<TextRun>,
}

/// One run of text inside a formula.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextRun {
    /// Characters in one style, with their spaces kept.
    Characters {
        /// The characters.
        text: String,
        /// The style of the text, such as [`Variant::Bold`] for `\textbf`.
        variant: Variant,
    },
    /// A formula inside the text, written between dollar signs.
    Math(MathList),
    /// A command that this crate does not define, whose source the range gives in bytes.
    Undefined(Range<usize>),
}

/// A subformula that takes up space without showing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Phantom {
    /// The subformula.
    pub list: MathList,
    /// Which dimensions of the subformula the phantom keeps.
    pub dimensions: PhantomDimensions,
}

/// Which dimensions of its subformula a phantom keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PhantomDimensions {
    /// Its width, height and depth, as `\phantom` keeps.
    #[default]
    All,
    /// Its width only, as `\hphantom` keeps.
    Width,
    /// Its height and depth only, as `\vphantom` keeps.
    HeightAndDepth,
}

/// An alignment, made of rows of cells.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Alignment {
    /// The family of environments that the alignment belongs to, which decides how its columns
    /// align and how far apart they are.
    pub kind: AlignmentKind,
    /// The style of the cells.
    pub style: Style,
    /// The columns that an `array` declares, or the one column of a `subarray`. It is empty for
    /// the other environments, whose columns follow from their kind.
    pub columns: Vec<Column>,
    /// The vertical rules after the last column that an `array` declares, in order.
    pub rules_after_columns: Vec<Rule>,
    /// The rows.
    pub rows: Vec<Row>,
    /// The horizontal rules after the last row, in order.
    pub rules_after_rows: Vec<Rule>,
    /// The `\arraystretch` where the alignment starts, in units of 1/65,536, as TeX reads a
    /// factor. It scales the strut of each row of an `array` and of the environments that amsmath
    /// builds on one, which are `cases` and the matrices other than `smallmatrix`.
    ///
    /// It is 65,536, a factor of 1, except in amsmath's `cases` and anywhere inside one, because
    /// `cases` sets it to 1.2 for the rest of the environment and LaTeX builds the strut of each
    /// `array` from the `\arraystretch` where the `array` starts.
    pub array_stretch: i32,
}

impl Alignment {
    /// Returns the vertical rules that follow the column at the zero-based index `column` of an
    /// `array`, in order. The slice is empty for a column without rules after it and for a column
    /// that the `array` does not declare.
    ///
    /// LaTeX's preamble puts the rules between two columns and those after the last column into
    /// the template of the column before them, so a row draws them only when it has a cell in
    /// that column.
    #[must_use]
    pub fn rules_after(&self, column: usize) -> &[Rule] {
        let next = column.saturating_add(1);
        match self.columns.get(next) {
            Some(next) => &next.rules_before,
            None if next == self.columns.len() => &self.rules_after_columns,
            None => &[],
        }
    }
}

/// The family of environments that an alignment belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlignmentKind {
    /// Centered columns, as in `matrix` and `pmatrix`.
    #[default]
    Matrix,
    /// Centered columns of cells in script style, closer together than a matrix's, as in
    /// `smallmatrix`.
    SmallMatrix,
    /// One column of cells in script style, centered or aligned to the left, whose rows sit as far
    /// apart as the two parts of `\atop` in script style, as in amsmath's `subarray` and
    /// `\substack`.
    Subarray,
    /// The columns that an `array` declares.
    Array,
    /// Two columns aligned to the left with a quad after the first column, as in amsmath's
    /// `cases`, which builds an `array` with an `\arraystretch` of 1.2.
    Cases,
    /// Two columns aligned to the left with a quad at the start of the second column and the rows
    /// spaced as those of `gathered`, as in mathtools' `dcases`, `rcases` and `drcases`.
    MathtoolsCases,
    /// Pairs of columns, the first of each pair aligned to the right and the second to the left,
    /// as in `aligned`, `align` and `split`.
    Aligned,
    /// Pairs of columns as in `Aligned`, with no space between the pairs, as in `alignat` and
    /// `alignedat`.
    AlignedAt,
    /// Centered columns, as in `gathered` and `gather`, in the lines of a display and in an
    /// `equation` that `\\` or `&` splits. In an environment, each `&` starts another column.
    Gathered,
    /// The one line of amsmath's `equation` or `equation*`, set as `gathered` sets a line.
    ///
    /// The math list keeps it only where the environment is not the whole of a display formula,
    /// which LaTeX rejects, because the line of a whole display `equation` is the formula's list.
    Equation,
}

/// A column that an `array` declares.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Column {
    /// How the cells of the column align.
    pub alignment: ColumnAlignment,
    /// The vertical rules before the column, in order.
    pub rules_before: Vec<Rule>,
}

/// A horizontal or vertical rule of an alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rule {
    /// A solid rule, from `\hline` or from `|` in the column specification of an `array`.
    #[default]
    Solid,
    /// A dashed rule, from `\hdashline` or from `:` in the column specification of an `array`,
    /// as the arydshln package draws them.
    Dashed,
}

/// How the cells of a column align.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColumnAlignment {
    /// To the left, from `l`.
    Left,
    /// In the center, from `c`.
    #[default]
    Center,
    /// To the right, from `r`.
    Right,
}

/// A row of an alignment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Row {
    /// The cells, which may be fewer than the columns of other rows.
    pub cells: Vec<MathList>,
    /// The tag that `\tag` gives the row.
    pub tag: Option<Tag>,
    /// The horizontal rules before the row, in order.
    pub rules_before: Vec<Rule>,
    /// The length in brackets after the `\\` that ends the row, or zero without one. An `em` or
    /// `ex` in it is one of the text size even in a script, because TeX measures it with the
    /// current text font, which a script does not change.
    ///
    /// LaTeX's `array`, on which amsmath builds `cases` and its matrices other than
    /// `smallmatrix`, makes a row with a positive length at least as deep as its strut and the
    /// length together, and puts any other length below the row. amsmath's other environments
    /// always put the length below the row.
    pub space_after: Dimension,
}

/// The tag of an equation, from `\tag` or `\tag*`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tag {
    /// The text of the tag.
    pub text: Text,
    /// Whether the tag shows in parentheses, as `\tag` shows it and `\tag*` does not.
    pub parenthesized: bool,
    /// The range of the source, in bytes, of `\tag` or `\tag*` and its text.
    pub range: Range<usize>,
}

/// One of the four styles of TeX.
///
/// TeX also has a cramped form of each style, which layout derives from where a list sits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Style {
    /// The style of a display formula.
    Display,
    /// The style of an inline formula.
    #[default]
    Text,
    /// The style of a first-level script.
    Script,
    /// The style of a script inside a script.
    ScriptScript,
}

/// A length, in one of the units of TeX.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Dimension {
    /// The length in units of 1/65,536 of the unit, as TeX stores lengths in scaled points.
    pub scaled: i32,
    /// The unit.
    pub unit: Unit,
}

/// A unit of length of TeX.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Unit {
    /// The em of the current font size.
    #[default]
    Em,
    /// The x-height of the current font.
    Ex,
    /// The math unit, of which 18 make one em of the current size.
    Mu,
    /// The printer's point, 1/72.27 inch.
    Pt,
    /// The pica, 12 points.
    Pc,
    /// The inch.
    In,
    /// The big point, 1/72 inch.
    Bp,
    /// The centimeter.
    Cm,
    /// The millimeter.
    Mm,
    /// The didot point, 1238/1157 points.
    Dd,
    /// The cicero, 12 didot points.
    Cc,
}

impl Dimension {
    /// Returns a length of `scaled` divided by 65,536 units.
    #[must_use]
    pub const fn new(scaled: i32, unit: Unit) -> Self {
        Self { scaled, unit }
    }

    /// Returns a length of a whole number of mu. A count past 32,767 or below −32,768 gives the
    /// longest length of that sign.
    #[must_use]
    pub const fn mu(mu: i32) -> Self {
        Self::new(mu.saturating_mul(65_536), Unit::Mu)
    }

    /// Returns a length of a whole number of em. A count past 32,767 or below −32,768 gives the
    /// longest length of that sign.
    #[must_use]
    pub const fn em(em: i32) -> Self {
        Self::new(em.saturating_mul(65_536), Unit::Em)
    }
}

impl Atom {
    /// Returns whether the atom has a superscript or a subscript.
    pub(crate) fn has_scripts(&self) -> bool {
        self.superscript.is_some() || self.subscript.is_some()
    }

    /// Returns whether the atom is an arrow that grows under or over its labels, as
    /// `\xrightarrow` makes, which the list holds as a rel atom whose nucleus is an accent
    /// without a base.
    #[must_use]
    pub fn is_extensible_arrow(&self) -> bool {
        self.class == Class::Rel
            && matches!(&self.nucleus, Nucleus::Accent(accent) if accent.base.items.is_empty())
    }

    /// Returns whether the atom is a function name such as `sin`, an op atom whose name is in
    /// upright letters and whose scripts never go above and below.
    pub(crate) fn is_function(&self) -> bool {
        self.class == Class::Op
            && self.limits == Limits::NoLimits
            && matches!(self.nucleus, Nucleus::Operator(_))
    }
}

impl Item {
    /// Returns whether the item is a prime without scripts, as `'` makes.
    pub(crate) fn is_prime(&self) -> bool {
        matches!(
            &self.kind,
            ItemKind::Atom(Atom {
                nucleus: Nucleus::Symbol(Symbol {
                    character: '′' | '″' | '‴' | '⁗',
                    ..
                }),
                superscript: None,
                subscript: None,
                ..
            })
        )
    }
}

impl MathList {
    /// Returns the symbol of a list that holds one atom without scripts whose nucleus is a symbol.
    pub(crate) fn single_symbol(&self) -> Option<Symbol> {
        match self.items.as_slice() {
            [
                Item {
                    kind:
                        ItemKind::Atom(Atom {
                            nucleus: Nucleus::Symbol(symbol),
                            superscript: None,
                            subscript: None,
                            ..
                        }),
                    ..
                },
            ] => Some(*symbol),
            _ => None,
        }
    }

    /// Returns the text of an operator name whose list holds only symbols that are not crossed out
    /// and thin spaces, with U+2009 THIN SPACE for each space, or `None` for a list that text
    /// cannot show as it is.
    pub(crate) fn operator_name(&self) -> Option<String> {
        let mut name = String::new();
        for item in &self.items {
            match &item.kind {
                ItemKind::Atom(Atom {
                    nucleus: Nucleus::Symbol(symbol),
                    superscript: None,
                    subscript: None,
                    ..
                }) if !symbol.negated => name.push(symbol.styled_character()),
                ItemKind::Space(space) if *space == Dimension::mu(3) => name.push('\u{2009}'),
                _ => return None,
            }
        }
        Some(name)
    }

    /// Returns the number of items from `start` that make one number, which are ord digits with at
    /// most one decimal point before or between them and scripts only on the last.
    pub(crate) fn number_length(&self, start: usize) -> usize {
        let mut length = 0;
        let mut digits = 0;
        let mut point = false;
        for item in self.items.iter().skip(start) {
            let ItemKind::Atom(atom) = &item.kind else {
                break;
            };
            let Nucleus::Symbol(symbol) = &atom.nucleus else {
                break;
            };
            if atom.class != Class::Ord || symbol.negated {
                break;
            }
            if symbol.character.is_ascii_digit() {
                length += 1;
                digits = length;
            } else if symbol.character == '.' && !point {
                point = true;
                length += 1;
            } else {
                break;
            }
            if atom.has_scripts() {
                break;
            }
        }
        digits
    }

    /// Returns the characters of the number of `length` items from `start`, each as `character`
    /// gives it, with the last atom when it carries scripts.
    pub(crate) fn number(
        &self,
        start: usize,
        length: usize,
        character: fn(Symbol) -> char,
    ) -> (String, Option<&Atom>) {
        let mut digits = String::new();
        let mut last = None;
        for item in self.items.iter().skip(start).take(length) {
            if let ItemKind::Atom(atom) = &item.kind {
                if let Nucleus::Symbol(symbol) = &atom.nucleus {
                    digits.push(character(*symbol));
                }
                last = Some(atom);
            }
        }
        (digits, last.filter(|atom| atom.has_scripts()))
    }
}

impl Symbol {
    /// Returns whether the symbol is an operator in MathML, because its class is not ord, it is a
    /// delimiter, or it is an operator that TeX's rules turned into an ord atom, such as the minus
    /// sign of `-x`.
    pub(crate) fn is_operator(self, class: Class) -> bool {
        class != Class::Ord
            || self.is_operator_character()
            || matches!(
                self.character,
                '|' | '/'
                    | '\\'
                    | '‖'
                    | '⟨'
                    | '⟩'
                    | '⌊'
                    | '⌋'
                    | '⌈'
                    | '⌉'
                    | '↑'
                    | '↓'
                    | '⇑'
                    | '⇓'
            )
    }

    /// Returns whether the character typed directly would make an atom of a class other than ord.
    pub(crate) fn is_operator_character(self) -> bool {
        crate::symbols::typed(self.character).is_some_and(|command| command.class != Class::Ord)
    }
}
