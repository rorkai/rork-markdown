//! The link reference definitions of a document, which links in brackets look up by label.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};

use crate::characters;
use crate::definition::{LABEL_LIMIT, PARENTHESES_LIMIT};
use crate::escape::unescape;

/// The bytes of destinations and titles that reference links may copy from their definitions
/// however short the document is so far.
///
/// See [`References::expand`] for the bound that grows with the document.
const EXPANSION_FLOOR: usize = 100_000;

/// What a link reference definition gives the links that name its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub destination: String,
    pub title: String,
}

/// The definitions that the document holds so far, by normalized label, with the labels that links
/// looked up before any definition held them.
#[derive(Clone, Debug, Default)]
pub struct References {
    definitions: HashMap<String, Definition>,
    /// The hashes of the labels that a lookup missed.
    missed: HashSet<u64>,
    hasher: RandomState,
    /// The bytes of destinations and titles that reference links copied so far.
    expanded: usize,
    /// Whether the model shows a paragraph whose record may still go, so that the copies that its
    /// links make are worth noting.
    tracking: bool,
    /// The copies that the links of that paragraph made.
    copies: Vec<Copy>,
    /// The copies that the links of a paragraph made before its record went, with how many links
    /// made each. While the model reads the paragraph's lines once more, the same links take them
    /// over without counting their bytes again.
    paid: HashMap<Copy, usize>,
}

/// A link that copied a definition, by the hash of its normalized label and the end of its text in
/// the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Copy {
    label: u64,
    end: usize,
}

impl References {
    /// Returns the bytes that the references reserve on the heap.
    ///
    /// They hold the definitions, the labels that lookups missed and a note for each copy that a
    /// link of the paragraph that shows made.
    pub fn memory(&self) -> usize {
        self.definitions.capacity() * size_of::<(String, Definition)>()
            + self
                .definitions
                .iter()
                .map(|(label, definition)| {
                    label.capacity()
                        + definition.destination.capacity()
                        + definition.title.capacity()
                })
                .sum::<usize>()
            + self.missed.capacity() * size_of::<u64>()
            + self.copies.capacity() * size_of::<Copy>()
            + self.paid.capacity() * size_of::<(Copy, usize)>()
    }

    /// Adds a definition under a normalized label, unless an earlier definition holds that label.
    pub fn define(&mut self, label: String, definition: Definition) {
        self.definitions.entry(label).or_insert(definition);
    }

    /// Returns the definition that holds a normalized label for a reference link whose text ends at
    /// byte `end` of the document, and counts the destination and title that the link copies.
    ///
    /// Returns `None` when no definition holds the label, and remembers the label then. Also
    /// returns `None` when the copy would take the bytes that reference links copied past `end` or
    /// past [`EXPANSION_FLOOR`], whichever is larger. A long definition that many short links name
    /// would otherwise make the model and its patches grow with the square of the document. The
    /// bound depends only on where the link ends, so a document that streams in decides each link
    /// as one push of the same text does. A link that [`References::take_back`] lets take over an
    /// earlier copy counts nothing.
    pub fn expand(&mut self, label: &str, end: usize) -> Option<&Definition> {
        let hash = self.hasher.hash_one(label);
        let Some(definition) = self.definitions.get(label) else {
            self.missed.insert(hash);
            return None;
        };
        let copy = Copy { label: hash, end };
        if let Some(count) = self.paid.get_mut(&copy).filter(|count| **count > 0) {
            *count -= 1;
        } else {
            let expanded = self.expanded + definition.destination.len() + definition.title.len();
            if expanded > end.max(EXPANSION_FLOOR) {
                return None;
            }
            self.expanded = expanded;
        }
        if self.tracking {
            self.copies.push(copy);
        }
        Some(definition)
    }

    /// Starts to note the copies that links make anew, as the model starts to show a paragraph.
    ///
    /// The caller calls [`References::settle`] once the paragraph's record can no longer go.
    pub fn track(&mut self) {
        self.tracking = true;
        self.copies.clear();
    }

    /// Lets the links of the paragraph that the model started to show last take over the copies
    /// they made, once its record goes and before the model reads its lines once more.
    ///
    /// A link takes over a copy when it has the same label and ends at the same byte. The caller
    /// calls [`References::settle`] once the model has read the lines again.
    pub fn take_back(&mut self) {
        for copy in self.copies.drain(..) {
            *self.paid.entry(copy).or_default() += 1;
        }
    }

    /// Ends what [`References::track`] and [`References::take_back`] started, once the paragraph
    /// that the model showed last can no longer lose its record.
    ///
    /// A copy that no link took over stays counted. Its link may have gone out in a patch already
    /// and may not show now, as when a table splits its label across two cells, so a document
    /// cannot send a long destination again with each such line. A table row or a heading never
    /// loses its record the way a paragraph does, so no copy is noted until the next paragraph
    /// shows. The noted copies go with their storage, so that memory holds only those of the
    /// paragraph that shows, and the next paragraph read again costs time in proportion to its own
    /// links.
    pub fn settle(&mut self) {
        self.tracking = false;
        self.copies = Vec::new();
        self.paid = HashMap::new();
    }

    /// Returns whether a definition holds a normalized label, and remembers the label when none
    /// does, without counting anything that a link copies.
    pub fn holds(&mut self, label: &str) -> bool {
        let held = self.definitions.contains_key(label);
        if !held {
            self.missed.insert(self.hasher.hash_one(label));
        }
        held
    }

    /// Returns whether a definition now holds a label that a lookup missed, or one whose hash
    /// matches such a label.
    pub fn defines_missed(&self) -> bool {
        !self.missed.is_empty()
            && self
                .definitions
                .keys()
                .any(|label| self.missed.contains(&self.hasher.hash_one(label)))
    }

