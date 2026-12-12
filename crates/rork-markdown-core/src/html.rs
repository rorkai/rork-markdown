//! The start and end conditions of the seven kinds of HTML block.

/// The tag names that start an HTML block of kind 1.
const VERBATIM: [&[u8]; 4] = [b"pre", b"script", b"style", b"textarea"];

/// The tag names that start an HTML block of kind 6.
const BLOCK_TAGS: [&[u8]; 62] = [
    b"address",
    b"article",
    b"aside",
    b"base",
    b"basefont",
    b"blockquote",
    b"body",
    b"caption",
    b"center",
    b"col",
    b"colgroup",
    b"dd",
    b"details",
    b"dialog",
    b"dir",
    b"div",
    b"dl",
    b"dt",
    b"fieldset",
    b"figcaption",
    b"figure",
    b"footer",
    b"form",
    b"frame",
    b"frameset",
    b"h1",
    b"h2",
    b"h3",
    b"h4",
    b"h5",
    b"h6",
    b"head",
    b"header",
    b"hr",
    b"html",
    b"iframe",
    b"legend",
    b"li",
    b"link",
    b"main",
    b"menu",
    b"menuitem",
    b"nav",
    b"noframes",
    b"ol",
    b"optgroup",
    b"option",
    b"p",
    b"param",
    b"search",
    b"section",
    b"summary",
    b"table",
    b"tbody",
    b"td",
    b"tfoot",
    b"th",
    b"thead",
    b"title",
    b"tr",
    b"track",
    b"ul",
];

/// What the start of a line says about the HTML block kinds 1 to 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// The line starts an HTML block of this kind.
    Kind(u8),
    /// The line starts none of these kinds.
    No,
    /// More of the line decides.
    More,
}

/// Matches the start conditions of kinds 1 to 6 against a line that begins with `<`.
///
/// `line` holds the line from its `<` up to the bytes read so far, and `complete` says whether the
/// line ends there. The answer looks at most 14 bytes, so a caller may ask again after each byte.
pub fn start(line: &[u8], complete: bool) -> Start {
    let rest = line.get(1..).unwrap_or_default();
    if rest.first() == Some(&b'!') {
        return declaration(&rest[1..], complete);
    }
    if rest.first() == Some(&b'?') {
        return Start::Kind(3);
    }
    let closing = rest.first() == Some(&b'/');
    let name_start = usize::from(closing);
    let name_length = rest[name_start..]
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric())
        .count();
    let name = &rest[name_start..name_start + name_length];
    let after = &rest[name_start + name_length..];
    if after.is_empty() && !complete {
        let could_grow = VERBATIM
            .iter()
            .chain(&BLOCK_TAGS)
            .any(|tag| tag.len() > name.len() && tag[..name.len()].eq_ignore_ascii_case(name));
        let could_end = !name.is_empty() && is_tag(name, closing).is_some();
        return if could_grow || could_end {
            Start::More
        } else {
            Start::No
        };
    }
    match is_tag(name, closing) {
        Some(1) if after.is_empty() || matches!(after[0], b' ' | b'\t' | b'>') => Start::Kind(1),
        Some(6) => match after {
            [] | [b' ' | b'\t' | b'>', ..] | [b'/', b'>', ..] => Start::Kind(6),
            [b'/'] if !complete => Start::More,
            _ => Start::No,
        },
        _ => Start::No,
    }
}

/// Returns the kind that a complete tag name starts, 1 or 6, if it starts one.
fn is_tag(name: &[u8], closing: bool) -> Option<u8> {
    if !closing && VERBATIM.iter().any(|tag| tag.eq_ignore_ascii_case(name)) {
        Some(1)
    } else if BLOCK_TAGS.iter().any(|tag| tag.eq_ignore_ascii_case(name)) {
        Some(6)
    } else {
        None
    }
}

/// Matches kinds 2, 4 and 5 against the bytes after `<!`.
fn declaration(rest: &[u8], complete: bool) -> Start {
    for (pattern, kind) in [(&b"--"[..], 2), (&b"[CDATA["[..], 5)] {
        let length = rest.len().min(pattern.len());
        if rest[..length] == pattern[..length] {
            return if length == pattern.len() {
                Start::Kind(kind)
            } else if complete {
                Start::No
            } else {
                Start::More
            };
        }
    }
    match rest.first() {
        Some(byte) if byte.is_ascii_alphabetic() => Start::Kind(4),
        None if !complete => Start::More,
        _ => Start::No,
    }
}

