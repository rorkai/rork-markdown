//! The text that tells the reader where a link goes before they open it.
//!
//! Whoever writes a document chooses its addresses, so an address can try to look like another one.
//! It can name a well-known site as the user before its real host, or push the host out of a narrow
//! menu. [`shown_address`] finds the host where a browser finds it, by the rules of the URL
//! Standard, and keeps its end in sight. It shows the host as the text spells it, so an encoded
//! letter such as `%65` stays as it is.
//!
//! # Examples
//!
//! ```
//! use rork_markdown_layout::link_address::shown_address;
//!
//! let shown = shown_address("https://example.com@files.example.net/a");
//! assert_eq!(shown, "\u{2066}https://files.example.net/a\u{2069}");
//! ```

use crate::analysis::grapheme_cluster_ends;

/// The number of characters that show of an address, unless its host needs more.
const MOST_CHARACTERS: usize = 60;

/// The number of characters that show of a host.
///
/// The longest name of a host has 253 characters, which would fill a small screen in large type.
const MOST_OF_HOST: usize = 120;

/// The number of characters that show of a scheme, such as `https`.
const MOST_OF_SCHEME: usize = 20;

/// The schemes for which a browser takes a backslash for a slash and finds the host behind any
/// number of them.
const WEB_SCHEMES: [&str; 5] = ["https", "http", "wss", "ws", "ftp"];

const LEFT_TO_RIGHT_ISOLATE: char = '\u{2066}';
const END_OF_ISOLATE: char = '\u{2069}';
const ELLIPSIS: char = '…';
const HEXADECIMAL: &[u8; 16] = b"0123456789ABCDEF";

/// Returns the text that shows the address of a link.
///
/// It leaves out a user name and a password, which stand before the host. A long address loses its
/// end, but nothing of its host. A host of more than 120 characters loses its start, because its
/// end says who owns it. An address without a host, such as that of an email, loses only its end.
///
/// The text reads from left to right wherever it stands, also with a host in Arabic. The isolates of
/// the Unicode Bidirectional Algorithm around it do that. A character that would change the
/// direction or end the line shows as its percent-encoded bytes.
#[must_use]
pub fn shown_address(address: &str) -> String {
    let address: String = address
        .chars()
        .filter(|character| !matches!(character, '\t' | '\n' | '\r'))
        .collect();
    let address = address.trim_matches(|character| character <= ' ');
    let mut shown = String::from(LEFT_TO_RIGHT_ISOLATE);
    match Parts::of(address) {
        Some(parts) => parts.write(&mut shown),
        None => push_start(&mut shown, &visible(address), MOST_CHARACTERS),
    }
    shown.push(END_OF_ISOLATE);
    shown
}

/// The parts of an address with a host.
struct Parts<'a> {
    /// The scheme, or `None` in an address such as `//example.com`, which takes that of its page.
    scheme: Option<&'a str>,
    host: &'a str,
    /// Everything after the host, which starts with the port if there is one.
    rest: String,
}

impl<'a> Parts<'a> {
    /// Finds the parts of an address, or returns `None` if it has no host.
    fn of(address: &'a str) -> Option<Self> {
        let (scheme, rest) = split_scheme(address);
        let is_web = scheme.is_none_or(|scheme| {
            WEB_SCHEMES
                .iter()
                .any(|web| scheme.eq_ignore_ascii_case(web))
        });
        let host_start = rest.trim_start_matches(['/', '\\']);
        let has_host = match scheme {
            Some(_) if is_web => true,
            Some(_) => rest.starts_with("//"),
            None => rest.len() >= host_start.len() + 2,
        };
        if !has_host {
            return None;
        }
        let rest = if is_web { host_start } else { &rest[2..] };
        let (authority, path) = split_before(rest, &['/', '\\', '?', '#']);
        let server = authority
            .rsplit_once('@')
            .map_or(authority, |(_, server)| server);
        let (host, port) = match server.find(']') {
            Some(end) if server.starts_with('[') => server.split_at(end + 1),
            _ => split_before(server, &[':']),
        };
        if host.is_empty() {
            return None;
        }
        let (folders, query) = split_before(path, &['?', '#']);
        let folders = if is_web {
            folders.replace('\\', "/")
        } else {
            folders.to_owned()
        };
        Some(Self {
            scheme,
            host,
            rest: format!("{port}{folders}{query}"),
        })
    }

    fn write(&self, shown: &mut String) {
        let host = visible(self.host);
        let rest = visible(&self.rest);
        let length = host.chars().count();
        if length > MOST_OF_HOST {
            shown.push(ELLIPSIS);
            push_host(shown, end_of(&host, MOST_OF_HOST));
            push_start(shown, &rest, 0);
            return;
        }
        let mut start = length + "//".len();
        if let Some(scheme) = self.scheme {
            push_start(shown, scheme, MOST_OF_SCHEME);
            shown.push(':');
            start += scheme.len() + ":".len();
        }
        shown.push_str("//");
        push_host(shown, &host);
        push_start(shown, &rest, MOST_CHARACTERS.saturating_sub(start));
    }
}

/// Splits the scheme off an address, which has none if it is relative.
fn split_scheme(address: &str) -> (Option<&str>, &str) {
    let is_scheme = |scheme: &str| {
        scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "+-.".contains(character))
    };
    match address.split_once(':') {
        Some((scheme, rest)) if is_scheme(scheme) => (Some(scheme), rest),
        _ => (None, address),
    }
}

/// Splits a text before the first of some characters, or at its end without any.
fn split_before<'a>(text: &'a str, characters: &[char]) -> (&'a str, &'a str) {
    text.split_at(text.find(characters).unwrap_or(text.len()))
}

/// Adds a host, which an isolate keeps apart if it can hold letters that read from right to left.
///
/// The digits of a path would otherwise move to the other side of such a host.
fn push_host(shown: &mut String, host: &str) {
    if host.is_ascii() {
        shown.push_str(host);
    } else {
        shown.push(LEFT_TO_RIGHT_ISOLATE);
        shown.push_str(host);
        shown.push(END_OF_ISOLATE);
    }
}

/// Adds the start of a text, with an ellipsis if it has more than `most` characters.
fn push_start(shown: &mut String, text: &str, most: usize) {
    let Some((end, _)) = text.char_indices().nth(most) else {
        shown.push_str(text);
        return;
    };
    let end = grapheme_cluster_ends(text)
        .take_while(|&cluster_end| cluster_end <= end)
        .last();
    shown.push_str(&text[..end.unwrap_or(0)]);
    shown.push(ELLIPSIS);
}

/// Returns the end of a text, with at most `most` characters.
fn end_of(text: &str, most: usize) -> &str {
    let excess = text.chars().count().saturating_sub(most);
    let start = text
        .char_indices()
        .nth(excess)
        .map_or(text.len(), |(start, _)| start);
    let cluster_start = grapheme_cluster_ends(text).find(|&end| end >= start);
    &text[cluster_start.unwrap_or(text.len())..]
}

/// Writes the characters that would change the direction or end the line as percent-encoded bytes.
fn visible(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for character in text.chars() {
        let is_hidden = character.is_control()
            || matches!(
                character,
                '\u{61C}'
                    | '\u{200E}'
                    | '\u{200F}'
                    | '\u{2028}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
            );
        if !is_hidden {
            shown.push(character);
            continue;
        }
        for byte in character.encode_utf8(&mut [0; 4]).bytes() {
            shown.push('%');
            shown.extend(
                [byte >> 4, byte & 15].map(|digit| char::from(HEXADECIMAL[usize::from(digit)])),
            );
        }
    }
    shown
}
