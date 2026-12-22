//! The MathML Core that the web shows for a formula.
//!
//! The writer follows TeX where TeX and MathML Core differ. TeX's spacing table decides the space
//! between atoms. That space goes into the `lspace` or `rspace` of an `mo` beside it, preferring
//! the operator whose class causes the space, or into an `mspace` when neither atom is an `mo`.
//! Every `mo` states its `form`, its spacing and whether it stretches, so the operator dictionary
//! of a browser changes nothing. The writer tracks TeX's style, so it decides itself whether
//! limits go above and below, and an element deeper than scriptscript style carries
//! `scriptlevel="2"`, so it stops shrinking where TeX stops.

use std::fmt::Write as _;
use std::ops::Range;

use crate::limits::{self, Limit, LimitError};
use crate::list::{
    Accent, Alignment, AlignmentKind, Atom, BigDelimiter, ColumnAlignment, Dimension, Fraction,
    Item, ItemKind, Limits, MathList, Nucleus, Phantom, PhantomDimensions, Position, Radical, Row,
    Rule, Style, Symbol, Tag, Text, TextRun, Unit,
};
use crate::{Class, Formula, Mode, Variant};

/// The width of TeX's null delimiter space, 1.2 points, in ems of a 10 point font times 65,536.
const NULL_DELIMITER_SPACE: i32 = 7_864;

/// The gap below each row of `subarray` that another row follows, in ems of the text size, from
/// the MATH table of STIX Two Math, the font that the web draws math with. amsmath puts the
/// baselines of the rows as far apart as the two parts of `\atop` in script style, the font's
/// `StackTopShiftUp` and `StackBottomShiftDown` of 470 and 385 units of 1,000 at 70%, and lets
/// the rows come no closer than its `StackGapMin` of 150 units. The gap is that least distance.
const SUBARRAY_ROW_GAP: &str = "0.105em";

/// The height of the strut of each row of `subarray` right below another row, which with
/// [`SUBARRAY_ROW_GAP`] puts the baselines of rows without descenders as far apart as amsmath
/// puts them.
const SUBARRAY_STRUT: &str = "0.4935em";

/// The empty `mtd` before each row of a display with tags, which takes half its width so that the
/// rows stay centered.
const SPACER_CELL: &str = "<mtd style=\"padding:0;width:50%\"></mtd>";

/// Writes `formula` as one `math` element.
pub(crate) fn write(formula: &Formula) -> Result<String, LimitError> {
    let list = formula.list();
    let spans_display =
        formula.mode() == Mode::Display && (formula.tag().is_some() || is_tagged_alignment(list));
    let mut writer = Writer {
        output: String::new(),
        source: formula.source(),
        depth: 0,
        full: false,
        spans_display: spans_display && formula.tag().is_none(),
    };
    let style = match formula.mode() {
        Mode::Display if spans_display => {
            writer.push("<math display=\"block\" style=\"display:block;width:100%\">");
            writer.push("<semantics style=\"display:block;width:100%\">");
            Style::Display
        }
        Mode::Display => {
            writer.push("<math display=\"block\"><semantics>");
            Style::Display
        }
        Mode::Inline => {
            writer.push("<math><semantics>");
            Style::Text
        }
    };
    match formula.tag() {
        Some(tag) => {
            writer.push("<mtable displaystyle=\"true\" style=\"width:100%\"><mtr>");
            writer.push(SPACER_CELL);
            writer.push("<mtd style=\"padding:0\">");
            writer.row(list, style);
            writer.push("</mtd>");
            writer.tag_cell(Some(tag), true, "0", false, "0.5em");
            writer.push("</mtr></mtable>");
        }
        None => writer.row(list, style),
    }
    writer.push("<annotation encoding=\"application/x-tex\">");
    writer.escaped(formula.source());
    writer.push("</annotation></semantics></math>");
    if writer.full {
        Err(LimitError::new(Limit::MathMlBytes))
    } else {
        Ok(writer.output)
    }
}

/// The state of one write.
struct Writer<'a> {
    output: String,
    source: &'a str,
    /// The script level of the element being written, which is 0 in display and text style, 1 in
    /// script style and 2 in scriptscript style.
    depth: u8,
    /// Whether the output reached its limit, after which the writer adds nothing.
    full: bool,
    /// Whether the next alignment is the whole of a display with tags, so that it spans the width
    /// of the display and its tags sit at the right edge.
    spans_display: bool,
}

/// The space in mu around one item of a list, split by where it goes.
#[derive(Clone, Copy, Debug, Default)]
struct Spacing {
    /// The width of an `mspace` before the item.
    space: u8,
    /// The `lspace` of the `mo` that starts the item.
    lspace: u8,
    /// The `rspace` of the `mo` that ends the item.
    rspace: u8,
}

/// Whether the `mo` at each edge of an atom can carry the space beside it.
#[derive(Clone, Copy, Debug, Default)]
struct Edges {
    left: bool,
    right: bool,
}

/// What every row of an alignment's table shares.
#[derive(Clone, Copy, Debug)]
struct Table {
    /// The number of columns of the table, which is that of its longest row.
    columns: usize,
    /// Whether the cells set the script level back to that of text, because the table sits in a
    /// script.
    full_size: bool,
    /// Whether the alignment has a tagged row, so that each row has a cell for its tag.
    tagged: bool,
    /// Whether the table spans the width of the display.
    spans: bool,
    /// The padding at the outer edges of the table, which is 0 except in a matrix with a
    /// horizontal rule, whose outer cells keep `\arraycolsep` for the rule to span.
    edge_padding: &'static str,
    /// The space between the last cell of a row and its tag, which is 0.5 em less the padding at
    /// the edges.
    tag_gap: &'static str,
}

