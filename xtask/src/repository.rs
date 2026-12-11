use std::fmt;
use std::fs;
use std::path::Path;
use std::process::Command;

use comrak::Arena;

use crate::finding::Finding;
use crate::markdown;
use crate::prose::{self, ProseKind};

/// The pathspecs of the Markdown files that the prose check reads by default.
///
/// Files under a `Fixtures` directory or the root `fixtures` directory are input for tests, not
/// prose, so they are left out.
pub const MARKDOWN_PATHSPECS: [&str; 3] = [
    "*.md",
    ":(exclude,glob)**/Fixtures/**",
    ":(exclude,glob)fixtures/**",
];

/// What a tracked file holds.
pub enum Contents {
    /// UTF-8 text with its line endings unchanged.
    Text(String),

    /// Bytes that are not UTF-8 text, such as an image or a UTF-16 file.
    Binary,

    /// A path that does not name a readable file.
    Missing,
}

/// The files a check reads, and the way every check reports what it found.
///
/// Git lists the files, so the list is always what the index tracks. Their contents come from
/// `root`, which is the working tree by default. The pre-commit hook points it at a snapshot of
/// the index, so the hook checks the bytes that Git is about to commit.
pub struct Repository {
    /// The directory that Git commands run in.
    pub directory: String,

    /// The directory that file contents are read from, relative to `directory` or absolute.
    pub root: String,
}

/// A Git command that a check needs failed.
#[derive(Debug)]
pub struct GitError {
    command: String,
    status: String,
}

impl fmt::Display for GitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "git {} failed with exit status {}. Run the check from inside the repository.",
            self.command, self.status
        )
    }
}

impl Repository {
    /// Creates a repository that runs Git in `directory` and reads file contents from `root`.
    pub fn new(directory: impl Into<String>, root: impl Into<String>) -> Self {
        Self {
            directory: directory.into(),
            root: root.into(),
        }
    }

    /// Returns the paths that Git tracks and that match one of the pathspecs, relative to the
    /// directory Git runs in.
    ///
    /// # Errors
    ///
    /// Returns an error when Git cannot list the files, such as outside a repository.
    pub fn tracked_files(&self, pathspecs: &[&str]) -> Result<Vec<String>, GitError> {
        let mut arguments = vec!["ls-files", "-z", "--"];
        arguments.extend_from_slice(pathspecs);
        Ok(self
            .git_text(&arguments)?
            .split('\0')
            .filter(|path| !path.is_empty() && !self.is_directory(path))
            .map(str::to_owned)
            .collect())
    }

    /// Returns what the file at a path holds.
    pub fn contents(&self, path: &str) -> Contents {
        if self.is_directory(path) {
            return Contents::Missing;
        }
        match fs::read(self.location(path)) {
            Ok(bytes) => String::from_utf8(bytes).map_or(Contents::Binary, Contents::Text),
            Err(_) => Contents::Missing,
        }
    }

    /// Returns the text of a file, or a finding that says why the file cannot be checked.
    pub fn text(&self, path: &str) -> Result<String, Finding> {
        match self.contents(path) {
            Contents::Text(text) => Ok(text),
            Contents::Binary => Err(Finding::new(path, 1, "The file is not UTF-8 text.")),
            Contents::Missing => Err(Finding::new(
                path,
                1,
                "The file does not exist or cannot be read.",
            )),
        }
    }

    /// Returns the prose problems in Markdown files, and a finding for each file that cannot be
    /// read as UTF-8 text.
    pub fn markdown_findings(&self, paths: &[String]) -> Vec<Finding> {
        let mut findings = Vec::new();
        for path in paths {
            match self.text(path) {
                Ok(text) => {
                    let arena = Arena::new();
                    let document = markdown::parse(&arena, &text, true);
                    let kind = if path == "README.md" {
                        ProseKind::Readme
                    } else {
                        ProseKind::Markdown
                    };
                    findings.extend(prose::findings(
                        &markdown::prose_blocks(document),
                        kind,
                        path,
                        0,
                    ));
                }
                Err(finding) => findings.push(finding),
            }
        }
        findings
    }

    /// Returns the commits that revisions select, oldest first, merge commits included, as the
    /// abbreviated commit ID and the full message of each.
    ///
    /// The revisions are any that `git log` accepts, such as `origin/main..HEAD` or
    /// `HEAD --not --remotes`.
    ///
    /// # Errors
    ///
    /// Returns an error when Git cannot read the revisions.
    pub fn commits(&self, revisions: &[String]) -> Result<Vec<(String, String)>, GitError> {
        let mut arguments = vec![
            "log",
            "--no-show-signature",
            "-z",
            "--reverse",
            "--format=%h%x00%B",
        ];
        arguments.extend(revisions.iter().map(String::as_str));
        arguments.push("--");
        let log = self.git_text(&arguments)?;
        let fields: Vec<&str> = log.split('\0').collect();
        Ok((0..fields.len().saturating_sub(1))
            .step_by(2)
            .map(|index| (fields[index].to_owned(), fields[index + 1].to_owned()))
            .collect())
    }

