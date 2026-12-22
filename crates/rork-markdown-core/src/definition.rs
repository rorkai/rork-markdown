//! Finds the link reference definitions at the start of a paragraph while its text streams in.
//!
//! A paragraph's text is read once, one byte at a time, with the line endings between its lines
//! given separately. The reader never goes back over its input, so the work for a paragraph grows
//! with its length even when a long title fails at its end.

/// The most characters that a link label may hold between its brackets.
pub const LABEL_LIMIT: usize = 999;

/// The deepest nesting of parentheses that a link destination may hold.
pub const PARENTHESES_LIMIT: u32 = 32;

/// Reads the text of one paragraph and counts the lines that its definitions hold.
///
/// A definition always ends at the end of a line, so the reader counts in lines. Once it fails,
/// every line from [`defined`](Self::defined) on is text, and it reads nothing more.
#[derive(Clone, Copy, Debug)]
pub struct Definitions {
    state: State,
    /// The index of the line being read, counted from the paragraph's first line.
    line: usize,
    /// The number of lines that complete definitions hold.
    defined: usize,
    /// The number of lines that the current definition holds without a title, while it reads a
    /// title that starts on a later line and could still fail.
    fallback: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Start,
    Label {
        length: usize,
        /// The spaces and tabs at the end of the label so far, which do not show yet.
        spaces: u16,
        escaped: bool,
        blank: bool,
    },
    Colon {
        length: usize,
    },
    BeforeDestination {
        broken: bool,
    },
    Angle {
        escaped: bool,
    },
    Bare {
        depth: u32,
        escaped: bool,
    },
    AfterDestination {
        spaced: bool,
    },
    NextLine,
    Title {
        close: u8,
        escaped: bool,
    },
    AfterTitle,
    Done,
}

impl Definitions {
    /// Starts reading at the first line of a paragraph.
    pub fn new() -> Self {
        Self {
            state: State::Start,
            line: 0,
            defined: 0,
            fallback: None,
        }
    }

    /// Returns whether the reader has stopped, so that the lines from
    /// [`defined`](Self::defined) on are text.
    pub fn is_done(&self) -> bool {
        self.state == State::Done
    }

    /// Returns whether the text so far ends inside a label that holds more than `most` characters,
    /// or right after its `]`, where only a `:` can still make it a definition.
    ///
    /// Spaces and tabs that end the text do not count, because they do not show yet.
    pub fn ends_in_label_past(&self, most: usize) -> bool {
        match self.state {
            State::Label { length, spaces, .. } => length - usize::from(spaces) > most,
            State::Colon { length } => length > most,
            _ => false,
        }
    }

    /// Returns the number of lines from the paragraph's start that complete definitions hold.
    pub fn defined(&self) -> usize {
        self.defined
    }