impl Writer<'_> {
    /// Appends text, unless the output would pass its limit.
    fn push(&mut self, text: &str) {
        if self.full || self.output.len() + text.len() > limits::MATHML_BYTES {
            self.full = true;
        } else {
            self.output.push_str(text);
        }
    }

    /// Appends text with the characters that XML reserves escaped, and U+FFFD REPLACEMENT
    /// CHARACTER for each character that XML 1.0 cannot hold.
    fn escaped(&mut self, text: &str) {
        let mut start = 0;
        for (index, character) in text.char_indices() {
            let escape = match character {
                '&' => "&amp;",
                '<' => "&lt;",
                '>' => "&gt;",
                '"' => "&quot;",
                '\t' | '\n' | '\r' => continue,
                '\u{0}'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => "\u{FFFD}",
                _ => continue,
            };
            self.push(text.get(start..index).unwrap_or_default());
            self.push(escape);
            start = index + character.len_utf8();
        }
        self.push(text.get(start..).unwrap_or_default());
    }

    /// Appends one character, escaped.
    fn character(&mut self, character: char) {
        let mut buffer = [0; 4];
        self.escaped(character.encode_utf8(&mut buffer));
    }

    /// Appends the source of a range as an `merror`.
    fn error(&mut self, range: Range<usize>) {
        self.push("<merror><mtext>");
        self.escaped(self.source.get(range).unwrap_or_default());
        self.push("</mtext></merror>");
    }

    /// Writes a list as one `mrow`, or as the one element it makes.
    fn row(&mut self, list: &MathList, style: Style) {
        if is_single(list) {
            self.items(list, style);
        } else {
            self.push("<mrow>");
            self.items(list, style);
            self.push("</mrow>");
        }
    }

    /// Writes a list `levels` script levels deeper than the element around it, as a script, a
    /// numerator or a degree is, with `scriptlevel="2"` where MathML would go deeper than that.
    fn deeper(&mut self, list: &MathList, style: Style, levels: u8, padding: Option<&str>) {
        let depth = self.depth;
        let clamped = depth + levels > 2;
        self.depth = (depth + levels).min(2);
        if clamped || padding.is_some() {
            self.push("<mrow");
            if clamped {
                self.push(" scriptlevel=\"2\"");
            }
            if let Some(padding) = padding {
                self.push(" style=\"");
                self.push(padding);
                self.push("\"");
            }
            self.push(">");
            self.items(list, style);
            self.push("</mrow>");
        } else {
            self.row(list, style);
        }
        self.depth = depth;
    }

    /// Writes the items of a list in order, with TeX's spacing between its atoms.
    fn items(&mut self, list: &MathList, style: Style) {
        self.items_before(list, style, None);
    }

    /// Writes the items of a list in order, with TeX's spacing between its atoms and before the
    /// `\right` delimiter that closes the list, whose edges `right` gives, and returns the part
    /// of that last space that goes into the delimiter's `lspace`.
    ///
    /// A `\middle` or `\right` delimiter and the space before it take the style that the list
    /// starts in, as TeX sizes them, even after a command such as `\scriptstyle` changes the
    /// style of the atoms around it. The `mstyle` elements of such commands close before the
    /// delimiter, so that it stretches with the whole list, and a `\middle` delimiter opens one
    /// again after it.
    fn items_before(&mut self, list: &MathList, style: Style, right: Option<Edges>) -> u8 {
        let depth = self.depth;
        let spacing = spacing(list, style, right);
        let mut style = style;
        let mut styles = 0;
        let mut index = 0;
        while let Some(item) = list.items.get(index)
            && !self.full
        {
            let around = spacing.get(index).copied().unwrap_or_default();
            if matches!(item.kind, ItemKind::Middle(_)) {
                self.close_styles(styles, depth);
            }
            if around.space != 0 {
                self.space(Dimension::mu(i32::from(around.space)));
            }
            match &item.kind {
                ItemKind::Atom(atom) => {
                    let digits = list.number_length(index);
                    if digits > 1 {
                        self.number(list, index, digits, style);
                        index += digits;
                        continue;
                    }
                    self.atom(atom, style, around);
                }
                ItemKind::Middle(delimiter) => {
                    self.fence(*delimiter, "infix", Spacing::default());
                    if styles > 0 {
                        self.open_style(style);
                        styles = 1;
                    }
                }
                ItemKind::Style(new) => {
                    style = *new;
                    self.open_style(style);
                    styles += 1;
                }
                ItemKind::Space(width) => self.space(*width),
                ItemKind::Misplaced => self.error(item.range.clone()),
            }
            index += 1;
        }
        self.close_styles(styles, depth);
        let end = spacing.last().copied().unwrap_or_default();
        if end.space != 0 {
            self.space(Dimension::mu(i32::from(end.space)));
        }
        end.lspace
    }

    /// Closes the `mstyle` elements of `styles` style changes and returns to `depth`.
    fn close_styles(&mut self, styles: usize, depth: u8) {
        for _ in 0..styles {
            self.push("</mstyle>");
        }
        self.depth = depth;
    }

    /// Opens an `mstyle` that sets `style`, which the caller closes.
    fn open_style(&mut self, style: Style) {
        self.depth = level(style);
        let mut element = String::new();
        let _ = write!(
            element,
            "<mstyle displaystyle=\"{}\" scriptlevel=\"{}\">",
            style == Style::Display,
            self.depth
        );
        self.push(&element);
    }

    /// Writes a run of digits, with a decimal point between them, as one `mn`.
    fn number(&mut self, list: &MathList, start: usize, length: usize, style: Style) {
        let (digits, scripted) = list.number(start, length, Symbol::styled_character);
        let base = |writer: &mut Self| {
            writer.push("<mn>");
            writer.escaped(&digits);
            writer.push("</mn>");
        };
        match scripted {
            Some(atom) => self.scripts(atom, style, false, [None; 2], base),
            None => base(self),
        }
    }

    /// Writes an atom with its scripts.
    fn atom(&mut self, atom: &Atom, style: Style, around: Spacing) {
        if atom.has_scripts() {
            let above = match atom.limits {
                Limits::Limits => true,
                Limits::NoLimits => false,
                Limits::Display => atom.class == Class::Op && style == Style::Display,
            };
            let paddings = match &atom.nucleus {
                Nucleus::Accent(accent) if atom.is_extensible_arrow() => {
                    arrow_paddings(accent.character).map(Some)
                }
                _ => [None; 2],
            };
            let left = Spacing {
                lspace: around.lspace,
                ..Spacing::default()
            };
            self.scripts(atom, style, above, paddings, |writer| {
                writer.nucleus(atom, style, left);
            });
        } else {
            self.nucleus(atom, style, around);
        }
        if atom.is_function() {
            let mut element = String::new();
            let _ = write!(
                element,
                "<mo form=\"infix\" lspace=\"0\" rspace=\"{}\">\u{2061}</mo>",
                em(around.rspace)
            );
            self.push(&element);
        }
    }

    /// Writes the scripts of an atom around the base that `base` writes, above and below it when
    /// `above` is set, with the CSS `paddings` of the subscript and the superscript.
    ///
    /// Primes at the start of a superscript beside the base stay on the baseline after it,
    /// because Unicode's prime characters already sit high, as the superscript primes of TeX do.
    fn scripts(
        &mut self,
        atom: &Atom,
        style: Style,
        above: bool,
        paddings: [Option<&str>; 2],
        base: impl FnOnce(&mut Self),
    ) {
        let subscript = atom.subscript.as_ref();
        let Some(superscript) = &atom.superscript else {
            self.attach(subscript, None, style, above, paddings, base);
            return;
        };
        let primes = if above {
            0
        } else {
            superscript
                .items
                .iter()
                .take_while(|item| item.is_prime())
                .count()
        };
        if primes == 0 {
            self.attach(subscript, Some(superscript), style, above, paddings, base);
            return;
        }
        let rest = MathList {
            items: superscript.items.get(primes..).unwrap_or_default().to_vec(),
        };
        let base_and_primes = |writer: &mut Self| {
            writer.push("<mrow>");
            base(writer);
            for item in superscript.items.iter().take(primes) {
                if let ItemKind::Atom(prime) = &item.kind {
                    writer.atom(prime, style, Spacing::default());
                }
            }
            writer.push("</mrow>");
        };
        if subscript.is_none() && rest.items.is_empty() {
            base_and_primes(self);
        } else {
            let rest = (!rest.items.is_empty()).then_some(&rest);
            self.attach(subscript, rest, style, false, paddings, base_and_primes);
        }
    }

    /// Writes a subscript and a superscript around the base that `base` writes, above and below
    /// it when `above` is set, with the CSS `paddings` of the two.
    fn attach(
        &mut self,
        subscript: Option<&MathList>,
        superscript: Option<&MathList>,
        style: Style,
        above: bool,
        paddings: [Option<&str>; 2],
        base: impl FnOnce(&mut Self),
    ) {
        let name = match (subscript, superscript, above) {
            (Some(_), Some(_), false) => "msubsup",
            (Some(_), None, false) => "msub",
            (_, _, false) => "msup",
            (Some(_), Some(_), true) => "munderover",
            (Some(_), None, true) => "munder",
            (_, _, true) => "mover",
        };
        self.push("<");
        self.push(name);
        self.push(">");
        base(self);
        let script = script_style(style);
        if let Some(subscript) = subscript {
            self.deeper(subscript, script, 1, paddings[0]);
        }
        if let Some(superscript) = superscript {
            self.deeper(superscript, script, 1, paddings[1]);
        }
        self.push("</");
        self.push(name);
        self.push(">");
    }

    /// Writes the nucleus of an atom.
    fn nucleus(&mut self, atom: &Atom, style: Style, around: Spacing) {
        match &atom.nucleus {
            Nucleus::Symbol(symbol) => self.symbol(*symbol, atom.class, around),
            Nucleus::List(list) => match list.single_symbol() {
                Some(symbol) => self.symbol(symbol, atom.class, around),
                None => self.row(list, style),
            },
            Nucleus::Operator(list) => self.operator(list, atom, style, around),
            Nucleus::Fraction(fraction) => self.fraction(fraction, style),
            Nucleus::Radical(radical) => self.radical(radical, style),
            Nucleus::Accent(accent) => self.accent(accent, style, around),
            Nucleus::Overline(list) => {
                self.push(
                    "<mover accent=\"true\" style=\"padding-top:0.175em;border-top:0.068em solid\">",
                );
                self.row(list, style);
                self.push(
                    "<mo form=\"postfix\" stretchy=\"true\" lspace=\"0\" rspace=\"0\" \
                     style=\"display:none\">\u{203E}</mo></mover>",
                );
            }
            Nucleus::Underline(list) => {
                self.push(
                    "<munder accentunder=\"true\" style=\"padding-bottom:0.175em;border-bottom:0.068em solid;margin-bottom:0.068em\">",
                );
                self.row(list, style);
                self.push(
                    "<mo form=\"postfix\" stretchy=\"true\" lspace=\"0\" rspace=\"0\" \
                     style=\"display:none\">_</mo></munder>",
                );
            }
            Nucleus::Delimited(delimited) => {
                self.push("<mrow>");
                let left = Spacing {
                    lspace: around.lspace,
                    ..Spacing::default()
                };
                self.fence(delimited.left, "prefix", left);
                let edges = Edges {
                    left: delimited.right.is_some(),
                    right: false,
                };
                let lspace = self.items_before(&delimited.list, style, Some(edges));
                let right = Spacing {
                    lspace,
                    rspace: around.rspace,
                    ..Spacing::default()
                };
                self.fence(delimited.right, "postfix", right);
                self.push("</mrow>");
            }
            Nucleus::BigDelimiter(big) => self.big_delimiter(*big, atom.class, around),
            Nucleus::Text(text) => self.text(text),
            Nucleus::Boxed(list) => {
                self.push(
                    "<mrow displaystyle=\"true\" scriptlevel=\"0\" style=\"border:0.04em solid;padding:0.3em\">",
                );
                let depth = std::mem::replace(&mut self.depth, 0);
                self.items(list, Style::Display);
                self.depth = depth;
                self.push("</mrow>");
            }
            Nucleus::Phantom(phantom) => self.phantom(phantom, style),
            Nucleus::Alignment(alignment) => self.alignment(alignment),
            Nucleus::Undefined(range) => self.error(range.clone()),
        }
    }

    /// Writes a symbol as an `mi`, an `mn` or an `mo`.
    ///
    /// A letter in TeX's default italic stays as it is in its `mi`, which MathML Core sets in
    /// italic itself, and becomes its italic character in an `mo`, which Core leaves upright. A letter that TeX sets upright and Core would set in italic, such as an
    /// uppercase Greek letter, carries `mathvariant="normal"`. An operator that TeX's rules turned
    /// into an ord atom, such as the minus sign of `-x`, is a prefix `mo`.
    fn symbol(&mut self, symbol: Symbol, class: Class, around: Spacing) {
        let styled = symbol.styled_character();
        let operator = symbol.is_operator(class);
        let automatic =
            !operator && symbol.variant.is_none() && styled != symbol.character && !symbol.negated;
        let character = if automatic { symbol.character } else { styled };
        let (open, close) = if operator {
            let form = if class == Class::Ord && symbol.is_operator_character() {
                "prefix"
            } else {
                form(class)
            };
            let mut element = String::new();
            let _ = write!(element, "<mo form=\"{form}\" stretchy=\"false\"");
            if class == Class::Op {
                element.push_str(" largeop=\"true\" movablelimits=\"false\"");
            }
            let _ = write!(
                element,
                " lspace=\"{}\" rspace=\"{}\">",
                em(around.lspace),
                em(around.rspace)
            );
            (element, "</mo>")
        } else if symbol.character.is_ascii_digit() {
            ("<mn>".to_owned(), "</mn>")
        } else if !automatic
            && character == symbol.character
            && (character.is_alphabetic() || character == '∇')
        {
            ("<mi mathvariant=\"normal\">".to_owned(), "</mi>")
        } else {
            ("<mi>".to_owned(), "</mi>")
        };
        self.push(&open);
        self.character(character);
        if symbol.negated {
            self.push("\u{338}");
        }
        self.push(close);
    }

    /// Writes an operator name such as `sin` or `mod`.
    ///
    /// An op atom whose scripts can go above and below, such as `lim`, and a name of another
    /// class, such as `mod`, are an `mo`. Any other op atom is a function name, an `mi` that
    /// [`Writer::atom`] follows with U+2061 FUNCTION APPLICATION. A name of one letter carries
    /// `mathvariant="normal"`, because MathML Core sets a lone letter in an `mi` in italic.
    fn operator(&mut self, list: &MathList, atom: &Atom, style: Style, around: Spacing) {
        let Some(name) = list.operator_name() else {
            self.row(list, style);
            return;
        };
        if atom.is_function() {
            self.push(if name.chars().nth(1).is_some() {
                "<mi>"
            } else {
                "<mi mathvariant=\"normal\">"
            });
            self.escaped(&name);
            self.push("</mi>");
            return;
        }
        let mut element = String::new();
        let _ = write!(
            element,
            "<mo form=\"{}\" stretchy=\"false\"",
            form(atom.class)
        );
        if atom.class == Class::Op {
            element.push_str(" movablelimits=\"false\"");
        }
        let _ = write!(
            element,
            " lspace=\"{}\" rspace=\"{}\">",
            em(around.lspace),
            em(around.rspace)
        );
        self.push(&element);
        self.escaped(&name);
        self.push("</mo>");
    }

    /// Writes a delimiter that grows with the list beside it, or TeX's null delimiter space for
    /// the null delimiter.
    fn fence(&mut self, delimiter: Option<char>, form: &str, around: Spacing) {
        let Some(delimiter) = delimiter else {
            self.space(Dimension::new(NULL_DELIMITER_SPACE, Unit::Em));
            return;
        };
        let mut element = String::new();
        let _ = write!(
            element,
            "<mo form=\"{form}\" fence=\"true\" stretchy=\"true\" symmetric=\"true\" lspace=\"{}\" rspace=\"{}\">",
            em(around.lspace),
            em(around.rspace)
        );
        self.push(&element);
        self.character(delimiter);
        self.push("</mo>");
    }

    /// Writes a delimiter of a fixed size, whose sizes are those of plain TeX's `\big` and its
    /// relatives in a 10 point font.
    fn big_delimiter(&mut self, big: BigDelimiter, class: Class, around: Spacing) {
        let Some(character) = big.character else {
            self.space(Dimension::new(NULL_DELIMITER_SPACE, Unit::Em));
            return;
        };
        let size = match big.size {
            1 => "1.2em",
            2 => "1.8em",
            3 => "2.4em",
            _ => "3em",
        };
        let mut element = String::new();
        let _ = write!(
            element,
            "<mo form=\"{}\" fence=\"true\" stretchy=\"true\" symmetric=\"true\" minsize=\"{size}\" maxsize=\"{size}\" lspace=\"{}\" rspace=\"{}\">",
            form(class),
            em(around.lspace),
            em(around.rspace)
        );
        self.push(&element);
        self.character(character);
        self.push("</mo>");
    }

    /// Writes a fraction with its delimiters and the style it sets.
    fn fraction(&mut self, fraction: &Fraction, style: Style) {
        let delimited = fraction.left.is_some() || fraction.right.is_some();
        if delimited {
            self.push("<mrow>");
            if let Some(left) = fraction.left {
                self.fence(Some(left), "prefix", Spacing::default());
            }
        }
        let depth = self.depth;
        let style = match fraction.style {
            Some(set) => {
                self.open_style(set);
                set
            }
            None => style,
        };
        let padding = match (fraction.left, fraction.right) {
            (None, None) => " style=\"padding-inline:0.12em\"",
            (Some(_), None) => " style=\"padding-right:0.12em\"",
            (None, Some(_)) => " style=\"padding-left:0.12em\"",
            (Some(_), Some(_)) => "",
        };
        self.push("<mfrac");
        if let Some(thickness) = fraction.thickness {
            let mut attribute = String::new();
            let _ = write!(attribute, " linethickness=\"{}\"", length(thickness));
            self.push(&attribute);
        }
        self.push(padding);
        self.push(">");
        let (part, levels) = match style {
            Style::Display => (Style::Text, 0),
            other => (script_style(other), 1),
        };
        self.deeper(&fraction.numerator, part, levels, None);
        self.deeper(&fraction.denominator, part, levels, None);
        self.push("</mfrac>");
        if fraction.style.is_some() {
            self.push("</mstyle>");
        }
        self.depth = depth;
        if delimited {
            if let Some(right) = fraction.right {
                self.fence(Some(right), "postfix", Spacing::default());
            }
            self.push("</mrow>");
        }
    }

    /// Writes a radical, whose degree TeX sets in scriptscript style.
    fn radical(&mut self, radical: &Radical, style: Style) {
        if let Some(degree) = &radical.degree {
            self.push("<mroot>");
            self.row(&radical.radicand, style);
            self.deeper(degree, Style::ScriptScript, 2, None);
            self.push("</mroot>");
        } else {
            self.push("<msqrt>");
            self.items(&radical.radicand, style);
            self.push("</msqrt>");
        }
    }

    /// Writes an accent, an arrow over or under content, a horizontal brace or the arrow of an
    /// extensible arrow, which has no base.
    fn accent(&mut self, accent: &Accent, style: Style, around: Spacing) {
        if accent.base.items.is_empty() {
            let mut element = String::new();
            let _ = write!(
                element,
                "<mo form=\"infix\" stretchy=\"true\" lspace=\"{}\" rspace=\"{}\">",
                em(around.lspace),
                em(around.rspace)
            );
            self.push(&element);
            self.character(accent.character);
            self.push("</mo>");
            return;
        }
        let (open, close) = match accent.position {
            Position::Over => ("<mover accent=\"true\">", "</mover>"),
            Position::Under => ("<munder accentunder=\"true\">", "</munder>"),
        };
        self.push(open);
        self.row(&accent.base, style);
        let mut element = String::new();
        let _ = write!(
            element,
            "<mo form=\"postfix\" stretchy=\"{}\" lspace=\"0\" rspace=\"0\">",
            accent.stretchy
        );
        self.push(&element);
        self.character(accent.character);
        self.push("</mo>");
        self.push(close);
    }

    /// Writes a phantom, with an `mpadded` that drops the dimensions it does not keep.
    fn phantom(&mut self, phantom: &Phantom, style: Style) {
        let padded = match phantom.dimensions {
            PhantomDimensions::All => None,
            PhantomDimensions::Width => Some("<mpadded height=\"0\" depth=\"0\">"),
            PhantomDimensions::HeightAndDepth => Some("<mpadded width=\"0\">"),
        };
        if let Some(padded) = padded {
            self.push(padded);
        }
        self.push("<mphantom>");
        self.items(&phantom.list, style);
        self.push("</mphantom>");
        if padded.is_some() {
            self.push("</mpadded>");
        }
    }

    /// Writes text as `mtext` elements, with a formula inside it as an `mrow`.
    ///
    /// A space at either end of a run becomes U+00A0 NO-BREAK SPACE, because CSS drops a space at
    /// the edge of an element.
    fn text(&mut self, text: &Text) {
        let single = text.runs.len() == 1;
        if !single {
            self.push("<mrow>");
        }
        for run in &text.runs {
            match run {
                TextRun::Characters {
                    text: characters,
                    variant,
                } => {
                    let css = text_style(*variant);
                    if css.is_empty() {
                        self.push("<mtext>");
                    } else {
                        self.push("<mtext style=\"");
                        self.push(css);
                        self.push("\">");
                    }
                    let last = characters.chars().count().saturating_sub(1);
                    let kept: String = characters
                        .chars()
                        .enumerate()
                        .map(|(position, character)| {
                            if character == ' ' && (position == 0 || position == last) {
                                '\u{A0}'
                            } else {
                                character
                            }
                        })
                        .collect();
                    self.escaped(&kept);
                    self.push("</mtext>");
                }
                TextRun::Math(list) => {
                    self.push("<mrow displaystyle=\"false\">");
                    self.items(list, Style::Text);
                    self.push("</mrow>");
                }
                TextRun::Undefined(range) => self.error(range.clone()),
            }
        }
        if !single {
            self.push("</mrow>");
        }
    }

    /// Writes the text of a tag, in parentheses unless it came from `\tag*`.
    fn tag(&mut self, tag: &Tag) {
        if tag.parenthesized {
            self.push("<mrow><mtext>(</mtext>");
            self.text(&tag.text);
            self.push("<mtext>)</mtext></mrow>");
        } else {
            self.text(&tag.text);
        }
    }

    /// Writes the `mtd` that holds a tag after a row, which takes half the width of the display
    /// and puts the tag at its right edge when `spans` is set, with the row's padding `below` and
    /// `gap` of space before the tag. The cell sets the script level back to that of the text when
    /// `full_size` is set, as the other cells of an alignment in a script do.
    ///
    /// The cell aligns with `-webkit-right`, because Chrome lays out a table of full width as if it
    /// were narrow when one of its cells sets `text-align:right`, and the plain `right` before it
    /// is for engines without the prefixed value. The tag inside resets the alignment, because
    /// WebKit spreads the `mtext` elements of a row apart when they inherit it (Chrome 159 and
    /// WebKit 22625, 2026-12-17).
    fn tag_cell(
        &mut self,
        tag: Option<&Tag>,
        spans: bool,
        below: &str,
        full_size: bool,
        gap: &str,
    ) {
        let level = if full_size { " scriptlevel=\"0\"" } else { "" };
        let mut cell = format!("<mtd{level} style=\"padding:0 0 {below} {gap}");
        if spans {
            cell.push_str(
                ";width:50%;text-align:right;text-align:-webkit-right\">\
                 <mrow style=\"text-align:left\">",
            );
        } else {
            cell.push_str("\">");
        }
        self.push(&cell);
        if let Some(tag) = tag {
            self.tag(tag);
        }
        self.push(if spans { "</mrow></mtd>" } else { "</mtd>" });
    }

    /// Writes an alignment as an `mtable`, with the CSS that MathML Core allows for what TeX's
    /// alignments do and Core has no attribute for.
    ///
    /// TeX sets the cells of an alignment as lists of their own, so a matrix in a script keeps the
    /// text size, and the table's lengths are in ems of the text size. The cells rather than the
    /// table set the script level back, so the table stays centered on the math axis of the
    /// script, as `\vcenter` centers it. A table whose outer columns have vertical rules reaches
    /// past its box by half a rule, as LaTeX's rules take no width. A matrix with a horizontal rule
    /// keeps `\arraycolsep` in its outer cells, so that the rule spans it, and takes it back with
    /// negative margins, as amsmath does. In a script, the margins sit on an `mrow` at the text
    /// size around the table, so that they are as wide as the padding of the cells. The space
    /// before a tag takes the place of the right margin, and a table that spans the display, whose
    /// padding stays even on both sides, needs no margins. `smallmatrix` has a thin space on each
    /// side, and it and `subarray` set their cells in script style, as amsmath does. The table's
    /// line height is 0, because Firefox gives each cell a line box as tall as the line height of
    /// the cell's font, which makes a row taller than its strut and its cells (Firefox 162,
    /// 2026-12-17).
    ///
    /// An alignment with a tagged row has a cell after each row for its tag. When the alignment is
    /// the whole display, the table spans the width of the display with an empty cell before each
    /// row, as Temml writes it, so that the rows stay centered and the tags sit at the right edge.
    /// WebKit, the engine of every iOS web view, lays out no CSS grid or flex on MathML (WebKit
    /// 22625, 2026-12-17), so the layout has to be a table.
    fn alignment(&mut self, alignment: &Alignment) {
        let tagged = is_tagged(alignment);
        let spans = std::mem::take(&mut self.spans_display) && tagged;
        let depth = self.depth;
        let small = alignment.kind == AlignmentKind::SmallMatrix;
        let columns = alignment
            .rows
            .iter()
            .map(|row| row.cells.len())
            .max()
            .unwrap_or(0);
        if small {
            self.push("<mrow>");
            self.space(Dimension::mu(3));
        }
        let mut element = String::new();
        let _ = write!(
            element,
            "<mtable displaystyle=\"{}\"",
            alignment.style == Style::Display
        );
        self.depth = 0;
        let mut css = vec!["line-height:0"];
        if spans {
            css.push("width:100%");
        }
        let ruled_matrix = alignment.kind == AlignmentKind::Matrix
            && (!alignment.rules_after_rows.is_empty()
                || alignment
                    .rows
                    .iter()
                    .any(|row| !row.rules_before.is_empty()));
        let mut margins = Vec::new();
        if ruled_matrix && !spans {
            margins.push("margin-left:-0.5em");
            if !tagged {
                margins.push("margin-right:-0.5em");
            }
        }
        let wrapped = depth != 0 && !margins.is_empty();
        if wrapped {
            let _ = write!(element, " scriptlevel=\"{depth}\"");
        } else {
            css.append(&mut margins);
        }
        if alignment.kind == AlignmentKind::Array {
            if alignment
                .columns
                .first()
                .is_some_and(|column| !column.rules_before.is_empty())
            {
                css.push("margin-left:-0.02em");
            }
            if columns > 0 && !alignment.rules_after(columns - 1).is_empty() {
                css.push("margin-right:-0.02em");
            }
        }
        let _ = write!(element, " style=\"{}\">", css.join(";"));
        if wrapped {
            self.push("<mrow scriptlevel=\"0\" style=\"");
            self.push(&margins.join(";"));
            self.push("\">");
        }
        self.push(&element);
        let table = Table {
            columns,
            full_size: depth != 0,
            tagged,
            spans,
            edge_padding: if ruled_matrix { "0.5em" } else { "0" },
            tag_gap: if ruled_matrix { "0" } else { "0.5em" },
        };
        for (index, row) in alignment.rows.iter().enumerate() {
            if self.full {
                break;
            }
            self.alignment_row(alignment, index, row, table);
        }
        self.push("</mtable>");
        if wrapped {
            self.push("</mrow>");
        }
        self.depth = depth;
        if small {
            self.space(Dimension::mu(3));
            self.push("</mrow>");
        }
    }

    /// Writes `row`, which sits at `index` in an alignment, as an `mtr`, with the strut that
    /// [`strut`] gives it in its first cell, a cell for its tag when the alignment is tagged and an
    /// empty cell before it when it spans the display.
    fn alignment_row(&mut self, alignment: &Alignment, index: usize, row: &Row, table: Table) {
        let last = index + 1 == alignment.rows.len();
        self.push("<mtr>");
        if table.spans {
            self.push(SPACER_CELL);
        }
        let script = alignment.style == Style::Script;
        let gap = if alignment
            .rows
            .get(index + 1)
            .is_none_or(|next| !next.rules_before.is_empty())
        {
            None
        } else {
            row_gap(alignment.kind)
        };
        let space = row.space_after;
        let deepens = space.scaled > 0
            && matches!(
                alignment.kind,
                AlignmentKind::Matrix | AlignmentKind::Array | AlignmentKind::Cases
            );
        let below = padding_below(gap, if deepens { Dimension::default() } else { space });
        for column in 0..table.columns {
            let mut css = cell_style(alignment, column, table, row.cells.len());
            let _ = write!(css, ";padding-top:0;padding-bottom:{below}");
            if let Some(rule) = rule(&row.rules_before) {
                let _ = write!(css, ";border-top:{rule}");
            }
            if last && let Some(rule) = rule(&alignment.rules_after_rows) {
                let _ = write!(css, ";border-bottom:{rule}");
            }
            self.push(if table.full_size {
                "<mtd scriptlevel=\"0\" style=\""
            } else {
                "<mtd style=\""
            });
            self.push(&css);
            self.push("\">");
            if column == 0
                && let Some(strut) = strut(
                    alignment,
                    index > 0 && row.rules_before.is_empty(),
                    deepens.then_some(space),
                )
            {
                self.push(&strut);
            }
            if let Some(cell) = row.cells.get(column) {
                if script {
                    self.push("<mstyle scriptlevel=\"1\">");
                    self.depth = 1;
                }
                self.row(cell, alignment.style);
                if script {
                    self.push("</mstyle>");
                    self.depth = 0;
                }
            }
            self.push("</mtd>");
        }
        if table.tagged {
            self.tag_cell(
                row.tag.as_ref(),
                table.spans,
                &below,
                table.full_size,
                table.tag_gap,
            );
        }
        self.push("</mtr>");
    }

    /// Writes space of a fixed width, which may be negative.
    fn space(&mut self, width: Dimension) {
        let mut element = String::new();
        if width.scaled < 0 {
            let positive = Dimension::new(width.scaled.saturating_neg(), width.unit);
            let _ = write!(
                element,
                "<mspace style=\"margin-left:-{}\"/>",
                length(positive)
            );
        } else {
            let _ = write!(element, "<mspace width=\"{}\"/>", length(width));
        }
        self.push(&element);
    }
}

