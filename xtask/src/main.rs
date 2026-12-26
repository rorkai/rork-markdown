//! Runs the repository checks that every platform shares, as `cargo xtask <command>`.
//!
//! Each command prints one line for each problem it finds, then a summary, and exits with status 1
//! when it found a problem or 2 when it could not run. Running `cargo xtask` without a command
//! lists the commands, and `docs/Writing.md` explains the rules they check.

#![forbid(unsafe_code)]

mod commit_message;
mod conventional_commit;
mod finding;
mod fuzz;
mod geometry;
mod markdown;
mod math_font;
mod math_references;
mod math_svg;
mod math_symbols;
mod math_tables;
mod notices;
mod prose;
mod pull_request;
mod repository;
mod rust_source;
mod spec;
mod stream;
mod tables;
#[cfg(test)]
mod test_support;
mod text;

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, fs};

use finding::Finding;
use repository::{MARKDOWN_PATHSPECS, Repository, report};

const USAGE: &str = "\
Usage: cargo xtask <command> [options] [arguments...]

Commands:
  markdown [paths...]       Check prose in Markdown files. Defaults to every tracked .md file
                            outside fixture directories.
  pull-request              Check a pull request title and description. Pass --title and
                            --body-file, or set PULL_REQUEST_TITLE and PULL_REQUEST_BODY.
  commit-message <file>     Check a commit message, as the commit-msg hook does.
  commits <revisions...>    Check the message of every commit that the revisions select,
                            such as origin/main..HEAD.
  rust-source [paths...]    Check comments and rustdoc in Rust files. Defaults to every
                            tracked .rs file.
  doc-comments <file>       Check the prose of the Swift doc comments that check-swift wrote
                            to a file.
  spec <commonmark> <gfm>   Check the core parser against the examples of a CommonMark spec and
                            the extension examples of a GitHub Flavored Markdown spec, as make
                            check-spec does after it downloads the pinned specs.
  fuzz [documents...]       Stream seeded random replies into the core parser in random chunks
                            and check what the platform sees, cutting some replies from the
                            documents. Pass --spec with a CommonMark spec to cut replies from
                            its examples too, --seed to repeat a run, one of --cases, --seconds
                            or --case to choose the cases, and --output with a directory for the
                            failing case.
  fuzz-math                 Read seeded random TeX with the math crate, lay it out with the math
                            font that --font names and the text fonts, and check that neither
                            panics, that the crate's limits hold and that each layout is finite.
                            It takes the options of fuzz apart from --spec.
  fuzz-excerpts             Select parts of seeded random replies and check that the Markdown of
                            each shows the same text with the same formatting. It takes the
                            options of fuzz apart from --spec.
  compare-geometry <before> <after>
                            List what lies elsewhere in the second of two folders that make
                            reply-geometry wrote. Pass --tolerance to leave out differences of
                            at most that many points.
  tables <categories> <case-folding> <entities> <grapheme-breaks> <east-asian-widths>
                            Write the core's character tables from DerivedGeneralCategory.txt,
                            CaseFolding.txt, GraphemeBreakProperty.txt and EastAsianWidth.txt of
                            the Unicode Character Database and from the HTML Standard's
                            entities.json to the file that --output names, as make tables does
                            after it downloads the pinned data.
  math-symbols <symbols> <unicode-xml> <math-classes> <katex-symbols>
                            Write where the math crate's symbols.txt differs from the W3C's
                            unicode.xml, Unicode's MathClass-15.txt and KaTeX's symbols.ts to
                            the file that --output names, as make math-symbols does after it
                            downloads the pinned files.
  math-tables <symbols> <math-classes>
                            Write the math crate's symbol tables from its symbols.txt and from
                            Unicode's MathClass-15.txt to the file that --output names, as make
                            math-tables does after it downloads the pinned data.
  math-references <formulas> <browser> [browser arguments...]
                            Render the formulas of a list as the math crate's MathML in a
                            browser with the math font that --font names and the text fonts,
                            and write where the browser draws each glyph to the file that
                            --output names, as make math-references does. The browser starts
                            with the page's URL after its arguments.
  math-svg <formulas> <references>
                            Draw the math module's layout of the formulas of a list with the
                            math font that --font names and the text fonts, over where the
                            reference file of make math-references places each glyph, as an SVG
                            image in the file that --output names.
  notices <notice>          Write the notice file to the file that --output names, keeping the
                            part of <notice> that is written by hand and adding the license
                            files of every crate that the C library compiles in, as make
                            notices does.

Options:
  --root <directory>        Read file contents from this directory instead of the working
                            tree. The pre-commit hook passes a snapshot of the index.
  --text-font <font>, --bold-text-font <font>, --italic-text-font <font>,
  --bold-italic-text-font <font>
                            Set the text of formulas in these OpenType files, at nine tenths of
                            the formula's size, for fuzz-math, math-references and math-svg.
                            Text in a style that no option names takes the math font.
  --fallback-font <font>    Set a cluster that neither the math font nor the text font can show
                            in this OpenType file, for the same commands. Without it, such a
                            cluster takes the math font's missing glyph.";

