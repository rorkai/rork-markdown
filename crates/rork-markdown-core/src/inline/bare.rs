//! Finds the URLs and email addresses that `GitHub` Flavored Markdown links without angle
//! brackets, as comrak 1.4.0 reads them (2026-12-13).
//!
//! A URL starts with `www.`, or with `http://`, `https://` or `ftp://` in any case, and runs up
//! to the next space, tab or `<`. A `www.` counts at the start of a line or after a space, a tab
//! or one of `*_~(`, and a scheme counts when no ASCII letter comes right before it. Trailing
//! punctuation then leaves the URL, and so do a `)` without a `(` to match it inside the URL and
//! a trailing character reference such as `&amp;`. What is left must hold a valid domain right
//! after the prefix. A character reference inside a URL shows as the text it stands for, in its
//! destination and in its text, as it does in a URI autolink. comrak 1.4.0 keeps such a reference
//! as written in both (2026-12-14).
//!
//! An email address is a local part made of ASCII letters, digits and the characters `.+-_`,
//! then an `@` and a domain. It may start with `mailto:` or `xmpp:`, and an `xmpp:` address may
//! end in a resource after a `/`. An address ends where a character reference starts.
//!
//! An address never links when what shows next to it would seem to continue it, because a tap would
//! then write to someone other than the address the reader sees. Before the address, an escape or a
//! character reference that shows a character of a mailbox name does that, and so does a code span
//! that shows one last, or any link or autolink. So does a run of delimiters after such a
//! character, whether or not the run shows, and a run of `_` that may still show. A character that
//! a mailbox name may hold but a local part may not, such as the `'` in `o'brien@example.com`, does
//! it when more such text comes before it.
//!
//! After the domain, an escape or a reference that shows more of a domain does it, and so does a
//! letter or a digit after a run of delimiters, which may show nothing. A `` ` ``, a `[` or a `![`
//! there does it too, because the code span, link or image it may start can show more of a domain,
//! or show nothing and let the text after it run into the domain. After a single ASCII period, a
//! letter or a digit of any script does it, as the next label of an international domain would. A
//! full stop outside ASCII that separates such labels, such as U+FF0E, does it before an ASCII
//! letter or digit. A letter outside ASCII that has case, a digit outside ASCII, a combining mark
//! or a character that shows nothing, such as a zero-width joiner, does it on either side. comrak
//! 1.4.0 also links no address next to a reference that shows such a character (2026-12-13).

use crate::characters;
use crate::escape::{Reference, Step};

/// What the bytes at the start of a URL say about its prefix.
enum Prefix {
    /// The bytes cannot start a URL.
    No,
    /// The bytes that arrived so far start a prefix, which needs more of them.
    More,
    /// `www.`, which the domain includes.
    Www,
    /// A scheme and `://`, of the given length.
    Scheme(usize),
}

/// The schemes that a URL may start with, followed by `://`.
const SCHEMES: [&[u8]; 3] = [b"http://", b"https://", b"ftp://"];

/// The most bytes at the end of an unfinished address that are searched for delimiters.
const SUFFIX_LIMIT: usize = 8;

/// A URL that starts at the cursor, read up to `at`.
#[derive(Clone, Copy, Debug)]
pub struct Url {
    at: usize,
    phase: Phase,
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    Prefix,
    /// The domain starts at `start`, which is the start of the URL for `www.`.
    Domain {
        start: usize,
        www: bool,
    },
    /// The domain has ended, and the bytes after it decide where the URL ends.
    After {
        domain: Domain,
        /// How many more `)` than `(` the URL holds so far.
        excess: isize,
        /// Whether the domain is valid as it is. An invalid one can still turn valid when
        /// trailing punctuation reaches back into it, so the bytes after it are read only while
        /// they could all leave the URL.
        valid: bool,
        /// The letters after a `&` while the bytes after an invalid domain might end in a
        /// character reference.
        letters: Option<usize>,
    },
}

/// The domain of a URL, by byte offsets.
#[derive(Clone, Copy, Debug)]
struct Domain {
    start: usize,
    end: usize,
    www: bool,
}

