//! The parser that reads the TeX of one formula into a math list.
//!
//! It reads the source once from start to end. Groups, scripts, arguments and environments
//! recurse, and the nesting limit bounds the depth of that recursion, so the time and the memory
//! of a parse grow linearly with the length of the source.

mod alignment;
mod commands;
mod text;

use std::ops::Range;

use crate::limits::{self, Limit, LimitError};
use crate::list::{
    Atom, Dimension, Fraction, Item, ItemKind, Limits, MathList, Nucleus, Symbol, Tag, Unit,
};
use crate::{Class, Mode, Variant, symbols};

/// The space that `\ ` and `~` make, the interword space of Computer Modern at 10 points.
const CONTROL_SPACE: Dimension = Dimension::new(21_845, Unit::Em);

/// The longest length that TeX accepts, `\maxdimen`, in scaled points.
const MAX_DIMENSION: i64 = 0x3FFF_FFFF;

/// What a parse produces before it becomes a [`crate::Formula`].
pub(crate) struct Parsed {
    pub(crate) list: MathList,
    pub(crate) tag: Option<Tag>,
}

/// Reads `source` into a math list. `open` says whether the formula is still streaming, in which
/// case the lists that have not closed keep a bin atom at their end.
pub(crate) fn parse(source: &str, mode: Mode, open: bool) -> Result<Parsed, LimitError> {
    if source.encode_utf16().nth(limits::SOURCE).is_some() {
        return Err(LimitError::new(Limit::Source));
    }
    let mut parser = Parser {
        source,
        position: 0,
        depth: 0,
        deepest: 0,
        cells: 0,
        mode,
        open,
        tag: None,
        row_tag: RowTag::Outside,
        top_equation: None,
        context: Context::Top,
        environment: "",
        array_stretch: alignment::ARRAY_STRETCH,
        error: None,
    };
    let list = parser.top_level();
    match parser.error {
        Some(error) => Err(error),
        None => Ok(Parsed {
            list,
            tag: parser.tag,
        }),
    }
}

/// The list that a parse is reading, which decides the tokens that end it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Context {
    /// The whole formula.
    Top,
    /// A group in braces.
    Group,
    /// An optional argument in brackets.
    Bracket,
    /// The list between `\left` and `\right`.
    Left,
    /// A cell of an alignment.
    Cell,
    /// A row of amsmath's `subarray`, which holds one cell, so `&` cannot stand in it.
    SubarrayRow,
    /// A row of `\substack`, which `\\` or the closing brace of the argument ends and which holds
    /// one cell.
    SubstackRow,
    /// A formula inside text, between dollar signs.
    TextMath,
}

/// The token that ended a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// The end of the source.
    Source,
    /// A closing brace.
    Brace,
    /// A closing bracket.
    Bracket,
    /// `\right`, which the parser has read but not its delimiter.
    Right,
    /// `&`.
    Tab,
    /// `\\` or `\cr`, which the parser has read, with the length in brackets after `\\`, or zero
    /// without one.
    Row(Dimension),
    /// `\end`, which the parser has read but not its name.
    Environment,
    /// A dollar sign.
    Dollar,
}

/// Where a `\tag` goes while the parser reads an alignment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum RowTag {
    /// No alignment is being read, so a tag belongs to the whole formula.
    #[default]
    Outside,
    /// A row without a tag so far is being read.
    Untagged,
    /// A row that `\tag` gave this tag is being read.
    Tagged(Tag),
}

impl RowTag {
    /// Returns the tag of the row.
    fn into_tag(self) -> Option<Tag> {
        match self {
            Self::Tagged(tag) => Some(tag),
            Self::Outside | Self::Untagged => None,
        }
    }
}

/// The alphabet that commands such as `\mathbf` and `\boldsymbol` chose for the list being read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Font {
    /// The alphabet of `\mathbf` and its relatives, which applies to Latin letters, digits and
    /// uppercase Greek letters, as TeX's math alphabets apply only to characters of the variable
    /// family.
    variant: Option<Variant>,
    /// Whether `\boldsymbol` applies, which makes every character bold.
    bold: bool,
}

