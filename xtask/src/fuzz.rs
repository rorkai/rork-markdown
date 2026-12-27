//! Streams random documents into the core parser in random chunks and checks what the platform
//! sees, as `make fuzz` does.
//!
//! A case is a list of steps that a host takes.
//!
//! - It pushes a chunk and delivers the patch, or loses the patch and catches up with a snapshot.
//! - It starts a second consumer from a snapshot.
//! - It resets the document to a newer generation, or finishes it.
//!
//! After every step the reference consumer has applied each patch, and its model, the parser's own
//! model and the parser's text equal those of a parser that read the document so far in one push,
//! or in one push and a finish once the document has ended. A copy of the parser that ends the
//! document after that step equals a parser that read the same text and finished, and for a
//! document that holds little besides emphasis, code and links it finds the content that comrak
//! finds. The text of each element that the core builds has runs and paragraphs that cover it. A
//! document that a view scrolls and draws between the steps keeps its blocks one below the other
//! and the text at the reader's place, and ends with the places of a document that is laid out
//! whole. A panic fails the case as well.
//!
//! The documents come from a seeded generator, so a seed and a case number name one case for good.
//! They mix lines built from Markdown syntax with spec examples, slices of long documents, deep
//! nesting, CR and CRLF line ends and malformed UTF-8, and a chunk may end anywhere, even inside a
//! UTF-8 sequence or a CRLF. Half of the cases parse with TeX formulas on. A failing case shrinks
//! to a smaller one that still fails before the run reports it.

mod case;
mod document;
mod excerpt;
mod markdown;
mod math;
mod random;
mod text;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use case::{Case, Failure};
use markdown::Corpus;
use random::Random;

use crate::{counted, spec};

/// The number of cases that a run takes when it is given no other limit.
const DEFAULT_CASES: u64 = 1000;

/// Which cases a run takes.
enum Cases {
    /// The cases numbered from 0 up to this count.
    Count(u64),
    /// Cases numbered from 0 until this much time has passed.
    Time(Duration),
    /// Only the case with this number.
    One(u64),
}

/// Runs the fuzzer with the options of `cargo xtask fuzz` and the paths of long documents, and
/// returns the exit status.
///
/// The status is 0 when every case passed and 1 after a failure, which the run prints and writes
/// to the directory that `--output` names.
pub fn run(options: &HashMap<String, String>, documents: &[String]) -> Result<u8, String> {
    let (seed, cases) = plan(options)?;
    let corpus = corpus(options.get("--spec"), documents)?;
    case::catch_panics();
    println!("Fuzzing the core parser with seed {seed}.");
    let started = Instant::now();
    let first = cases.first();
    let mut number = first;
    while cases.includes(number, started) {
        let case = markdown::case(&mut Random::for_case(seed, number), &corpus);
        if let Err(failure) = case::run(&case.steps, case.math) {
            return report(seed, number, case, &failure, options.get("--output"));
        }
        number += 1;
    }
    finish(seed, number - first, started);
    Ok(0)
}

/// Runs the fuzzer of the math crate with the options of `cargo xtask fuzz-math`, and returns the
/// exit status as [`run`] does.
pub fn run_math(options: &HashMap<String, String>) -> Result<u8, String> {
    let (seed, cases) = plan(options)?;
    if !options.contains_key("--font") {
        return Err("Pass --font with the math font that the formulas lay out with.".to_owned());
    }
    let font = crate::math_font::read(options)?;
    case::catch_panics();
    println!("Fuzzing the math crate with seed {seed}.");
    let started = Instant::now();
    let first = cases.first();
    let mut number = first;
    while cases.includes(number, started) {
        let mut random = Random::for_case(seed, number);
        let case = math::case(&mut random);
        if let Err(problem) = math::run(&case, &font, &mut random) {
            return math::report(seed, number, &case, &problem, options.get("--output"));
        }
        number += 1;
    }
    finish(seed, number - first, started);
    Ok(0)
}