    /// Forgets the labels that lookups missed and the bytes that links copied, before the document
    /// is read again from its start.
    pub fn restart(&mut self) {
        self.missed = HashSet::new();
        self.expanded = 0;
        self.tracking = false;
        self.copies = Vec::new();
        self.paid = HashMap::new();
    }
}

/// Returns a link label in the form that labels match in, or `None` when the label holds more
/// than [`LABEL_LIMIT`] characters or only spaces, tabs and line endings.
///
/// The label comes without its brackets. Its characters are case folded, the spaces, tabs and
/// line endings at its ends are dropped, and each run of them inside it becomes one space.
pub fn normalize(label: &str) -> Option<String> {
    if label.chars().count() > LABEL_LIMIT {
        return None;
    }
    let mut normalized = String::with_capacity(label.len());
    let mut space = false;
    for character in label.chars() {
        if matches!(character, ' ' | '\t' | '\n' | '\r') {
            space = !normalized.is_empty();
            continue;
        }
        if space {
            normalized.push(' ');
            space = false;
        }
        match characters::case_fold(character) {
            Some(folded) => normalized.push_str(folded),
            None => normalized.push(character),
        }
    }
    (!normalized.is_empty()).then_some(normalized)
}

/// Reads the link reference definitions that fill `text` and passes each one to `define`.
///
/// The text is a run of whole lines of a paragraph, each without the spaces and tabs it starts
/// with and each but the last ending with its line ending, that the definitions reader found to
/// hold only definitions. Reading stops at the first line that does not continue a definition.
pub fn parse(text: &str, mut define: impl FnMut(String, Definition)) {
    let mut reader = Reader {
        bytes: text.as_bytes(),
        at: 0,
    };
    while reader.at < reader.bytes.len() {
        let Some((label, definition, end)) = reader.definition(text) else {
            return;
        };
        reader.at = end;
        if let Some(label) = normalize(label) {
            define(label, definition);
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn spaces(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.at += 1;
        }
    }

    /// Skips a line ending and returns whether there was one.
    fn line_ending(&mut self) -> bool {
        match self.peek() {
            Some(b'\r') => {
                self.at += 1;
                if self.peek() == Some(b'\n') {
                    self.at += 1;
                }
                true
            }
            Some(b'\n') => {
                self.at += 1;
                true
            }
            _ => false,
        }
    }

    /// Reads one definition from the current offset and returns its label, the definition and
    /// where the line after it starts.
    fn definition<'t>(&mut self, text: &'t str) -> Option<(&'t str, Definition, usize)> {
        if self.peek() != Some(b'[') {
            return None;
        }
        self.at += 1;
        let label_start = self.at;
        loop {
            match self.peek()? {
                b']' => break,
                b'[' => return None,
                b'\\' => self.at += 2,
                _ => self.at += 1,
            }
        }
        let label = text.get(label_start..self.at)?;
        self.at += 1;
        if self.peek() != Some(b':') {
            return None;
        }
        self.at += 1;
        self.spaces();
        self.line_ending();
        self.spaces();
        let destination = self.destination(text)?;
        let after_destination = self.at;
        self.spaces();
        let spaced = self.at > after_destination;
        let line_end = self.at;
        let broken = self.line_ending();
        let next_line = self.at;
        if broken {
            self.spaces();
        }
        if (spaced || broken)
            && let Some(title) = self.title(text)
        {
            self.spaces();
            if self.line_ending() || self.peek().is_none() {
                let end = self.at;
                return Some((
                    label,
                    Definition {
                        destination: unescape(destination),
                        title: unescape(title),
                    },
                    end,
                ));
            }
        }
        if !broken && line_end < self.bytes.len() {
            return None;
        }
        Some((
            label,
            Definition {
                destination: unescape(destination),
                title: String::new(),
            },
            next_line,
        ))
    }

    fn destination<'t>(&mut self, text: &'t str) -> Option<&'t str> {
        if self.peek() == Some(b'<') {
            self.at += 1;
            let start = self.at;
            loop {
                match self.peek()? {
                    b'>' => break,
                    b'<' | b'\n' | b'\r' => return None,
                    b'\\' => self.at += 2,
                    _ => self.at += 1,
                }
            }
            let destination = text.get(start..self.at)?;
            self.at += 1;
            return Some(destination);
        }
        let start = self.at;
        let mut depth = 0;
        while let Some(byte) = self.peek() {
            match byte {
                b'\\'
                    if self
                        .bytes
                        .get(self.at + 1)
                        .is_some_and(u8::is_ascii_punctuation) =>
                {
                    self.at += 2;
                    continue;
                }
                b'(' => {
                    depth += 1;
                    if depth > PARENTHESES_LIMIT {
                        return None;
                    }
                }
                b')' if depth == 0 => break,
                b')' => depth -= 1,
                0x01..=0x20 | 0x7F => break,
                _ => {}
            }
            self.at += 1;
        }
        (self.at > start && depth == 0).then(|| text.get(start..self.at))?
    }

    fn title<'t>(&mut self, text: &'t str) -> Option<&'t str> {
        let open = self.peek()?;
        let close = match open {
            b'"' | b'\'' => open,
            b'(' => b')',
            _ => return None,
        };
        let saved = self.at;
        self.at += 1;
        let start = self.at;
        loop {
            match self.peek() {
                None => {
                    self.at = saved;
                    return None;
                }
                Some(b'\\') => self.at += 2,
                Some(byte) if byte == close => break,
                Some(b'(') if close == b')' => {
                    self.at = saved;
                    return None;
                }
                Some(_) => self.at += 1,
            }
        }
        let title = text.get(start..self.at.min(self.bytes.len()))?;
        self.at += 1;
        Some(title)
    }
}