impl Font {
    /// Returns the symbol that `character` makes in this font.
    fn symbol(self, character: char) -> Symbol {
        let variable = character.is_ascii_alphanumeric() || ('Α'..='Ω').contains(&character);
        let variant = if variable { self.variant } else { None };
        let variant = if self.bold {
            let base = variant.unwrap_or_else(|| {
                let italic = Symbol {
                    character,
                    variant: None,
                    negated: false,
                }
                .styled_character()
                    != character;
                if italic {
                    Variant::Italic
                } else {
                    Variant::Normal
                }
            });
            Some(base.bold())
        } else {
            variant
        };
        Symbol {
            character,
            variant,
            negated: false,
        }
    }
}

/// A token of TeX in math mode, with the source it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token<'a> {
    /// A control word such as `\alpha`, without its backslash.
    Word(&'a str),
    /// A control symbol such as `\,`, without its backslash.
    ControlSymbol(char),
    /// A backslash at the end of the source.
    Backslash,
    /// `{`.
    Begin,
    /// `}`.
    EndGroup,
    /// `^`.
    Superscript,
    /// `_`.
    Subscript,
    /// `&`.
    Tab,
    /// `'`.
    Prime,
    /// `~`, a space that does not break.
    Tilde,
    /// `$`.
    Dollar,
    /// `#`, which only a macro definition may hold.
    Parameter,
    /// Any other character.
    Character(char),
}

/// The state of one parse.
struct Parser<'a> {
    source: &'a str,
    /// The byte offset of the next character to read.
    position: usize,
    /// How deep the lists being read nest.
    depth: usize,
    /// The deepest that lists have nested since the innermost list being read started.
    deepest: usize,
    /// The cells that the formula's alignments hold so far.
    cells: usize,
    mode: Mode,
    open: bool,
    /// The tag that `\tag` gave the whole formula.
    tag: Option<Tag>,
    /// The tag of the row of an alignment being read.
    row_tag: RowTag,
    /// The source range of the last `equation` that the parser read at the top level of the
    /// formula, the only one that may be the whole of a display.
    top_equation: Option<Range<usize>>,
    /// The innermost list being read.
    context: Context,
    /// The name of the innermost environment being read, which only its own `\end` closes.
    environment: &'a str,
    /// The `\arraystretch` in effect, in units of 1/65,536.
    array_stretch: i32,
    /// The limit that the formula went past, after which the parser reads no more.
    error: Option<LimitError>,
}

impl<'a> Parser<'a> {
    /// Reads the whole formula. A display formula whose top level holds `\\` becomes a
    /// `gathered` alignment of its lines, as TeX's own display environments would set them, and
    /// the line of an `equation` that is the whole display formula becomes its list.
    fn top_level(&mut self) -> MathList {
        let start = self.position;
        let (list, end) = self.list(Context::Top, Font::default());
        let End::Row(space) = end else {
            return alignment::whole_equation(self, list);
        };
        alignment::gathered_lines(self, list, space, start)
    }

