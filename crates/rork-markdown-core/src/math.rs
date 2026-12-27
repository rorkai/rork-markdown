//! TeX formulas, which the parser reads once a caller turns on their delimiters.
//!
//! An inline formula opens with `$` or `\(` and a display formula with `$$`, `\[` or a math
//! fence. While a formula streams, the core holds back the end of its source that cannot show
//! yet, which [`PendingCommand`] tracks.

use std::fmt;
use std::ops::BitOr;

/// The UTF-16 code units that may arrive after a single `$` while its record waits.
pub const WAIT_LIMIT: usize = 64;

/// The UTF-16 code units of a formula's source, from its opening delimiter on, past which the
/// formula lays out as text and the core holds back nothing but a partial closing delimiter.
pub const SOURCE_LIMIT: usize = 8_192;

/// The longest name of a command whose argument names something, such as `fcolorbox`.
const NAME_LIMIT: usize = 9;

/// The commands whose argument names something, such as an environment or a color, so that a
/// part of the argument shows nothing useful.
const NAMING: [&[u8]; 6] = [
    b"begin",
    b"end",
    b"color",
    b"textcolor",
    b"colorbox",
    b"fcolorbox",
];

/// A set of the TeX delimiters that the parser reads as math.
///
/// The empty set, which [`Default`] gives, turns math off, so the parser reads a document the way
/// `CommonMark` and GitHub Flavored Markdown do. `docs/Math.md` describes each delimiter's rules.
///
/// ```
/// use rork_markdown_core::{MathDelimiters, Parser};
///
/// let without_dollar = MathDelimiters::ALL.difference(MathDelimiters::DOLLAR);
/// assert!(!without_dollar.contains(MathDelimiters::DOLLAR));
/// assert!(without_dollar.contains(MathDelimiters::PARENTHESES | MathDelimiters::FENCE));
/// assert!(MathDelimiters::default().is_empty());
///
/// let mut parser = Parser::with_math(without_dollar);
/// let _ = parser.push(b"It costs $5.");
/// ```
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct MathDelimiters(u8);

impl MathDelimiters {
    /// A single `$` on each side of an inline formula, as in `$x^2$`.
    pub const DOLLAR: Self = Self(1);
    /// `$$` at the start of a line, which opens a display formula that `$$` closes.
    pub const DOUBLE_DOLLAR: Self = Self(1 << 1);
    /// `\(` and `\)` around an inline formula.
    pub const PARENTHESES: Self = Self(1 << 2);
    /// `\[` at the start of a line, which opens a display formula that `\]` closes.
    pub const BRACKETS: Self = Self(1 << 3);
    /// A fenced code block whose info string is `math`, which holds a display formula.
    pub const FENCE: Self = Self(1 << 4);
    /// Every delimiter.
    pub const ALL: Self = Self::DOLLAR
        .union(Self::DOUBLE_DOLLAR)
        .union(Self::PARENTHESES)
        .union(Self::BRACKETS)
        .union(Self::FENCE);

    /// Returns the delimiters that are in either set.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Returns the delimiters of this set that `other` does not hold.
    #[must_use]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Returns whether this set holds every delimiter of `other`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Returns whether the set holds no delimiter, which turns math off.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl fmt::Debug for MathDelimiters {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names = [
            (Self::DOLLAR, "DOLLAR"),
            (Self::DOUBLE_DOLLAR, "DOUBLE_DOLLAR"),
            (Self::PARENTHESES, "PARENTHESES"),
            (Self::BRACKETS, "BRACKETS"),
            (Self::FENCE, "FENCE"),
        ];
        formatter.write_str("MathDelimiters(")?;
        let mut separator = "";
        for (delimiter, name) in names {
            if self.contains(delimiter) {
                formatter.write_str(separator)?;
                formatter.write_str(name)?;
                separator = " | ";
            }
        }
        formatter.write_str(")")
    }
}

impl BitOr for MathDelimiters {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        self.union(other)
    }
}

/// The delimiter that opened a formula, which value 0 of its record names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opener {
    Dollar = 1,
    DoubleDollar = 2,
    Parenthesis = 3,
    Bracket = 4,
    Fence = 5,
}

