//! Display formulas that start a block and may contain blank lines.

use crate::document::RecordKind;
use crate::model::{Model, Run, at, record};
use crate::source::Source;

#[derive(Clone, Debug)]
pub struct Display {
    close: [u8; 2],
    read: usize,
    closing: Option<usize>,
    shown: Run,
    paragraph_end: Option<u32>,
}

pub enum Scan {
    Waiting,
    Closed { next: usize, end: usize },
    Text,
}

impl Display {
    pub fn new(bytes: &[u8], start: usize) -> Option<Self> {
        let close = match bytes {
            [b'$', b'$', ..] => *b"$$",
            [b'\\', b'[', ..] => *b"\\]",
            _ => return None,
        };
        Some(Self {
            close,
            read: start + 2,
            closing: None,
            shown: Run::new(start),
            paragraph_end: None,
        })
    }

    /// Looks for the end of the formula and shows its text as a paragraph while the end has not
    /// arrived, unless `hidden` says that the paragraph before it does not show yet either.
    pub fn scan(
        &mut self,
        model: &mut Model,
        source: &Source,
        start: usize,
        finished: bool,
        hidden: bool,
    ) -> Scan {
        let bytes = source.text().as_bytes();
        let result = self.find_end(bytes, finished);
        if matches!(result, Scan::Waiting) {
            if hidden {
                return result;
            }
            if self.shown.end == start {
                if model.depth() == 0 {
                    model.open(record(
                        RecordKind::Paragraph,
                        at(source, start),
                        at(source, start),
                    ));
                } else {
                    model.change(0, |paragraph| self.paragraph_end = Some(paragraph.end));
                    let ending = if bytes[..start].ends_with(b"\r\n") {
                        2
                    } else {
                        1
                    };
                    self.shown = Run::new(start.saturating_sub(ending));
                }
            }
            model.show(source, &mut self.shown, bytes.len());
        } else {
            if let Some(end) = self.paragraph_end {
                model.cut(end);
                model.change(0, |paragraph| paragraph.end = end);
            } else if self.shown.end != start {
                model.drop_open(0);
            }
            if let Scan::Closed { end, .. } = result
                && source.text()[start + 2..end].trim().is_empty()
            {
                return Scan::Text;
            }
        }
        result
    }

    pub fn show(model: &mut Model, source: &Source, start: usize, end: usize) {
        model.open_in_place(record(
            RecordKind::Math,
            at(source, start),
            at(source, end + 2),
        ));
        let mut from = start + 2;
        for line in source.text()[from..end].split_inclusive('\n') {
            model.show(source, &mut Run::new(from), from + line.len());
            from += line.len();
        }
        model.close(0);
    }

    fn find_end(&mut self, bytes: &[u8], finished: bool) -> Scan {
        while self.closing.is_none() && self.read + 1 < bytes.len() {
            let pair = &bytes[self.read..self.read + 2];
            if pair == self.close {
                self.closing = Some(self.read);
                self.read += 2;
            } else if pair == b"\\[" && self.close == *b"\\]" {
                return Scan::Text;
            } else {
                self.read += 1 + usize::from(pair[0] == b'\\');
            }
        }
        let Some(end) = self.closing else {
            return if finished { Scan::Text } else { Scan::Waiting };
        };
        while let Some(&byte) = bytes.get(self.read) {
            match byte {
                b' ' | b'\t' => self.read += 1,
                b'\n' => {
                    return Scan::Closed {
                        next: self.read + 1,
                        end,
                    };
                }
                b'\r' => {
                    let crlf = bytes.get(self.read + 1) == Some(&b'\n');
                    return Scan::Closed {
                        next: self.read + 1 + usize::from(crlf),
                        end,
                    };
                }
                _ => return Scan::Text,
            }
        }
        if finished {
            Scan::Closed {
                next: self.read,
                end,
            }
        } else {
            Scan::Waiting
        }
    }
}