    /// Returns the remaining source.
    fn rest(&self) -> &'a str {
        self.source.get(self.position..).unwrap_or_default()
    }

    /// Returns the next character without reading it.
    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// Reads the next character.
    fn bump(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.position += character.len_utf8();
        Some(character)
    }

    /// Reads spaces and comments, which math mode ignores.
    fn skip_spaces(&mut self) {
        while let Some(character) = self.peek() {
            match character {
                ' ' | '\t' | '\n' | '\r' => {
                    self.bump();
                }
                '%' => self.skip_comment(),
                _ => break,
            }
        }
    }

    /// Reads a comment from its `%` through the end of its line, which LF, CR or CR LF ends.
    fn skip_comment(&mut self) {
        while let Some(character) = self.bump() {
            match character {
                '\n' => break,
                '\r' => {
                    if self.peek() == Some('\n') {
                        self.bump();
                    }
                    break;
                }
                _ => {}
            }
        }
    }

    /// Reads the next token of math mode after any spaces, with its range.
    fn token(&mut self) -> Option<(Token<'a>, Range<usize>)> {
        self.skip_spaces();
        let start = self.position;
        let character = self.bump()?;
        let token = match character {
            '\\' => match self.peek() {
                None => Token::Backslash,
                Some(next) if next.is_ascii_alphabetic() => {
                    let name_start = self.position;
                    while self.peek().is_some_and(|next| next.is_ascii_alphabetic()) {
                        self.bump();
                    }
                    Token::Word(
                        self.source
                            .get(name_start..self.position)
                            .unwrap_or_default(),
                    )
                }
                Some(next) => {
                    self.bump();
                    Token::ControlSymbol(next)
                }
            },
            '{' => Token::Begin,
            '}' => Token::EndGroup,
            '^' => Token::Superscript,
            '_' => Token::Subscript,
            '&' => Token::Tab,
            '\'' => Token::Prime,
            '~' => Token::Tilde,
            '$' => Token::Dollar,
            '#' => Token::Parameter,
            character => Token::Character(character),
        };
        Some((token, start..self.position))
    }

    /// Returns the next token without reading it.
    fn peek_token(&mut self) -> Option<Token<'a>> {
        let position = self.position;
        let token = self.token().map(|(token, _)| token);
        self.position = position;
        token
    }

    /// Enters a nested list, and returns `false` after recording the error when that goes past
    /// the nesting limit.
    fn enter(&mut self) -> bool {
        self.depth += 1;
        self.deepest = self.deepest.max(self.depth);
        if self.depth > limits::NESTING {
            self.fail(Limit::Nesting);
            return false;
        }
        true
    }

    /// Moves the list being read one level deeper, where an infix command such as `\over` puts
    /// the items before it and the items still to come, and records the error when that goes past
    /// the nesting limit.
    fn nest_fraction(&mut self) {
        self.depth += 1;
        self.deepest += 1;
        if self.deepest > limits::NESTING {
            self.fail(Limit::Nesting);
        }
    }

    /// Leaves a nested list.
    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Records that the formula went past `limit` and stops the parse.
    fn fail(&mut self, limit: Limit) {
        if self.error.is_none() {
            self.error = Some(LimitError::new(limit));
        }
        self.position = self.source.len();
    }

    /// Reads a list until a token that ends it in `context`, and returns it with that token.
    fn list(&mut self, context: Context, font: Font) -> (MathList, End) {
        self.list_after(Vec::new(), context, font)
    }

    /// Reads a list that starts with `items`, as [`Parser::list`] does.
    fn list_after(&mut self, items: Vec<Item>, context: Context, font: Font) -> (MathList, End) {
        let (mut list, end) = self.unsettled_list(items, context, font);
        settle_classes(&mut list, end != End::Source || !self.open);
        (list, end)
    }

    /// Reads a list that starts with `items`, as [`Parser::list_after`] does, but leaves the
    /// classes of its atoms unsettled.
    fn unsettled_list(
        &mut self,
        items: Vec<Item>,
        context: Context,
        font: Font,
    ) -> (MathList, End) {
        let outer = std::mem::replace(&mut self.context, context);
        let outer_deepest = std::mem::replace(&mut self.deepest, self.depth);
        let mut items = items;
        let mut font = font;
        let mut numerator: Option<(Vec<Item>, Infix, Range<usize>)> = None;
        let ends_rows = matches!(
            context,
            Context::Cell | Context::SubarrayRow | Context::SubstackRow
        ) || context == Context::Top && self.mode == Mode::Display;
        let end = loop {
            let Some((token, range)) = self.token() else {
                break End::Source;
            };
            match token {
                Token::EndGroup if matches!(context, Context::Group | Context::SubstackRow) => {
                    break End::Brace;
                }
                Token::Character(']') if context == Context::Bracket => break End::Bracket,
                Token::Tab if context == Context::Cell => break End::Tab,
                Token::Dollar if context == Context::TextMath => break End::Dollar,
                Token::Word("right") if context == Context::Left => break End::Right,
                Token::Word("middle") if context == Context::Left => {
                    let delimiter = self.delimiter();
                    push(
                        &mut items,
                        ItemKind::Middle(delimiter),
                        range.start..self.position,
                    );
                }
                Token::Word("end") if matches!(context, Context::Cell | Context::SubarrayRow) => {
                    if self.closes_environment() {
                        break End::Environment;
                    }
                    misplaced(&mut items, range.start..self.position);
                }
                Token::ControlSymbol('\\') if ends_rows => break End::Row(self.row_spacing()),
                Token::Word("cr") if ends_rows => break End::Row(Dimension::default()),
                Token::Superscript | Token::Subscript => {
                    self.script(&mut items, token, range, font);
                }
                Token::Prime => self.primes(&mut items, range, font),
                Token::Word(name) if Infix::named(name).is_some() => {
                    match (Infix::named(name), &numerator) {
                        (Some(kind), None) => {
                            self.nest_fraction();
                            numerator = Some((std::mem::take(&mut items), kind, range));
                        }
                        _ => misplaced(&mut items, range),
                    }
                }
                Token::Word(name @ ("rm" | "bf" | "it" | "sf" | "tt" | "cal" | "mit")) => {
                    font.variant = switch_variant(name);
                }
                token => self.item(&mut items, token, range, font, false),
            }
        };
        self.context = outer;
        if numerator.is_some() {
            self.leave();
        }
        self.deepest = self.deepest.max(outer_deepest);
        let closed = end != End::Source || !self.open;
        let list = match numerator {
            Some((numerator, kind, range)) => infix_fraction(numerator, items, kind, range, closed),
            None => MathList { items },
        };
        (list, end)
    }

    /// Reads one item that `token` starts and appends what it makes to `items`. `alone` is set
    /// when the token is a whole argument, so the tokens after it lie outside the item's list.
    fn item(
        &mut self,
        items: &mut Vec<Item>,
        token: Token<'a>,
        range: Range<usize>,
        font: Font,
        alone: bool,
    ) {
        match token {
            Token::Character(character) => {
                push_character(items, character, range, font);
                self.overlays(items, font);
            }
            Token::Begin => {
                let (list, _) = self.group(font, true);
                push_atom(
                    items,
                    Class::Ord,
                    Nucleus::List(list),
                    range.start..self.position,
                );
            }
            Token::Tilde => push(items, ItemKind::Space(CONTROL_SPACE), range),
            Token::Word(name) => {
                if !self.command(items, name, range.clone(), font) {
                    let name = if name == "dots" {
                        dots(if alone { None } else { self.peek_token() })
                    } else {
                        name
                    };
                    push_symbol_command(items, name, range, font);
                    self.overlays(items, font);
                }
            }
            Token::ControlSymbol(character) => push_control_symbol(items, character, range, font),
            Token::EndGroup
            | Token::Tab
            | Token::Dollar
            | Token::Parameter
            | Token::Backslash
            | Token::Superscript
            | Token::Subscript
            | Token::Prime => misplaced(items, range),
        }
    }

    /// Returns whether the `\end` that the parser has read closes the environment being read, and
    /// reads its argument when it does not. An argument that has not fully arrived at the end of
    /// the source closes it, so an `\end` that is still streaming never shows as an error.
    fn closes_environment(&mut self) -> bool {
        let position = self.position;
        let closes = match self.raw_argument() {
            None => {
                let at_end = self.rest().is_empty();
                self.position = position;
                at_end
            }
            Some(argument) => {
                self.source.as_bytes().get(argument.end) != Some(&b'}')
                    || self.source.get(argument).unwrap_or_default().trim() == self.environment
            }
        };
        if closes {
            self.position = position;
        }
        closes
    }

    /// Reads each U+0338 COMBINING LONG SOLIDUS OVERLAY right after a symbol, which crosses out
    /// that symbol, so that an argument of one symbol keeps its overlay.
    fn overlays(&mut self, items: &mut Vec<Item>, font: Font) {
        while self.rest().starts_with('\u{338}') {
            let start = self.position;
            self.bump();
            let overlay = start..self.position;
            if !cross_out_previous(items, &overlay) {
                push_character(items, '\u{338}', overlay, font);
            }
        }
    }

    /// Reads a group whose `{` the parser has read, and returns its list with whether its `}`
    /// closed it, with the classes of its atoms settled when `settle` is set.
    fn group(&mut self, font: Font, settle: bool) -> (MathList, bool) {
        if !self.enter() {
            return (MathList::default(), true);
        }
        let (mut list, end) = self.unsettled_list(Vec::new(), Context::Group, font);
        self.leave();
        let closed = end != End::Source || !self.open;
        if settle {
            settle_classes(&mut list, closed);
        }
        (list, closed)
    }

    /// Reads an argument, which is a group or a single token, and returns its list. An argument
    /// that has not arrived is an empty list.
    fn argument(&mut self, font: Font) -> MathList {
        self.read_argument(font, true).0
    }

    /// Reads an argument as [`Parser::argument`] does, but leaves the classes of its atoms for the
    /// caller to settle, and returns it with whether it closed.
    fn spliced_argument(&mut self, font: Font) -> (MathList, bool) {
        self.read_argument(font, false)
    }

    /// Returns whether the next token ends the list being read or the lists around it, or no token
    /// follows, so that an argument cannot start with it.
    fn ends_list(&mut self) -> bool {
        match self.peek_token() {
            None
            | Some(
                Token::EndGroup
                | Token::Tab
                | Token::Dollar
                | Token::Superscript
                | Token::Subscript
                | Token::ControlSymbol('\\'),
            ) => true,
            Some(Token::Character(']')) => self.context == Context::Bracket,
            Some(Token::Word(name)) => Infix::named(name).is_some() || is_list_end(name),
            Some(_) => false,
        }
    }

    /// Reads an argument, and settles the classes of its atoms when `settle` is set. Returns the
    /// list with whether it closed.
    fn read_argument(&mut self, font: Font, settle: bool) -> (MathList, bool) {
        if self.ends_list() {
            return (MathList::default(), true);
        }
        match self.token() {
            Some((Token::Begin, _)) => self.group(font, settle),
            None => (MathList::default(), true),
            Some((token, range)) => {
                if !self.enter() {
                    return (MathList::default(), true);
                }
                let mut items = Vec::new();
                match token {
                    Token::Prime => self.primes(&mut items, range, font),
                    token => self.item(&mut items, token, range, font, true),
                }
                self.leave();
                let mut list = MathList { items };
                if settle {
                    settle_classes(&mut list, true);
                }
                (list, true)
            }
        }
    }

    /// Reads an optional argument in brackets, if one follows, and returns its list.
    fn optional_argument(&mut self, font: Font) -> Option<MathList> {
        self.skip_spaces();
        if self.peek() != Some('[') {
            return None;
        }
        self.bump();
        if !self.enter() {
            return Some(MathList::default());
        }
        let (list, _) = self.list(Context::Bracket, font);
        self.leave();
        Some(list)
    }

    /// Attaches a superscript or a subscript to the last atom of `items`, or to a new empty atom
    /// when the list holds no atom at its end or that atom already has that script.
    fn script(&mut self, items: &mut Vec<Item>, token: Token<'a>, range: Range<usize>, font: Font) {
        let superscript = token == Token::Superscript;
        let script = self.argument(font);
        let end = self.position;
        let reuse = matches!(
            items.last(),
            Some(Item { kind: ItemKind::Atom(atom), .. })
                if if superscript { atom.superscript.is_none() } else { atom.subscript.is_none() }
        );
        if !reuse {
            push_atom(
                items,
                Class::Ord,
                Nucleus::List(MathList::default()),
                range.start..range.start,
            );
        }
        if let Some(Item {
            kind: ItemKind::Atom(atom),
            range: item_range,
        }) = items.last_mut()
        {
            if superscript {
                atom.superscript = Some(script);
            } else {
                atom.subscript = Some(script);
            }
            item_range.end = end;
        }
    }

    /// Reads a run of primes, whose first `'` the parser has read, and attaches them as a
    /// superscript, together with a `^` argument that follows them, as TeX does.
    fn primes(&mut self, items: &mut Vec<Item>, range: Range<usize>, font: Font) {
        let mut count = 1;
        let mut end = range.end;
        loop {
            let position = self.position;
            if let Some((Token::Prime, prime)) = self.token() {
                count += 1;
                end = prime.end;
            } else {
                self.position = position;
                break;
            }
        }
        let mut superscript = Vec::new();
        let mut remaining = count;
        while remaining > 0 {
            let (character, used) = match remaining {
                1 => ('′', 1),
                2 => ('″', 2),
                3 => ('‴', 3),
                _ => ('⁗', 4),
            };
            push_atom(
                &mut superscript,
                Class::Ord,
                Nucleus::Symbol(Symbol {
                    character,
                    variant: None,
                    negated: false,
                }),
                range.start..end,
            );
            remaining -= used;
        }
        let mut closed = true;
        if self.peek_token() == Some(Token::Superscript) {
            self.token();
            let (argument, argument_closed) = self.read_argument(font, true);
            superscript.extend(argument.items);
            closed = argument_closed;
        }
        let end = self.position;
        let reuse = matches!(
            items.last(),
            Some(Item { kind: ItemKind::Atom(atom), .. }) if atom.superscript.is_none()
        );
        if !reuse {
            push_atom(
                items,
                Class::Ord,
                Nucleus::List(MathList::default()),
                range.start..range.start,
            );
        }
        if let Some(Item {
            kind: ItemKind::Atom(atom),
            range: item_range,
        }) = items.last_mut()
        {
            let mut list = MathList { items: superscript };
            settle_classes(&mut list, closed);
            atom.superscript = Some(list);
            item_range.end = end;
        }
    }

    /// Reads the length in brackets after `\\` and returns it, or zero when no length in brackets
    /// follows.
    fn row_spacing(&mut self) -> Dimension {
        let position = self.position;
        self.skip_spaces();
        if self.peek() == Some('[') {
            self.bump();
            if let Some(length) = self.dimension() {
                self.skip_spaces();
                if self.peek() == Some(']') {
                    self.bump();
                    return length;
                }
            }
        }
        self.position = position;
        Dimension::default()
    }

    /// Reads a length such as `3pt` or `-0.5em`, after any spaces. A length in scaled points comes
    /// back in points, whose 1/65,536 parts are scaled points.
    fn dimension(&mut self) -> Option<Dimension> {
        let position = self.position;
        self.skip_spaces();
        let negative = match self.peek() {
            Some('-') => {
                self.bump();
                true
            }
            Some('+') => {
                self.bump();
                false
            }
            _ => false,
        };
        let mut whole: i64 = 0;
        let mut fraction: i64 = 0;
        let mut scale: i64 = 1;
        let mut digits = 0;
        let mut in_fraction = false;
        while let Some(character) = self.peek() {
            match character {
                '0'..='9' => {
                    let digit = i64::from(u32::from(character) - u32::from('0'));
                    if in_fraction {
                        if scale < 1_000_000 {
                            fraction = fraction * 10 + digit;
                            scale *= 10;
                        }
                    } else {
                        whole = (whole * 10 + digit).min(MAX_DIMENSION);
                    }
                    digits += 1;
                }
                '.' | ',' if !in_fraction => in_fraction = true,
                _ => break,
            }
            self.bump();
        }
        self.skip_spaces();
        let Some(name) = self.rest().get(..2).filter(|_| digits > 0) else {
            self.position = position;
            return None;
        };
        let unit = match name {
            "sp" => None,
            "em" => Some(Unit::Em),
            "ex" => Some(Unit::Ex),
            "mu" => Some(Unit::Mu),
            "pt" => Some(Unit::Pt),
            "pc" => Some(Unit::Pc),
            "in" => Some(Unit::In),
            "bp" => Some(Unit::Bp),
            "cm" => Some(Unit::Cm),
            "mm" => Some(Unit::Mm),
            "dd" => Some(Unit::Dd),
            "cc" => Some(Unit::Cc),
            _ => {
                self.position = position;
                return None;
            }
        };
        self.position += 2;
        let scaled = match unit {
            Some(_) => whole.min(16_384) * 65_536 + fraction * 65_536 / scale,
            None => whole,
        };
        let scaled = i32::try_from(if negative { -scaled } else { scaled }).ok()?;
        Some(Dimension::new(scaled, unit.unwrap_or(Unit::Pt)))
    }

    /// Reads the text of an argument in braces without parsing it, such as the name of a color or
    /// an environment, and returns its range. A missing or unclosed brace gives the text that has
    /// arrived. A brace in a comment does not count, as in TeX, but the range keeps the comment.
    fn raw_argument(&mut self) -> Option<Range<usize>> {
        self.skip_spaces();
        if self.peek() != Some('{') {
            return None;
        }
        self.bump();
        let start = self.position;
        let mut depth = 0_usize;
        while let Some(character) = self.peek() {
            match character {
                '{' => depth += 1,
                '}' if depth == 0 => {
                    let end = self.position;
                    self.bump();
                    return Some(start..end);
                }
                '}' => depth -= 1,
                '\\' => {
                    self.bump();
                }
                '%' => {
                    self.skip_comment();
                    continue;
                }
                _ => {}
            }
            self.bump();
        }
        Some(start..self.position)
    }
}

