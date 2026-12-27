//! The steps of a case, how a case runs and how a failing case shrinks.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::{self, Write as _};
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rork_markdown_core::{MathDelimiters, Parser, Record};
use rork_markdown_layout::content::{DocumentContent, PartChange, TextElement};
use rork_markdown_oracle::Consumer;

use super::document::Page;
use super::text;
use crate::spec;
use crate::stream::{apply, consumer_model, deliver, model};

/// The most runs that shrinking one failing case may take.
const SHRINK_RUNS: usize = 20_000;

/// The longest time that shrinking one failing case may take.
const SHRINK_TIME: Duration = Duration::from_secs(120);

thread_local! {
    /// The message and location of the last panic on this thread, which the panic hook keeps.
    static PANIC: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The calls of one case and the parser they run on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    /// The TeX delimiters that the parser reads as math, as [`Parser::with_math`] takes them.
    pub math: MathDelimiters,
    /// The calls that the host makes, in order.
    pub steps: Vec<Step>,
}

/// One call that a host makes on the parser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Pushes a chunk and delivers its patch.
    Push(Vec<u8>),
    /// Pushes a chunk, loses its patch and catches up with a snapshot.
    Lose(Vec<u8>),
    /// Starts a second consumer from a snapshot, which must show the streamed model.
    Snapshot,
    /// Replaces the document with a chunk under a newer generation.
    Reset(Vec<u8>),
    /// Ends the document.
    Finish,
}

impl Step {
    fn bytes_mut(&mut self) -> Option<&mut Vec<u8>> {
        match self {
            Self::Push(bytes) | Self::Lose(bytes) | Self::Reset(bytes) => Some(bytes),
            Self::Snapshot | Self::Finish => None,
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Push(bytes) | Self::Lose(bytes) | Self::Reset(bytes) => bytes.len(),
            Self::Snapshot | Self::Finish => 0,
        }
    }
}

impl fmt::Display for Step {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Push(bytes) => write!(formatter, "push {}", Quoted(bytes)),
            Self::Lose(bytes) => write!(formatter, "push {} and lose its patch", Quoted(bytes)),
            Self::Snapshot => formatter.write_str("snapshot into a second consumer"),
            Self::Reset(bytes) => write!(formatter, "reset to {}", Quoted(bytes)),
            Self::Finish => formatter.write_str("finish"),
        }
    }
}

/// Writes bytes as a quoted string, with control characters and malformed UTF-8 escaped.
pub struct Quoted<'a>(pub &'a [u8]);

impl fmt::Display for Quoted<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_char('"')?;
        for chunk in self.0.utf8_chunks() {
            for character in chunk.valid().chars() {
                write!(formatter, "{}", character.escape_debug())?;
            }
            for byte in chunk.invalid() {
                write!(formatter, "\\x{byte:02X}")?;
            }
        }
        formatter.write_char('"')
    }
}

/// The first thing that went wrong in a case.
#[derive(Debug)]
pub struct Failure {
    /// The index of the step that went wrong.
    pub step: usize,
    /// What went wrong, as a sentence without its final full stop.
    pub problem: String,
}

/// Makes the panic hook keep each panic's message for [`run`] instead of printing it.
pub fn catch_panics() {
    panic::set_hook(Box::new(|info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("The panic has no message.");
        let location = info
            .location()
            .map_or_else(String::new, |location| format!(" at {location}"));
        let problem = format!("the parser panics{location}\n  {message}");
        PANIC.with_borrow_mut(|panic| *panic = Some(problem));
    }));
}

/// Returns the last panic that the hook kept on this thread and forgets it.
pub fn forget_panic() -> Option<String> {
    PANIC.with_borrow_mut(Option::take)
}

/// Runs the steps of a case on a parser that reads the TeX delimiters in `math` as math and
/// returns the first thing that went wrong, including a panic.
pub fn run(steps: &[Step], math: MathDelimiters) -> Result<(), Failure> {
    let mut run = Run {
        parser: Parser::with_math(math),
        math,
        consumer: Consumer::new(),
        layout: Layout::default(),
        shown: 0,
        text: Vec::new(),
        step: 0,
    };
    PANIC.with_borrow_mut(Option::take);
    match panic::catch_unwind(AssertUnwindSafe(|| run.steps(steps))) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(problem)) => Err(Failure {
            step: run.step,
            problem,
        }),
        Err(_) => Err(Failure {
            step: run.step,
            problem: PANIC
                .with_borrow_mut(Option::take)
                .unwrap_or_else(|| "the parser panics".to_owned()),
        }),
    }
}

/// The parser and the consumer of a running case, with the document that the parser read since its
/// last reset.
struct Run {
    parser: Parser,
    math: MathDelimiters,
    consumer: Consumer,
    layout: Layout,
    shown: usize,
    text: Vec<u8>,
    step: usize,
}