/// What reading a URL led to.
pub enum Read {
    Wait(Url),
    /// The bytes do not make a URL. A `www.` URL whose domain ends at `dead` fails for every
    /// `www.` that starts inside that domain too.
    Fail {
        dead: Option<usize>,
    },
    /// A URL ends at `end`, and `www` tells whether its destination needs `http://` in front.
    Found {
        end: usize,
        www: bool,
    },
}

impl Url {
    pub fn new(start: usize) -> Self {
        Self {
            at: start,
            phase: Phase::Prefix,
        }
    }

    /// Reads on in a URL that starts at `start` in a line whose content that arrived ends at
    /// `limit`, and `closed` tells whether more of it can arrive.
    pub fn read(mut self, bytes: &[u8], start: usize, limit: usize, closed: bool) -> Read {
        loop {
            match self.phase {
                Phase::Prefix => match prefix(&bytes[start..limit]) {
                    Prefix::No => return Read::Fail { dead: None },
                    Prefix::More if closed => return Read::Fail { dead: None },
                    Prefix::More => return Read::Wait(self),
                    Prefix::Www => {
                        self.at = start + 4;
                        self.phase = Phase::Domain { start, www: true };
                    }
                    Prefix::Scheme(length) => {
                        self.at = start + length;
                        self.phase = Phase::Domain {
                            start: start + length,
                            www: false,
                        };
                    }
                },
                Phase::Domain { start: first, www } => {
                    while self.at < limit && domain_byte(bytes[self.at]) {
                        self.at += 1;
                    }
                    if self.at == limit && !closed {
                        return Read::Wait(self);
                    }
                    let domain = Domain {
                        start: first,
                        end: self.at,
                        www,
                    };
                    self.phase = Phase::After {
                        domain,
                        excess: 0,
                        valid: valid_domain(&bytes[first..self.at], www),
                        letters: None,
                    };
                }
                Phase::After {
                    domain,
                    mut excess,
                    valid,
                    mut letters,
                } => {
                    let fail = Read::Fail {
                        dead: domain.www.then_some(domain.end),
                    };
                    while self.at < limit && !ends_url(bytes[self.at]) {
                        let byte = bytes[self.at];
                        match byte {
                            b'(' => excess -= 1,
                            b')' => excess += 1,
                            _ => {}
                        }
                        if !valid {
                            letters = match (letters, byte) {
                                (Some(count), byte) if byte.is_ascii_alphabetic() => {
                                    Some(count + 1)
                                }
                                (Some(count), b';') if count > 0 => None,
                                (None, b'&') => Some(0),
                                (None, byte) if trailing(byte) || matches!(byte, b';' | b')') => {
                                    None
                                }
                                _ => return fail,
                            };
                        }
                        self.at += 1;
                    }
                    if self.at == limit && !closed {
                        self.phase = Phase::After {
                            domain,
                            excess,
                            valid,
                            letters,
                        };
                        return Read::Wait(self);
                    }
                    let end = trim(bytes, start, self.at, excess);
                    let kept = domain.end.min(end).max(domain.start);
                    return if end > domain.end && valid
                        || end <= domain.end && valid_domain(&bytes[domain.start..kept], domain.www)
                    {
                        Read::Found {
                            end,
                            www: domain.www,
                        }
                    } else {
                        fail
                    };
                }
            }
        }
    }
}

/// An email address whose `@` is at the cursor, read up to `at`.
#[derive(Clone, Copy, Debug)]
pub struct Email {
    /// Where the address starts, at its local part or at its `mailto:` or `xmpp:`.
    pub start: usize,
    /// Whether the address starts with `mailto:` or `xmpp:`, so that its text is its
    /// destination.
    pub prefixed: bool,
    xmpp: bool,
    at: usize,
    /// Where the resource of an `xmpp:` address starts, once the `/` before it arrived.
    resource: Option<usize>,
    /// The run of `_` at `at` and the `~` after it, as far as they were read, so that a run that
    /// arrives in many chunks is read once.
    run: Option<RunRead>,
    /// The length of the run of `_` that ended the domain because it closes emphasis.
    closer: Option<usize>,
    /// What came right after the domain, as far as it was read, so that a long stretch of it
    /// that arrives in many chunks is read once.
    gap: Gap,
    /// The URL that starts at `at` inside the domain, while it waits for the bytes that decide
    /// it.
    pub url: Option<Url>,
}

