//! Streams each document it is given through the core parser into the reference consumer and
//! prints the transcript that `make check-abi` compares with the Swift program's.
//!
//! The arguments are the paths of the documents, which are read in the order given. Each
//! document streams in the appends that [`appends`] returns. The host drops the first patch at or
//! after the middle append, so the consumer finds a gap and takes a snapshot, as a host does after
//! a missed patch. After the finish, the reply is reset to generation 2 with the whole document
//! and finished again.
//!
//! The transcript gives one line for each call that can return a patch, with the consumer's
//! outcome or `no-change`. The model follows as a digest after every 1024th append, after a
//! snapshot and at the end, and in full after the first finish.

use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use rork_markdown_benchmark::appends;
use rork_markdown_core::Parser;
use rork_markdown_oracle::{Consumer, Delivery};

/// How many appends go by between two digests of the model.
const DIGEST_EVERY: usize = 1024;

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
    let pieces = appends(text);
    let middle = pieces.len() / 2;
    let mut dropped = false;
    let mut host = Host {
        parser: Parser::new(),
        consumer: Consumer::new(),
        transcript,
    };
    for (index, piece) in pieces.iter().enumerate() {
        let number = index + 1;
        host.consumer.append(piece);
        let patch = host.parser.push(piece.as_bytes());
        let _ = write!(host.transcript, "append {number} ");
        match patch {
            None => host.transcript.push_str("no-change\n"),
            Some(_) if !dropped && index >= middle => {
                dropped = true;
                host.transcript.push_str("dropped\n");
            }
            Some(patch) => host.deliver(&patch),
        }
        if number % DIGEST_EVERY == 0 {
            host.digest();
        }
    }
    host.transcript.push_str("finish ");
    let patch = host.parser.finish();
    host.deliver_or_no_change(patch);
    host.transcript.push_str(&host.consumer.model());
    host.consumer.reset(2, text);
    host.transcript.push_str("reset 2 ");
    match host.parser.reset(2, text.as_bytes()) {
        Ok(patch) => host.deliver(&patch),
        Err(error) => {
            let _ = writeln!(host.transcript, "{error}");
        }
    }
    host.transcript.push_str("finish ");
    let patch = host.parser.finish();
    host.deliver_or_no_change(patch);
    host.digest();
}

/// The parser and the consumer of one reply, as a host app holds them.
struct Host<'a> {
    parser: Parser,
    consumer: Consumer,
    transcript: &'a mut String,
}

impl Host<'_> {
    /// Gives a patch to the consumer and writes what happened, then takes a snapshot if the
    /// consumer asks for one.
    fn deliver(&mut self, patch: &[u8]) {
        let delivery = self.consumer.receive(patch);
        self.describe(&delivery);
        if !delivery.requests_snapshot {
            return;
        }
        self.transcript.push_str("snapshot ");
        if let Some(snapshot) = self.parser.snapshot() {
            let delivery = self.consumer.receive(&snapshot);
            self.describe(&delivery);
        } else {
            self.transcript.push_str("served\n");
            if self.consumer.no_snapshot() {
                self.transcript.push_str("plain text\n");
            }
        }
        self.digest();
    }

    fn deliver_or_no_change(&mut self, patch: Option<Vec<u8>>) {
        match patch {
            Some(patch) => self.deliver(&patch),
            None => self.transcript.push_str("no-change\n"),
        }
    }

    fn describe(&mut self, delivery: &Delivery) {
        let _ = writeln!(self.transcript, "{}", delivery.outcome.line());
        if delivery.requests_snapshot {
            self.transcript.push_str("request snapshot\n");
        }
        if delivery.shows_plain_text {
            self.transcript.push_str("plain text\n");
        }
    }

    /// Writes a 64-bit FNV-1a digest of the model's transcript form.
    fn digest(&mut self) {
        let model = self.consumer.model();
        let digest = model.bytes().fold(0xCBF2_9CE4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3)
        });
        let _ = writeln!(self.transcript, "model fnv1a={digest:016x}");
    }
}
