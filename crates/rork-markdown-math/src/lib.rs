//! The TeX math of rork-markdown.
//!
//! A [`Formula`] reads the TeX of one formula into a [`MathList`], TeX's own model of a formula
//! as Appendix G of The `TeXbook` describes it. From that list it writes MathML Core for the web,
//! the [`MathExpression`] tree that iOS turns into an `AXMathExpression`, and a spoken form whose
//! [`Spoken`] tokens a platform turns into words.
//!
//! The crate reads the commands that KaTeX supports in the first tier of `docs/Math.md`. A command
//! it does not define, or a token that cannot stand where it is, becomes an item that shows its
//! source in the error color, and the rest of the formula typesets. A formula past one of the
//! bounds of [`Limit`] returns a [`LimitError`] instead, and its TeX then shows as text.
//!
//! # Example
//!
//! ```
//! use rork_markdown_math::{Class, Formula, ItemKind, Mode, Nucleus};
//!
//! let formula = Formula::parse(r"a + \frac{1}{2}", Mode::Inline)?;
//! let classes: Vec<Class> = formula
//!     .list()
//!     .items
//!     .iter()
//!     .filter_map(|item| match &item.kind {
//!         ItemKind::Atom(atom) => Some(atom.class),
//!         _ => None,
//!     })
//!     .collect();
//! assert_eq!(classes, [Class::Ord, Class::Bin, Class::Ord]);
//! assert!(formula.to_mathml()?.contains("<mfrac"));
//! # Ok::<(), rork_markdown_math::LimitError>(())
//! ```

#![forbid(unsafe_code)]

mod class;
mod expression;
mod limits;
mod list;
mod mathml;
mod parser;
mod spoken;
mod symbols;
mod variant;

pub use class::{Class, Spacing};
pub use expression::MathExpression;
pub use limits::{Limit, LimitError};
pub use list::{
    Accent, Alignment, AlignmentKind, Atom, BigDelimiter, Column, ColumnAlignment, Delimited,
    Dimension, Fraction, Item, ItemKind, Limits, MathList, Nucleus, Phantom, PhantomDimensions,
    Position, Radical, Row, Rule, Style, Symbol, Tag, Text, TextRun, Unit,
};
pub use spoken::Spoken;
pub use variant::Variant;

/// Whether a formula sits inside a paragraph or is a block of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// A formula inside a paragraph, which starts in text style.
    #[default]
    Inline,
    /// A formula that is a block of its own, which starts in display style and may carry a
    /// `\tag`.
    Display,
}

/// One formula, read from its TeX into a math list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Formula {
    source: String,
    mode: Mode,
    open: bool,
    list: MathList,
    tag: Option<Tag>,
}

impl Formula {
    /// Reads the TeX of a formula that has closed, without its delimiters.
    ///
    /// The parse takes time and memory that grow linearly with the length of `source`.
    ///
    /// # Errors
    ///
    /// Returns a [`LimitError`] when the formula goes past one of the bounds that [`Limit`] lists,
    /// other than [`Limit::MathMlBytes`], which only [`Formula::to_mathml`] checks.
    pub fn parse(source: &str, mode: Mode) -> Result<Self, LimitError> {
        Self::read(source, mode, false)
    }

    /// Reads the TeX of a formula that is still streaming, without its opening delimiter.
    ///
    /// The result differs from that of [`Formula::parse`] only at the end of the source. A group,
    /// an environment or a `\left` that has not closed stays open, an argument that has not
    /// arrived is empty, and a bin atom at the end of a list that has not closed keeps its class,
    /// so its spacing does not change when the next atom arrives.
    ///
    /// # Errors
    ///
    /// Returns a [`LimitError`] when the formula goes past one of the bounds that [`Limit`] lists,
    /// other than [`Limit::MathMlBytes`], which only [`Formula::to_mathml`] checks.
    pub fn parse_open(source: &str, mode: Mode) -> Result<Self, LimitError> {
        Self::read(source, mode, true)
    }

    fn read(source: &str, mode: Mode, open: bool) -> Result<Self, LimitError> {
        let parsed = parser::parse(source, mode, open)?;
        Ok(Self {
            source: source.to_owned(),
            mode,
            open,
            list: parsed.list,
            tag: parsed.tag,
        })
    }

    /// Returns the TeX that the formula was read from.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Returns whether the formula sits inside a paragraph or is a block of its own.
    #[must_use]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Returns whether the formula was read while it was still streaming.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Returns the math list of the formula.
    #[must_use]
    pub fn list(&self) -> &MathList {
        &self.list
    }

    /// Returns the tag that `\tag` gave a display formula outside an alignment, if any.
    #[must_use]
    pub fn tag(&self) -> Option<&Tag> {
        self.tag.as_ref()
    }

    /// Returns the formula as one MathML Core `math` element, with its TeX in an `annotation`
    /// whose encoding is `application/x-tex`.
    ///
    /// The MathML follows TeX where the two differ. Each `mo` carries its `form` and the `lspace`
    /// and `rspace` that TeX's spacing table gives it, and a script deeper than scriptscript style
    /// carries `scriptlevel="2"`, so a browser stops shrinking where TeX does. An item that shows
    /// its source in the error color is an `merror` element.
    ///
    /// # Errors
    ///
    /// Returns a [`LimitError`] for [`Limit::MathMlBytes`] when the MathML would take more than
    /// 1 MiB.
    pub fn to_mathml(&self) -> Result<String, LimitError> {
        mathml::write(self)
    }

    /// Returns the tree that iOS turns into an `AXMathExpression`, whose classes follow MathML.
    #[must_use]
    pub fn expression(&self) -> MathExpression {
        expression::expression(self)
    }

    /// Returns the spoken form of the formula as tokens that a platform turns into words, so
    /// another language needs no change to this crate.
    #[must_use]
    pub fn spoken_form(&self) -> Vec<Spoken> {
        spoken::spoken_form(self)
    }
}