/// Returns whether a line meets the end condition of an HTML block of kind 1 to 5.
pub fn ends(kind: u8, line: &[u8]) -> bool {
    let contains = |pattern: &[u8]| line.windows(pattern.len()).any(|window| window == pattern);
    match kind {
        1 => line.windows(2).enumerate().any(|(index, window)| {
            window == b"</"
                && VERBATIM.iter().any(|tag| {
                    line.get(index + 2..index + 3 + tag.len())
                        .is_some_and(|rest| {
                            rest[..tag.len()].eq_ignore_ascii_case(tag) && rest[tag.len()] == b'>'
                        })
                })
        }),
        2 => contains(b"-->"),
        3 => contains(b"?>"),
        4 => line.contains(&b'>'),
        5 => contains(b"]]>"),
        _ => false,
    }
}

/// Reads an open or closing tag one byte at a time, for the start condition of kind 7.
///
/// Kind 7 needs the whole tag on the line, followed only by spaces and tabs, so the reader treats
/// the end of the line as the end of its input.
#[derive(Clone, Copy, Debug)]
pub struct Tag {
    state: State,
    closing: bool,
    /// The first bytes of the tag name, enough to tell the names that kind 7 leaves out.
    name: [u8; 9],
    name_length: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Open,
    Slash,
    Name,
    ClosingSpace,
    BeforeAttribute { spaced: bool },
    Attribute,
    AfterAttribute,
    BeforeValue,
    Unquoted,
    Quoted(u8),
    SelfClosing,
    Done,
    Failed,
}

impl Tag {
    /// Starts reading after the `<`.
    pub fn new() -> Self {
        Self {
            state: State::Open,
            closing: false,
            name: [0; 9],
            name_length: 0,
        }
    }

    /// Reads one more byte of the line and returns whether the line can still start kind 7.
    pub fn step(&mut self, byte: u8) -> bool {
        let space = matches!(byte, b' ' | b'\t');
        self.state = match self.state {
            State::Open if byte == b'/' => {
                self.closing = true;
                State::Slash
            }
            State::Open | State::Slash if byte.is_ascii_alphabetic() => {
                self.push_name(byte);
                State::Name
            }
            State::Name if byte.is_ascii_alphanumeric() || byte == b'-' => {
                self.push_name(byte);
                State::Name
            }
            State::Name if self.closing && space => State::ClosingSpace,
            State::Name | State::ClosingSpace if self.closing && byte == b'>' => State::Done,
            State::ClosingSpace if space => State::ClosingSpace,
            State::Name | State::Unquoted if space => State::BeforeAttribute { spaced: true },
            State::Name
            | State::BeforeAttribute { .. }
            | State::Attribute
            | State::AfterAttribute
            | State::Unquoted
                if byte == b'>' =>
            {
                State::Done
            }
            State::Name
            | State::BeforeAttribute { .. }
            | State::Attribute
            | State::AfterAttribute
                if !self.closing && byte == b'/' =>
            {
                State::SelfClosing
            }
            State::BeforeAttribute { .. } if space => State::BeforeAttribute { spaced: true },
            State::BeforeAttribute { spaced: true } | State::AfterAttribute
                if byte.is_ascii_alphabetic() || matches!(byte, b'_' | b':') =>
            {
                State::Attribute
            }
            State::Attribute
                if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-') =>
            {
                State::Attribute
            }
            State::Attribute | State::AfterAttribute if space => State::AfterAttribute,
            State::Attribute | State::AfterAttribute if byte == b'=' => State::BeforeValue,
            State::BeforeValue if space => State::BeforeValue,
            State::BeforeValue if matches!(byte, b'"' | b'\'') => State::Quoted(byte),
            State::BeforeValue | State::Unquoted
                if !matches!(byte, b'"' | b'\'' | b'=' | b'<' | b'>' | b'`') =>
            {
                State::Unquoted
            }
            State::Quoted(quote) if byte == quote => State::BeforeAttribute { spaced: false },
            State::Quoted(quote) => State::Quoted(quote),
            State::SelfClosing if byte == b'>' => State::Done,
            State::Done if space => State::Done,
            _ => State::Failed,
        };
        self.state != State::Failed
    }

    /// Returns whether the line read so far starts an HTML block of kind 7 if it ends here.
    pub fn starts_block(&self) -> bool {
        let name = &self.name[..self.name_length];
        self.state == State::Done
            && (self.closing || !VERBATIM.iter().any(|tag| tag.eq_ignore_ascii_case(name)))
    }

    fn push_name(&mut self, byte: u8) {
        if let Some(slot) = self.name.get_mut(self.name_length) {
            *slot = byte;
        }
        self.name_length = (self.name_length + 1).min(self.name.len());
    }
}
