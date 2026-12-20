//! The commands that take arguments or build structure, from `\frac` to `\begin`.

use std::ops::Range;

use super::{
    CONTROL_SPACE, Font, Parser, Token, misplaced, push, push_atom, push_character,
    push_control_symbol, push_symbol_command, settle_classes,
};
use crate::list::{
    Accent, Atom, BigDelimiter, Delimited, Dimension, Fraction, Item, ItemKind, Limits, MathList,
    Nucleus, Phantom, PhantomDimensions, Position, Radical, Style, Symbol, Tag, Unit,
};
use crate::{Class, Mode, Variant, symbols};

impl Parser<'_> {
    /// Reads the arguments of the command `name` whose control word the parser has read and
    /// appends what it makes. Returns `false` when `name` is none of these commands.
    pub(super) fn command(
        &mut self,
        items: &mut Vec<Item>,
        name: &str,
        range: Range<usize>,
        font: Font,
    ) -> bool {
        self.fraction_command(items, name, &range, font)
            || self.accent_command(items, name, &range, font)
            || self.font_command(items, name, &range, font)
            || self.spacing_command(items, name, &range)
            || self.operator_command(items, name, &range, font)
            || self.delimiter_command(items, name, &range, font)
            || self.structure_command(items, name, &range, font)
    }

    /// Reads a fraction, a binomial or a radical.
    fn fraction_command(
        &mut self,
        items: &mut Vec<Item>,
        name: &str,
        range: &Range<usize>,
        font: Font,
    ) -> bool {
        let (style, binomial) = match name {
            "frac" => (None, false),
            "dfrac" | "cfrac" => (Some(Style::Display), false),
            "tfrac" => (Some(Style::Text), false),
            "binom" => (None, true),
            "dbinom" => (Some(Style::Display), true),
            "tbinom" => (Some(Style::Text), true),
            "genfrac" => {
                self.generalized_fraction(items, range, font);
                return true;
            }
            "sqrt" => {
                let degree = self.optional_argument(font);
                let radicand = self.argument(font);
                push_atom(
                    items,
                    Class::Ord,
                    Nucleus::Radical(Box::new(Radical { degree, radicand })),
                    range.start..self.position,
                );
                return true;
            }
            _ => return false,
        };
        if name == "cfrac" {
            let _ = self.optional_argument(font);
        }
        let numerator = self.argument(font);
        let denominator = self.argument(font);
        let fraction = Fraction {
            numerator,
            denominator,
            thickness: binomial.then(Dimension::default),
            left: binomial.then_some('('),
            right: binomial.then_some(')'),
            style,
        };
        push_atom(
            items,
            Class::Ord,
            Nucleus::Fraction(Box::new(fraction)),
            range.start..self.position,
        );
        true
    }

    /// Reads `\genfrac{left}{right}{thickness}{style}{numerator}{denominator}`.
    fn generalized_fraction(&mut self, items: &mut Vec<Item>, range: &Range<usize>, font: Font) {
        let left = self.delimiter_argument();
        let right = self.delimiter_argument();
        let thickness = self.raw_argument().and_then(|thickness| {
            let position = self.position;
            self.position = thickness.start;
            let dimension = self.dimension();
            self.position = position;
            dimension
        });
        let style = self.style_argument();
        let numerator = self.argument(font);
        let denominator = self.argument(font);
        push_atom(
            items,
            Class::Ord,
            Nucleus::Fraction(Box::new(Fraction {
                numerator,
                denominator,
                thickness,
                left,
                right,
                style,
            })),
            range.start..self.position,
        );
    }

    /// Reads the style of `\genfrac`, a digit from 0 to 3 alone or in braces, where empty braces
    /// stand for the style around the fraction.
    fn style_argument(&mut self) -> Option<Style> {
        self.skip_spaces();
        let digit = if self.peek() == Some('{') {
            self.raw_argument()
                .and_then(|style| self.source.get(style))
                .unwrap_or_default()
        } else if self.ends_list() {
            ""
        } else {
            let start = self.position;
            self.token();
            self.source.get(start..self.position).unwrap_or_default()
        };
        match digit.trim() {
            "0" => Some(Style::Display),
            "1" => Some(Style::Text),
            "2" => Some(Style::Script),
            "3" => Some(Style::ScriptScript),
            _ => None,
        }
    }

    /// Reads a delimiter for `\genfrac`, alone or in braces, where empty braces stand for none.
    fn delimiter_argument(&mut self) -> Option<char> {
        self.skip_spaces();
        if self.peek() != Some('{') {
            return self.delimiter();
        }
        let argument = self.raw_argument()?;
        let position = self.position;
        self.position = argument.start;
        let delimiter = self.delimiter();
        self.position = position;
        delimiter
    }

    /// Reads an accent, an arrow over or under content, a horizontal brace, `\overline`,
    /// `\underline` or a command that stacks one subformula over another.
    fn accent_command(
        &mut self,
        items: &mut Vec<Item>,
        name: &str,
        range: &Range<usize>,
        font: Font,
    ) -> bool {
        if let Some((character, position, stretchy)) = accent(name) {
            let base = self.argument(font);
            let braces = matches!(name, "overbrace" | "underbrace");
            items.push(Item {
                kind: ItemKind::Atom(Atom {
                    class: if braces { Class::Op } else { Class::Ord },
                    nucleus: Nucleus::Accent(Box::new(Accent {
                        character,
                        base,
                        position,
                        stretchy,
                    })),
                    superscript: None,
                    subscript: None,
                    limits: if braces {
                        Limits::Limits
                    } else {
                        Limits::Display
                    },
                }),
                range: range.start..self.position,
            });
            return true;
        }
        if let Some(character) = extensible_arrow(name) {
            let below = self.optional_argument(font);
            let above = self.argument(font);
            let arrow = Atom {
                class: Class::Rel,
                nucleus: Nucleus::Accent(Box::new(Accent {
                    character,
                    base: MathList::default(),
                    position: Position::Over,
                    stretchy: true,
                })),
                superscript: Some(above),
                subscript: below,
                limits: Limits::Limits,
            };
            push_stack(items, arrow, range.start..self.position);
            return true;
        }
        match name {
            "overline" | "underline" => {
                let list = self.argument(font);
                let nucleus = if name == "overline" {
                    Nucleus::Overline(list)
                } else {
                    Nucleus::Underline(list)
                };
                push_atom(items, Class::Ord, nucleus, range.start..self.position);
            }
            "overset" | "underset" | "stackrel" => {
                let script = self.argument(font);
                let (mut base, closed) = self.spliced_argument(font);
                let class = if name == "stackrel" {
                    Class::Rel
                } else {
                    single_class(&base)
                };
                settle_classes(&mut base, closed);
                let (superscript, subscript) = if name == "underset" {
                    (None, Some(script))
                } else {
                    (Some(script), None)
                };
                let stack = Atom {
                    class,
                    nucleus: Nucleus::List(base),
                    superscript,
                    subscript,
                    limits: Limits::Limits,
                };
                push_stack(items, stack, range.start..self.position);
            }
            _ => return false,
        }
        true
    }

    /// Reads a command that chooses an alphabet, the text commands and the style commands.
    fn font_command(
        &mut self,
        items: &mut Vec<Item>,
        name: &str,
        range: &Range<usize>,
        font: Font,
    ) -> bool {
        if let Some(variant) = math_alphabet(name) {
            let (list, closed) = self.spliced_argument(Font {
                variant: Some(variant),
                ..font
            });
            splice(items, list, closed, range.start..self.position);
            return true;
        }
        if matches!(name, "boldsymbol" | "bm") {
            let (list, closed) = self.spliced_argument(Font { bold: true, ..font });
            splice(items, list, closed, range.start..self.position);
            return true;
        }
        if name == "mathnormal" {
            let (list, closed) = self.spliced_argument(Font {
                variant: None,
                ..font
            });
            splice(items, list, closed, range.start..self.position);
            return true;
        }
        if let Some(variant) = text_variant(name) {
            let text = self.text_argument(variant);
            push_atom(
                items,
                Class::Ord,
                Nucleus::Text(text),
                range.start..self.position,
            );
            return true;
        }
        let style = match name {
            "displaystyle" => Style::Display,
            "textstyle" => Style::Text,
            "scriptstyle" => Style::Script,
            "scriptscriptstyle" => Style::ScriptScript,
            _ => return false,
        };
        push(items, ItemKind::Style(style), range.clone());
        true
    }

    /// Reads a command that makes space.
    fn spacing_command(&mut self, items: &mut Vec<Item>, name: &str, range: &Range<usize>) -> bool {
        let width = match name {
            "thinspace" => Some(Dimension::mu(3)),
            "medspace" => Some(Dimension::mu(4)),
            "thickspace" => Some(Dimension::mu(5)),
            "negthinspace" => Some(Dimension::mu(-3)),
            "negmedspace" => Some(Dimension::mu(-4)),
            "negthickspace" => Some(Dimension::mu(-5)),
            "enspace" => Some(Dimension::new(32_768, Unit::Em)),
            "quad" => Some(Dimension::em(1)),
            "qquad" => Some(Dimension::em(2)),
            "space" | "nobreakspace" => Some(CONTROL_SPACE),
            "hspace" => {
                self.skip_spaces();
                if self.peek() == Some('*') {
                    self.bump();
                }
                self.raw_argument().and_then(|argument| {
                    let position = self.position;
                    self.position = argument.start;
                    let dimension = self.dimension();
                    self.position = position;
                    dimension
                })
            }
            "kern" | "mkern" | "hskip" | "mskip" => self.dimension(),
            _ => return false,
        };
        match width {
            Some(width) => push(items, ItemKind::Space(width), range.start..self.position),
            None => misplaced(items, range.start..self.position),
        }
        true
    }

    /// Reads an operator name, a command that sets the class of a subformula, `\limits` and its
    /// relatives, and the modulo commands.
    fn operator_command(
        &mut self,
        items: &mut Vec<Item>,
        name: &str,
        range: &Range<usize>,
        font: Font,
    ) -> bool {
        if let Some(limits) = operator_limits(name) {
            push_operator(items, name, limits, range.clone());
            return true;
        }
        if let Some(class) = explicit_class(name) {
            let list = self.argument(font);
            push_atom(
                items,
                class,
                Nucleus::List(list),
                range.start..self.position,
            );
            return true;
        }
        match name {
            "operatorname" => {
                self.skip_spaces();
                let limits = if self.peek() == Some('*') {
                    self.bump();
                    Limits::Display
                } else {
                    Limits::NoLimits
                };
                let list = self.argument(Font {
                    variant: Some(Variant::Normal),
                    ..font
                });
                items.push(Item {
                    kind: ItemKind::Atom(Atom {
                        class: Class::Op,
                        nucleus: Nucleus::Operator(list),
                        superscript: None,
                        subscript: None,
                        limits,
                    }),
                    range: range.start..self.position,
                });
            }
            "limits" | "nolimits" | "displaylimits" => {
                let limits = match name {
                    "limits" => Limits::Limits,
                    "nolimits" => Limits::NoLimits,
                    _ => Limits::Display,
                };
                match items.last_mut() {
                    Some(Item {
                        kind: ItemKind::Atom(atom),
                        range: item_range,
                    }) if atom.class == Class::Op => {
                        atom.limits = limits;
                        item_range.end = range.end;
                    }
                    _ => misplaced(items, range.clone()),
                }
            }
            "bmod" => {
                push_operator_class(items, "mod", Class::Bin, range.clone());
            }
            "pmod" | "pod" | "mod" => self.modulo(items, name, range, font),
            _ => return false,
        }
        true
    }

    /// Reads `\pmod`, `\pod` or `\mod` and their argument, with the space that amsmath puts before
    /// them.
    fn modulo(&mut self, items: &mut Vec<Item>, name: &str, range: &Range<usize>, font: Font) {
        let display = self.mode == Mode::Display;
        let before = match (name, display) {
            ("mod", false) => 12,
            (_, true) => 18,
            (_, false) => 8,
        };
        let argument = self.argument(font);
        let end = self.position;
        push(items, ItemKind::Space(Dimension::mu(before)), range.clone());
        let parenthesized = name != "mod";
        if parenthesized {
            push_symbol(items, '(', Class::Open, range.clone());
        }
        if name != "pod" {
            push_operator_class(items, "mod", Class::Ord, range.clone());
            push(items, ItemKind::Space(Dimension::mu(6)), range.clone());
        }
        items.extend(argument.items);
        if parenthesized {
            push_symbol(items, ')', Class::Close, range.end..end);
        }
    }

    /// Reads `\left`, `\right` and `\middle` where they cannot stand, and the fixed-size
    /// delimiters.
    fn delimiter_command(
        &mut self,
        items: &mut Vec<Item>,
        name: &str,
        range: &Range<usize>,
        font: Font,
    ) -> bool {
        if let Some((size, class)) = big_delimiter(name) {
            let character = self.delimiter();
            push_atom(
                items,
                class,
                Nucleus::BigDelimiter(BigDelimiter { character, size }),
                range.start..self.position,
            );
            return true;
        }
        match name {
            "left" => self.left(items, range, font),
            "right" | "middle" => {
                let _ = self.delimiter();
                misplaced(items, range.start..self.position);
            }
            _ => return false,
        }
        true
    }

    /// Reads `\left`, the list after it and the `\right` that closes it.
    fn left(&mut self, items: &mut Vec<Item>, range: &Range<usize>, font: Font) {
        let left = self.delimiter();
        if !self.enter() {
            return;
        }
        let (list, end) = self.list(super::Context::Left, font);
        self.leave();
        let right = if end == super::End::Right {
            self.delimiter()
        } else {
            None
        };
        push_atom(
            items,
            Class::Inner,
            Nucleus::Delimited(Box::new(Delimited { left, list, right })),
            range.start..self.position,
        );
    }

    /// Reads the commands that build structure around content: environments, `\boxed`, phantoms,
    /// colors, `\not`, the arrows that TeX spaces like `\iff`, tags and the commands that this
    /// crate accepts and ignores.
    fn structure_command(
        &mut self,
        items: &mut Vec<Item>,
        name: &str,
        range: &Range<usize>,
        font: Font,
    ) -> bool {
        match name {
            "begin" => self.environment(items, range, font),
            "end" | "hline" | "cr" => {
                if name == "end" {
                    let _ = self.raw_argument();
                }
                misplaced(items, range.start..self.position);
            }
            "substack" => self.substack(items, range, font),
            "boxed" => {
                let list = self.argument(font);
                push_atom(
                    items,
                    Class::Ord,
                    Nucleus::Boxed(list),
                    range.start..self.position,
                );
            }
            "phantom" | "hphantom" | "vphantom" => {
                let list = self.argument(font);
                let dimensions = match name {
                    "hphantom" => PhantomDimensions::Width,
                    "vphantom" => PhantomDimensions::HeightAndDepth,
                    _ => PhantomDimensions::All,
                };
                push_atom(
                    items,
                    Class::Ord,
                    Nucleus::Phantom(Box::new(Phantom { list, dimensions })),
                    range.start..self.position,
                );
            }
            "color" | "label" => {
                let _ = self.raw_argument();
            }
            "textcolor" => {
                let _ = self.raw_argument();
                let (list, closed) = self.spliced_argument(font);
                splice(items, list, closed, range.start..self.position);
            }
            "colorbox" | "fcolorbox" => {
                let _ = self.raw_argument();
                if name == "fcolorbox" {
                    let _ = self.raw_argument();
                }
                let text = self.text_argument(Variant::Normal);
                push_atom(
                    items,
                    Class::Ord,
                    Nucleus::Text(text),
                    range.start..self.position,
                );
            }
            "not" => self.not(items, range, font),
            "iff" | "implies" | "impliedby" => {
                let character = match name {
                    "iff" => '⟺',
                    "implies" => '⟹',
                    _ => '⟸',
                };
                push(items, ItemKind::Space(Dimension::mu(5)), range.clone());
                push_symbol(items, character, Class::Rel, range.clone());
                push(items, ItemKind::Space(Dimension::mu(5)), range.clone());
            }
            "tag" => self.tag(items, range),
            "notag" | "nonumber" => {}
            _ => return false,
        }
        true
    }

    /// Reads `\not` and crosses out the symbol after it.
    fn not(&mut self, items: &mut Vec<Item>, range: &Range<usize>, font: Font) {
        let position = self.position;
        let mut next = Vec::new();
        self.crossed_out(&mut next, font);
        if let [
            Item {
                kind: ItemKind::Atom(atom),
                range: next_range,
            },
        ] = next.as_mut_slice()
            && let Nucleus::Symbol(symbol) = &mut atom.nucleus
        {
            negate(symbol);
            next_range.start = range.start;
            items.append(&mut next);
            return;
        }
        self.position = position;
        push_symbol(items, '\u{29F8}', Class::Rel, range.clone());
    }

    /// Reads what `\not` crosses out into `items`, which is a character or a command that stands
    /// for one character, alone or in braces. It reads at most three tokens, so `\not` never parses
    /// a structure only to find that it cannot cross it out.
    fn crossed_out(&mut self, items: &mut Vec<Item>, font: Font) {
        if self.ends_list() {
            return;
        }
        let braced = self.peek_token() == Some(Token::Begin);
        if braced {
            self.token();
        }
        let Some((token, range)) = self.token() else {
            return;
        };
        if braced && self.peek_token() != Some(Token::EndGroup) {
            return;
        }
        match token {
            Token::Character(character) => push_character(items, character, range, font),
            Token::Word(name) if symbols::command(name).is_some() => {
                push_symbol_command(items, name, range, font);
            }
            Token::ControlSymbol(character) => push_control_symbol(items, character, range, font),
            _ => return,
        }
        if braced {
            self.token();
            if let Some(last) = items.last_mut() {
                last.range.end = self.position;
            }
        }
    }

    /// Reads `\tag` or `\tag*` and its text, which belongs to the formula or to the row of an
    /// alignment. A second tag for the same formula or row is misplaced, and the first one stays.
    fn tag(&mut self, items: &mut Vec<Item>, range: &Range<usize>) {
        self.skip_spaces();
        let parenthesized = if self.peek() == Some('*') {
            self.bump();
            false
        } else {
            true
        };
        let text = self.text_argument(Variant::Normal);
        let tag = Tag {
            text,
            parenthesized,
            range: range.start..self.position,
        };
        if self.mode != Mode::Display || !self.place_tag(tag) {
            misplaced(items, range.start..self.position);
        }
    }

    /// Reads a delimiter after `\left`, `\right`, `\middle` or `\big`. Returns `None` for the
    /// null delimiter `.`, and also when no delimiter follows, in which case it reads nothing.
    pub(super) fn delimiter(&mut self) -> Option<char> {
        let position = self.position;
        let character = match self.token() {
            Some((Token::Character('.'), _)) => return None,
            Some((Token::Character(character @ ('(' | ')' | '[' | ']' | '|' | '/')), _)) => {
                character
            }
            Some((Token::Character('<'), _)) => '⟨',
            Some((Token::Character('>'), _)) => '⟩',
            Some((Token::Character(character), _)) if is_delimiter_character(character) => {
                character
            }
            Some((Token::ControlSymbol(character @ ('{' | '}' | '|')), _)) => {
                let mut name = [0; 4];
                symbols::command(character.encode_utf8(&mut name))
                    .map(|command| command.character)?
            }
            Some((Token::Word(name), _)) if is_delimiter_name(name) => {
                symbols::command(name).map(|command| command.character)?
            }
            _ => {
                self.position = position;
                return None;
            }
        };
        Some(character)
    }
}