/// Returns whether a control word ends the list that holds it in some context, so that it never
/// counts as the argument of a command.
fn is_list_end(name: &str) -> bool {
    matches!(name, "right" | "end" | "cr")
}

/// The alphabet that an old switch such as `\bf` chooses.
fn switch_variant(name: &str) -> Option<Variant> {
    match name {
        "rm" => Some(Variant::Normal),
        "bf" => Some(Variant::Bold),
        "it" | "mit" => Some(Variant::Italic),
        "sf" => Some(Variant::SansSerif),
        "tt" => Some(Variant::Monospace),
        "cal" => Some(Variant::Script),
        _ => None,
    }
}

/// A command that turns the list around it into a fraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Infix {
    Over,
    Atop,
    Choose,
    Brace,
    Brack,
}

impl Infix {
    fn named(name: &str) -> Option<Self> {
        match name {
            "over" => Some(Self::Over),
            "atop" => Some(Self::Atop),
            "choose" => Some(Self::Choose),
            "brace" => Some(Self::Brace),
            "brack" => Some(Self::Brack),
            _ => None,
        }
    }
}

/// Makes the list of one inner atom that holds the fraction of the items before and after an
/// infix command such as `\over`.
fn infix_fraction(
    numerator: Vec<Item>,
    denominator: Vec<Item>,
    kind: Infix,
    command: Range<usize>,
    closed: bool,
) -> MathList {
    let mut numerator = MathList { items: numerator };
    let mut denominator = MathList { items: denominator };
    settle_classes(&mut numerator, true);
    settle_classes(&mut denominator, closed);
    let (thickness, left, right) = match kind {
        Infix::Over => (None, None, None),
        Infix::Atop => (Some(Dimension::default()), None, None),
        Infix::Choose => (Some(Dimension::default()), Some('('), Some(')')),
        Infix::Brace => (Some(Dimension::default()), Some('{'), Some('}')),
        Infix::Brack => (Some(Dimension::default()), Some('['), Some(']')),
    };
    let start = numerator
        .items
        .first()
        .map_or(command.start, |item| item.range.start.min(command.start));
    let end = denominator
        .items
        .last()
        .map_or(command.end, |item| item.range.end.max(command.end));
    MathList {
        items: vec![Item {
            kind: ItemKind::Atom(Atom {
                class: Class::Inner,
                nucleus: Nucleus::Fraction(Box::new(Fraction {
                    numerator,
                    denominator,
                    thickness,
                    left,
                    right,
                    style: None,
                })),
                superscript: None,
                subscript: None,
                limits: Limits::Display,
            }),
            range: start..end,
        }],
    }
}

