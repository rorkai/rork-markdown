use std::ops::Range;

use crate::memory;

/// The byte distance between two checkpoints of the UTF-16 index.
const STRIDE: usize = 64;

/// The most UTF-16 code units that [`Source::position`] scans past an earlier place before it
/// starts from a checkpoint instead.
const NEARBY: usize = 16 * STRIDE;

/// A place in the text, given both as a byte offset and as the UTF-16 offset of the same place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Position {
    pub(crate) byte: usize,
    pub(crate) units: usize,
}

/// The source text of a document, decoded from UTF-8 that arrives in chunks of any size.
///
/// A chunk may end inside a UTF-8 sequence or right after a CR. The source keeps those bytes, at
/// most three, until the next chunk shows how they continue, so a CRLF split across two chunks
/// still reads as one line ending. Each maximal invalid subpart of malformed UTF-8 reads as one
/// U+FFFD, as `String::from_utf8_lossy` reads it.
///
/// The source also converts byte offsets into UTF-16 offsets, which patches use. A checkpoint
/// every 64 bytes keeps each conversion to a scan of at most 63 bytes, and a source that holds
/// only ASCII converts without a scan.
///
/// # Example
///
/// ```
/// use rork_markdown_core::Source;
///
/// let mut source = Source::new();
/// source.push(b"caf\xC3");
/// assert_eq!(source.text(), "caf");
///
/// source.push(b"\xA9 \xF0\x9F\x8D\xB0");
/// assert_eq!(source.text(), "café 🍰");
/// assert_eq!(source.utf16_offset(source.text().len()), 7);
/// ```
#[derive(Clone, Debug)]
pub struct Source {
    text: String,
    pending: Vec<u8>,
    units: usize,
    checkpoints: Vec<usize>,
    ascii_prefix: usize,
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
            ascii_prefix: 0,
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

    /// Returns the length of the ASCII run that starts the text, which is the same in bytes and
    /// in UTF-16 code units.
    pub(crate) fn ascii_prefix(&self) -> usize {
        self.ascii_prefix
    }

    /// Returns the byte offset of a UTF-16 offset into the text, which undoes
    /// [`utf16_offset`](Self::utf16_offset).
    ///
    /// The result is the first character boundary before which the text holds at least `units`
    /// UTF-16 code units, so an offset between the two units of a surrogate pair gives the end of
    /// its character. An offset past the end of the text gives the text's length. Like the other
    /// conversion, it scans from the checkpoint before the offset.
    ///
    /// # Example
    ///
    /// ```
    /// use rork_markdown_core::Source;
    ///
    /// let mut source = Source::new();
    /// source.push("café 🍰".as_bytes());
    /// assert_eq!(source.byte_offset(5), 6);
    /// assert_eq!(source.byte_offset(7), source.text().len());
    /// ```
    #[must_use]
    pub fn byte_offset(&self, units: usize) -> usize {
        self.scan(self.checkpoint(units), units).byte
    }

    /// Returns the place of a UTF-16 offset, with the same byte offset as
    /// [`byte_offset`](Self::byte_offset).
    ///
    /// If the offset lies past the ASCII prefix and a short way after `after`, the scan starts at
    /// `after` instead of at a checkpoint. Converting offsets in the order of the text then reads
    /// each byte after the prefix about once.
    pub(crate) fn position(&self, after: Position, units: usize) -> Position {
        let from =
            if units > self.ascii_prefix && (after.units..=after.units + NEARBY).contains(&units) {
                after
            } else {
                self.checkpoint(units)
            };
        self.scan(from, units)
    }

    /// Returns the last place at or before a UTF-16 offset that the index knows without a scan.
    fn checkpoint(&self, units: usize) -> Position {
        let from = self.ascii_prefix;
        if units <= from {
            return Position { byte: units, units };
        }
        if units >= self.units {
            return Position {
                byte: self.text.len(),
                units: self.units,
            };
        }
        let passed = self.checkpoints.partition_point(|&count| count <= units);
        match passed.checked_sub(1) {
            Some(index) => Position {
                byte: from + passed * STRIDE,
                units: self.checkpoints[index],
            },
            None => Position {
                byte: from,
                units: from,
            },
        }
    }

