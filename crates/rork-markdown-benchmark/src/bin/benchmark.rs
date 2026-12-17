//! Streams each shared document through the core parser and prints one `BENCHMARK` line of JSON
//! for each, then checks the results against the budgets in `docs/Engineering.md`.
//!
//! `-document mixed,steps` picks the documents, `-runs 5` sets how many times each one is
//! streamed and parsed, and `-math all` reads every TeX delimiter as math, which `-math none`, the
//! default, leaves as Markdown. The program exits with a failure when a document goes over a
//! budget.

use std::hint::black_box;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use rork_markdown_benchmark::{SHAPES, Shape, appends};
use rork_markdown_core::{MathDelimiters, Parser};

/// The scales at which the benchmark parses each document, as multiples of its committed size.
const SCALES: [usize; 5] = [1, 2, 4, 8, 16];

/// A budget from `docs/Engineering.md`, in microseconds.
struct Budget {
    documents: &'static [&'static str],
    append_p50: f64,
    append_p99: f64,
    one_shot: Option<f64>,
}

const BUDGETS: [Budget; 2] = [
    Budget {
        documents: &["mixed", "steps", "math"],
        append_p50: 50.0,
        append_p99: 250.0,
        one_shot: Some(10_000.0),
    },
    Budget {
        documents: &["code-400"],
        append_p50: 20.0,
        append_p99: 100.0,
        one_shot: None,
    },
];

/// The options of a run.
struct Options {
    names: Vec<String>,
    runs: usize,
    math: MathDelimiters,
}

/// What one stream of a document measured.
struct Stream {
    appends: usize,
    p50: Duration,
    p99: Duration,
    max: Duration,
    finish: Duration,
    snapshot: Duration,
    memory: usize,
}

/// The medians over every run of a document at one scale.
struct Measurement {
    bytes: usize,
    appends: usize,
    p50: f64,
    p99: f64,
    max: f64,
    finish: f64,
    snapshot: f64,
    one_shot: f64,
    memory: usize,
}

fn main() -> ExitCode {
    let Options { names, runs, math } = match options(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    let mut over = Vec::new();
    for shape in SHAPES {
        if !names.is_empty() && !names.iter().any(|name| name == shape.name) {
            continue;
        }
        let results: Vec<Measurement> = SCALES
            .iter()
            .map(|&scale| measure(shape, scale, runs, math))
            .collect();
        println!("BENCHMARK {}", report(shape, &results, math));
        over.extend(check(shape, &results[0]));
    }
    if over.is_empty() {
        println!("BENCHMARK every document is within its budgets");
        ExitCode::SUCCESS
    } else {
        for line in over {
            eprintln!("{line}");
        }
        ExitCode::FAILURE
    }
}

fn options(mut arguments: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut names = Vec::new();
    let mut runs = 5;
    let mut math = MathDelimiters::default();
    while let Some(argument) = arguments.next() {
        let value = arguments
            .next()
            .ok_or(format!("{argument} needs a value."))?;
        match argument.as_str() {
            "-document" => {
                for name in value.split(',') {
                    if !SHAPES.iter().any(|shape| shape.name == name) {
                        return Err(format!("No document is called {name}."));
                    }
                    names.push(name.to_owned());
                }
            }
            "-runs" => {
                runs = value
                    .parse()
                    .ok()
                    .filter(|&runs| runs > 0)
                    .ok_or(format!("-runs needs a positive number, not {value}."))?;
            }
            "-math" => {
                math = match value.as_str() {
                    "all" => MathDelimiters::ALL,
                    "none" => MathDelimiters::default(),
                    _ => return Err(format!("-math needs all or none, not {value}.")),
                };
            }
            _ => {
                return Err(format!(
                    "Unknown option {argument}. The options are -document, -runs and -math."
                ));
            }
        }
    }
    Ok(Options { names, runs, math })
}

fn measure(shape: Shape, scale: usize, runs: usize, math: MathDelimiters) -> Measurement {
    let text = shape.generate(scale);
    let pieces = appends(&text);
    let streams: Vec<Stream> = (0..runs).map(|_| stream(&pieces, math)).collect();
    let one_shot: Vec<Duration> = (0..runs).map(|_| parse(&text, math)).collect();
    Measurement {
        bytes: text.len(),
        appends: streams[0].appends,
        p50: median(streams.iter().map(|stream| stream.p50)),
        p99: median(streams.iter().map(|stream| stream.p99)),
        max: median(streams.iter().map(|stream| stream.max)),
        finish: median(streams.iter().map(|stream| stream.finish)),
        snapshot: median(streams.iter().map(|stream| stream.snapshot)),
        one_shot: median(one_shot.into_iter()),
        memory: streams[0].memory,
    }
}

fn stream(pieces: &[&str], math: MathDelimiters) -> Stream {
    let mut parser = Parser::with_math(math);
    let mut times = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let start = Instant::now();
        let patch = parser.push(piece.as_bytes());
        times.push(start.elapsed());
        black_box(patch);
    }
    let start = Instant::now();
    let patch = parser.finish();
    let finish = start.elapsed();
    black_box(patch);
    let start = Instant::now();
    let patch = parser.snapshot();
    let snapshot = start.elapsed();
    black_box(patch);
    times.sort_unstable();
    Stream {
        appends: times.len(),
        p50: percentile(&times, 50),
        p99: percentile(&times, 99),
        max: times.last().copied().unwrap_or_default(),
        finish,
        snapshot,
        memory: parser.heap_size(),
    }
}