/// Applies TeX's rules that turn a bin atom into an ord one, from Appendix G of The `TeXbook`.
///
/// A bin atom becomes ord at the start of a list, after a bin, op, rel, open or punct atom, and
/// before a rel, close or punct atom. At the end of a list it becomes ord only once that list has
/// closed, so an open formula keeps the spacing of a trailing binary operator. A `\middle`
/// delimiter counts as a close atom for what precedes it and an open one for what follows it.
pub(crate) fn settle_classes(list: &mut MathList, closed: bool) {
    let mut previous: Option<(usize, Class)> = None;
    for index in 0..list.items.len() {
        let current = match &list.items[index].kind {
            ItemKind::Atom(atom) => atom.class,
            ItemKind::Middle(_) => Class::Close,
            _ => continue,
        };
        let mut current = current;
        if current == Class::Bin
            && matches!(
                previous,
                None | Some((
                    _,
                    Class::Bin | Class::Op | Class::Rel | Class::Open | Class::Punct
                ))
            )
        {
            current = Class::Ord;
        }
        if matches!(current, Class::Rel | Class::Close | Class::Punct)
            && let Some((before, Class::Bin)) = previous
        {
            set_class(list, before, Class::Ord);
        }
        if let ItemKind::Atom(atom) = &mut list.items[index].kind {
            atom.class = current;
            previous = Some((index, current));
        } else {
            previous = Some((index, Class::Open));
        }
    }
    if closed && let Some((last, Class::Bin)) = previous {
        set_class(list, last, Class::Ord);
    }
}