/// What reading an email address led to.
pub enum Mail {
    Wait(Email),
    Fail,
    /// The address ends at `end`. `closer` is the length of the run of `_` that ended its domain
    /// because the run closes emphasis, if one did.
    Found {
        end: usize,
        closer: Option<usize>,
    },
    /// The run of `_` from `at` to `end` inside the domain ends the domain when it closes
    /// emphasis that opened before the address. Any `~` right after the run end at `after`, and
    /// the run waits for more bytes when `after` is where the content that arrived ends.
    Run {
        email: Email,
        at: usize,
        end: usize,
        after: usize,
    },
    /// A URL may start at `at` inside the domain, and the domain ends there when it does.
    Url {
        email: Email,
        at: usize,
    },
}

impl Email {
    /// Starts an address whose `@` is at `at`, or returns `None` when the text before it holds
    /// no local part. `text` is where the stretch of the line that an address may start in
    /// begins, and `first` is where the line starts.
    ///
    /// A `mailto:` or `xmpp:` counts when no ASCII letter comes right before it. The address then
    /// also takes the characters of a local part right before it, as comrak 1.4.0 does
    /// (2026-12-13), so `1mailto:a@b.c` is one address.
    ///
    /// `shown` is the end of the latest construct that may show a character of a mailbox name,
    /// which joins an address to it as text before it would.
    pub fn new(bytes: &[u8], text: usize, first: usize, at: usize, shown: usize) -> Option<Self> {
        let mut local = at;
        while local > text && local_byte(bytes[local - 1]) {
            local -= 1;
        }
        let prefix = [(&b"mailto:"[..], false), (&b"xmpp:"[..], true)]
            .into_iter()
            .find(|(prefix, _)| {
                local >= text + prefix.len()
                    && bytes[local - prefix.len()..local] == **prefix
                    && (local - prefix.len() == first
                        || !bytes[local - prefix.len() - 1].is_ascii_alphabetic())
            });
        if prefix.is_none() && local == at {
            return None;
        }
        let mut start = prefix.map_or(local, |(prefix, _)| local - prefix.len());
        while prefix.is_some() && start > text && local_byte(bytes[start - 1]) {
            start -= 1;
        }
        if character_before(bytes, start).is_some_and(joins) || joined(bytes, text, start, shown) {
            return None;
        }
        Some(Self {
            start,
            prefixed: prefix.is_some(),
            xmpp: prefix.is_some_and(|(_, xmpp)| xmpp),
            at: at + 1,
            resource: None,
            run: None,
            closer: None,
            gap: Gap::default(),
            url: None,
        })
    }

