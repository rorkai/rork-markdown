//! Builds the documents of a case and cuts them into the steps that a host takes.

use rork_markdown_core::MathDelimiters;

use super::case::{Case, Step};
use super::random::Random;

/// The Markdown that documents are cut from, besides the lines that the generator builds itself.
#[derive(Default)]
pub struct Corpus {
    /// Short documents, such as the examples of the `CommonMark` spec.
    pub examples: Vec<String>,
    /// Long documents, such as the shared documents in `fixtures/documents`.
    pub documents: Vec<Vec<u8>>,
}

/// The longest document in bytes, which keeps a case fast enough to check after every step.
const LONGEST: usize = 4096;

/// Container markers that start a line, some of them repeated to nest.
const CONTAINERS: [&str; 14] = [
    "> ", ">", " > ", "- ", "* ", "+ ", "1. ", "2) ", "10. ", "-\t", "  ", "    ", "\t", "   - ",
];

/// Text that may turn a line into a leaf block of its own, or close one.
const LEADERS: [&str; 63] = [
    "# ",
    "## ",
    "###### ",
    "####### ",
    "#",
    "```",
    "````",
    "~~~",
    "``` rust",
    "~~~ a`b",
    "```a`b",
    "    ",
    "---",
    "***",
    "_ _ _",
    "===",
    "--",
    "- - -",
    "<div>",
    "</div>",
    "<pre>",
    "</pre>",
    "<script>",
    "</script>",
    "<style>",
    "<textarea>",
    "<!-- ",
    "-->",
    "<?x",
    "?>",
    "<!DOCTYPE html>",
    "<![CDATA[",
    "]]>",
    "<a href=\"x\">",
    "</b>",
    "<custom-tag>",
    "[a]: /url \"title\"",
    "[a]:",
    "[a]: <b c>",
    "[ ] ",
    "[x]",
    "[X]\t",
    "[ ]\\",
    "[x]: /x",
    "[a label of more than sixty four characters shows before its bracket",
    "[a label of more than sixty four characters shows before its bracket]: /url",
    "'title'",
    "| a | b |",
    "| --- | :-: |",
    "a | b",
    "-|-",
    "|:-|",
    "|",
    "| `c\\|d` |",
    "$$",
    "\\[",
    "\\]",
    "\\",
    "$$$",
    "$$ x",
    "\\[x\\]",
    "```math",
    "~~~ math x",
];

/// Words and inline syntax, with text that UTF-8 and UTF-16 encode in more than one unit.
const WORDS: [&str; 79] = [
    "word",
    "alpha beta",
    "`code`",
    "*em*",
    "**strong**",
    "_a_",
    "[link](/url)",
    "![image](/a.png)",
    "<https://example.com>",
    "&amp;",
    "&#123;",
    "\\*",
    "é",
    "e\u{301}",
    "日本語",
    "😀",
    "👩\u{200D}👩\u{200D}👧",
    "\u{200F}",
    "\u{FEFF}",
    "\u{2028}",
    "\u{85}",
    "\0",
    "\t",
    "  ",
    "#",
    "-",
    ">",
    "`",
    "~",
    "<",
    "[",
    "]",
    "*",
    "_",
    "***",
    "![",
    "](",
    ")",
    "](/u \"t\")",
    "[a]",
    "[a][]",
    "[b][a]",
    "<https://a.example/?b=1&amp;c=2>",
    "*a **b** c*",
    "~~struck~~",
    "~a~",
    "~~",
    "~~~",
    "www.example.com",
    "https://a.example/b_c?d=(e)",
    "(www.a.example).",
    "a.b@example.com",
    "mailto:a@b.example",
    "xmpp:a@b.example/c",
    "@",
    "http://",
    "$x$",
    "$x_1 * y$",
    "$$x^2$$",
    "\\(a\\)",
    "$",
    "\\(",
    "$5",
    "$5.99",
    "US$",
    "a$b$",
    "$x$th",
    "$$$",
    "$HOME",
    "$?",
    "\\$",
    "\\)",
    "\\|",
    "\\fr",
    "\\frac{a}{b}",
    "\\begin{ali",
    "\\begin{align}",
    "\\color{red}",
    "\u{600}",
];

/// Marks that open and close emphasis, strikethrough, code spans and links, with words in several
/// scripts and the punctuation that decides whether a run can open or close.
const STYLED: [&str; 37] = [
    "*", "*", "*", "**", "**", "**", "***", "****", "~~", "~~", "~", "~~~", "_", "__", "`", "`",
    "word", "a", "b", "7", "重点", "نص", "é", ".", "!", "\"", "。", "「", "\n", "\n", "\n\n", "[",
    "[", "![", "](", "](u)", ")",
];