/// Appends the argument of a command that only changes the look of its list, such as `\mathbf`.
///
/// One atom without scripts joins the list around it with the range of the command, `range`, and
/// that list settles its class, so `\boldsymbol{+}` stays a bin atom, as amsmath keeps the class of
/// a single symbol. Any other list becomes one ord
/// atom with `range`, as the group that LaTeX's math alphabets make, so a script after it applies
/// to all of it and a style change inside it ends with it. Its classes settle as a list that
/// `closed` says has or has not closed.
fn splice(items: &mut Vec<Item>, list: MathList, closed: bool, range: Range<usize>) {
    let single = matches!(
        list.items.as_slice(),
        [Item { kind: ItemKind::Atom(atom), .. }] if !atom.has_scripts()
    );
    if single {
        items.extend(list.items.into_iter().map(|item| Item {
            range: range.clone(),
            ..item
        }));
        return;
    }
    let mut list = list;
    settle_classes(&mut list, closed);
    push_atom(items, Class::Ord, Nucleus::List(list), range);
}

/// Appends `stack`, an atom whose scripts are labels above and below it, inside an atom of the
/// same class whose own scripts stay free for a script that follows, which then applies to the
/// whole stack.
fn push_stack(items: &mut Vec<Item>, stack: Atom, range: Range<usize>) {
    let class = stack.class;
    let stack = Item {
        kind: ItemKind::Atom(stack),
        range: range.clone(),
    };
    push_atom(
        items,
        class,
        Nucleus::List(MathList { items: vec![stack] }),
        range,
    );
}