    /// Reads on in an address whose `@` is at `at`, in a line whose content that arrived ends at
    /// `limit`, and `closed` tells whether more of it can arrive.
    ///
    /// comrak 1.4.0 links URLs before it looks for email addresses in the text left between them
    /// (2026-12-13). So a URL that starts inside the domain ends the domain, and so does a run of
    /// `_` that closes emphasis around the address. [`Mail::Run`] and [`Mail::Url`] hand such a
    /// place back to the caller, and `ends` gives the caller's answer for the place at `self.at`
    /// once it has one.
    pub fn read(
        mut self,
        bytes: &[u8],
        at: usize,
        limit: usize,
        closed: bool,
        ends: Option<bool>,
    ) -> Mail {
        if let Some(first) = self.resource {
            return self.resource(bytes, first, limit, closed);
        }
        let mut ends = ends;
        while self.closer.is_none() && self.at < limit && email_domain_byte(bytes[self.at]) {
            let byte = bytes[self.at];
            if byte == b'.' {
                match bytes.get(self.at + 1).filter(|_| self.at + 1 < limit) {
                    Some(next) if next.is_ascii_alphanumeric() => {
                        self.at += 1;
                        continue;
                    }
                    None if !closed => return Mail::Wait(self),
                    _ => break,
                }
            }
            let run = byte == b'_';
            if !run && !starts(bytes, self.at, at, limit) {
                self.at += 1;
                continue;
            }
            match ends.take() {
                Some(true) => {
                    if run {
                        self.closer = self
                            .run
                            .filter(|read| read.at == self.at)
                            .map(|read| read.end - read.at);
                    }
                    break;
                }
                Some(false) if run => {
                    while self.at < limit && bytes[self.at] == b'_' {
                        self.at += 1;
                    }
                }
                Some(false) => self.at += 1,
                None if run => {
                    let (mut end, mut after) = match self.run {
                        Some(run) if run.at == self.at => (run.end, run.after),
                        _ => (self.at, self.at),
                    };
                    if end == after {
                        while end < limit && bytes[end] == b'_' {
                            end += 1;
                        }
                        after = end;
                    }
                    while after < limit && bytes[after] == b'~' {
                        after += 1;
                    }
                    self.run = Some(RunRead {
                        at: self.at,
                        end,
                        after,
                    });
                    return Mail::Run {
                        email: self,
                        at: self.at,
                        end,
                        after,
                    };
                }
                None => {
                    return Mail::Url {
                        email: self,
                        at: self.at,
                    };
                }
            }
        }
        if self.at == limit && !closed {
            return Mail::Wait(self);
        }
        let end = self.at;
        if end < limit && bytes[end] == b'@' {
            return Mail::Fail;
        }
        match self.continued(bytes, end, limit, closed) {
            None => return Mail::Wait(self),
            Some(true) => return Mail::Fail,
            Some(false) => {}
        }
        let domain = &bytes[at + 1..end];
        if !domain.contains(&b'.') || !domain.last().is_some_and(u8::is_ascii_alphabetic) {
            return Mail::Fail;
        }
        if self.xmpp && end < limit && bytes[end] == b'/' {
            self.resource = Some(end + 1);
            self.at = end + 1;
            return self.resource(bytes, end + 1, limit, closed);
        }
        Mail::Found {
            end,
            closer: self.closer,
        }
    }

    /// Returns whether what shows after the domain that ends at `end` seems to continue it, or
    /// `None` while the bytes that decide it can still arrive.
    ///
    /// The check reads past the periods, the delimiters and the escaped `.`, `-` and `_` right
    /// after the domain. A delimiter may show nothing and an escape shows punctuation that a
    /// domain may hold, so after either a letter, a digit, `-` or `@` continues the domain unless
    /// two periods come before it, as in an ellipsis. A full stop outside ASCII that separates
    /// the labels of an international domain counts as a period, and an ASCII letter or digit
    /// after it continues the domain too. A letter of a script without case does not, because
    /// such a full stop also ends a sentence in that script. A `` ` ``, a `[` or a `![` among
    /// them continues the domain whatever follows, because the code span, link or image it may
    /// start can show anything, even nothing. An escaped `@` continues it too, and so does
    /// whatever passes [`shows_address`].
    fn continued(&mut self, bytes: &[u8], end: usize, limit: usize, closed: bool) -> Option<bool> {
        let undecided = if closed { Some(false) } else { None };
        let gap = &mut self.gap;
        let mut at = gap.after.max(end);
        while at < limit {
            match bytes[at] {
                b'.' => gap.periods = gap.periods.saturating_add(1).min(2),
                0xE3 | 0xEF if separator(bytes, at, limit) => {
                    gap.periods = gap.periods.saturating_add(1).min(2);
                    gap.wide = true;
                    at += 2;
                }
                b'_' | b'*' | b'~' => gap.hides = true,
                b'`' | b'[' => return Some(true),
                b'!' => match bytes.get(at + 1).filter(|_| at + 1 < limit) {
                    Some(b'[') => return Some(true),
                    _ => break,
                },
                b'\\' => match bytes.get(at + 1).filter(|_| at + 1 < limit) {
                    None => break,
                    Some(b'@') => return Some(true),
                    Some(&escaped @ (b'.' | b'-' | b'_')) => {
                        if escaped == b'.' {
                            gap.periods = gap.periods.saturating_add(1).min(2);
                        }
                        gap.hides = true;
                        at += 1;
                    }
                    Some(_) => return Some(false),
                },
                _ => break,
            }
            at += 1;
        }
        gap.after = at;
        if at == limit || matches!(bytes[at], b'\\' | b'!') && at + 1 == limit {
            return undecided;
        }
        let byte = bytes[at];
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'@') {
            return Some((gap.hides || gap.wide) && gap.periods < 2);
        }
        shows_address(bytes, at, limit, closed, gap.periods == 1 && !gap.wide)
    }

    /// Reads the resource of an `xmpp:` address, which starts at `first`.
    fn resource(mut self, bytes: &[u8], first: usize, limit: usize, closed: bool) -> Mail {
        while self.at < limit
            && (bytes[self.at].is_ascii_alphanumeric()
                || matches!(bytes[self.at], b'.' | b'-' | b'_' | b'/'))
        {
            self.at += 1;
        }
        if self.at == limit && !closed {
            return Mail::Wait(self);
        }
        if self.at < limit && bytes[self.at] == b'@' {
            return Mail::Fail;
        }
        let mut end = self.at;
        while end > first && bytes[end - 1] == b'.' {
            end -= 1;
        }
        if end == first || bytes[end - 1] == b'/' {
            return Mail::Fail;
        }
        Mail::Found {
            end,
            closer: self.closer,
        }
    }
}