/// Runs the fuzzer of selections with the options of `cargo xtask fuzz-excerpts`, and returns the
/// exit status as [`run`] does.
pub fn run_excerpts(options: &HashMap<String, String>) -> Result<u8, String> {
    let (seed, cases) = plan(options)?;
    case::catch_panics();
    println!("Fuzzing the Markdown of selections with seed {seed}.");
    let started = Instant::now();
    let first = cases.first();
    let mut number = first;
    while cases.includes(number, started) {
        let selection = excerpt::selection(&mut Random::for_case(seed, number));
        if let Err(problem) = excerpt::run(&selection) {
            return excerpt::report(seed, number, &selection, &problem, options.get("--output"));
        }
        number += 1;
    }
    finish(seed, number - first, started);
    Ok(0)
}

/// Returns the seed and the cases that the options name.
fn plan(options: &HashMap<String, String>) -> Result<(u64, Cases), String> {
    let seed = match options.get("--seed") {
        Some(seed) => number(seed, "--seed")?,
        None => clock_seed(),
    };
    let cases = match (
        options.get("--cases"),
        options.get("--seconds"),
        options.get("--case"),
    ) {
        (None, None, None) => Cases::Count(DEFAULT_CASES),
        (Some(count), None, None) => Cases::Count(number(count, "--cases")?),
        (None, Some(seconds), None) => {
            Cases::Time(Duration::from_secs(number(seconds, "--seconds")?))
        }
        (None, None, Some(case)) => Cases::One(number(case, "--case")?),
        _ => return Err("Pass at most one of --cases, --seconds and --case.".to_owned()),
    };
    Ok((seed, cases))
}

impl Cases {
    /// Returns the number of the first case.
    fn first(&self) -> u64 {
        match self {
            Self::One(case) => *case,
            Self::Count(_) | Self::Time(_) => 0,
        }
    }

    /// Returns whether the run takes the case with this number, given when it started.
    fn includes(&self, number: u64, started: Instant) -> bool {
        match self {
            Self::Count(count) => number < *count,
            Self::Time(limit) => started.elapsed() < *limit,
            Self::One(case) => number == *case,
        }
    }
}

/// Prints how many cases a run took and how long it ran.
fn finish(seed: u64, cases: u64, started: Instant) {
    println!(
        "Ran {} from seed {seed} in {}, and each one passed.",
        counted(
            usize::try_from(cases).unwrap_or(usize::MAX),
            "case",
            "cases"
        ),
        counted(
            usize::try_from(started.elapsed().as_secs()).unwrap_or(usize::MAX),
            "second",
            "seconds"
        )
    );
}

/// Ends the first line of a problem with a full stop, ahead of the lines that show its details.
fn sentence(problem: &str) -> String {
    match problem.split_once('\n') {
        Some((first, details)) => format!("{first}.\n{details}"),
        None => format!("{problem}."),
    }
}

fn number(text: &str, option: &str) -> Result<u64, String> {
    text.parse()
        .map_err(|_| format!("{option} takes a whole number, not {text}."))
}

/// Returns a seed from the clock, for a run that names none.
fn clock_seed() -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (now.as_secs() << 30) ^ u64::from(now.subsec_nanos())
}

/// Reads the examples of a spec and the Markdown that documents are cut from.
fn corpus(spec: Option<&String>, documents: &[String]) -> Result<Corpus, String> {
    let mut corpus = Corpus::default();
    if let Some(path) = spec {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("{path} cannot be read as UTF-8 text: {error}"))?;
        corpus.examples = spec::examples(&text)
            .into_iter()
            .map(|example| example.markdown)
            .collect();
    }
    for path in documents {
        let bytes = fs::read(path).map_err(|error| format!("{path} cannot be read: {error}"))?;
        if !bytes.is_empty() {
            corpus.documents.push(bytes);
        }
    }
    Ok(corpus)
}