/// Appends an atom that shows `character`.
fn push_symbol(items: &mut Vec<Item>, character: char, class: Class, range: Range<usize>) {
    push_atom(
        items,
        class,
        Nucleus::Symbol(Symbol {
            character,
            variant: None,
            negated: false,
        }),
        range,
    );
}

/// Appends an op atom that shows an operator name such as `sin`.
fn push_operator(items: &mut Vec<Item>, name: &str, limits: Limits, range: Range<usize>) {
    let mut list = operator_name(name, &range);
    settle_classes(&mut list, true);
    items.push(Item {
        kind: ItemKind::Atom(Atom {
            class: Class::Op,
            nucleus: Nucleus::Operator(list),
            superscript: None,
            subscript: None,
            limits,
        }),
        range,
    });
}

/// Appends an atom of the given class that shows an operator name, as `\bmod` makes a bin atom.
fn push_operator_class(items: &mut Vec<Item>, name: &str, class: Class, range: Range<usize>) {
    let list = operator_name(name, &range);
    push_atom(items, class, Nucleus::Operator(list), range);
}

/// Returns the list of upright letters that spell an operator name, with a thin space where the
/// name has one, as in `lim sup`.
fn operator_name(name: &str, range: &Range<usize>) -> MathList {
    let spelled = match name {
        "limsup" => "lim sup",
        "liminf" => "lim inf",
        name => name,
    };
    MathList {
        items: spelled
            .chars()
            .map(|character| {
                if character == ' ' {
                    Item {
                        kind: ItemKind::Space(Dimension::mu(3)),
                        range: range.clone(),
                    }
                } else {
                    Item {
                        kind: ItemKind::Atom(Atom {
                            class: Class::Ord,
                            nucleus: Nucleus::Symbol(Symbol {
                                character,
                                variant: Some(Variant::Normal),
                                negated: false,
                            }),
                            superscript: None,
                            subscript: None,
                            limits: Limits::Display,
                        }),
                        range: range.clone(),
                    }
                }
            })
            .collect(),
    }
}

