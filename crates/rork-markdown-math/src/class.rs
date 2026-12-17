//! The atom classes of TeX and the space that TeX puts between two atoms.

use crate::Style;

/// The class of an atom, which decides the space around it.
///
/// These are the eight classes of Appendix G of The `TeXbook`. A radical, an accent, an overline,
/// an underline and a fraction from `\frac`, `\binom` or `\genfrac` count as [`Class::Ord`], as
/// TeX treats them when it places spaces. An infix fraction such as `a \over b` counts as
/// [`Class::Inner`], and `\overbrace` and `\underbrace` count as [`Class::Op`], as plain TeX
/// defines them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    /// An ordinary atom, such as a letter, a digit or `\infty`.
    #[default]
    Ord,
    /// A large operator, such as `\sum` or `\lim`.
    Op,
    /// A binary operation, such as `+` or `\times`.
    Bin,
    /// A relation, such as `=` or `\leq`.
    Rel,
    /// An opening delimiter, such as `(`.
    Open,
    /// A closing delimiter, such as `)`.
    Close,
    /// Punctuation, such as `,`.
    Punct,
    /// A delimited subformula, such as the result of `\left( … \right)`.
    Inner,
}

/// The space that TeX puts between two adjacent atoms.
///
/// The widths are the math glue that plain TeX sets, which are 3 mu for [`Spacing::Thin`], 4 mu
/// for [`Spacing::Medium`] and 5 mu for [`Spacing::Thick`], where 18 mu make one em of the
/// current size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Spacing {
    /// No space.
    #[default]
    None,
    /// The width of `\thinmuskip`.
    Thin,
    /// The width of `\medmuskip`.
    Medium,
    /// The width of `\thickmuskip`.
    Thick,
}

impl Spacing {
    /// Returns the width in mu, where 18 mu make one em of the current size.
    #[must_use]
    pub fn mu(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Thin => 3,
            Self::Medium => 4,
            Self::Thick => 5,
        }
    }
}

impl Class {
    /// Returns the space that TeX puts between an atom of this class and the atom of class `next`
    /// that follows it, in the given style.
    ///
    /// This is the table in chapter 18 of The `TeXbook`. The entries that it puts in parentheses
    /// apply only in display and text style, so they give [`Spacing::None`] in script and
    /// scriptscript style. A pair that TeX never forms, such as two adjacent bin atoms, gives
    /// [`Spacing::None`], because the rules that turn a bin atom into an ord one have already
    /// removed it from any list that this crate builds.
    #[must_use]
    pub fn spacing(self, next: Self, style: Style) -> Spacing {
        use Class::{Bin, Close, Inner, Op, Open, Ord, Punct, Rel};
        let (spacing, only_in_display_and_text) = match (self, next) {
            (Ord | Close | Inner, Op) | (Op, Ord | Op) => (Spacing::Thin, false),
            (Ord | Op | Close, Inner) | (Punct, Ord | Op | Rel | Open | Close | Punct | Inner) => {
                (Spacing::Thin, true)
            }
            (Inner, Ord | Open | Punct | Inner) => (Spacing::Thin, true),
            (Ord | Close | Inner, Bin) | (Bin, Ord | Op | Open | Inner) => (Spacing::Medium, true),
            (Ord | Op | Close | Inner, Rel) | (Rel, Ord | Op | Open | Inner) => {
                (Spacing::Thick, true)
            }
            _ => (Spacing::None, false),
        };
        if only_in_display_and_text && matches!(style, Style::Script | Style::ScriptScript) {
            Spacing::None
        } else {
            spacing
        }
    }
}
