//! The shared benchmark documents, which `fixtures/documents` holds, and the generator that writes
//! them.
//!
//! Each document is synthetic and comes from a fixed seed, so it is the same on every run and
//! every machine. A document can also be generated larger than the committed one, which is how
//! the benchmark checks that time grows linearly with the input.

use std::fmt::Write;

/// A shape of document that the benchmark streams.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// The file name of the committed document in `fixtures/documents`, without the extension.
    pub name: &'static str,
    generate: fn(usize) -> String,
}

impl Shape {
    /// Returns the document at `scale` times its committed size.
    ///
    /// A scale of 1 returns the committed document. A larger scale repeats the shape's unit, such
    /// as a section, a step, a code line or a table row, until the document is that many times
    /// larger, so the result keeps the shape. A scale of 0 reads as 1.
    #[must_use]
    pub fn generate(&self, scale: usize) -> String {
        (self.generate)(scale.max(1))
    }
}

/// The shapes of the shared documents, in the order the benchmark reports them.
pub const SHAPES: [Shape; 7] = [
    Shape {
        name: "mixed",
        generate: mixed,
    },
    Shape {
        name: "steps",
        generate: steps,
    },
    Shape {
        name: "math",
        generate: math,
    },
    Shape {
        name: "code-400",
        generate: |scale| code(400 * scale),
    },
    Shape {
        name: "code-2000",
        generate: |scale| code(2000 * scale),
    },
    Shape {
        name: "table-1000",
        generate: |scale| table_document(1000 * scale),
    },
    Shape {
        name: "paragraph",
        generate: paragraph_document,
    },
];

/// Splits a document into the appends that the benchmark streams, of 24 to 42 bytes each.
///
/// An append that would end inside a UTF-8 sequence takes the rest of the sequence too, because a
/// model streams whole characters. The sizes come from a fixed seed, so every run splits a document
/// the same way. `ios/Checks/StreamChecks/DocumentAppends.swift`, which the Swift checks and the
/// benchmark app share, splits a document with the same generator, so a change here needs the same
/// change there.
#[must_use]
pub fn appends(text: &str) -> Vec<&str> {
    let mut random = Random::new(0x2545_F491_4F6C_DD1D);
    let mut appends = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + random.between(24, 42)).min(text.len());
        while !text.is_char_boundary(end) {
            end += 1;
        }
        appends.push(&text[start..end]);
        start = end;
    }
    appends
}

/// The size in bytes that the long documents grow to, before they end at the next unit.
const LONG_DOCUMENT: usize = 318 * 1024;

/// The size in bytes of the long paragraph, before it ends at the next sentence.
const LONG_PARAGRAPH: usize = 64 * 1024;

/// A xorshift generator, which makes the documents the same on every platform.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        let mut state = self.0;
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        self.0 = state;
        state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Returns a number from `low` to `high`, both included.
    fn between(&mut self, low: usize, high: usize) -> usize {
        let span = u64::try_from(high - low + 1).unwrap_or(u64::MAX);
        low + usize::try_from(self.next() % span).unwrap_or(0)
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.between(0, items.len() - 1)]
    }
}

const WORDS: &[&str] = &[
    "the", "parser", "reads", "each", "line", "and", "keeps", "state", "for", "open", "blocks",
    "a", "value", "returns", "when", "input", "ends", "list", "item", "table", "row", "cell",
    "text", "buffer", "offset", "range", "update", "stream", "layout", "view", "after", "before",
    "every", "new", "old", "with", "without", "from", "into", "over", "under", "small", "large",
    "first", "last", "next", "order", "index", "count", "width", "height", "color", "theme",
    "font", "size", "page", "scroll", "frame", "patch", "record", "tree", "node", "child",
    "parent", "depth", "limit", "rule", "case", "test", "check", "result", "error", "option",
    "flag", "step", "path", "file", "name", "key", "map", "set", "queue", "task", "clock", "timer",
];

const JAPANESE: &[&str] = &[
    "このライブラリは、長い返信でも一定の速さで文字を表示できるように設計されています。",
    "表の各行は個別に配置されるため、新しい行が届いても前の行は再計算されません。",
    "日本語の文章は、行の折り返しが単語の区切りではなく文字の単位で行われます。",
];