/// Returns the class of a list that holds one atom, or ord for any other list, as amsmath's
/// `\overset` takes the class of its base.
fn single_class(list: &MathList) -> Class {
    match list.items.as_slice() {
        [
            Item {
                kind: ItemKind::Atom(atom),
                ..
            },
        ] => atom.class,
        _ => Class::Ord,
    }
}

/// Returns the limits of an operator name that plain TeX, amsmath or KaTeX defines, or `None`
/// for any other name.
fn operator_limits(name: &str) -> Option<Limits> {
    match name {
        "arccos" | "arcsin" | "arctan" | "arctg" | "arcctg" | "arg" | "ch" | "cos" | "cosec"
        | "cosh" | "cot" | "cotg" | "coth" | "csc" | "ctg" | "cth" | "deg" | "dim" | "exp"
        | "hom" | "ker" | "lg" | "ln" | "log" | "sec" | "sin" | "sinh" | "sh" | "tan" | "tanh"
        | "tg" | "th" => Some(Limits::NoLimits),
        "det" | "gcd" | "inf" | "lim" | "liminf" | "limsup" | "max" | "min" | "Pr" | "sup" => {
            Some(Limits::Display)
        }
        _ => None,
    }
}

/// Returns the class that `\mathord` and its relatives give their argument.
fn explicit_class(name: &str) -> Option<Class> {
    match name {
        "mathord" => Some(Class::Ord),
        "mathop" => Some(Class::Op),
        "mathbin" => Some(Class::Bin),
        "mathrel" => Some(Class::Rel),
        "mathopen" => Some(Class::Open),
        "mathclose" => Some(Class::Close),
        "mathpunct" => Some(Class::Punct),
        "mathinner" => Some(Class::Inner),
        _ => None,
    }
}