/// Returns whether a list writes as exactly one element.
fn is_single(list: &MathList) -> bool {
    if !list.items.is_empty() && list.number_length(0) == list.items.len() {
        return true;
    }
    let [item] = list.items.as_slice() else {
        return false;
    };
    match &item.kind {
        ItemKind::Atom(atom) => !atom.is_function(),
        ItemKind::Middle(_) | ItemKind::Misplaced | ItemKind::Space(_) => true,
        ItemKind::Style(_) => false,
    }
}

/// Returns, for each item of a list and then for the `\right` delimiter that may close it, the
/// space that TeX puts before it and where that space goes.
///
/// The space between two atoms goes into the `rspace` of the first when it is an `mo` whose class
/// causes the space, then into the `lspace` of the second when it starts with an `mo`, then into
/// the `rspace` of the first, and otherwise into an `mspace` before the second. Explicit space and
/// style changes between two atoms do not separate them, as rule 20 of Appendix G reads. A
/// `\middle` or `\right` delimiter counts as a close atom in the style that the list starts in,
/// as TeX's `make_left_right` sets it. After a style change, the space before such a delimiter
/// goes into its `lspace` or an `mspace` before it, which sit outside the change's `mstyle`.
fn spacing(list: &MathList, style: Style, right: Option<Edges>) -> Vec<Spacing> {
    let mut spacing = vec![Spacing::default(); list.items.len() + 1];
    let enclosing = style;
    let mut style = style;
    let mut restyled = false;
    let mut previous: Option<(usize, Class, Edges)> = None;
    for (index, item) in list.items.iter().enumerate() {
        let (class, after, edges) = match &item.kind {
            ItemKind::Atom(atom) => (atom.class, atom.class, edges(atom)),
            ItemKind::Middle(_) => (Class::Close, Class::Open, Edges::default()),
            ItemKind::Style(new) => {
                style = *new;
                restyled = true;
                continue;
            }
            ItemKind::Space(_) | ItemKind::Misplaced => continue,
        };
        if let Some(before) = previous {
            let fence = matches!(item.kind, ItemKind::Middle(_));
            let style = if fence { enclosing } else { style };
            place(
                &mut spacing,
                before,
                (index, class, edges),
                style,
                fence && restyled,
            );
        }
        previous = Some((index, after, edges));
    }
    if let (Some(before), Some(edges)) = (previous, right) {
        place(
            &mut spacing,
            before,
            (list.items.len(), Class::Close, edges),
            enclosing,
            restyled,
        );
    }
    spacing
}

