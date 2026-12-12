use std::ops::Range;

use crate::memory;

/// The byte distance between two checkpoints of the UTF-16 index.
const STRIDE: usize = 64;

/// The source text of a reply, decoded from UTF-8 that arrives in chunks of any size.
///
/// A chunk may end inside a UTF-8 sequence or right after a CR. The source keeps those bytes, at
/// most three, until the next chunk shows how they continue, so a CRLF split across two chunks
/// still reads as one line ending. Each maximal invalid subpart of malformed UTF-8 reads as one
/// U+FFFD, as `String::from_utf8_lossy` reads it.
///
/// The source also converts byte offsets into UTF-16 offsets, which patches use. A checkpoint
/// every 64 bytes keeps each conversion to a scan of at most 63 bytes, and a source that holds
/// only ASCII converts without a scan.
#[derive(Clone, Debug)]
pub struct Source {
    text: String,
    pending: Vec<u8>,
    units: usize,
    checkpoints: Vec<usize>,
    ascii: bool,
}

impl Source {
    /// Creates an empty source.
    #[must_use]
    pub fn new() -> Self {
        Self {
            text: String::new(),
            pending: Vec::new(),
            units: 0,
            checkpoints: Vec::new(),
            ascii: true,
        }
    }

    /// Returns the bytes that the text and its index reserve on the heap.
    pub(crate) fn memory(&self) -> usize {
        self.text.capacity() + memory::reserved(&self.pending) + memory::reserved(&self.checkpoints)
    }

    /// Returns the text decoded so far, without the bytes that wait for the next chunk.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the length of the decoded text in UTF-16 code units.
    #[must_use]
    pub fn len_utf16(&self) -> usize {
        self.units
    }

    /// Decodes a chunk of UTF-8 and appends it to the text.
    ///
    /// Returns the UTF-16 ranges of the U+FFFD characters that replaced malformed input, in order
    /// and with neighbouring ranges joined. The result is empty when the input was well formed.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Range<usize>> {
        let joined;
        let input = if self.pending.is_empty() {
            bytes
        } else {
            let mut both = std::mem::take(&mut self.pending);
            both.extend_from_slice(bytes);
            joined = both;
            joined.as_slice()
        };
        let mut replaced = Vec::new();
        let mut consumed = 0;
        for chunk in input.utf8_chunks() {
            let (valid, invalid) = (chunk.valid(), chunk.invalid());
            consumed += valid.len() + invalid.len();
            let last = consumed == input.len();
            if last && invalid.is_empty() && valid.ends_with('\r') {
                self.extend(&valid[..valid.len() - 1]);
                self.pending.push(b'\r');
            } else {
                self.extend(valid);
            }
            if last && is_incomplete(invalid) {
                self.pending.extend_from_slice(invalid);
            } else if !invalid.is_empty() {
                self.replace(&mut replaced);
            }
        }
        replaced
    }

    /// Decodes the bytes that still wait for a next chunk, because no chunk follows.
    ///
    /// An incomplete UTF-8 sequence becomes one U+FFFD, and a CR stays a CR. Returns the UTF-16
    /// range of the U+FFFD if one was added, as [`push`](Self::push) does.
    pub fn finish(&mut self) -> Vec<Range<usize>> {
        let pending = std::mem::take(&mut self.pending);
        let mut replaced = Vec::new();
        if pending == b"\r" {
            self.extend("\r");
        } else if !pending.is_empty() {
            self.replace(&mut replaced);
        }
        replaced
    }

    /// Returns the UTF-16 offset of a byte offset into the text.
    ///
    /// The result counts the UTF-16 code units of every character that starts before `byte`, so
    /// an offset inside a character counts that whole character. An offset past the end of the
    /// text counts the whole text.
    #[must_use]
    pub fn utf16(&self, byte: usize) -> usize {
        let byte = byte.min(self.text.len());
        if self.ascii {
            return byte;
        }
        let chunk = byte / STRIDE;
        let base = chunk
            .checked_sub(1)
            .and_then(|index| self.checkpoints.get(index))
            .copied()
            .unwrap_or(0);
        base + units(&self.text.as_bytes()[chunk * STRIDE..byte])
    }

    fn extend(&mut self, text: &str) {
        self.text.push_str(text);
        self.units += units(text.as_bytes());
        self.ascii &= text.is_ascii();
        let bytes = self.text.as_bytes();
        while let Some(chunk) = bytes.get(self.checkpoints.len() * STRIDE..)
            && chunk.len() >= STRIDE
        {
            let base = self.checkpoints.last().copied().unwrap_or(0);
            self.checkpoints.push(base + units(&chunk[..STRIDE]));
        }
    }

    fn replace(&mut self, replaced: &mut Vec<Range<usize>>) {
        let start = self.units;
        self.extend("\u{FFFD}");
        match replaced.last_mut() {
            Some(last) if last.end == start => last.end = self.units,
            _ => replaced.push(start..self.units),
        }
    }
}

impl Default for Source {
    fn default() -> Self {
        Self::new()
    }
}

/// Counts the UTF-16 code units of the characters whose first byte lies in `bytes`.
fn units(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .map(|&byte| usize::from(byte & 0xC0 != 0x80) + usize::from(byte >= 0xF0))
        .sum()
}

/// Returns whether bytes form the start of a UTF-8 sequence that more bytes could complete.
fn is_incomplete(bytes: &[u8]) -> bool {
    !bytes.is_empty() && std::str::from_utf8(bytes).is_err_and(|error| error.error_len().is_none())
}