/// Returns the alphabet of a math alphabet command such as `\mathbf`.
fn math_alphabet(name: &str) -> Option<Variant> {
    match name {
        "mathrm" | "mathup" => Some(Variant::Normal),
        "mathit" => Some(Variant::Italic),
        "mathbf" => Some(Variant::Bold),
        "mathsf" => Some(Variant::SansSerif),
        "mathtt" => Some(Variant::Monospace),
        "mathcal" | "mathscr" => Some(Variant::Script),
        "mathfrak" => Some(Variant::Fraktur),
        "mathbb" | "Bbb" => Some(Variant::DoubleStruck),
        _ => None,
    }
}

/// Returns the style of a text command such as `\textbf`.
fn text_variant(name: &str) -> Option<Variant> {
    match name {
        "text" | "textrm" | "textup" | "textnormal" | "mbox" | "hbox" => Some(Variant::Normal),
        "textbf" => Some(Variant::Bold),
        "textit" | "emph" => Some(Variant::Italic),
        "textsf" => Some(Variant::SansSerif),
        "texttt" => Some(Variant::Monospace),
        _ => None,
    }
}

/// Returns the character, position and stretchiness of an accent command.
///
/// A wide accent is a combining mark, the character that math fonts give wider variants, and a
/// narrow one is a spacing mark, which keeps its own width beside its base.
fn accent(name: &str) -> Option<(char, Position, bool)> {
    let (character, position, stretchy) = match name {
        "hat" => ('^', Position::Over, false),
        "check" => ('ˇ', Position::Over, false),
        "tilde" => ('~', Position::Over, false),
        "acute" => ('´', Position::Over, false),
        "grave" => ('`', Position::Over, false),
        "dot" => ('˙', Position::Over, false),
        "ddot" => ('¨', Position::Over, false),
        "dddot" => ('\u{20DB}', Position::Over, false),
        "breve" => ('˘', Position::Over, false),
        "bar" => ('¯', Position::Over, false),
        "vec" => ('\u{20D7}', Position::Over, false),
        "mathring" => ('˚', Position::Over, false),
        "widehat" => ('\u{302}', Position::Over, true),
        "widetilde" => ('\u{303}', Position::Over, true),
        "widecheck" => ('\u{30C}', Position::Over, true),
        "overrightarrow" => ('→', Position::Over, true),
        "overleftarrow" => ('←', Position::Over, true),
        "overleftrightarrow" => ('↔', Position::Over, true),
        "Overrightarrow" => ('⇒', Position::Over, true),
        "overrightharpoon" => ('⇀', Position::Over, true),
        "overleftharpoon" => ('↼', Position::Over, true),
        "underrightarrow" => ('→', Position::Under, true),
        "underleftarrow" => ('←', Position::Under, true),
        "underleftrightarrow" => ('↔', Position::Under, true),
        "utilde" => ('\u{330}', Position::Under, true),
        "overbrace" => ('⏞', Position::Over, true),
        "underbrace" => ('⏟', Position::Under, true),
        _ => return None,
    };
    Some((character, position, stretchy))
}

