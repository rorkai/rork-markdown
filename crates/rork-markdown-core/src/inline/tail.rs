//! The state machine that reads what follows the `]` of a link's text, which is a destination
//! and title in parentheses or a link label in brackets.

use crate::definition::{LABEL_LIMIT, PARENTHESES_LIMIT};
use crate::escape::Step;

/// What follows a `]`, read one byte at a time from the byte after the `(` or the `[`.
#[derive(Clone, Debug)]
pub enum Tail {
    Inline(Inline),
    Label(Label),
}

/// A destination and an optional title in parentheses, such as `(/url "title")`.
#[derive(Clone, Debug)]
pub struct Inline {
    state: State,
    /// The destination's bytes as they are in the source.
    pub destination: Vec<u8>,
    /// The title's bytes as they are in the source, without its quotes or parentheses.
    pub title: Vec<u8>,
    /// The line endings in the current run of spaces, tabs and line endings.
    endings: u8,
    /// Whether the byte before was a CR, so that an LF after it ends the same line.
    cr: bool,
    /// The parentheses that a destination without angle brackets holds open.
    depth: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    BeforeDestination,
    Angle { escaped: bool },
    Bare { escaped: bool },
    AfterDestination { spaced: bool },
    Title { close: u8, escaped: bool },
    AfterTitle,
}

/// A link label in brackets, such as `[label]`, after its `[`.
#[derive(Clone, Debug)]
pub struct Label {
    /// The label's bytes as they are in the source.
    pub text: Vec<u8>,
    /// The characters read so far.
    pub characters: usize,
    escaped: bool,
}

/// What a tail needs to arrive before it can end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissingDelimiter {
    /// The `)` that ends the tail.
    Parenthesis,
    /// The byte that ends the title, and then a `)`.
    Title(u8),
    /// The `]` that ends the label.
    Bracket,
}

impl Tail {
    pub fn inline() -> Self {
        Self::Inline(Inline {
            state: State::BeforeDestination,
            destination: Vec::new(),
            title: Vec::new(),
            endings: 0,
            cr: false,
            depth: 0,
        })
    }

    pub fn label() -> Self {
        Self::Label(Label {
            text: Vec::new(),
            characters: 0,
            escaped: false,
        })
    }

    /// Returns the bytes that the tail reserves on the heap.
    pub fn memory(&self) -> usize {
        match self {
            Self::Inline(inline) => inline.destination.capacity() + inline.title.capacity(),
            Self::Label(label) => label.text.capacity(),
        }
    }

    /// Reads one more byte of the tail and returns [`Step::Done`] once the byte ends it.
    pub fn step(&mut self, byte: u8) -> Step {
        match self {
            Self::Inline(inline) => inline.step(byte),
            Self::Label(label) => label.step(byte),
        }
    }

    /// Returns what the tail needs to arrive before it can end.
    pub fn wait(&self) -> MissingDelimiter {
        match self {
            Self::Inline(Inline {
                state: State::Title { close, .. },
                ..
            }) => MissingDelimiter::Title(*close),
            Self::Inline(_) => MissingDelimiter::Parenthesis,
            Self::Label(_) => MissingDelimiter::Bracket,
        }
    }
}

impl Inline {
    fn step(&mut self, byte: u8) -> Step {
        let space = matches!(byte, b' ' | b'\t' | b'\n' | b'\r');
        let control = matches!(byte, 0x00..0x20 | 0x7F);
        let next = match self.state {
            State::BeforeDestination | State::AfterDestination { .. } | State::AfterTitle
                if space =>
            {
                if !self.space(byte) {
                    return Step::Fail;
                }
                match self.state {
                    State::AfterDestination { .. } => State::AfterDestination { spaced: true },
                    state => state,
                }
            }
            State::BeforeDestination | State::AfterDestination { .. } | State::AfterTitle
                if byte == b')' =>
            {
                return Step::Done;
            }
            State::BeforeDestination if byte == b'<' => State::Angle { escaped: false },
            State::BeforeDestination if control => return Step::Fail,
            State::BeforeDestination => {
                self.endings = 0;
                return self.bare(byte);
            }
            State::Angle { escaped } => {
                if matches!(byte, b'\n' | b'\r') || (!escaped && byte == b'<') {
                    return Step::Fail;
                }
                if !escaped && byte == b'>' {
                    self.endings = 0;
                    State::AfterDestination { spaced: false }
                } else {
                    self.destination.push(byte);
                    State::Angle {
                        escaped: !escaped && byte == b'\\',
                    }
                }
            }
            State::Bare { escaped } if escaped && byte.is_ascii_punctuation() => {
                self.destination.push(byte);
                State::Bare { escaped: false }
            }
            State::Bare { .. } if space => {
                if self.depth > 0 {
                    return Step::Fail;
                }
                self.endings = 0;
                self.state = State::AfterDestination { spaced: true };
                return if self.space(byte) {
                    Step::Continue
                } else {
                    Step::Fail
                };
            }
            State::Bare { .. } => return self.bare(byte),
            State::AfterDestination { spaced: true } if matches!(byte, b'"' | b'\'' | b'(') => {
                State::Title {
                    close: if byte == b'(' { b')' } else { byte },
                    escaped: false,
                }
            }
            State::Title { close, escaped } => {
                if !escaped && byte == close {
                    self.endings = 0;
                    State::AfterTitle
                } else if !escaped && close == b')' && byte == b'(' {
                    return Step::Fail;
                } else {
                    self.title.push(byte);
                    State::Title {
                        close,
                        escaped: !escaped && byte == b'\\',
                    }
                }
            }
            _ => return Step::Fail,
        };
        self.state = next;
        Step::Continue
    }

    /// Reads a space, a tab or a byte of a line ending between the parts of the tail, of which
    /// at most one line ending may come between two parts. Returns false past that.
    fn space(&mut self, byte: u8) -> bool {
        let cr = std::mem::replace(&mut self.cr, byte == b'\r');
        match byte {
            b'\r' => self.endings += 1,
            b'\n' if !cr => self.endings += 1,
            _ => {}
        }
        self.endings <= 1
    }

    /// Reads one byte of a destination without angle brackets, which is not a space.
    fn bare(&mut self, byte: u8) -> Step {
        if matches!(byte, 0x00..0x20 | 0x7F) {
            return Step::Fail;
        }
        match byte {
            b'(' => {
                self.depth += 1;
                if self.depth > PARENTHESES_LIMIT {
                    return Step::Fail;
                }
            }
            b')' if self.depth == 0 => return Step::Done,
            b')' => self.depth -= 1,
            _ => {}
        }
        let escaped = matches!(self.state, State::Bare { escaped: true });
        self.destination.push(byte);
        self.state = State::Bare {
            escaped: !escaped && byte == b'\\',
        };
        Step::Continue
    }
}

impl Label {
    fn step(&mut self, byte: u8) -> Step {
        if !self.escaped {
            match byte {
                b']' => return Step::Done,
                b'[' => return Step::Fail,
                _ => {}
            }
        }
        self.characters += usize::from(byte & 0xC0 != 0x80);
        if self.characters > LABEL_LIMIT {
            return Step::Fail;
        }
        self.escaped = !self.escaped && byte == b'\\';
        self.text.push(byte);
        Step::Continue
    }
}
