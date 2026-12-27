//! The state machines that read an autolink or a piece of raw HTML after its `<`.

use crate::escape::Step;

/// A `<` that may start an autolink or a piece of raw HTML.
#[derive(Clone, Copy, Debug)]
pub struct Tag {
    uri: Uri,
    email: Email,
    html: Html,
}

/// What a tag needs to arrive before it can end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissingDelimiter {
    /// A `>`.
    Bracket,
    /// The quote that ends an attribute value, and then a `>`.
    Quote(u8),
    /// The `-->` that ends a comment.
    Comment,
    /// The `]]>` that ends a CDATA section.
    Cdata,
    /// The `?>` that ends a processing instruction.
    Instruction,
}

/// What a tag turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagKind {
    Uri,
    Email,
    Html,
}

/// A URI autolink after its `<`.
#[derive(Clone, Copy, Debug)]
enum Uri {
    Scheme(u8),
    Rest,
    Failed,
}

/// An email autolink after its `<`.
#[derive(Clone, Copy, Debug)]
enum Email {
    Local { any: bool },
    Domain { label: u8, hyphen: bool },
    Failed,
}

/// A piece of raw HTML after its `<`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Html {
    Start,
    OpenName,
    /// Right after a quoted attribute value.
    AfterValue,
    /// Spaces, tabs and line endings after a tag name or an attribute value.
    Space,
    AttributeName,
    AfterAttributeName,
    BeforeValue,
    Unquoted,
    Quoted(u8),
    SelfClosing,
    Slash,
    CloseName,
    CloseSpace,
    Bang,
    BangDash,
    /// The text of a comment. `dashes` counts the dashes that end it so far, and `fresh` holds
    /// while nothing but one dash follows the `<!--`, when `>` ends the comment at once.
    Comment {
        dashes: u8,
        fresh: bool,
    },
    /// The bytes of `CDATA[` that a CDATA section matched so far.
    CdataStart(u8),
    /// The text of a CDATA section, with the number of `]` that end it so far.
    Cdata(u8),
    Declaration,
    /// The text of a processing instruction, with whether a `?` ends it so far.
    Instruction(bool),
    Failed,
}

impl Tag {
    pub fn new() -> Self {
        Self {
            uri: Uri::Scheme(0),
            email: Email::Local { any: false },
            html: Html::Start,
        }
    }

    /// Hands the tag one more byte and returns what it found if the byte completes it.
    pub fn step(&mut self, byte: u8) -> Option<TagKind> {
        let uri = self.uri.step(byte);
        let email = self.email.step(byte);
        let html = self.html.step(byte);
        if uri == Step::Done {
            Some(TagKind::Uri)
        } else if email == Step::Done {
            Some(TagKind::Email)
        } else if html == Step::Done {
            Some(TagKind::Html)
        } else {
            None
        }
    }

    pub fn failed(self) -> bool {
        matches!(self.uri, Uri::Failed)
            && matches!(self.email, Email::Failed)
            && self.html == Html::Failed
    }

    /// Returns what the tag needs to arrive before it can end.
    pub fn wait(self) -> MissingDelimiter {
        if !matches!(self.uri, Uri::Failed) || !matches!(self.email, Email::Failed) {
            return MissingDelimiter::Bracket;
        }
        match self.html {
            Html::Quoted(quote) => MissingDelimiter::Quote(quote),
            Html::Comment { .. } => MissingDelimiter::Comment,
            Html::Cdata(_) => MissingDelimiter::Cdata,
            Html::Instruction(_) => MissingDelimiter::Instruction,
            _ => MissingDelimiter::Bracket,
        }
    }
}

impl Uri {
    fn step(&mut self, byte: u8) -> Step {
        let step = match *self {
            Self::Scheme(length) if byte == b':' && length >= 2 => {
                *self = Self::Rest;
                Step::Continue
            }
            Self::Scheme(0) if byte.is_ascii_alphabetic() => {
                *self = Self::Scheme(1);
                Step::Continue
            }
            Self::Scheme(length)
                if length > 0
                    && length < 32
                    && (byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'.' | b'-')) =>
            {
                *self = Self::Scheme(length + 1);
                Step::Continue
            }
            Self::Rest => match byte {
                b'>' => Step::Done,
                b'<' | b' ' | 0x7f | 0..=0x1f => Step::Fail,
                _ => Step::Continue,
            },
            _ => Step::Fail,
        };
        if step == Step::Fail {
            *self = Self::Failed;
        }
        step
    }
}