fn sentence(random: &mut Random) -> String {
    let count = random.between(6, 16);
    let mut text = String::new();
    for index in 0..count {
        if index > 0 {
            text.push(' ');
        }
        let word = random.pick(WORDS);
        let word = if index == 0 {
            let mut characters = word.chars();
            characters.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + characters.as_str()
            })
        } else {
            word.to_owned()
        };
        match random.between(0, 19) {
            0 => {
                let _ = write!(text, "`{word}`");
            }
            1 => {
                let _ = write!(text, "**{word}**");
            }
            2 => {
                let _ = write!(text, "*{word}*");
            }
            3 => {
                let page = random.between(1, 999);
                let _ = write!(text, "[{word}](https://example.com/docs/{page})");
            }
            4 => {
                let _ = write!(text, "~~{word}~~");
            }
            _ => text += &word,
        }
    }
    text.push('.');
    text
}

fn paragraph(random: &mut Random) -> String {
    let count = random.between(2, 5);
    let sentences: Vec<String> = (0..count).map(|_| sentence(random)).collect();
    sentences.join(" ")
}

const INLINE_FORMULAS: &[&str] = &[
    "$x$",
    "$x^2 + y^2 = r^2$",
    "$\\frac{a}{b}$",
    "$O(n \\log n)$",
    "$\\sum_{i=1}^{n} i$",
    "$\\sqrt{2}$",
    "\\(\\alpha + \\beta\\)",
    "\\(e^{i\\pi} + 1 = 0\\)",
];

const PRICES_AND_VARIABLES: &[&str] = &["$5", "$12.99", "US$40", "$1,200", "$HOME", "$PATH"];

const DISPLAY_FORMULAS: &[&str] = &[
    "\\int_0^1 x^2 \\, dx = \\frac{1}{3}",
    "\\sum_{k=0}^{n} \\binom{n}{k} = 2^n",
    "\\lim_{n \\to \\infty} \\left(1 + \\frac{1}{n}\\right)^n = e",
    "\\mathbf{A} \\mathbf{x} = \\mathbf{b}",
    "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}",
];

/// Returns a sentence whose words include inline formulas, prices and shell variables.
fn math_sentence(random: &mut Random) -> String {
    let count = random.between(6, 16);
    let words: Vec<&str> = (0..count)
        .map(|_| match random.between(0, 19) {
            0 | 1 => random.pick(INLINE_FORMULAS),
            2 => random.pick(PRICES_AND_VARIABLES),
            _ => random.pick(WORDS),
        })
        .collect();
    words.join(" ") + "."
}

fn code_lines(random: &mut Random, lines: usize, indent: &str) -> String {
    let mut text = String::new();
    for index in 0..lines {
        text += indent;
        text += &" ".repeat(random.between(0, 3) * 4);
        match random.between(0, 3) {
            0 => {
                let input = random.between(0, 99);
                let factor = random.between(0, 9999);
                let _ = writeln!(
                    text,
                    "let value_{index} = compute(input_{input}, {factor});"
                );
            }
            1 => {
                let count = random.between(0, 99);
                let _ = writeln!(
                    text,
                    "if count_{count} > limit {{ return Err(Error::TooLong({index})); }}"
                );
            }
            2 => {
                let factor = random.between(1, 64);
                let _ = writeln!(text, "total += items[{index}].width * {factor} / scale;");
            }
            _ => {
                let words = [random.pick(WORDS), random.pick(WORDS), random.pick(WORDS)];
                let _ = writeln!(text, "// {}", words.join(" "));
            }
        }
    }
    text
}

fn code_block(random: &mut Random, lines: usize) -> String {
    format!("```rust\n{}```\n", code_lines(random, lines, ""))
}

fn table(random: &mut Random, rows: usize) -> String {
    let mut text = String::from("| Name | Value | Unit | Note |\n| --- | ---: | :---: | --- |\n");
    for _ in 0..rows {
        let name = random.pick(WORDS);
        let value = random.between(1, 99_999);
        let note = [random.pick(WORDS), random.pick(WORDS)];
        let code = random.pick(WORDS);
        let _ = writeln!(
            text,
            "| {name} | {value} | ms | {} `{code}` |",
            note.join(" ")
        );
    }
    text
}