/// Returns whether what shows from `at` starts with a character reference that shows a
/// character of an address, or with a character that [`joins`] the letters before it. Returns
/// `None` while the bytes that decide it can still arrive.
///
/// `label` tells whether a single period comes right before `at`, so that a letter or a digit of
/// any script, shown directly or by a reference, would read as the next label of the domain.
fn shows_address(bytes: &[u8], at: usize, limit: usize, closed: bool, label: bool) -> Option<bool> {
    let undecided = || if closed { Some(false) } else { None };
    if at == limit {
        return undecided();
    }
    match bytes[at] {
        b'&' => {
            let mut state = Reference::Start;
            let mut next = at + 1;
            loop {
                if next == limit {
                    return undecided();
                }
                match state.step(bytes[next]) {
                    Step::Continue => next += 1,
                    Step::Fail => return Some(false),
                    Step::Done => break,
                }
            }
            let mut buffer = [0; 4];
            let shown = std::str::from_utf8(&bytes[at + 1..next])
                .ok()
                .and_then(|name| state.text(name, &mut buffer))
                .and_then(|shown| shown.chars().next());
            Some(shown.is_some_and(|character| {
                character.is_ascii_alphanumeric()
                    || matches!(
                        character,
                        '.' | '-' | '_' | '@' | '+' | '\u{3002}' | '\u{FF0E}' | '\u{FF61}'
                    )
                    || joins(character)
                    || label && character.is_alphanumeric()
            }))
        }
        byte if !byte.is_ascii() => Some(
            character_at(bytes, at, limit)
                .is_some_and(|character| joins(character) || label && character.is_alphanumeric()),
        ),
        _ => Some(false),
    }
}

/// Returns whether a character outside ASCII reads as part of the letters next to it, so that
/// an address that ends or starts beside it would seem longer than its link. A letter that has
/// case does, as `é` and `ǅ` do, and so does a digit or another number, a combining mark, a
/// variation selector or a character that shows nothing, such as a zero-width joiner. A letter of
/// a script without case, such as Chinese, does not, because text in such a script often runs
/// into an address without a space.
pub fn joins(character: char) -> bool {
    !character.is_ascii()
        && (character.is_lowercase()
            || character.is_uppercase()
            || characters::is_word_part(character))
}

/// Returns the character that ends right before `at`, in bytes that hold UTF-8.
pub fn character_before(bytes: &[u8], at: usize) -> Option<char> {
    let mut start = at.checked_sub(1)?;
    while start > 0 && at - start < 4 && bytes[start] & 0xC0 == 0x80 {
        start -= 1;
    }
    std::str::from_utf8(&bytes[start..at]).ok()?.chars().next()
}