/// Returns the arrow of an extensible arrow command such as `\xrightarrow`.
fn extensible_arrow(name: &str) -> Option<char> {
    Some(match name {
        "xrightarrow" => '→',
        "xleftarrow" => '←',
        "xleftrightarrow" => '↔',
        "xRightarrow" => '⇒',
        "xLeftarrow" => '⇐',
        "xLeftrightarrow" => '⇔',
        "xmapsto" => '↦',
        "xhookrightarrow" => '↪',
        "xhookleftarrow" => '↩',
        "xtwoheadrightarrow" => '↠',
        "xtwoheadleftarrow" => '↞',
        "xrightharpoonup" => '⇀',
        "xrightharpoondown" => '⇁',
        "xleftharpoonup" => '↼',
        "xleftharpoondown" => '↽',
        "xrightleftharpoons" => '⇌',
        "xleftrightharpoons" => '⇋',
        "xlongequal" => '=',
        _ => return None,
    })
}

/// Returns the size and class of a fixed-size delimiter command such as `\bigl`.
fn big_delimiter(name: &str) -> Option<(u8, Class)> {
    let (size, rest) = [("Bigg", 4), ("bigg", 3), ("Big", 2), ("big", 1)]
        .into_iter()
        .find_map(|(prefix, size)| name.strip_prefix(prefix).map(|rest| (size, rest)))?;
    let class = match rest {
        "" => Class::Ord,
        "l" => Class::Open,
        "r" => Class::Close,
        "m" => Class::Rel,
        _ => return None,
    };
    Some((size, class))
}