/// Shrinks a failing case, prints it and writes it to the output directory, if there is one.
fn report(
    seed: u64,
    number: u64,
    case: Case,
    failure: &Failure,
    output: Option<&String>,
) -> Result<u8, String> {
    let Case { math, steps } = case;
    let parser = if math.is_empty() {
        "a parser without TeX formulas".to_owned()
    } else {
        format!("a parser that reads {math:?} as math")
    };
    let mut text = format!(
        "Case {number} of seed {seed} fails on {parser} after step {} of {}, because {}\n",
        failure.step + 1,
        steps.len(),
        sentence(&failure.problem)
    );
    let shrunk = case::shrink(steps, |candidate| case::run(candidate, math).is_err());
    if let Err(failure) = case::run(&shrunk, math) {
        let _ = writeln!(
            text,
            "It shrinks to {}, and fails after step {} because {}",
            counted(shrunk.len(), "step", "steps"),
            failure.step + 1,
            sentence(&failure.problem)
        );
    }
    for (index, step) in shrunk.iter().enumerate() {
        let _ = writeln!(text, "{:>4}. {step}", index + 1);
    }
    let _ = write!(
        text,
        "Run cargo xtask fuzz --seed {seed} --case {number} with the same spec and documents to run it again."
    );
    if let Some(directory) = output {
        let path = Path::new(directory).join(format!("seed-{seed}-case-{number}.txt"));
        fs::create_dir_all(directory)
            .and_then(|()| fs::write(&path, &text))
            .map_err(|error| format!("{} cannot be written: {error}", path.display()))?;
        let _ = write!(text, " The case is also in {}.", path.display());
    }
    eprintln!("{text}");
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::case::{Quoted, Step, run, shrink};
    use super::markdown::{Corpus, case};
    use super::random::Random;

    fn corpus() -> Corpus {
        Corpus {
            examples: vec![
                "> quote\n- item\n".to_owned(),
                "```\ncode\n```\n".to_owned(),
            ],
            documents: vec!["# Title\r\n\r\ntext é\n".repeat(40).into_bytes()],
        }
    }

    #[test]
    fn a_seed_and_a_case_number_name_the_same_steps() {
        let corpus = corpus();
        let first = case(&mut Random::for_case(7, 3), &corpus);
        assert_eq!(first, case(&mut Random::for_case(7, 3), &corpus));
        assert_ne!(first, case(&mut Random::for_case(7, 4), &corpus));
        assert_ne!(first, case(&mut Random::for_case(8, 3), &corpus));
    }

    #[test]
    fn the_parser_passes_generated_cases() {
        let corpus = corpus();
        for number in 0..20 {
            let case = case(&mut Random::for_case(1, number), &corpus);
            if let Err(failure) = run(&case.steps, case.math) {
                panic!(
                    "Case {number} fails after step {}: {}",
                    failure.step + 1,
                    failure.problem
                );
            }
        }
    }

    #[test]
    fn shrinking_keeps_the_failure_and_drops_the_rest() {
        let steps = vec![
            Step::Push(b"# Title\n\n".to_vec()),
            Step::Lose(b"> quote\r".to_vec()),
            Step::Snapshot,
            Step::Push(b"\ntext".to_vec()),
            Step::Finish,
        ];
        let fails = |steps: &[Step]| {
            steps.iter().any(|step| match step {
                Step::Push(bytes) | Step::Lose(bytes) => bytes.contains(&b'\r'),
                _ => false,
            }) && steps.last() == Some(&Step::Finish)
        };
        assert_eq!(
            shrink(steps, fails),
            [Step::Push(b"\r".to_vec()), Step::Finish]
        );
    }

    #[test]
    fn quotes_control_characters_and_malformed_utf8() {
        assert_eq!(
            Quoted(b"a\"\r\n\xC3\xA9\xE2\x82").to_string(),
            r#""a\"\r\né\xE2\x82""#
        );
    }
}