impl Run {
    fn steps(&mut self, steps: &[Step]) -> Result<(), String> {
        for (index, step) in steps.iter().enumerate() {
            self.step = index;
            self.take(step)?;
            self.compare()?;
            self.layout.follow(&mut self.parser)?;
        }
        self.layout.finish(&self.parser)
    }

    fn take(&mut self, step: &Step) -> Result<(), String> {
        match step {
            Step::Push(bytes) => {
                let patch = self.push(bytes)?;
                deliver(
                    &mut self.consumer,
                    &self.parser,
                    &mut self.shown,
                    patch.as_deref(),
                )
            }
            Step::Lose(bytes) => {
                let lost = self.push(bytes)?.is_some();
                deliver(&mut self.consumer, &self.parser, &mut self.shown, None)?;
                match self.parser.snapshot() {
                    Some(snapshot) => apply(&mut self.consumer, &snapshot),
                    None if lost => Err("the parser serves no snapshot after a lost patch".into()),
                    None => Ok(()),
                }
            }
            Step::Snapshot => {
                let Some(snapshot) = self.parser.snapshot() else {
                    return Ok(());
                };
                let mut second = Consumer::new();
                second.reset(self.parser.generation(), self.parser.text());
                apply(&mut second, &snapshot)?;
                same(
                    "the consumer that took the snapshot",
                    &consumer_model(&second),
                    "the streamed consumer",
                    &consumer_model(&self.consumer),
                )
            }
            Step::Reset(bytes) => {
                let generation = self.parser.generation() + 1;
                let patch = self
                    .parser
                    .reset(generation, bytes)
                    .map_err(|error| error.to_string())?;
                self.text.clone_from(bytes);
                self.consumer.reset(generation, self.parser.text());
                self.shown = self.parser.text().len();
                apply(&mut self.consumer, &patch)
            }
            Step::Finish => {
                let finished = self.parser.is_finished();
                let patch = self.parser.finish();
                if finished && patch.is_some() {
                    return Err("a second finish returns a patch".into());
                }
                deliver(
                    &mut self.consumer,
                    &self.parser,
                    &mut self.shown,
                    patch.as_deref(),
                )
            }
        }
    }

    /// Pushes a chunk, which belongs to the document unless the document has ended.
    fn push(&mut self, bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
        let finished = self.parser.is_finished();
        let patch = self.parser.push(bytes);
        if !finished {
            self.text.extend_from_slice(bytes);
            Ok(patch)
        } else if patch.is_some() {
            Err("a push after the finish returns a patch".into())
        } else {
            Ok(None)
        }
    }

    /// Compares the parser and the consumer with a parser that read the document so far in one
    /// push, or in one push and a finish once the document has ended.
    ///
    /// Then ends the document right here, on copies of both parsers, whose models must be equal
    /// too. When the parser reads no math and the document holds little besides emphasis, comrak
    /// must find the same content in it, as [`compares_with_comrak`] says.
    fn compare(&self) -> Result<(), String> {
        let mut reference = Parser::with_math(self.math);
        let _ = reference.push(&self.text);
        let name = if self.parser.is_finished() {
            let _ = reference.finish();
            "a one-shot parse"
        } else {
            "one push"
        };
        if self.parser.text() != reference.text() {
            return Err(format!(
                "the parser decodes the document into other text than {name}.\n  the parser: {}\n  {name}: {}",
                Quoted(self.parser.text().as_bytes()),
                Quoted(reference.text().as_bytes())
            ));
        }
        let elements = self.parser.text().encode_utf16().count();
        if self.parser.len_utf16() != elements {
            return Err(format!(
                "the parser counts {} UTF-16 units in a text of {elements}",
                self.parser.len_utf16()
            ));
        }
        let expected = model(reference.document());
        same(
            "the parser",
            &model(self.parser.document()),
            name,
            &expected,
        )?;
        same(
            "the consumer",
            &consumer_model(&self.consumer),
            name,
            &expected,
        )?;
        let mut ended = self.parser.clone();
        let _ = ended.finish();
        let _ = reference.finish();
        same(
            "the parser that ends here",
            &model(ended.document()),
            "a one-shot parse",
            &model(reference.document()),
        )?;
        let text = ended.text();
        if self.math.is_empty() && compares_with_comrak(text) {
            spec::matches_comrak(ended.document(), text)?;
        }
        Ok(())
    }
}

/// The layout of the document, with the parts that a host holds after it applied every change.
#[derive(Default)]
struct Layout {
    content: DocumentContent,
    generation: u64,
    parts: Vec<Part>,
    page: Page,
}