/// Returns whether a control word names a delimiter that `\left` accepts.
fn is_delimiter_name(name: &str) -> bool {
    matches!(
        name,
        "langle"
            | "rangle"
            | "lbrace"
            | "rbrace"
            | "lbrack"
            | "rbrack"
            | "lparen"
            | "rparen"
            | "vert"
            | "Vert"
            | "lvert"
            | "rvert"
            | "lVert"
            | "rVert"
            | "lfloor"
            | "rfloor"
            | "lceil"
            | "rceil"
            | "lgroup"
            | "rgroup"
            | "lmoustache"
            | "rmoustache"
            | "uparrow"
            | "downarrow"
            | "updownarrow"
            | "Uparrow"
            | "Downarrow"
            | "Updownarrow"
            | "backslash"
            | "arrowvert"
            | "Arrowvert"
            | "bracevert"
            | "ulcorner"
            | "urcorner"
            | "llcorner"
            | "lrcorner"
    )
}

/// Returns whether a character typed directly is a delimiter that `\left` accepts.
fn is_delimiter_character(character: char) -> bool {
    matches!(
        character,
        '⟨' | '⟩'
            | '⌊'
            | '⌋'
            | '⌈'
            | '⌉'
            | '‖'
            | '↑'
            | '↓'
            | '↕'
            | '⇑'
            | '⇓'
            | '⇕'
            | '⟮'
            | '⟯'
    )
}

