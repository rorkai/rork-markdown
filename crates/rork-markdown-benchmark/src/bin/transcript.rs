//! Streams each document it is given through the core and prints the transcript of its elements
//! that `make check-abi` compares with the Swift program's.
//!
//! The arguments are the paths of the documents, which are read in the order given. Each document
//! streams with math on in the appends that [`appends`] returns, and the document's content follows
//! the parser after each of them. After the finish, the document is reset to generation 2 with its
//! whole text and finished again.
//!
//! The transcript gives what each call changed, with a digest of the elements that changed, and
//! every element in full after each finish.

use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use rork_markdown_benchmark::appends;
use rork_markdown_core::{MathDelimiters, Parser, Record};
use rork_markdown_layout::content::{
    DocumentContent, DocumentContentChange, PartChange, PartContent, TextElement,
};
use rork_markdown_layout::display_list::WritingDirection;

fn main() -> ExitCode {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("Pass the paths of the documents to stream.");
        return ExitCode::FAILURE;
    }
    let mut transcript = String::new();
    for path in &paths {
        let Ok(text) = fs::read_to_string(path) else {
            eprintln!("Cannot read {path} as UTF-8 text.");
            return ExitCode::FAILURE;
        };
        let name = Path::new(path)
            .file_name()
            .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned());
        stream(&name, &text, &mut transcript);
    }
    print!("{transcript}");
    ExitCode::SUCCESS
}

/// Streams one document and writes its part of the transcript.
fn stream(name: &str, text: &str, transcript: &mut String) {
    let _ = writeln!(transcript, "document {name}");
    let mut parser = Parser::with_math(MathDelimiters::ALL);
    let mut content = DocumentContent::new();
    for (index, piece) in appends(text).iter().enumerate() {
        let _ = parser.push(piece.as_bytes());
        let _ = writeln!(transcript, "append {}", index + 1);
        let change = content.update(&mut parser);
        write_change(&change, &content, transcript);
    }
    let _ = parser.finish();
    transcript.push_str("finish\n");
    let change = content.update(&mut parser);
    write_change(&change, &content, transcript);
    write_elements(&content, transcript);
    let _ = parser.reset(2, text.as_bytes());
    transcript.push_str("reset 2\n");
    let change = content.update(&mut parser);
    write_change(&change, &content, transcript);
    let _ = parser.finish();
    transcript.push_str("finish\n");
    let change = content.update(&mut parser);
    write_change(&change, &content, transcript);
    write_elements(&content, transcript);
}

/// Writes every element of the document.
fn write_elements(content: &DocumentContent, transcript: &mut String) {
    for (_, elements) in (0..content.part_count()).filter_map(|index| content.part(index)) {
        for element in elements.elements() {
            write_element(element, transcript);
        }
    }
}

fn write_change(
    change: &DocumentContentChange,
    content: &DocumentContent,
    transcript: &mut String,
) {
    for part in &change.parts {
        let Some((id, elements)) = content.part(part.index) else {
            let _ = writeln!(transcript, "part {} has no index", part.id);
            continue;
        };
        let elements = elements.elements();
        let (change, first, record) = match part.change {
            PartChange::New => ("new", 0, 0),
            PartChange::Replaced => ("replaced", 0, 0),
            PartChange::Elements { from, record } => ("units", from, record),
        };
        let mut changed = String::new();
        for element in &elements[first..elements.len() - part.same_element_count] {
            write_element(element, &mut changed);
        }
        let _ = writeln!(
            transcript,
            "part {id} at {} {change} {first} record {record} of {} same {} fnv1a={:016x}",
            part.index,
            elements.len(),
            part.same_element_count,
            fnv1a(changed.bytes().map(u64::from))
        );
    }
    for id in &change.removed {
        let _ = writeln!(transcript, "removed {id}");
    }
    if let Some(start) = content.hidden_wait() {
        let _ = writeln!(transcript, "waiting {start}");
    }
}

/// Writes everything that an element holds, with its text and its strings as digests.
fn write_element(element: &TextElement, transcript: &mut String) {
    let content = match element.content {
        PartContent::Text => "text",
        PartContent::Marker => "marker",
        PartContent::Card => "card",
    };
    let direction = match element.direction {
        Some(WritingDirection::LeftToRight) => "left-to-right",
        Some(WritingDirection::RightToLeft) => "right-to-left",
        None => "natural",
    };
    let (strings, ends) = element.strings();
    let _ = write!(
        transcript,
        "unit {} {content} {direction} first={} digits={} counts={},{},{} images={} strings={},{}",
        element.block,
        element.first_record,
        element.marker_digits,
        element.counts.half_ems,
        element.counts.paragraphs,
        element.counts.line_breaks,
        element.has_images_outside_tables(),
        ends.len(),
        strings.len(),
    );
    if let Some(children) = &element.children {
        let _ = write!(transcript, " children={}..{}", children.start, children.end);
    }
    let _ = writeln!(
        transcript,
        "\n  source {}+{} fnv1a={:016x}",
        element.text_start,
        element.text.len(),
        fnv1a(element.text.iter().copied().map(u64::from))
    );
    for container in &element.containers {
        let _ = writeln!(
            transcript,
            "  container {} {} {}",
            container.record, container.position, container.marker_digits
        );
    }
    for cut in &element.cuts {
        let _ = writeln!(
            transcript,
            "  cut {} {} {}",
            cut.record, cut.first_position, cut.marker_digits
        );
    }
    for quote in &element.open_quotes {
        let _ = writeln!(transcript, "  open-quote {quote}");
    }
    for record in &element.card_containers {
        write_record("around", record, transcript);
    }
    for record in &element.records {
        write_record("record", record, transcript);
    }
    let mut start = 0;
    for &end in ends {
        let string = &strings.as_bytes()[start..end as usize];
        let _ = writeln!(
            transcript,
            "  string {} fnv1a={:016x}",
            string.len(),
            fnv1a(string.iter().copied().map(u64::from))
        );
        start = end as usize;
    }
}

fn write_record(label: &str, record: &Record, transcript: &mut String) {
    let [first, second, third, fourth] = record.values;
    let _ = writeln!(
        transcript,
        "  {label} {} flags={} depth={} size={} {}..{} values={first},{second},{third},{fourth}",
        record.kind as u16, record.flags, record.depth, record.size, record.start, record.end,
    );
}

/// Returns the 64-bit FNV-1a hash of numbers, each taken as one step.
fn fnv1a(numbers: impl Iterator<Item = u64>) -> u64 {
    numbers.fold(0xCBF2_9CE4_8422_2325, |hash, number| {
        (hash ^ number).wrapping_mul(0x0000_0100_0000_01B3)
    })
}