impl Email {
    fn step(&mut self, byte: u8) -> Step {
        let next = match *self {
            Self::Local { any: true } if byte == b'@' => Self::Domain {
                label: 0,
                hyphen: false,
            },
            Self::Local { .. }
                if byte.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&byte) =>
            {
                Self::Local { any: true }
            }
            Self::Domain { label, hyphen } => match byte {
                b'>' if label > 0 && !hyphen => return Step::Done,
                b'.' if label > 0 && !hyphen => Self::Domain {
                    label: 0,
                    hyphen: false,
                },
                b'-' if label > 0 && label < 63 => Self::Domain {
                    label: label + 1,
                    hyphen: true,
                },
                _ if byte.is_ascii_alphanumeric() && label < 63 => Self::Domain {
                    label: label + 1,
                    hyphen: false,
                },
                _ => Self::Failed,
            },
            _ => Self::Failed,
        };
        *self = next;
        if matches!(next, Self::Failed) {
            Step::Fail
        } else {
            Step::Continue
        }
    }
}

impl Html {
    fn step(&mut self, byte: u8) -> Step {
        let space = matches!(byte, b' ' | b'\t' | b'\n' | b'\r');
        let name_start = byte.is_ascii_alphabetic() || matches!(byte, b'_' | b':');
        let name = byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-');
        let unquoted = !space && !matches!(byte, b'"' | b'\'' | b'=' | b'<' | b'>' | b'`');
        if byte == b'>' && self.ends_at_bracket() {
            return Step::Done;
        }
        let next = match (*self, byte) {
            (Self::Start, b'/') => Self::Slash,
            (Self::Start, b'!') => Self::Bang,
            (Self::Start, b'?') => Self::Instruction(false),
            (Self::Start, _) if byte.is_ascii_alphabetic() => Self::OpenName,
            (Self::OpenName, _) if byte.is_ascii_alphanumeric() || byte == b'-' => Self::OpenName,
            (Self::OpenName | Self::AfterValue | Self::Unquoted | Self::Space, _) if space => {
                Self::Space
            }
            (
                Self::OpenName
                | Self::AfterValue
                | Self::Space
                | Self::AttributeName
                | Self::AfterAttributeName,
                b'/',
            ) => Self::SelfClosing,
            (Self::Space | Self::AfterAttributeName, _) if name_start => Self::AttributeName,
            (Self::AttributeName, _) if name => Self::AttributeName,
            (Self::AttributeName | Self::AfterAttributeName, _) if space => {
                Self::AfterAttributeName
            }
            (Self::AttributeName | Self::AfterAttributeName, b'=') => Self::BeforeValue,
            (Self::BeforeValue, _) if space => Self::BeforeValue,
            (Self::BeforeValue, b'"' | b'\'') => Self::Quoted(byte),
            (Self::BeforeValue | Self::Unquoted, _) if unquoted => Self::Unquoted,
            (Self::Quoted(quote), _) if byte == quote => Self::AfterValue,
            (Self::Quoted(quote), _) => Self::Quoted(quote),
            (Self::Slash, _) if byte.is_ascii_alphabetic() => Self::CloseName,
            (Self::CloseName, _) if byte.is_ascii_alphanumeric() || byte == b'-' => Self::CloseName,
            (Self::CloseName | Self::CloseSpace, _) if space => Self::CloseSpace,
            (Self::Bang, b'-') => Self::BangDash,
            (Self::Bang, b'[') => Self::CdataStart(0),
            (Self::Bang, _) if byte.is_ascii_alphabetic() => Self::Declaration,
            (Self::BangDash, b'-') => Self::Comment {
                dashes: 0,
                fresh: true,
            },
            (Self::Comment { dashes, fresh }, b'-') => Self::Comment {
                dashes: dashes.saturating_add(1),
                fresh: fresh && dashes == 0,
            },
            (Self::Comment { .. }, _) => Self::Comment {
                dashes: 0,
                fresh: false,
            },
            (Self::CdataStart(matched), _) if b"CDATA["[usize::from(matched)] == byte => {
                if matched == 5 {
                    Self::Cdata(0)
                } else {
                    Self::CdataStart(matched + 1)
                }
            }
            (Self::Cdata(brackets), b']') => Self::Cdata((brackets + 1).min(2)),
            (Self::Cdata(_), _) => Self::Cdata(0),
            (Self::Declaration, _) => Self::Declaration,
            (Self::Instruction(_), _) => Self::Instruction(byte == b'?'),
            _ => Self::Failed,
        };
        *self = next;
        if next == Self::Failed {
            Step::Fail
        } else {
            Step::Continue
        }
    }

    /// Returns whether a `>` completes the piece of HTML.
    fn ends_at_bracket(self) -> bool {
        match self {
            Self::Comment { dashes, fresh } => fresh || dashes >= 2,
            Self::Cdata(brackets) => brackets == 2,
            Self::Instruction(question) => question,
            Self::OpenName
            | Self::AfterValue
            | Self::Space
            | Self::AttributeName
            | Self::AfterAttributeName
            | Self::Unquoted
            | Self::SelfClosing
            | Self::CloseName
            | Self::CloseSpace
            | Self::Declaration => true,
            _ => false,
        }
    }
}