/// The end of an open formula's source that the core holds back while it streams.
///
/// That is a control word until a byte that is not a letter ends it, so `\fr` never shows on
/// its way to `\frac`, and a backslash until the byte after it arrives, which may complete a
/// closing delimiter. It is also a command that names something, such as `\begin` or `\color`,
/// with the spaces after it and the arguments that name something, until the closing brace of
/// the last of them or the end of the line arrives. `\fcolorbox` names two colors, and every
/// other such command names one thing. Each byte of the source passes once, in order.
#[derive(Clone, Copy, Debug)]
pub struct PendingCommand {
    state: State,
    /// The letters of the latest control word, as far as a naming command's name reaches.
    name: [u8; NAME_LIMIT],
    /// The number of letters in the latest control word.
    length: usize,
    /// The number of the latest control word's naming arguments that have closed.
    closed: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Plain,
    /// A backslash at this offset that no backslash before it escapes.
    Backslash(usize),
    /// A control word whose backslash is at this offset.
    Word(usize),
    /// The spaces after a naming command whose backslash is at this offset.
    Space(usize),
    /// The argument of a naming command whose backslash is at this offset.
    Argument(usize),
}

impl PendingCommand {
    pub const fn new() -> Self {
        Self {
            state: State::Plain,
            name: [0; NAME_LIMIT],
            length: 0,
            closed: 0,
        }
    }

    /// Reads the byte of the source at `at`.
    pub fn step(&mut self, byte: u8, at: usize) {
        self.state = match self.state {
            _ if matches!(byte, b'\n' | b'\r') => State::Plain,
            State::Backslash(start) if byte.is_ascii_alphabetic() => {
                self.name[0] = byte;
                self.length = 1;
                self.closed = 0;
                State::Word(start)
            }
            State::Backslash(_) => State::Plain,
            State::Word(start) if byte.is_ascii_alphabetic() => {
                if let Some(letter) = self.name.get_mut(self.length) {
                    *letter = byte;
                }
                self.length += 1;
                State::Word(start)
            }
            State::Word(start) | State::Space(start) if byte == b'{' && self.names() > 0 => {
                State::Argument(start)
            }
            State::Word(start) | State::Space(start)
                if matches!(byte, b' ' | b'\t') && self.names() > 0 =>
            {
                State::Space(start)
            }
            State::Argument(start) if byte == b'}' => {
                self.closed += 1;
                if self.closed < self.names() {
                    State::Space(start)
                } else {
                    State::Plain
                }
            }
            State::Argument(start) => State::Argument(start),
            _ if byte == b'\\' => State::Backslash(at),
            _ => State::Plain,
        };
    }

    /// Returns where the part that the core holds back starts, or `None` when it holds nothing.
    pub const fn start(&self) -> Option<usize> {
        match self.state {
            State::Plain => None,
            State::Backslash(start)
            | State::Word(start)
            | State::Space(start)
            | State::Argument(start) => Some(start),
        }
    }

    /// Returns where the part that the core holds back starts once spaces or tabs that do not
    /// show follow the source. They end a control word, but a backslash before them stays held,
    /// because the control space that it makes with them would not show.
    pub fn start_before_spaces(&self) -> Option<usize> {
        match self.state {
            State::Word(_) if self.names() == 0 => None,
            _ => self.start(),
        }
    }

    /// Returns how many arguments of the latest control word name something.
    fn names(&self) -> usize {
        match self.name.get(..self.length) {
            Some(b"fcolorbox") => 2,
            Some(name) if NAMING.contains(&name) => 1,
            _ => 0,
        }
    }
}

/// Finds the closing delimiter of a `$$` or `\[` display formula in its lines.
///
/// A backslash escapes the byte after it, so `\$` and `\\` never start a delimiter, and a run of
/// three or more dollar signs is text, so `$$` closes only when the byte after it is not a `$`.
/// The bytes of each line pass once, in order.
#[derive(Clone, Copy, Debug)]
pub struct Closer {
    opener: Opener,
    /// Whether the byte before is a backslash that no backslash before it escapes.
    escaped: bool,
    /// The start and the length of the run of dollar signs right before the next byte.
    dollars: Option<(usize, usize)>,
}

impl Closer {
    pub const fn new(opener: Opener) -> Self {
        Self {
            opener,
            escaped: false,
            dollars: None,
        }
    }