/// Line ends, weighted toward LF, with a hard break and a missing end among them.
const ENDINGS: [&str; 12] = [
    "\n", "\n", "\n", "\n", "\n", "\n", "\r\n", "\r\n", "\r", "  \n", "\\\n", "",
];

/// Blank lines, some of them holding spaces or a tab.
const BLANKS: [&str; 5] = ["\n", "\n", "  \n", "\t\n", "\r\n"];

/// Malformed UTF-8, such as a lone continuation byte, a cut sequence, an encoded surrogate, an
/// overlong form and a code point past U+10FFFF.
const MALFORMED: [&[u8]; 8] = [
    &[0x80],
    &[0xC3],
    &[0xE2, 0x82],
    &[0xF0, 0x9F, 0x98],
    &[0xFF],
    &[0xED, 0xA0, 0x80],
    &[0xC0, 0xAF],
    &[0xF4, 0x90, 0x80, 0x80],
];

/// Bytes that a mutation writes over another byte, most of them Markdown syntax.
const SYNTAX: &[u8] = b" \t\r\n>-*+#`~<[]!|\\=_0123456789";

/// Returns one case, which turns TeX formulas on half of the time.
pub fn case(random: &mut Random, corpus: &Corpus) -> Case {
    let math = math(random);
    let chunks = Chunks::pick(random);
    let mut steps = Vec::new();
    let replies = if random.one_in(6) { 2 } else { 1 };
    for index in 0..replies {
        let reply = reply(random, corpus);
        let mut rest = reply.as_slice();
        if index > 0 {
            if random.one_in(2) {
                steps.push(Step::Finish);
            }
            let (first, later) = reply.split_at(random.below(reply.len() + 1));
            steps.push(Step::Reset(first.to_vec()));
            rest = later;
        }
        split(random, chunks, rest, &mut steps);
    }
    if !random.one_in(10) {
        steps.push(Step::Finish);
        if random.one_in(4) {
            steps.push(Step::Snapshot);
        }
        if random.one_in(10) {
            steps.push(Step::Push(b"late".to_vec()));
        }
    }
    Case { math, steps }
}

/// Returns the TeX delimiters of a case, which are none half of the time, all of them a quarter
/// of the time and otherwise a random set.
fn math(random: &mut Random) -> MathDelimiters {
    if random.one_in(2) {
        return MathDelimiters::default();
    }
    if random.one_in(2) {
        return MathDelimiters::ALL;
    }
    let mut math = MathDelimiters::default();
    for delimiter in [
        MathDelimiters::DOLLAR,
        MathDelimiters::DOUBLE_DOLLAR,
        MathDelimiters::PARENTHESES,
        MathDelimiters::BRACKETS,
        MathDelimiters::FENCE,
    ] {
        if random.one_in(2) {
            math = math | delimiter;
        }
    }
    math
}

/// How a case cuts its documents into chunks.
#[derive(Clone, Copy)]
enum Chunks {
    Bytes,
    Small,
    Medium,
    Large,
    Whole,
}

impl Chunks {
    fn pick(random: &mut Random) -> Self {
        match random.below(20) {
            0 => Self::Bytes,
            1..=6 => Self::Small,
            7..=13 => Self::Medium,
            14..=17 => Self::Large,
            _ => Self::Whole,
        }
    }

    fn size(self, random: &mut Random) -> usize {
        match self {
            Self::Bytes => 1,
            Self::Small => random.between(1, 4),
            Self::Medium => random.between(1, 16),
            Self::Large => random.between(1, 128),
            Self::Whole => usize::MAX,
        }
    }
}

/// Cuts `bytes` into chunks at any byte, with a lost patch, a snapshot or an empty push now and
/// then.
fn split(random: &mut Random, chunks: Chunks, mut bytes: &[u8], steps: &mut Vec<Step>) {
    while !bytes.is_empty() {
        let (chunk, rest) = bytes.split_at(chunks.size(random).min(bytes.len()));
        bytes = rest;
        steps.push(if random.one_in(40) {
            Step::Lose(chunk.to_vec())
        } else {
            Step::Push(chunk.to_vec())
        });
        if random.one_in(60) {
            steps.push(Step::Snapshot);
        }
        if random.one_in(80) {
            steps.push(Step::Push(Vec::new()));
        }
    }
}