/// Puts the space between two atoms, each given by its index, its class and its edges, where
/// [`spacing`] says it goes, or before the second when `outside` keeps it out of the first.
fn place(
    spacing: &mut [Spacing],
    (before, before_class, before_edges): (usize, Class, Edges),
    (index, class, edges): (usize, Class, Edges),
    style: Style,
    outside: bool,
) {
    let width = before_class.spacing(class, style).mu();
    if width == 0 {
        return;
    }
    if outside {
        if edges.left {
            spacing[index].lspace = width;
        } else {
            spacing[index].space = width;
        }
        return;
    }
    let causes = matches!(
        before_class,
        Class::Op | Class::Bin | Class::Rel | Class::Punct | Class::Inner
    );
    if before_edges.right && causes {
        spacing[before].rspace = width;
    } else if edges.left {
        spacing[index].lspace = width;
    } else if before_edges.right {
        spacing[before].rspace = width;
    } else {
        spacing[index].space = width;
    }
}

/// Returns whether the `mo` at each edge of an atom can carry the space beside it.
fn edges(atom: &Atom) -> Edges {
    let bare = atom.superscript.is_none() && atom.subscript.is_none();
    let both = |value: bool| Edges {
        left: value,
        right: value,
    };
    match &atom.nucleus {
        Nucleus::Symbol(symbol) => both(bare && symbol.is_operator(atom.class)),
        Nucleus::List(list) => both(
            bare && list
                .single_symbol()
                .is_some_and(|symbol| symbol.is_operator(atom.class)),
        ),
        Nucleus::Operator(_) if atom.is_function() => Edges {
            left: false,
            right: true,
        },
        Nucleus::Operator(list) => both(bare && list.operator_name().is_some()),
        Nucleus::Delimited(delimited) => Edges {
            left: delimited.left.is_some(),
            right: bare && delimited.right.is_some(),
        },
        Nucleus::BigDelimiter(big) => both(bare && big.character.is_some()),
        Nucleus::Accent(accent) => both(bare && accent.base.items.is_empty()),
        _ => Edges::default(),
    }
}

