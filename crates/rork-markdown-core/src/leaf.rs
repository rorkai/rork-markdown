//! Tells the kind of a leaf block from the first bytes of its line, one byte at a time.

use crate::html::{self, Start, Tag};
use crate::math::{MathDelimiters, Opener};

/// The columns of indentation that start indented code, and that a line of it loses.
pub const CODE_INDENT: usize = 4;

/// What the classifier needs to know about the block that the line may continue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    None,
    /// An open paragraph that the line reaches through all of its containers.
    Paragraph,
    /// An open paragraph that the line can continue only as a lazy continuation line, because
    /// it does not reach every container that holds the paragraph.
    Lazy,
    Indented,
    Fenced {
        marker: u8,
        length: usize,
    },
    Html(u8),
    /// An open display formula, whose lines are its content.
    Display,
}

/// A construct that the bytes of a line so far could still become.
#[derive(Clone, Copy, Debug)]
pub enum Pending {
    /// A run of `#` that could open an ATX heading.
    Heading(usize),
    /// A run of backticks or tildes that could open a code fence, and whether its info string
    /// started.
    Fence {
        marker: u8,
        count: usize,
        info: bool,
    },
    /// A run that could close the open code fence, and whether spaces or tabs follow it.
    Close { count: usize, tail: bool },
    /// Marks that could form a setext underline or a thematic break.
    Marks {
        marker: u8,
        count: usize,
        setext: bool,
        rule: bool,
        spaced: bool,
    },
    /// A `<` that could start an HTML block. `ruled_out` says that kinds 1 to 6 no longer can,
    /// and `tag` reads the line for kind 7.
    Html { ruled_out: bool, tag: Option<Tag> },
    /// A run of `$` that could open a display formula with exactly two.
    Dollars(usize),
    /// A backslash that could open a display formula with `\[`.
    Backslash,
}

/// The kind that a line settles as before its end.
#[derive(Clone, Copy, Debug)]
pub enum Verdict {
    Text,
    Heading(usize),
    Code,
    HtmlStart(u8),
    Html,
    /// The opening delimiter of a display formula.
    Display(Opener),
    /// A line of a display formula's content.
    Formula,
}

/// What the first byte of a leaf block tells about its line.
pub enum Begin {
    Known(Verdict),
    Pending(Pending),
}

/// Classifies the first byte of a leaf block that is not a space or a tab, which sits `indent`
/// columns after the start of the innermost container's content, where `math` holds the display
/// delimiters that may open a formula on the line.
pub fn begin(context: Context, byte: u8, indent: usize, math: MathDelimiters) -> Begin {
    let paragraph = context == Context::Paragraph;
    let continues = matches!(context, Context::Paragraph | Context::Lazy);
    match context {
        Context::Fenced { marker, .. } if indent < CODE_INDENT && byte == marker => {
            Begin::Pending(Pending::Close {
                count: 1,
                tail: false,
            })
        }
        Context::Fenced { .. } => Begin::Known(Verdict::Code),
        Context::Html(_) => Begin::Known(Verdict::Html),
        Context::Display => Begin::Known(Verdict::Formula),
        _ if indent >= CODE_INDENT => Begin::Known(if continues {
            Verdict::Text
        } else {
            Verdict::Code
        }),
        _ => {
            let marks = |setext, rule| Pending::Marks {
                marker: byte,
                count: 1,
                setext,
                rule,
                spaced: false,
            };
            Begin::Pending(match byte {
                b'#' => Pending::Heading(1),
                b'`' | b'~' => Pending::Fence {
                    marker: byte,
                    count: 1,
                    info: false,
                },
                b'<' => Pending::Html {
                    ruled_out: false,
                    tag: (!paragraph).then(Tag::new),
                },
                b'=' if paragraph => marks(true, false),
                b'-' => marks(paragraph, true),
                b'*' | b'_' => marks(false, true),
                b'$' if math.contains(MathDelimiters::DOUBLE_DOLLAR) => Pending::Dollars(1),
                b'\\' if math.contains(MathDelimiters::BRACKETS) => Pending::Backslash,
                _ => return Begin::Known(Verdict::Text),
            })
        }
    }
}

/// Feeds one more byte to a pending construct and returns the line's kind once it settles.
pub fn step(
    pending: &mut Pending,
    context: Context,
    bytes: &[u8],
    first: usize,
    at: usize,
) -> Option<Verdict> {
    let byte = bytes[at];
    let space = byte == b' ' || byte == b'\t';
    match pending {
        Pending::Heading(count) if byte == b'#' => {
            *count += 1;
            (*count > 6).then_some(Verdict::Text)
        }
        Pending::Heading(count) => Some(if space {
            Verdict::Heading(*count)
        } else {
            Verdict::Text
        }),
        Pending::Fence {
            marker,
            count,
            info,
        } => {
            if !*info && byte == *marker {
                *count += 1;
                None
            } else if *count < 3 {
                Some(Verdict::Text)
            } else {
                *info = true;
                (*marker == b'`' && byte == b'`').then_some(Verdict::Text)
            }
        }
        Pending::Close { count, tail } => {
            let Context::Fenced { marker, length } = context else {
                return Some(Verdict::Code);
            };
            if byte == marker && !*tail {
                *count += 1;
                None
            } else if space && *count >= length {
                *tail = true;
                None
            } else {
                Some(Verdict::Code)
            }
        }
        Pending::Marks {
            marker,
            count,
            setext,
            rule,
            spaced,
        } => {
            if byte == *marker {
                *count += 1;
                *setext &= !*spaced;
            } else if space {
                *spaced = true;
            } else {
                *setext = false;
                *rule = false;
            }
            (!*setext && !*rule).then_some(Verdict::Text)
        }
        Pending::Html { ruled_out, tag } => {
            if let Some(reader) = tag
                && !reader.step(byte)
            {
                *tag = None;
            }
            if !*ruled_out {
                match html::start(&bytes[first..=at], false) {
                    Start::Kind(kind) => return Some(Verdict::HtmlStart(kind)),
                    Start::No => *ruled_out = true,
                    Start::More => {}
                }
            }
            (*ruled_out && tag.is_none()).then_some(Verdict::Text)
        }
        Pending::Dollars(count) if byte == b'$' => {
            *count += 1;
            (*count > 2).then_some(Verdict::Text)
        }
        Pending::Dollars(count) => Some(if *count == 2 {
            Verdict::Display(Opener::DoubleDollar)
        } else {
            Verdict::Text
        }),
        Pending::Backslash => Some(if byte == b'[' {
            Verdict::Display(Opener::Bracket)
        } else {
            Verdict::Text
        }),
    }
}