    /// Reads the byte at `at` and returns where the closing delimiter starts when this byte ends
    /// it, which for `$$` is the byte after it.
    pub fn step(&mut self, byte: u8, at: usize) -> Option<usize> {
        if std::mem::take(&mut self.escaped) {
            return (self.opener == Opener::Bracket && byte == b']').then(|| at - 1);
        }
        if byte == b'$' && self.opener == Opener::DoubleDollar {
            self.dollars = Some(
                self.dollars
                    .map_or((at, 1), |(start, run)| (start, run + 1)),
            );
            return None;
        }
        self.escaped = byte == b'\\';
        self.end()
    }

    /// Returns where the closing delimiter starts when the line ends right after it, and starts
    /// a new run of dollar signs.
    pub fn end(&mut self) -> Option<usize> {
        self.dollars
            .take()
            .and_then(|(start, run)| (run == 2).then_some(start))
    }

    /// Returns where a delimiter that the next byte may complete starts, which is a backslash
    /// right before `end` after `\[`, or one or two dollar signs right before it after `$$`.
    pub fn partial(&self, end: usize) -> Option<usize> {
        if self.escaped && self.opener == Opener::Bracket {
            Some(end - 1)
        } else {
            self.dollars
                .and_then(|(start, run)| (run <= 2).then_some(start))
        }
    }

    /// Starts a new line, which no delimiter continues from the line before.
    pub fn line(&mut self) {
        self.escaped = false;
        self.dollars = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{Closer, Opener, PendingCommand};

    fn held(source: &str) -> Option<usize> {
        let mut hold = PendingCommand::new();
        for (at, byte) in source.bytes().enumerate() {
            hold.step(byte, at);
        }
        hold.start()
    }

    #[test]
    fn a_formula_holds_back_only_what_more_bytes_can_still_change() {
        assert_eq!(held(r"x+\fr"), Some(2));
        assert_eq!(held(r"x+\frac"), Some(2));
        assert_eq!(held(r"x+\frac{"), None);
        assert_eq!(held(r"x \\"), None);
        assert_eq!(held(r"x \\\"), Some(4));
        assert_eq!(held(r"\begin{ali"), Some(0));
        assert_eq!(held(r"\begin {ali"), Some(0));
        assert_eq!(held(r"\begin{align}"), None);
        assert_eq!(held(r"\color{re"), Some(0));
        assert_eq!(held("\\begin{ali\n"), None);
        assert_eq!(held(r"\mathbb{R"), None);
        assert_eq!(held(r"\colorboxes{re"), None);
        assert_eq!(held(r"\fcolorbox{red} {bl"), Some(0));
        assert_eq!(held(r"\fcolorbox{red}{blue}{te"), None);
        assert_eq!(held(r"\colorbox{red}{te"), None);
    }

    fn closed(opener: Opener, source: &str) -> Option<usize> {
        let mut closer = Closer::new(opener);
        source
            .bytes()
            .enumerate()
            .find_map(|(at, byte)| closer.step(byte, at))
            .or_else(|| closer.end())
    }

    #[test]
    fn a_display_closes_at_its_first_delimiter_that_no_backslash_escapes() {
        assert_eq!(closed(Opener::DoubleDollar, r"a \$$ b $$"), Some(8));
        assert_eq!(closed(Opener::DoubleDollar, r"a \\$$"), Some(4));
        assert_eq!(closed(Opener::DoubleDollar, r"\text{$x$} $"), None);
        assert_eq!(closed(Opener::DoubleDollar, r"a$$$b$$ c"), Some(5));
        assert_eq!(closed(Opener::DoubleDollar, r"a$$$"), None);
        assert_eq!(closed(Opener::Bracket, r"a \\] \]"), Some(6));
        assert_eq!(closed(Opener::Bracket, "$$"), None);
    }

    #[test]
    fn only_a_bracket_display_holds_back_a_trailing_backslash() {
        for (opener, partial) in [(Opener::DoubleDollar, None), (Opener::Bracket, Some(1))] {
            let mut closer = Closer::new(opener);
            closer.step(b'x', 0);
            closer.step(b'\\', 1);
            assert_eq!(closer.partial(2), partial);
        }
    }
}
