//! Links and images that show before the whole of their source has arrived.
//!
//! The text after a `[` hides until the character after its `]` arrives, because only that
//! character tells a link from other text in brackets, such as `[1]`. The search for the `]` ends
//! with the line and after [`TEXT_LIMIT`] characters, so text in brackets that is no link shows
//! with little delay. After a `(`, the text in the brackets shows as a link with an empty
//! destination, and the address hides until the `)` arrives.
//!
//! The runs in the brackets match one another in that link, but the list of delimiters stays as it
//! was. The records that the link replaced come back before the cursor moves on, so the scanner
//! decides on the construct as if nothing had shown.

use super::delimiters::{Bracket, Match};
use super::{Act, at, record};
use super::{Inlines, Outcome, Pending, nesting};
use crate::document::RecordKind;
use crate::model::{DEPTH_LIMIT, Model, Wrap};
use crate::source::Source;

/// The most characters after a `[` that hide while its `]` may still arrive.
const TEXT_LIMIT: usize = 64;

/// The most records and delimiters in the brackets of a link that shows before its address does.
///
/// Showing the link copies them, so a longer text shows with its brackets until the `)` arrives.
/// That keeps the work for each `](` from growing with the paragraph.
const COPY_LIMIT: usize = 256;

/// The search for the `]` that ends the bracket at the cursor.
#[derive(Clone, Copy, Debug)]
pub(super) struct Opening {
    image: bool,
    /// The bytes of the cursor's line before this offset are read.
    read: usize,
    /// The characters read after the `[`.
    characters: usize,
    /// The brackets that wait for a `]`, with this one.
    depth: usize,
    /// Whether the last byte is a backslash that escapes the next one.
    escaped: bool,
}

impl Inlines {
    /// Starts to read the text after the `[` or the `![` at the cursor, which shows at once when
    /// a search that started before it already read it.
    pub(super) fn begin_bracket(&mut self, image: bool) -> Outcome {
        if self.cursor < self.searched || self.terminators.is_some() {
            return Outcome::Act(Act::Bracket { image });
        }
        self.pending = Pending::Bracket(Opening {
            image,
            read: self.cursor + 1 + usize::from(image),
            characters: 0,
            depth: 1,
            escaped: false,
        });
        Outcome::Moved
    }

    /// Reads on in the text after the `[` at the cursor.
    pub(super) fn bracket(&mut self, bytes: &[u8], mut opening: Opening) -> Outcome {
        let limit = self.limit();
        while opening.read < limit && opening.depth > 0 && opening.characters <= TEXT_LIMIT {
            let byte = bytes[opening.read];
            opening.read += 1;
            opening.characters += usize::from(byte & 0xC0 != 0x80);
            match byte {
                _ if opening.escaped => opening.escaped = false,
                b'\\' => opening.escaped = true,
                b'[' => opening.depth += 1,
                b']' => opening.depth -= 1,
                _ => {}
            }
        }
        let decided = if opening.depth == 0 {
            opening.read < limit || self.settled()
        } else {
            opening.characters > TEXT_LIMIT || self.closed()
        };
        if !decided {
            return self.wait(Pending::Bracket(opening));
        }
        self.searched = opening.read;
        Outcome::Act(Act::Bracket {
            image: opening.image,
        })
    }

    /// Shows the text in the innermost bracket as a link without an address, while the address
    /// after the `](` at the cursor arrives. Shows the source instead when the link would copy too
    /// much or nest too deep.
    pub(super) fn show_waiting_link(&mut self, model: &mut Model, source: &Source) {
        if self.replaced.is_some() {
            return;
        }
        let mut matches = std::mem::take(&mut self.matches);
        if !self.show_link(model, source, &mut matches) {
            self.show_tail(model, source);
        }
        matches.clear();
        self.matches = matches;
    }

    /// Puts the link of the innermost bracket around its text, and returns whether it did.
    fn show_link(&mut self, model: &mut Model, source: &Source, matches: &mut Vec<Match>) -> bool {
        let limit = nesting(self.outside(model));
        let Some(bracket) = self.delimiters.bracket() else {
            return false;
        };
        let Some(replaced) = model.keep_from(at(source, bracket.start), COPY_LIMIT) else {
            return false;
        };
        let Some(height) = self.delimiters.preview_link(limit, COPY_LIMIT, matches) else {
            return false;
        };
        if model.depth() + usize::from(height) > DEPTH_LIMIT + 1 {
            return false;
        }
        let mut wraps = std::mem::take(&mut self.wraps);
        wraps.clear();
        wraps.extend(matches.iter().map(|found| found.wrap(source)));
        wraps.push(self.link_wrap(source, &bracket, self.cursor + 2));
        model.wrap(&mut wraps);
        self.wraps = wraps;
        self.replaced = Some(replaced);
        true
    }

    /// Returns the container of a link or an image from `bracket` to `end`, whose text ends at the
    /// cursor and whose destination and title are empty.
    pub(super) fn link_wrap(&self, source: &Source, bracket: &Bracket, end: usize) -> Wrap {
        let kind = if bracket.image {
            RecordKind::Image
        } else {
            RecordKind::Link
        };
        Wrap {
            record: record(kind, at(source, bracket.start), at(source, end)),
            content_start: at(source, bracket.end),
            content_end: at(source, self.cursor),
        }
    }
}