/// Returns the character that starts at `at`, in bytes that hold UTF-8 up to `limit`.
fn character_at(bytes: &[u8], at: usize, limit: usize) -> Option<char> {
    let slice = &bytes[at..limit.min(at + 4)];
    let valid = match std::str::from_utf8(slice) {
        Ok(text) => text,
        Err(error) => std::str::from_utf8(&slice[..error.valid_up_to()]).ok()?,
    };
    valid.chars().next()
}

/// The periods, delimiters and escaped punctuation right after the domain of an email address.
#[derive(Clone, Copy, Debug, Default)]
struct Gap {
    /// Where the bytes that were not read yet start.
    after: usize,
    /// How many periods it shows, up to 2.
    periods: u8,
    /// Whether it holds a delimiter, which may show nothing, or an escape, which shows
    /// punctuation that a domain may hold.
    hides: bool,
    /// Whether one of its periods is a full stop outside ASCII that separates the labels of an
    /// international domain.
    wide: bool,
}

/// Returns whether a full stop outside ASCII that separates the labels of an international
/// domain starts at `at`. That is U+3002, U+FF0E or U+FF61.
fn separator(bytes: &[u8], at: usize, limit: usize) -> bool {
    matches!(
        bytes.get(at..at + 3).filter(|_| at + 3 <= limit),
        Some([0xE3, 0x80, 0x82] | [0xEF, 0xBC, 0x8E] | [0xEF, 0xBD, 0xA1])
    )
}

/// A run of `_` in the domain of an email address that starts at `at`, read up to `end`, with
/// the `~` after it read up to `after`.
#[derive(Clone, Copy, Debug)]
struct RunRead {
    at: usize,
    end: usize,
    after: usize,
}

/// Returns whether the byte at `at` may start a URL or an email address, judged by the byte
/// before it and the bytes after it that arrived, when the line starts at `first` and its
/// content that arrived ends at `limit`.
#[inline]
pub fn starts(bytes: &[u8], at: usize, first: usize, limit: usize) -> bool {
    let before = (at > first).then(|| bytes[at - 1]);
    let next = |offset: usize, wanted: u8| {
        bytes
            .get(at + offset)
            .filter(|_| at + offset < limit)
            .is_none_or(|byte| byte.eq_ignore_ascii_case(&wanted))
    };
    match bytes[at] {
        b'w' => {
            before.is_none_or(|byte| matches!(byte, b' ' | b'\t' | b'*' | b'_' | b'~' | b'('))
                && next(1, b'w')
                && next(2, b'w')
                && next(3, b'.')
        }
        b'h' | b'H' | b'f' | b'F' => {
            before.is_none_or(|byte| !byte.is_ascii_alphabetic()) && next(1, b't')
        }
        b'@' => true,
        _ => false,
    }
}

/// Reads the prefix of a URL from the bytes that arrived.
fn prefix(bytes: &[u8]) -> Prefix {
    if bytes.first() == Some(&b'w') {
        let length = bytes.len().min(4);
        return if bytes[..length] != b"www."[..length] {
            Prefix::No
        } else if length < 4 {
            Prefix::More
        } else {
            Prefix::Www
        };
    }
    let mut more = false;
    for scheme in SCHEMES {
        let length = bytes.len().min(scheme.len());
        if bytes[..length].eq_ignore_ascii_case(&scheme[..length]) {
            if length == scheme.len() {
                return Prefix::Scheme(length);
            }
            more = true;
        }
    }
    if more { Prefix::More } else { Prefix::No }
}

/// Returns whether a byte may be part of the domain of a URL. comrak 1.4.0 counts a backslash as
/// part of the domain (2026-12-13), so `http://a.b\\_c` fails as a domain with `_` in its last
/// part.
fn domain_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'\\') || byte >= 0x80
}

/// Returns whether a byte ends a URL.
fn ends_url(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'<')
}

/// Returns whether a byte leaves the end of a URL as trailing punctuation.
fn trailing(byte: u8) -> bool {
    matches!(
        byte,
        b'?' | b'!' | b'.' | b',' | b':' | b'*' | b'_' | b'~' | b'"' | b'\''
    )
}