/// Returns the `form` of an `mo` of the given class.
fn form(class: Class) -> &'static str {
    match class {
        Class::Open | Class::Op => "prefix",
        Class::Close => "postfix",
        _ => "infix",
    }
}

/// Returns the style of the scripts of a list in `style`.
fn script_style(style: Style) -> Style {
    match style {
        Style::Display | Style::Text => Style::Script,
        Style::Script | Style::ScriptScript => Style::ScriptScript,
    }
}

/// Returns the script level of a style.
fn level(style: Style) -> u8 {
    match style {
        Style::Display | Style::Text => 0,
        Style::Script => 1,
        Style::ScriptScript => 2,
    }
}

/// Returns the paddings of the subscript and the superscript of an extensible arrow.
///
/// amsmath's `\ext@arrow` makes the arrow 14 mu wider than its wider script and centers each
/// script over it with a kern of 3 mu on the side of the arrow's head, which puts the script
/// 5.5 mu from the tail of an arrow that fits it. The padding is therefore 5.5 mu at the tail and
/// 8.5 mu at the head. mathtools gives each script of a pair of harpoons the padding of the harpoon
/// next to it. The equals sign of `\xlongequal` has no head, and extarrows 1.2.0 gives it 9 mu on
/// each side.
fn arrow_paddings(arrow: char) -> [&'static str; 2] {
    let head_left = "padding-left:0.4722em;padding-right:0.3056em";
    let head_right = "padding-left:0.3056em;padding-right:0.4722em";
    match arrow {
        '=' => ["padding-left:0.5em;padding-right:0.5em"; 2],
        '←' | '⇐' | '↩' | '↞' | '↼' | '↽' => [head_left; 2],
        '⇌' => [head_left, head_right],
        '⇋' => [head_right, head_left],
        _ => [head_right; 2],
    }
}