fn set_class(list: &mut MathList, index: usize, class: Class) {
    if let Some(Item {
        kind: ItemKind::Atom(atom),
        ..
    }) = list.items.get_mut(index)
    {
        atom.class = class;
    }
}

/// Appends what a control symbol such as `\,` or `\{` makes.
fn push_control_symbol(items: &mut Vec<Item>, character: char, range: Range<usize>, font: Font) {
    let space = match character {
        ',' => Some(Dimension::mu(3)),
        ':' | '>' => Some(Dimension::mu(4)),
        ';' => Some(Dimension::mu(5)),
        '!' => Some(Dimension::mu(-3)),
        ' ' | '\t' | '\n' | '\r' => Some(CONTROL_SPACE),
        _ => None,
    };
    if let Some(space) = space {
        push(items, ItemKind::Space(space), range);
        return;
    }
    if character == '\\' {
        misplaced(items, range);
        return;
    }
    let mut name = [0; 4];
    push_symbol_command(items, character.encode_utf8(&mut name), range, font);
}

/// Crosses out the symbol just before U+0338 COMBINING LONG SOLIDUS OVERLAY at `range`, which
/// joins that symbol's range as `\not` does, and returns `false` when no symbol without scripts
/// ends where the overlay starts.
fn cross_out_previous(items: &mut [Item], range: &Range<usize>) -> bool {
    let Some(Item {
        kind: ItemKind::Atom(atom),
        range: previous,
    }) = items.last_mut()
    else {
        return false;
    };
    if previous.end != range.start || atom.has_scripts() {
        return false;
    }
    let Nucleus::Symbol(symbol) = &mut atom.nucleus else {
        return false;
    };
    commands::negate(symbol);
    previous.end = range.end;
    true
}