/// The id of a part of the document and its elements.
type Part = (u64, Vec<Arc<TextElement>>);

impl Layout {
    /// Applies what changed in the parser's document, and compares the parts that a host then holds
    /// with those of a layout that reads the document whole.
    fn follow(&mut self, parser: &mut Parser) -> Result<(), String> {
        let starts_over = self.generation != parser.generation();
        if starts_over {
            self.generation = parser.generation();
            self.parts.clear();
        }
        let mut whole = DocumentContent::new();
        let _ = whole.update(&mut parser.clone());
        let change = self.content.update(parser);
        self.parts.retain(|(id, _)| !change.removed.contains(id));
        for part in &change.parts {
            let Some((id, elements)) = self.content.part(part.index) else {
                return Err(format!("the layout has no part {}", part.index));
            };
            let elements = elements.elements();
            if part.change == PartChange::New && part.index <= self.parts.len() {
                self.parts.insert(part.index, (id, elements.to_vec()));
                continue;
            }
            let (from, record) = match part.change {
                PartChange::Elements { from, record } => (from, record),
                PartChange::New | PartChange::Replaced => (0, 0),
            };
            let same = part.same_element_count;
            match self.parts.get_mut(part.index) {
                Some((held, earlier))
                    if *held == id
                        && from + same <= earlier.len()
                        && from + same < elements.len()
                        && (same == 0 || earlier.len() == elements.len()) =>
                {
                    let mut before = descriptions(earlier);
                    let mut now = descriptions(elements);
                    before.retain(|&index, _| (index as usize) < record);
                    now.retain(|&index, _| (index as usize) < record);
                    if before != now {
                        return Err(format!(
                            "part {id} changed before record {record}.\n  before: {before:?}\n  now: {now:?}"
                        ));
                    }
                    let changed = from..earlier.len() - same;
                    earlier.splice(
                        changed,
                        elements[from..elements.len() - same].iter().cloned(),
                    );
                }
                _ => return Err(format!("the change of part {id} names a wrong place")),
            }
        }
        let expected = (0..whole.part_count())
            .filter_map(|index| whole.part(index))
            .map(|(id, elements)| (id, elements.elements().to_vec()));
        let expected: Vec<Part> = expected.collect();
        if self.parts != expected {
            return Err(format!(
                "a host holds other elements than a layout of the whole document.\n  the host: {:?}\n  the layout: {expected:?}",
                self.parts
            ));
        }
        for (_, elements) in &self.parts {
            elements
                .iter()
                .try_for_each(|element| text::check(element))?;
        }
        if self.content.hidden_wait() != whole.hidden_wait() {
            return Err("the layout hides other text than one of the whole document".into());
        }
        let is_complete = parser.is_finished();
        self.page
            .follow(&self.content, &change, starts_over, is_complete)
    }

    /// Compares the places of the blocks with those of the same text laid out whole.
    fn finish(&mut self, parser: &Parser) -> Result<(), String> {
        let mut whole = DocumentContent::new();
        let change = whole.update(&mut parser.clone());
        self.page.finish(&whole, &change)
    }
}

/// Describes the records that the elements of a part hold, by their indexes in the block.
///
/// The records around the elements' own ones leave out their sizes and ranges, which follow from
/// what they hold. The root of a card has the direction of the text around the card.
fn descriptions(elements: &[Arc<TextElement>]) -> BTreeMap<u32, String> {
    let mut descriptions = BTreeMap::new();
    for element in elements {
        let describe = |record: &Record| {
            let (strings, values) = record.values.split_at(record.kind.string_count());
            let strings: Vec<_> = strings.iter().map(|&index| element.string(index)).collect();
            format!("{:?} {} {values:?} {strings:?}", record.kind, record.flags)
        };
        let shared = element.containers.len() - element.card_containers.len();
        let around = element
            .card_containers
            .iter()
            .chain(&element.records[..shared]);
        for (place, record) in element.containers.iter().zip(around) {
            descriptions
                .entry(place.record)
                .or_insert_with(|| format!("{} {place:?}", describe(record)));
        }
        for (index, record) in (0..).zip(&element.records).skip(shared) {
            let cut = element.cuts.iter().find(|cut| cut.record == index);
            let index = element.first_record + index - u32::try_from(shared).unwrap_or(u32::MAX);
            let range = record.start..record.end;
            let start = (range.start - element.text_start) as usize;
            let end = (range.end - element.text_start) as usize;
            let text = String::from_utf16_lossy(match record.size {
                1 => &element.text[start..end],
                _ => &[],
            });
            let (depth, size) = (record.depth, record.size);
            descriptions.insert(
                index,
                format!(
                    "{} {depth} {size} {range:?} {text:?} {cut:?}",
                    describe(record)
                ),
            );
        }
    }
    if let Some(element) = elements.first() {
        let root = element.containers.get(element.card_containers.len());
        let root = root.map_or(element.first_record, |root| root.record);
        if let (Some(direction), Some(root)) = (element.direction, descriptions.get_mut(&root)) {
            let _ = write!(root, " {direction:?}");
        }
    }
    descriptions
}