fn parse(text: &str, math: MathDelimiters) -> Duration {
    let mut parser = Parser::with_math(math);
    let start = Instant::now();
    black_box(parser.push(text.as_bytes()));
    black_box(parser.finish());
    start.elapsed()
}

/// Returns the nearest-rank percentile of times sorted from the shortest.
fn percentile(sorted: &[Duration], percent: usize) -> Duration {
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted.get(rank - 1).copied().unwrap_or_default()
}

/// Returns the median in microseconds.
fn median(times: impl Iterator<Item = Duration>) -> f64 {
    let mut times: Vec<Duration> = times.collect();
    times.sort_unstable();
    times
        .get(times.len() / 2)
        .map_or(0.0, |time| time.as_secs_f64() * 1e6)
}

fn report(shape: Shape, results: &[Measurement], math: MathDelimiters) -> String {
    let base = &results[0];
    let scaling: Vec<String> = results
        .iter()
        .zip(SCALES)
        .map(|(result, scale)| {
            format!(
                "{{\"append_p50_us\":{:.3},\"append_p99_us\":{:.3},\"bytes\":{},\"memory_bytes\":{},\"one_shot_ns_per_byte\":{:.3},\"scale\":{scale}}}",
                result.p50,
                result.p99,
                result.bytes,
                result.memory,
                nanoseconds_per_byte(result),
            )
        })
        .collect();
    format!(
        "{{\"append_max_us\":{:.3},\"append_p50_us\":{:.3},\"append_p99_us\":{:.3},\"appends\":{},\"bytes\":{},\"document\":\"{}\",\"finish_us\":{:.3},\"math\":{},\"memory_bytes\":{},\"one_shot_ms\":{:.3},\"scaling\":[{}],\"snapshot_us\":{:.3},\"target\":\"{}-{}\"}}",
        base.max,
        base.p50,
        base.p99,
        base.appends,
        base.bytes,
        shape.name,
        base.finish,
        !math.is_empty(),
        base.memory,
        base.one_shot / 1e3,
        scaling.join(","),
        base.snapshot,
        std::env::consts::ARCH,
        std::env::consts::OS,
    )
}

fn nanoseconds_per_byte(result: &Measurement) -> f64 {
    let bytes = f64::from(u32::try_from(result.bytes).unwrap_or(u32::MAX));
    result.one_shot * 1e3 / bytes
}

/// Returns a line for each budget that the document at its committed size goes over.
fn check(shape: Shape, result: &Measurement) -> Vec<String> {
    let mut over = Vec::new();
    for budget in BUDGETS
        .iter()
        .filter(|budget| budget.documents.contains(&shape.name))
    {
        let limits = [
            ("p50 per append", result.p50, Some(budget.append_p50)),
            ("p99 per append", result.p99, Some(budget.append_p99)),
            ("one-shot parse", result.one_shot, budget.one_shot),
        ];
        for (name, value, limit) in limits {
            if let Some(limit) = limit.filter(|&limit| value > limit) {
                over.push(format!(
                    "The {name} of {} takes {value:.1} µs, over its budget of {limit:.0} µs.",
                    shape.name
                ));
            }
        }
    }
    over
}