/// A document of many short sections, each with a heading, paragraphs and one list, code block,
/// table or quote.
fn mixed(scale: usize) -> String {
    let mut random = Random::new(0x9E37_79B9_7F4A_7C15);
    let mut text = String::new();
    let mut section = 1;
    while text.len() < LONG_DOCUMENT * scale {
        let _ = write!(text, "## Section {section}\n\n");
        section += 1;
        for _ in 0..random.between(1, 3) {
            text += &paragraph(&mut random);
            text += "\n\n";
        }
        if section % 8 == 0 {
            let first = random.pick(JAPANESE);
            let second = random.pick(JAPANESE);
            let _ = write!(text, "{first}{second}\n\n");
        }
        match random.between(0, 6) {
            0 => {
                for _ in 0..random.between(3, 7) {
                    let _ = writeln!(text, "- {}", sentence(&mut random));
                }
            }
            1 => {
                for number in 1..=random.between(3, 7) {
                    let _ = writeln!(text, "{number}. {}", sentence(&mut random));
                }
            }
            2 | 3 => {
                let lines = random.between(8, 60);
                text += &code_block(&mut random, lines);
            }
            4 => {
                let rows = random.between(5, 15);
                text += &table(&mut random, rows);
            }
            _ => {
                let first = sentence(&mut random);
                let second = sentence(&mut random);
                let _ = writeln!(text, "> {first}\n> {second}");
            }
        }
        text.push('\n');
    }
    text
}

/// A document that is one numbered list of steps, each with a paragraph, a code block and another
/// paragraph.
fn steps(scale: usize) -> String {
    let mut random = Random::new(0x1234_5678_9ABC_DEF1);
    let mut text = String::from("Follow these steps.\n\n");
    let mut number = 1;
    while text.len() < LONG_DOCUMENT * scale {
        let marker = format!("{number}. ");
        let indent = " ".repeat(marker.len());
        text += &marker;
        text += &paragraph(&mut random);
        text += "\n\n";
        let lines = random.between(8, 40);
        let code = code_lines(&mut random, lines, &indent);
        let _ = write!(text, "{indent}```rust\n{code}{indent}```\n\n");
        text += &indent;
        text += &paragraph(&mut random);
        text += "\n\n";
        number += 1;
    }
    text
}

/// A document of many short sections, each with a heading, paragraphs whose prose holds inline
/// formulas, prices and shell variables, and one display formula, math fence, list or quote.
fn math(scale: usize) -> String {
    let mut random = Random::new(0x2F69_3B1C_7D45_A8E3);
    let mut text = String::new();
    let mut section = 1;
    while text.len() < LONG_DOCUMENT * scale {
        let _ = write!(text, "## Section {section}\n\n");
        section += 1;
        for _ in 0..random.between(1, 3) {
            let count = random.between(2, 5);
            let sentences: Vec<String> = (0..count).map(|_| math_sentence(&mut random)).collect();
            text += &sentences.join(" ");
            text += "\n\n";
        }
        let formula = random.pick(DISPLAY_FORMULAS);
        match random.between(0, 4) {
            0 => {
                let _ = writeln!(text, "$$\n{formula}\n$$");
            }
            1 => {
                let _ = writeln!(text, "\\[\n{formula}\n\\]");
            }
            2 => {
                let _ = writeln!(text, "```math\n{formula}\n```");
            }
            3 => {
                for _ in 0..random.between(3, 7) {
                    let _ = writeln!(text, "- {}", math_sentence(&mut random));
                }
            }
            _ => {
                let sentence = math_sentence(&mut random);
                let _ = writeln!(text, "> {sentence}\n>\n> $$\n> {formula}\n> $$");
            }
        }
        text.push('\n');
    }
    text
}

/// A document that holds one code block of `lines` lines.
fn code(lines: usize) -> String {
    let mut random = Random::new(0xDEAD_BEEF_CAFE_F00D);
    format!("Here is the file.\n\n{}", code_block(&mut random, lines))
}

/// A document that holds one table of `rows` rows.
fn table_document(rows: usize) -> String {
    let mut random = Random::new(0x0BAD_F00D_1234_5678);
    format!("The results follow.\n\n{}", table(&mut random, rows))
}

/// A document that is one paragraph on a single line.
fn paragraph_document(scale: usize) -> String {
    let mut random = Random::new(0x5DEE_CE66_D1CE_4E5B);
    let mut text = sentence(&mut random);
    while text.len() < LONG_PARAGRAPH * scale {
        text.push(' ');
        text += &sentence(&mut random);
    }
    text.push('\n');
    text
}