/// Returns whether a byte may be part of the domain of an email address.
fn email_domain_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')
}

/// Returns whether a byte may be part of the local part of an email address.
pub fn local_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'+' | b'-' | b'_')
}

/// Returns whether a byte may be part of a mailbox name, which allows more than the local part
/// of an address that GitHub Flavored Markdown links, such as `&` and `'`.
pub fn mailbox_byte(byte: u8) -> bool {
    local_byte(byte) || b"!#$%&'*/=?^`{|}~".contains(&byte)
}

/// Returns whether a character may be part of a mailbox name or [`joins`] the letters next to
/// it.
pub fn mailbox_character(character: char) -> bool {
    joins(character) || u8::try_from(character).is_ok_and(mailbox_byte)
}

/// Returns whether the bytes right before `start` join an address that starts there to the
/// text before it, as the `'` in `o'brien@example.com` does. That takes a byte that a mailbox
/// name may hold but a local part may not, in the text that starts at `text`. Before that byte
/// comes a byte that a mailbox name may hold or a character that [`joins`], in that text too, or
/// the end of a construct at `shown` that may show a character of a mailbox name.
fn joined(bytes: &[u8], text: usize, start: usize, shown: usize) -> bool {
    let Some(before) = start.checked_sub(1).filter(|&before| before >= text) else {
        return false;
    };
    !local_byte(bytes[before])
        && mailbox_byte(bytes[before])
        && (shown == before
            || before > text
                && (mailbox_byte(bytes[before - 1])
                    || character_before(bytes, before).is_some_and(joins)))
}

/// Returns where a URL from `start` to `end` ends once trailing punctuation, a `)` that no `(`
/// matches and a trailing character reference leave it. `excess` is how many more `)` than `(`
/// the URL holds.
fn trim(bytes: &[u8], start: usize, mut end: usize, mut excess: isize) -> usize {
    while end > start {
        let last = bytes[end - 1];
        if trailing(last) {
            end -= 1;
        } else if last == b';' {
            let mut letters = end - 1;
            while letters > start && bytes[letters - 1].is_ascii_alphabetic() {
                letters -= 1;
            }
            end = if letters < end - 1 && letters > start && bytes[letters - 1] == b'&' {
                letters - 1
            } else {
                end - 1
            };
        } else if last == b')' && excess > 0 {
            excess -= 1;
            end -= 1;
        } else {
            break;
        }
    }
    end
}

/// Returns the end of the part of `address` that shows while more bytes may follow it.
///
/// Delimiters at its end may close a style around it, so they wait for the next character together
/// with the punctuation after them. Only the last [`SUFFIX_LIMIT`] bytes are searched, and a longer
/// run of delimiters and punctuation shows, so the work does not grow with the address.
pub fn shown_end(address: &[u8]) -> usize {
    let first = address.len().saturating_sub(SUFFIX_LIMIT);
    let suffix = &address[first..];
    let punctuation = |&byte: &u8| trailing(byte) || matches!(byte, b')' | b';');
    let Some(last) = suffix.iter().rposition(|byte| !punctuation(byte)) else {
        return address.len();
    };
    suffix[last..]
        .iter()
        .position(|byte| b"*_~".contains(byte))
        .map_or(address.len(), |mark| first + last + mark)
}

/// Returns whether the domain of a URL is valid.
///
/// A `www.` domain needs another `.` after its first, and the domain after a scheme starts with
/// a letter, a digit or a character outside ASCII. The last two parts between periods hold no
/// `_`.
fn valid_domain(domain: &[u8], www: bool) -> bool {
    let Some(&first) = domain.first() else {
        return false;
    };
    if www {
        if !domain.get(4..).is_some_and(|rest| rest.contains(&b'.')) {
            return false;
        }
    } else if !(first.is_ascii_alphanumeric() || first >= 0x80) {
        return false;
    }
    let tail = domain
        .iter()
        .rposition(|&byte| byte == b'.')
        .and_then(|last| domain[..last].iter().rposition(|&byte| byte == b'.'))
        .map_or(0, |second| second + 1);
    !domain[tail..].contains(&b'_')
}