/// Crosses out `symbol`, with the single character that Unicode gives it crossed out where there
/// is one.
pub(super) fn negate(symbol: &mut Symbol) {
    match negated(symbol.character) {
        Some(character) => symbol.character = character,
        None => symbol.negated = true,
    }
}

/// Returns the single character that Unicode gives `character` crossed out, as the canonical
/// decomposition of that character into `character` and U+0338 records.
fn negated(character: char) -> Option<char> {
    Some(match character {
        '=' => '≠',
        '<' => '≮',
        '>' => '≯',
        '∈' => '∉',
        '∋' => '∌',
        '⊂' => '⊄',
        '⊃' => '⊅',
        '⊆' => '⊈',
        '⊇' => '⊉',
        '≡' => '≢',
        '∼' => '≁',
        '≃' => '≄',
        '≅' => '≇',
        '≈' => '≉',
        '≍' => '≭',
        '≤' => '≰',
        '≥' => '≱',
        '≲' => '≴',
        '≳' => '≵',
        '≶' => '≸',
        '≷' => '≹',
        '≺' => '⊀',
        '≻' => '⊁',
        '≼' => '⋠',
        '≽' => '⋡',
        '⊑' => '⋢',
        '⊒' => '⋣',
        '⊢' => '⊬',
        '⊨' => '⊭',
        '⊩' => '⊮',
        '⊫' => '⊯',
        '⊲' => '⋪',
        '⊳' => '⋫',
        '⊴' => '⋬',
        '⊵' => '⋭',
        '←' => '↚',
        '→' => '↛',
        '↔' => '↮',
        '⇐' => '⇍',
        '⇔' => '⇎',
        '⇒' => '⇏',
        '∃' => '∄',
        '∣' => '∤',
        '∥' => '∦',
        _ => return None,
    })
}