    /// Moves forward from a place at or before a UTF-16 offset to the first character boundary
    /// before which the text holds at least that many UTF-16 code units.
    ///
    /// A byte adds at most one code unit, except the first byte of a character of two code units.
    /// Each step therefore reads as many bytes as code units are still missing and never passes
    /// the boundary it looks for. If a step ends inside a character, it has counted that character
    /// whole, and the scan moves on to its end.
    fn scan(&self, mut position: Position, units: usize) -> Position {
        let bytes = self.text.as_bytes();
        while position.units < units && position.byte < bytes.len() {
            let end = bytes.len().min(position.byte + units - position.units);
            position.units += self::units(&bytes[position.byte..end]);
            position.byte = end;
        }
        while !self.text.is_char_boundary(position.byte) {
            position.byte += 1;
        }
        position
    }

    /// Decodes a chunk of UTF-8 and appends it to the text.
    ///
    /// Returns the UTF-16 ranges of the U+FFFD characters that replaced malformed input, in order
    /// and with neighboring ranges joined. The result is empty when the input was well formed.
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
        if !input.ends_with(b"\r")
            && let Ok(valid) = std::str::from_utf8(input)
        {
            self.extend(valid);
            return Vec::new();
        }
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
    pub fn utf16_offset(&self, byte: usize) -> usize {
        if byte >= self.text.len() {
            return self.units;
        }
        let from = self.ascii_prefix;
        if byte <= from {
            return byte;
        }
        let chunk = (byte - from) / STRIDE;
        let base = chunk
            .checked_sub(1)
            .and_then(|index| self.checkpoints.get(index))
            .copied()
            .unwrap_or(from);
        base + units(&self.text.as_bytes()[from + chunk * STRIDE..byte])
    }

    fn extend(&mut self, text: &str) {
        let start = self.text.len();
        self.text.push_str(text);
        let from = self.ascii_prefix;
        if from == start && text.is_ascii() {
            self.ascii_prefix = self.text.len();
            self.units = self.text.len();
            return;
        }
        let mut offset = start;
        let mut next = from + (self.checkpoints.len() + 1) * STRIDE;
        let bytes = self.text.as_bytes();
        while next <= bytes.len() {
            self.units += units(&bytes[offset..next]);
            self.checkpoints.push(self.units);
            offset = next;
            next += STRIDE;
        }
        self.units += units(&bytes[offset..]);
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
    let (words, tail) = bytes.as_chunks::<8>();
    let mut count = words.len() * 8;
    for word in words {
        let bits = u64::from_ne_bytes(*word);
        let high = bits & 0x8080_8080_8080_8080;
        let continuations = high & !(bits << 1);
        let four_byte_starts = high & (bits << 1) & (bits << 2) & (bits << 3);
        count -= continuations.count_ones() as usize;
        count += four_byte_starts.count_ones() as usize;
    }
    for &byte in tail {
        count += usize::from(byte & 0xC0 != 0x80) + usize::from(byte >= 0xF0);
    }
    count
}

/// Returns whether bytes form the start of a UTF-8 sequence that more bytes could complete.
fn is_incomplete(bytes: &[u8]) -> bool {
    !bytes.is_empty() && std::str::from_utf8(bytes).is_err_and(|error| error.error_len().is_none())
}

#[cfg(test)]
mod tests {
    use super::{Position, Source};

    #[test]
    fn a_scan_from_any_earlier_place_stops_at_the_first_boundary_that_holds_the_offset() {
        let mut source = Source::new();
        source.push(&[b'x'; 70]);
        let line =
            "caf\u{E9} \u{6F22}\u{5B57} \u{1F600}\u{1F469}\u{200D}\u{1F467} a\u{302}\u{301}\r\n";
        source.push(line.repeat(90).as_bytes());
        source.finish();
        let text = source.text();
        let boundaries: Vec<Position> = text
            .char_indices()
            .map(|(byte, _)| byte)
            .chain([text.len()])
            .map(|byte| Position {
                byte,
                units: text[..byte].encode_utf16().count(),
            })
            .collect();
        for &after in boundaries.iter().step_by(13) {
            for units in 0..=source.len_utf16() + 2 {
                let expected = boundaries
                    .iter()
                    .find(|boundary| boundary.units >= units)
                    .copied()
                    .unwrap_or(boundaries[boundaries.len() - 1]);
                assert_eq!(
                    source.position(after, units),
                    expected,
                    "{after:?} to {units}"
                );
            }
        }
    }
}