/// Returns the CSS of a run of text in a formula.
fn text_style(variant: Variant) -> &'static str {
    match variant {
        Variant::Normal | Variant::DoubleStruck | Variant::Script | Variant::Fraktur => "",
        Variant::Bold | Variant::BoldFraktur | Variant::BoldScript => "font-weight:bold",
        Variant::Italic => "font-style:italic",
        Variant::BoldItalic => "font-weight:bold;font-style:italic",
        Variant::SansSerif => "font-family:sans-serif",
        Variant::BoldSansSerif => "font-family:sans-serif;font-weight:bold",
        Variant::SansSerifItalic => "font-family:sans-serif;font-style:italic",
        Variant::SansSerifBoldItalic => "font-family:sans-serif;font-weight:bold;font-style:italic",
        Variant::Monospace => "font-family:monospace",
    }
}

/// Returns the CSS border of `rules`, or `None` for no rule.
///
/// One rule is LaTeX's `\arrayrulewidth`, 0.4 points, and a dashed one is a dashed border. Two or
/// more draw as a double border as wide as LaTeX's two rules with `\doublerulesep`, 2 points,
/// between their centers, whose two lines CSS makes a third of the border's width each. CSS has
/// no dashed double border, so two rules draw as a double border even when they are dashed.
fn rule(rules: &[Rule]) -> Option<&'static str> {
    match rules {
        [] => None,
        [Rule::Solid] => Some("0.04em solid"),
        [Rule::Dashed] => Some("0.04em dashed"),
        _ => Some("0.24em double"),
    }
}