    /// Reads more of the current line, without its leading spaces and tabs.
    pub fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if self.state == State::Done {
                return;
            }
            self.step(byte);
        }
    }

    /// Reads the line ending between the current line and the next one.
    pub fn line_break(&mut self) {
        self.state = match self.state {
            State::Label { length, blank, .. } if length < LABEL_LIMIT => State::Label {
                length: length + 1,
                spaces: 0,
                escaped: false,
                blank,
            },
            State::BeforeDestination { broken: false } => State::BeforeDestination { broken: true },
            State::Bare { depth: 0, .. } | State::AfterDestination { .. } => {
                self.fallback = Some(self.line + 1);
                State::NextLine
            }
            State::Title { close, .. } => State::Title {
                close,
                escaped: false,
            },
            State::AfterTitle => {
                self.defined = self.line + 1;
                State::Start
            }
            State::Done => State::Done,
            _ => self.fail(),
        };
        self.line += 1;
    }

    /// Ends the paragraph's text, which settles the definition that the reader is in.
    pub fn finish(&mut self) {
        match self.state {
            State::Bare { depth: 0, .. } | State::AfterDestination { .. } | State::AfterTitle => {
                self.defined = self.line + 1;
            }
            State::NextLine => self.defined = self.fallback.unwrap_or(self.defined),
            State::Start | State::Done => {}
            _ => {
                self.fail();
            }
        }
        self.fallback = None;
        self.state = State::Done;
    }

    /// Reads one byte of a line.
    ///
    /// A NUL reads as U+FFFD, as the Markdown spec asks, so it is not a control character here.
    fn step(&mut self, byte: u8) {
        let space = matches!(byte, b' ' | b'\t');
        let control = matches!(byte, 0x01..0x20 | 0x7F);
        self.state = match self.state {
            State::Start if byte == b'[' => State::Label {
                length: 0,
                spaces: 0,
                escaped: false,
                blank: true,
            },
            State::Label {
                length,
                spaces,
                escaped,
                blank,
            } => {
                let next = length + usize::from(byte & 0xC0 != 0x80);
                if !escaped && byte == b']' {
                    if blank {
                        self.fail()
                    } else {
                        State::Colon { length }
                    }
                } else if next > LABEL_LIMIT || (!escaped && byte == b'[') {
                    self.fail()
                } else {
                    State::Label {
                        length: next,
                        spaces: if space { spaces + 1 } else { 0 },
                        escaped: !escaped && byte == b'\\',
                        blank: blank && space,
                    }
                }
            }
            State::Colon { .. } if byte == b':' => State::BeforeDestination { broken: false },
            State::BeforeDestination { broken } if space => State::BeforeDestination { broken },
            State::BeforeDestination { .. } if byte == b'<' => State::Angle { escaped: false },
            State::BeforeDestination { .. } if !control => self.bare(0, byte),
            State::Angle { escaped: true } => State::Angle { escaped: false },
            State::Angle { escaped: false } => match byte {
                b'>' => State::AfterDestination { spaced: false },
                b'<' => self.fail(),
                _ => State::Angle {
                    escaped: byte == b'\\',
                },
            },
            State::Bare { depth, escaped } => {
                if escaped && byte.is_ascii_punctuation() {
                    State::Bare {
                        depth,
                        escaped: false,
                    }
                } else if space && depth == 0 {
                    State::AfterDestination { spaced: true }
                } else if space || control {
                    self.fail()
                } else {
                    self.bare(depth, byte)
                }
            }
            State::AfterDestination { .. } if space => State::AfterDestination { spaced: true },
            State::AfterDestination { spaced: true } if matches!(byte, b'"' | b'\'' | b'(') => {
                title(byte)
            }
            State::NextLine if matches!(byte, b'"' | b'\'' | b'(') => title(byte),
            State::NextLine => {
                self.defined = self.fallback.take().unwrap_or(self.defined);
                self.state = State::Start;
                return self.step(byte);
            }
            State::Title { close, escaped } => {
                if escaped {
                    State::Title {
                        close,
                        escaped: false,
                    }
                } else if byte == close {
                    State::AfterTitle
                } else if close == b')' && byte == b'(' {
                    self.fail()
                } else {
                    State::Title {
                        close,
                        escaped: byte == b'\\',
                    }
                }
            }
            State::AfterTitle if space => State::AfterTitle,
            State::Done => State::Done,
            _ => self.fail(),
        };
    }

    /// Reads one byte of a destination that is not in angle brackets, which is neither a space
    /// nor a control character.
    fn bare(&mut self, depth: u32, byte: u8) -> State {
        match byte {
            b'(' if depth < PARENTHESES_LIMIT => State::Bare {
                depth: depth + 1,
                escaped: false,
            },
            b')' if depth > 0 => State::Bare {
                depth: depth - 1,
                escaped: false,
            },
            b'(' | b')' => self.fail(),
            _ => State::Bare {
                depth,
                escaped: byte == b'\\',
            },
        }
    }

    /// Stops reading and returns the state that says so.
    ///
    /// A definition whose title fails still stands without the title when a line ending comes
    /// between its destination and the title.
    fn fail(&mut self) -> State {
        if let Some(lines) = self.fallback.take() {
            self.defined = lines;
        }
        State::Done
    }
}

fn title(open: u8) -> State {
    State::Title {
        close: if open == b'(' { b')' } else { open },
        escaped: false,
    }
}