/// Appends the atom that a character typed directly makes.
fn push_character(items: &mut Vec<Item>, character: char, range: Range<usize>, font: Font) {
    if character == '\u{A0}' {
        push(items, ItemKind::Space(CONTROL_SPACE), range);
        return;
    }
    match symbols::typed(character) {
        Some(command) => push_command(items, command, range, font),
        None => misplaced(items, range),
    }
}

/// Returns the command that `\dots` stands for before `next`, as amsmath's `\dots` picks one
/// from the token after it. It is `\dotsb`, on the math axis, before a binary operator or a
/// relation, before `\not` and before the commands that amsmath marks for it, such as `\sum` and
/// `\iff`. It is `\dotsi` before an integral, `\dotsc` before a comma, and `\dotso`, on the
/// baseline, before anything else.
fn dots(next: Option<Token<'_>>) -> &'static str {
    let class = match next {
        Some(Token::Character(',')) => return "dotsc",
        Some(Token::Character(character)) => symbols::typed(character).map(|typed| typed.class),
        Some(Token::Word("int" | "oint" | "iint" | "iiint" | "iiiint" | "idotsint")) => {
            return "dotsi";
        }
        Some(Token::Word(
            "not" | "implies" | "impliedby" | "iff" | "xrightarrow" | "xleftarrow" | "coprod"
            | "prod" | "sum" | "bigcap" | "bigcup" | "bigodot" | "bigoplus" | "bigotimes"
            | "bigsqcup" | "biguplus" | "bigvee" | "bigwedge",
        )) => return "dotsb",
        Some(Token::Word(name)) => symbols::command(name).map(|command| command.class),
        _ => None,
    };
    if matches!(class, Some(Class::Bin | Class::Rel)) {
        "dotsb"
    } else {
        "dotso"
    }
}

/// Appends the atom of a command that stands for one character, or an undefined command.
fn push_symbol_command(items: &mut Vec<Item>, name: &str, range: Range<usize>, font: Font) {
    match symbols::command(name) {
        Some(command) => push_command(items, command, range, font),
        None => push_atom(items, Class::Ord, Nucleus::Undefined(range.clone()), range),
    }
}

/// Appends the atom of a character with the class and limits that `command` gives it.
fn push_command(items: &mut Vec<Item>, command: symbols::Command, range: Range<usize>, font: Font) {
    items.push(Item {
        kind: ItemKind::Atom(Atom {
            class: command.class,
            nucleus: Nucleus::Symbol(font.symbol(command.character)),
            superscript: None,
            subscript: None,
            limits: command.limits,
        }),
        range,
    });
}

/// Appends an item.
fn push(items: &mut Vec<Item>, kind: ItemKind, range: Range<usize>) {
    items.push(Item { kind, range });
}

/// Appends an atom without scripts.
fn push_atom(items: &mut Vec<Item>, class: Class, nucleus: Nucleus, range: Range<usize>) {
    items.push(Item {
        kind: ItemKind::Atom(Atom {
            class,
            nucleus,
            superscript: None,
            subscript: None,
            limits: Limits::Display,
        }),
        range,
    });
}

/// Appends a token that cannot stand where it is.
fn misplaced(items: &mut Vec<Item>, range: Range<usize>) {
    push(items, ItemKind::Misplaced, range);
}