/// Returns the strut at the start of a row of `alignment`, which is as tall and as deep as LaTeX's
/// strut of a 12 point `\baselineskip`, and `deeper` deeper than that, as LaTeX's `array` makes a
/// row whose `\\` has a positive length. The `\arraystretch` of the alignment scales the strut of
/// an `array` and of the environments that amsmath builds on one.
///
/// amsmath sets the rows of `smallmatrix` without a strut, 6 points from baseline to baseline
/// unless they come closer than 1.5 points. Each row right below another row has a strut of 4.5
/// points above its baseline instead, so that with the row gap it keeps rows without descenders
/// 6 points apart and taller rows 1.5 points apart. `subarray` does the same with its own
/// distances. A row below a horizontal rule needs none, because TeX puts no glue next to a rule.
fn strut(alignment: &Alignment, below_row: bool, deeper: Option<Dimension>) -> Option<String> {
    let stretched = |stretch: f64| {
        format!(
            "<mspace height=\"{}\" depth=\"{}\"",
            css_length(0.84 * stretch, "em"),
            css_length(0.36 * stretch, "em")
        )
    };
    let mut strut = match alignment.kind {
        AlignmentKind::SmallMatrix | AlignmentKind::Subarray if !below_row => return None,
        AlignmentKind::SmallMatrix => "<mspace height=\"0.45em\"".to_owned(),
        AlignmentKind::Subarray => format!("<mspace height=\"{SUBARRAY_STRUT}\""),
        AlignmentKind::Matrix | AlignmentKind::Array | AlignmentKind::Cases => {
            stretched(f64::from(alignment.array_stretch) / 65_536.0)
        }
        AlignmentKind::MathtoolsCases
        | AlignmentKind::Aligned
        | AlignmentKind::AlignedAt
        | AlignmentKind::Gathered
        | AlignmentKind::Equation => stretched(1.0),
    };
    if let Some(deeper) = deeper {
        let _ = write!(strut, " style=\"padding-bottom:{}\"", length(deeper));
    }
    strut.push_str("/>");
    Some(strut)
}