struct Arguments {
    command: String,
    positional: Vec<String>,
    options: HashMap<String, String>,
}

impl Arguments {
    fn parse(arguments: impl IntoIterator<Item = String>) -> Option<Self> {
        let mut arguments = arguments.into_iter();
        let command = arguments.next()?;
        let mut positional = Vec::new();
        let mut options = HashMap::new();
        while let Some(argument) = arguments.next() {
            if matches!(
                argument.as_str(),
                "--root"
                    | "--title"
                    | "--body-file"
                    | "--seed"
                    | "--cases"
                    | "--seconds"
                    | "--case"
                    | "--tolerance"
                    | "--spec"
                    | "--output"
                    | "--font"
                    | "--text-font"
                    | "--bold-text-font"
                    | "--italic-text-font"
                    | "--bold-italic-text-font"
                    | "--fallback-font"
            ) {
                options.insert(argument, arguments.next()?);
            } else {
                positional.push(argument);
            }
        }
        Some(Self {
            command,
            positional,
            options,
        })
    }
}

fn main() -> ExitCode {
    let Some(arguments) = Arguments::parse(env::args().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(&arguments) {
        Ok(status) => ExitCode::from(status),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

fn run(arguments: &Arguments) -> Result<u8, String> {
    let root = arguments.options.get("--root").map_or(".", String::as_str);
    let repository = Repository::new(".", root);
    let paths = &arguments.positional;
    match arguments.command.as_str() {
        "markdown" => {
            let paths = files(&repository, paths, &MARKDOWN_PATHSPECS)?;
            Ok(report(
                &repository.markdown_findings(&paths),
                &format!("{} Markdown files", paths.len()),
            ))
        }
        "pull-request" => check_pull_request(arguments),
        "commit-message" => {
            let message = read_text(paths.first().ok_or(USAGE)?)?;
            Ok(report(
                &commit_message::findings(&message, "commit message", true),
                "the commit message",
            ))
        }
        "commits" => check_commits(&repository, paths),
        "rust-source" => check_rust_source(&repository, paths),
        "doc-comments" => check_doc_comments(paths.first().ok_or(USAGE)?),
        "spec" => {
            let [commonmark, gfm] = paths.as_slice() else {
                return Err(USAGE.to_owned());
            };
            Ok(check_spec(&read_text(commonmark)?, &read_text(gfm)?))
        }
        "tables" => write_tables(arguments),
        "math-symbols" => write_math_symbols(arguments),
        "math-tables" => write_math_tables(arguments),
        "math-references" => math_references::run(&arguments.options, paths),
        "math-svg" => math_svg::run(&arguments.options, paths),
        "notices" => write_notices(arguments),
        "fuzz" => fuzz::run(&arguments.options, paths),
        "fuzz-math" => fuzz::run_math(&arguments.options),
        "fuzz-excerpts" => fuzz::run_excerpts(&arguments.options),
        "compare-geometry" => geometry::run(&arguments.options, paths),
        _ => Err(USAGE.to_owned()),
    }
}

fn files(
    repository: &Repository,
    paths: &[String],
    pathspecs: &[&str],
) -> Result<Vec<String>, String> {
    if paths.is_empty() {
        repository
            .tracked_files(pathspecs)
            .map_err(|error| error.to_string())
    } else {
        Ok(paths.to_vec())
    }
}

fn check_pull_request(arguments: &Arguments) -> Result<u8, String> {
    let title = arguments
        .options
        .get("--title")
        .cloned()
        .or_else(|| env::var("PULL_REQUEST_TITLE").ok());
    let body = match arguments.options.get("--body-file") {
        Some(path) => Some(read_text(path)?),
        None => env::var("PULL_REQUEST_BODY").ok(),
    };
    let (Some(title), Some(body)) = (title, body) else {
        return Err(USAGE.to_owned());
    };
    Ok(report(
        &pull_request::findings(&title, &body),
        "the pull request title and description",
    ))
}

fn check_commits(repository: &Repository, revisions: &[String]) -> Result<u8, String> {
    if revisions.is_empty() {
        return Err(USAGE.to_owned());
    }
    let commits = repository
        .commits(revisions)
        .map_err(|error| error.to_string())?;
    let findings: Vec<Finding> = commits
        .iter()
        .flat_map(|(id, message)| commit_message::findings(message, &format!("commit {id}"), false))
        .collect();
    Ok(report(
        &findings,
        &counted(commits.len(), "commit message", "commit messages"),
    ))
}

fn check_rust_source(repository: &Repository, paths: &[String]) -> Result<u8, String> {
    let paths = files(repository, paths, &["*.rs"])?;
    let mut findings = Vec::new();
    for path in &paths {
        match repository.text(path) {
            Ok(source) => findings.extend(rust_source::findings(&source, path)),
            Err(finding) => findings.push(finding),
        }
    }
    Ok(report(
        &findings,
        &counted(paths.len(), "Rust file", "Rust files"),
    ))
}

fn check_doc_comments(path: &str) -> Result<u8, String> {
    let records = read_text(path)?;
    let fields: Vec<&str> = records.split('\0').collect();
    let (records, _) = fields.as_chunks::<3>();
    let mut findings = Vec::new();
    for [path_in_record, line, markdown] in records {
        let line = line.parse::<usize>().map_err(|_| {
            format!("{path} is not a file that check-swift wrote. Run check-swift again.")
        })?;
        findings.extend(prose::documentation_findings(
            markdown,
            path_in_record,
            line,
        ));
    }
    Ok(report(
        &findings,
        &counted(records.len(), "Swift doc comment", "Swift doc comments"),
    ))
}

/// Checks the examples of the `CommonMark` spec, then the extension examples of the `GitHub`
/// Flavored Markdown spec, and fails when either has a problem.
fn check_spec(commonmark: &str, gfm: &str) -> u8 {
    let commonmark = spec::examples(commonmark);
    let gfm: Vec<_> = spec::examples(gfm)
        .into_iter()
        .filter(|example| example.extension.is_some())
        .collect();
    let checks = [
        ("CommonMark", &commonmark, spec::COMMONMARK_KNOWN),
        ("GitHub Flavored Markdown", &gfm, spec::GFM_KNOWN),
    ];
    let mut problems = 0;
    for (name, examples, known) in checks {
        let report = spec::check(examples, known);
        for problem in &report.problems {
            eprintln!("{name} {problem}");
        }
        for known in &report.known {
            println!("{name} {known}");
        }
        println!(
            "Compared the blocks of {} {name} examples with comrak and the inline content of {}, {} of them known to differ. Streamed {} of {}.",
            report.compared,
            report.inlines,
            report.known.len(),
            report.streamed,
            examples.len()
        );
        problems += report.problems.len();
    }
    let examples = commonmark.len() + gfm.len();
    if problems == 0 {
        println!(
            "No problems in {}.",
            counted(examples, "spec example", "spec examples")
        );
        return 0;
    }
    let plural = if problems == 1 { "" } else { "s" };
    eprintln!("{problems} problem{plural} in the spec examples.");
    1
}

fn write_tables(arguments: &Arguments) -> Result<u8, String> {
    let (
        [
            categories,
            case_folding,
            entities,
            grapheme_breaks,
            east_asian_widths,
        ],
        Some(output),
    ) = (
        arguments.positional.as_slice(),
        arguments.options.get("--output"),
    )
    else {
        return Err(USAGE.to_owned());
    };
    let module = tables::module(&tables::Sources {
        categories: &read_text(categories)?,
        case_folding: &read_text(case_folding)?,
        entities: &read_text(entities)?,
        grapheme_breaks: &read_text(grapheme_breaks)?,
        east_asian_widths: &read_text(east_asian_widths)?,
    })?;
    fs::write(output, module).map_err(|error| format!("{output} cannot be written: {error}"))?;
    Ok(0)
}

fn write_math_symbols(arguments: &Arguments) -> Result<u8, String> {
    let ([symbols, unicode_xml, math_classes, katex], Some(output)) = (
        arguments.positional.as_slice(),
        arguments.options.get("--output"),
    ) else {
        return Err(USAGE.to_owned());
    };
    let list = math_symbols::differences(
        &read_text(symbols)?,
        &read_text(unicode_xml)?,
        &read_text(math_classes)?,
        &read_text(katex)?,
    )?;
    fs::write(output, list).map_err(|error| format!("{output} cannot be written: {error}"))?;
    Ok(0)
}

fn write_math_tables(arguments: &Arguments) -> Result<u8, String> {
    let ([symbols, math_classes], Some(output)) = (
        arguments.positional.as_slice(),
        arguments.options.get("--output"),
    ) else {
        return Err(USAGE.to_owned());
    };
    let module = math_tables::module(&read_text(symbols)?, &read_text(math_classes)?)?;
    fs::write(output, module).map_err(|error| format!("{output} cannot be written: {error}"))?;
    Ok(0)
}

fn write_notices(arguments: &Arguments) -> Result<u8, String> {
    let ([current], Some(output)) = (
        arguments.positional.as_slice(),
        arguments.options.get("--output"),
    ) else {
        return Err(USAGE.to_owned());
    };
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let workspace = env::current_dir()
        .and_then(fs::canonicalize)
        .map_err(|error| format!("The current directory cannot be read: {error}"))?;
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")))
        .ok_or("Neither CARGO_HOME nor HOME is set, so Cargo's registry cannot be found.")?;
    let notice = notices::notice(
        &read_text(current)?,
        &cargo,
        &workspace,
        &cargo_home.join("registry").join("src"),
    )?;
    fs::write(output, notice).map_err(|error| format!("{output} cannot be written: {error}"))?;
    Ok(0)
}

fn counted(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn read_text(path: &str) -> Result<String, String> {
    fs::read_to_string(path)
        .map_err(|error| format!("{path} cannot be read as UTF-8 text: {error}"))
}
