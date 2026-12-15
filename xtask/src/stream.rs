//! Streams text through the core parser into the reference consumer, and describes the model on
//! each side in one form so that a check can compare them.

use std::fmt::Write as _;

use rork_markdown_core::{Document, Parser};
use rork_markdown_oracle::{Consumer, Outcome};

/// Returns a parser that read `bytes` in one push and then finished.
pub fn one_shot(bytes: &[u8]) -> Parser {
    let mut parser = fresh(bytes);
    let _ = parser.finish();
    parser
}

/// Returns a parser that read `bytes` in one push, without a finish.
pub fn fresh(bytes: &[u8]) -> Parser {
    let mut parser = Parser::new();
    let _ = parser.push(bytes);
    parser
}

/// Hands the consumer the text it lacks and then the patch, if there is one.
///
/// `shown` is the length in bytes of the parser's text that the consumer already holds. Returns an
/// error that names the outcome when the consumer does not apply the patch.
pub fn deliver(
    consumer: &mut Consumer,
    parser: &Parser,
    shown: &mut usize,
    patch: Option<&[u8]>,
) -> Result<(), String> {
    let text = parser.text();
    consumer.append(&text[*shown..]);
    *shown = text.len();
    patch.map_or(Ok(()), |patch| apply(consumer, patch))
}

/// Hands the consumer a patch, and returns an error that names the outcome unless the consumer
/// applies it.
pub fn apply(consumer: &mut Consumer, patch: &[u8]) -> Result<(), String> {
    let delivery = consumer.receive(patch);
    if delivery.outcome == Outcome::Applied {
        Ok(())
    } else {
        Err(format!(
            "the consumer rejects the patch with {}",
            delivery.outcome.line()
        ))
    }
}

/// Describes a document's blocks and records, with the strings they reference and the offset from
/// which it shows as plain text.
pub fn model(document: &Document) -> String {
    let mut text = plain_text(document.plain_text_from);
    for block in &document.blocks {
        let _ = write!(text, "[block {}", block.id);
        for record in &block.records {
            let count = record.kind.string_count();
            let strings: Vec<&str> = record.values[..count]
                .iter()
                .map(|&id| document.strings.get(id).unwrap_or_default())
                .collect();
            let values = if count == 0 { record.values } else { [0; 4] };
            let _ = write!(
                text,
                " ({} {} {} {} {}..{} {values:?} {strings:?})",
                u16::from(record.kind),
                record.flags,
                record.depth,
                record.size,
                record.start,
                record.end,
            );
        }
        text.push(']');
    }
    text
}

/// Describes the consumer's model in the form that [`model`] uses.
pub fn consumer_model(consumer: &Consumer) -> String {
    let mut text = plain_text(consumer.plain_text_from());
    for (id, records) in consumer.blocks() {
        let _ = write!(text, "[block {id}");
        for record in records {
            let values = if record.strings.is_empty() {
                record.values
            } else {
                [0; 4]
            };
            let strings: Vec<&str> = record.strings.iter().map(String::as_str).collect();
            let _ = write!(
                text,
                " ({} {} {} {} {}..{} {values:?} {strings:?})",
                record.kind, record.flags, record.depth, record.size, record.start, record.end,
            );
        }
        text.push(']');
    }
    text
}

/// Describes the offset from which a model shows as plain text, or nothing for a model without one.
fn plain_text(from: Option<u32>) -> String {
    from.map_or_else(String::new, |offset| format!("[plain text from {offset}]"))
}