/// Returns the space below a row of an alignment that another row follows with no horizontal
/// rule between them, which is amsmath's `\jot` in the alignments of lines and mathtools' cases
/// and the `\lineskip` of `smallmatrix` and of `subarray`. The rows of an array touch, as LaTeX
/// stacks them, and TeX puts no glue next to a rule.
fn row_gap(kind: AlignmentKind) -> Option<&'static str> {
    match kind {
        AlignmentKind::Aligned
        | AlignmentKind::AlignedAt
        | AlignmentKind::Gathered
        | AlignmentKind::Equation
        | AlignmentKind::MathtoolsCases => Some("0.3em"),
        AlignmentKind::SmallMatrix => Some("0.15em"),
        AlignmentKind::Subarray => Some(SUBARRAY_ROW_GAP),
        AlignmentKind::Matrix | AlignmentKind::Array | AlignmentKind::Cases => None,
    }
}

/// Returns the CSS padding under a row from its row gap and the space after it. CSS padding
/// cannot be negative, so a negative space takes off no more than the gap.
fn padding_below(gap: Option<&str>, space: Dimension) -> String {
    let magnitude = length(Dimension::new(space.scaled.saturating_abs(), space.unit));
    let sign = if magnitude == "0" {
        0
    } else {
        space.scaled.signum()
    };
    match (gap, sign) {
        (Some(gap), 0) => gap.to_owned(),
        (Some(gap), 1) => format!("calc({gap} + {magnitude})"),
        (Some(gap), _) => format!("calc({gap} - {magnitude})"),
        (None, 1) => magnitude,
        (None, _) => "0".to_owned(),
    }
}

/// Returns the CSS of the cell at `column` of a row with `cells` cells, which sets how it aligns,
/// the space on each side and its vertical rules.
///
/// The space follows LaTeX. An `array` puts `\arraycolsep`, 5 points, on each side of every column,
/// and a vertical rule sits on the middle of the space between two columns and takes no width, so
/// the padding beside a rule leaves out half of its border. A matrix drops the space at the outer
/// edges unless `table` keeps it for a horizontal rule, `smallmatrix` puts amsmath's `\thickspace`
/// between its columns, `subarray` puts no space beside its one column, and `cases` puts a quad
/// after its first column, whose template holds it. mathtools' cases put the quad at the start of
/// the second column instead, so cases without a second column have none. An `aligned` alignment
/// puts 1em before each pair of columns after the first, and `alignedat` puts nothing between its
/// pairs.
///
/// A rule is a border of the cell whose template LaTeX's preamble puts it in, which is the
/// first cell for the rules before the first column and the cell before the rules otherwise,
/// so a row without that cell has no such rule.
fn cell_style(alignment: &Alignment, column: usize, table: Table, cells: usize) -> String {
    let first = column == 0;
    let last = column + 1 == table.columns;
    let outer = |edge: bool, width| if edge { table.edge_padding } else { width };
    let first_rules = alignment
        .columns
        .first()
        .map_or(&[][..], |column| &column.rules_before);
    let beside_rule = |rules: &[Rule]| if rules.is_empty() { "0.5em" } else { "0.48em" };
    let (align, left, right) = match alignment.kind {
        AlignmentKind::Matrix | AlignmentKind::Gathered | AlignmentKind::Equation => (
            ColumnAlignment::Center,
            outer(first, "0.5em"),
            outer(last, "0.5em"),
        ),
        AlignmentKind::SmallMatrix => (ColumnAlignment::Center, outer(first, "0.2777em"), "0"),
        AlignmentKind::Subarray => (
            alignment
                .columns
                .first()
                .map_or(ColumnAlignment::Center, |column| column.alignment),
            "0",
            "0",
        ),
        AlignmentKind::Array => (
            alignment
                .columns
                .get(column)
                .map_or(ColumnAlignment::Center, |column| column.alignment),
            beside_rule(if first {
                first_rules
            } else {
                alignment.rules_after(column - 1)
            }),
            beside_rule(alignment.rules_after(column)),
        ),
        AlignmentKind::Cases => (ColumnAlignment::Left, "0", if first { "1em" } else { "0" }),
        AlignmentKind::MathtoolsCases => (
            ColumnAlignment::Left,
            if column == 1 { "1em" } else { "0" },
            "0",
        ),
        AlignmentKind::Aligned if column.is_multiple_of(2) => {
            (ColumnAlignment::Right, outer(first, "1em"), "0")
        }
        AlignmentKind::AlignedAt if column.is_multiple_of(2) => (ColumnAlignment::Right, "0", "0"),
        AlignmentKind::Aligned | AlignmentKind::AlignedAt => (ColumnAlignment::Left, "0", "0"),
    };
    let align = match align {
        ColumnAlignment::Left => "left",
        ColumnAlignment::Right => "right",
        ColumnAlignment::Center => "center",
    };
    let mut css = format!("text-align:{align};padding-left:{left};padding-right:{right}");
    if alignment.kind == AlignmentKind::Array && column < cells {
        if first && let Some(rule) = rule(first_rules) {
            let _ = write!(css, ";border-left:{rule}");
        }
        if let Some(rule) = rule(alignment.rules_after(column)) {
            let _ = write!(css, ";border-right:{rule}");
        }
    }
    css
}

/// Returns whether an alignment has a tagged row.
fn is_tagged(alignment: &Alignment) -> bool {
    alignment.rows.iter().any(|row| row.tag.is_some())
}

/// Returns whether a list is one alignment with a tagged row and nothing else, which then
/// spans the width of the display.
fn is_tagged_alignment(list: &MathList) -> bool {
    matches!(
        list.items.as_slice(),
        [Item { kind: ItemKind::Atom(atom), .. }]
            if !atom.has_scripts()
                && matches!(&atom.nucleus, Nucleus::Alignment(alignment) if is_tagged(alignment))
    )
}

/// Returns a CSS length for a dimension, converting TeX's points to CSS points.
fn length(dimension: Dimension) -> String {
    const POINT: f64 = 72.0 / 72.27;
    const DIDOT: f64 = 1238.0 / 1157.0 * POINT;
    let value = f64::from(dimension.scaled) / 65_536.0;
    let (value, unit) = match dimension.unit {
        Unit::Em => (value, "em"),
        Unit::Ex => (value, "ex"),
        Unit::Mu => (value / 18.0, "em"),
        Unit::Pt => (value * POINT, "pt"),
        Unit::Pc => (value * 12.0 * POINT, "pt"),
        Unit::In => (value, "in"),
        Unit::Bp => (value, "pt"),
        Unit::Cm => (value, "cm"),
        Unit::Mm => (value, "mm"),
        Unit::Dd => (value * DIDOT, "pt"),
        Unit::Cc => (value * 12.0 * DIDOT, "pt"),
    };
    css_length(value, unit)
}

/// Returns `value` in `unit` as a CSS length, rounded to four decimal places.
fn css_length(value: f64, unit: &str) -> String {
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if rounded == 0.0 {
        "0".to_owned()
    } else {
        format!("{rounded}{unit}")
    }
}

/// Returns the CSS length of a whole number of mu.
fn em(mu: u8) -> String {
    length(Dimension::mu(i32::from(mu)))
}