/// Returns whether the check compares the content of a document with what comrak finds.
///
/// A document of words, spaces, common punctuation and the marks of emphasis, strikethrough, code
/// and links holds no construct on which the two differ for a known reason, such as an email
/// address. comrak 1.4.0 misses some code spans after a run of two or more backticks (2026-12-22),
/// so a document with such a run is left out.
fn compares_with_comrak(text: &str) -> bool {
    let known = |character: char| {
        character.is_alphanumeric() || "*_~`[]() \n.,!?\"'，。「」".contains(character)
    };
    text.chars().all(known) && !text.contains("``")
}

/// Returns an error that shows both models unless they are the same.
fn same(first: &str, model: &str, second: &str, expected: &str) -> Result<(), String> {
    if model == expected {
        Ok(())
    } else {
        Err(format!(
            "{first} holds another model than {second}.\n  {first}: {model}\n  {second}: {expected}"
        ))
    }
}

/// Returns a smaller case for which `fails` still holds, found by deleting steps and bytes,
/// merging chunks and delivering lost patches.
///
/// Shrinking stops when no change keeps the failure, or after [`SHRINK_RUNS`] runs or
/// [`SHRINK_TIME`], whichever comes first.
pub fn shrink(steps: Vec<Step>, fails: impl Fn(&[Step]) -> bool) -> Vec<Step> {
    let mut shrinker = Shrinker {
        steps,
        fails,
        runs: 0,
        deadline: Instant::now() + SHRINK_TIME,
    };
    while shrinker.remove_steps()
        | shrinker.merge_pushes()
        | shrinker.deliver_lost_patches()
        | shrinker.remove_bytes()
    {}
    shrinker.steps
}

struct Shrinker<F> {
    steps: Vec<Step>,
    fails: F,
    runs: usize,
    deadline: Instant,
}

impl<F: Fn(&[Step]) -> bool> Shrinker<F> {
    /// Keeps `candidate` if it still fails, and returns whether it did.
    fn attempt(&mut self, candidate: Vec<Step>) -> bool {
        if self.runs >= SHRINK_RUNS || Instant::now() >= self.deadline {
            return false;
        }
        self.runs += 1;
        let fails = (self.fails)(&candidate);
        if fails {
            self.steps = candidate;
        }
        fails
    }

    fn remove_steps(&mut self) -> bool {
        let mut shrunk = false;
        let mut size = self.steps.len();
        while size > 0 {
            let mut start = 0;
            while start < self.steps.len() {
                let mut candidate = self.steps.clone();
                candidate.drain(start..(start + size).min(self.steps.len()));
                if self.attempt(candidate) {
                    shrunk = true;
                } else {
                    start += size;
                }
            }
            size /= 2;
        }
        shrunk
    }

    fn merge_pushes(&mut self) -> bool {
        let mut shrunk = false;
        let mut index = 0;
        while index + 1 < self.steps.len() {
            if let (Step::Push(first), Step::Push(second)) =
                (&self.steps[index], &self.steps[index + 1])
            {
                let merged = Step::Push([first.as_slice(), second].concat());
                let mut candidate = self.steps.clone();
                candidate.splice(index..index + 2, [merged]);
                if self.attempt(candidate) {
                    shrunk = true;
                    continue;
                }
            }
            index += 1;
        }
        shrunk
    }

    fn deliver_lost_patches(&mut self) -> bool {
        let mut shrunk = false;
        for index in 0..self.steps.len() {
            if let Step::Lose(bytes) = &self.steps[index] {
                let mut candidate = self.steps.clone();
                candidate[index] = Step::Push(bytes.clone());
                shrunk |= self.attempt(candidate);
            }
        }
        shrunk
    }

    fn remove_bytes(&mut self) -> bool {
        let mut shrunk = false;
        for index in 0..self.steps.len() {
            let mut size = self.steps[index].len();
            while size > 0 {
                let mut start = 0;
                while start < self.steps[index].len() {
                    let mut candidate = self.steps.clone();
                    if let Some(bytes) = candidate[index].bytes_mut() {
                        bytes.drain(start..(start + size).min(bytes.len()));
                    }
                    if self.attempt(candidate) {
                        shrunk = true;
                    } else {
                        start += size;
                    }
                }
                size /= 2;
            }
        }
        shrunk
    }
}