/// Returns a document from one of the sources, mutated a few times.
fn reply(random: &mut Random, corpus: &Corpus) -> Vec<u8> {
    if random.one_in(6) {
        return styled(random);
    }
    let mut reply = match random.below(10) {
        4..=6 if !corpus.examples.is_empty() => examples(random, &corpus.examples),
        7 | 8 if !corpus.documents.is_empty() => window(random, &corpus.documents),
        9 => nesting(random),
        _ => lines(random),
    };
    for _ in 0..random.below(4) {
        mutate(random, &mut reply);
    }
    if random.one_in(8) {
        let ending: &[u8] = if random.one_in(2) { b"\r\n" } else { b"\r" };
        reply = reply
            .iter()
            .flat_map(|&byte| {
                if byte == b'\n' {
                    ending.to_vec()
                } else {
                    vec![byte]
                }
            })
            .collect();
    }
    reply.truncate(LONGEST);
    reply
}

/// Returns lines built from container markers, block leaders, words and line ends.
fn lines(random: &mut Random) -> Vec<u8> {
    let mut reply = Vec::new();
    for _ in 0..random.between(1, 24) {
        if random.one_in(5) {
            reply.extend_from_slice(random.pick(&BLANKS).as_bytes());
            continue;
        }
        for _ in 0..random.below(4) {
            reply.extend_from_slice(random.pick(&CONTAINERS).as_bytes());
        }
        if random.one_in(2) {
            reply.extend_from_slice(random.pick(&LEADERS).as_bytes());
        }
        for _ in 0..random.below(6) {
            reply.extend_from_slice(random.pick(&WORDS).as_bytes());
            if random.one_in(2) {
                reply.push(b' ');
            }
        }
        reply.extend_from_slice(random.pick(&ENDINGS).as_bytes());
    }
    reply
}

/// Returns words among runs that may open and close styles, which comrak reads as well.
fn styled(random: &mut Random) -> Vec<u8> {
    let mut reply = Vec::new();
    for _ in 0..random.between(2, 24) {
        reply.extend_from_slice(random.pick(&STYLED).as_bytes());
        if random.one_in(3) {
            reply.push(b' ');
        }
    }
    reply
}

/// Returns one to four examples, one after the other.
fn examples(random: &mut Random, examples: &[String]) -> Vec<u8> {
    let mut reply = Vec::new();
    for _ in 0..random.between(1, 4) {
        reply.extend_from_slice(random.pick(examples).as_bytes());
        if random.one_in(3) {
            reply.push(b'\n');
        }
    }
    reply
}

/// Returns up to 2 KB of a document from any byte on, which may cut a UTF-8 sequence.
fn window(random: &mut Random, documents: &[Vec<u8>]) -> Vec<u8> {
    let document = random.pick(documents);
    let start = random.below(document.len());
    let end = (start + random.below(2048)).min(document.len());
    document[start..end].to_vec()
}

/// Returns lines that nest quotes and lists around 63 levels deep, the most that records allow.
fn nesting(random: &mut Random) -> Vec<u8> {
    let mut reply = Vec::new();
    for _ in 0..random.between(1, 3) {
        for _ in 0..random.between(20, 72) {
            reply.extend_from_slice(random.pick(&["> ", ">", "- ", "1. "]).as_bytes());
        }
        reply.extend_from_slice(b"text\n");
    }
    reply
}

/// Inserts, deletes, repeats or overwrites a few bytes somewhere in the document.
fn mutate(random: &mut Random, reply: &mut Vec<u8>) {
    let at = random.below(reply.len() + 1);
    let end = (at + random.between(1, 16)).min(reply.len());
    match random.below(5) {
        0 => {
            let tokens: &[&str] = match random.below(4) {
                0 => &CONTAINERS,
                1 => &LEADERS,
                2 => &WORDS,
                _ => &ENDINGS,
            };
            let token = random.pick(tokens).as_bytes();
            reply.splice(at..at, token.iter().copied());
        }
        1 => {
            reply.drain(at..end);
        }
        2 => {
            let copy = reply[at..end].to_vec();
            reply.splice(at..at, copy);
        }
        3 => {
            let bytes = random.pick(&MALFORMED);
            reply.splice(at..at, bytes.iter().copied());
        }
        _ => {
            if let Some(byte) = reply.get_mut(at) {
                *byte = *random.pick(SYNTAX);
            }
        }
    }
}