    fn location(&self, path: &str) -> String {
        if path.starts_with('/') {
            return path.to_owned();
        }
        let base = if self.root.starts_with('/') || self.directory == "." {
            self.root.clone()
        } else {
            format!("{}/{}", self.directory, self.root)
        };
        if base == "." {
            path.to_owned()
        } else {
            format!("{base}/{path}")
        }
    }

    fn is_directory(&self, path: &str) -> bool {
        fs::symlink_metadata(self.location(path)).is_ok_and(|metadata| metadata.is_dir())
    }

    fn git_text(&self, arguments: &[&str]) -> Result<String, GitError> {
        let failure = |status: String| GitError {
            command: arguments.first().copied().unwrap_or_default().to_owned(),
            status,
        };
        let output = Command::new("git")
            .args(arguments)
            .current_dir(Path::new(&self.directory))
            .stderr(std::process::Stdio::inherit())
            .output()
            .map_err(|error| failure(error.to_string()))?;
        if !output.status.success() {
            let status = output
                .status
                .code()
                .map_or_else(|| "unknown".to_owned(), |code| code.to_string());
            return Err(failure(status));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// Prints each finding, then a summary, and returns the exit status for the check.
///
/// When the `GITHUB_ACTIONS` environment variable is `true`, each finding is also printed as a
/// GitHub Actions error annotation so that it shows on the pull request. `checked` says what the
/// check read, such as "12 Markdown files". The status is 0 when there are no findings, otherwise
/// 1.
pub fn report(findings: &[Finding], checked: &str) -> u8 {
    let annotate = std::env::var("GITHUB_ACTIONS").is_ok_and(|value| value == "true");
    for finding in findings {
        eprintln!("{finding}");
        if annotate {
            let is_file =
                !["title", "body"].contains(&finding.path.as_str()) && !finding.path.contains(' ');
            let location = if is_file {
                format!("file={},line={},", finding.path, finding.line)
            } else {
                String::new()
            };
            println!(
                "::error {location}title=Repository check::{}",
                escaped(&finding.message)
            );
        }
    }
    if findings.is_empty() {
        println!("No problems in {checked}.");
        return 0;
    }
    let plural = if findings.len() == 1 { "" } else { "s" };
    eprintln!("{} problem{plural} in {checked}.", findings.len());
    1
}

fn escaped(message: &str) -> String {
    message
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

#[cfg(test)]
mod tests {
    use super::{MARKDOWN_PATHSPECS, Repository};
    use crate::test_support::{NO_LINES, TemporaryRepository};

    #[test]
    fn the_pre_commit_hook_reads_the_staged_bytes_not_the_working_copy() {
        let temporary = TemporaryRepository::new();
        temporary.write("The parser stops early; the rest is dropped.\n", "Notes.md");
        temporary.git(&["add", "."]);
        temporary.write("The parser stops early. The rest is dropped.\n", "Notes.md");
        let snapshot = format!("{}/.snapshot/", temporary.path().display());
        temporary.git(&["checkout-index", "--all", &format!("--prefix={snapshot}")]);
        let staged = Repository::new(temporary.path().to_string_lossy(), snapshot);
        let working = temporary.repository();
        let paths = working.tracked_files(&MARKDOWN_PATHSPECS).unwrap();
        let lines = |repository: &Repository| -> Vec<usize> {
            repository
                .markdown_findings(&paths)
                .iter()
                .map(|finding| finding.line)
                .collect()
        };
        assert_eq!(lines(&staged), [1]);
        assert_eq!(lines(&working), NO_LINES);
    }

    #[test]
    fn markdown_under_a_fixtures_directory_is_test_input_not_prose() {
        let temporary = TemporaryRepository::new();
        temporary.write("Two clauses; one line.\n", "Tests/Fixtures/sample.md");
        temporary.write("Two clauses; one line.\n", "fixtures/cases/sample.md");
        temporary.write("One clause.\n", "README.md");
        temporary.git(&["add", "."]);
        let paths = temporary
            .repository()
            .tracked_files(&MARKDOWN_PATHSPECS)
            .unwrap();
        assert_eq!(paths, ["README.md"]);
    }

    #[test]
    fn a_markdown_file_that_cannot_be_read_is_a_finding() {
        let temporary = TemporaryRepository::new();
        let utf16: Vec<u8> = "\u{FEFF}One clause."
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        temporary.write(utf16, "UTF16.md");
        let paths = ["UTF16.md".to_owned(), "Missing.md".to_owned()];
        let findings = temporary.repository().markdown_findings(&paths);
        let paths: Vec<&str> = findings
            .iter()
            .map(|finding| finding.path.as_str())
            .collect();
        assert_eq!(paths, ["UTF16.md", "Missing.md"]);
    }
}
