use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use tempfile::TempDir;

use crate::repository::Repository;

/// A Git repository in a temporary directory that is removed when the value is dropped.
pub struct TemporaryRepository {
    directory: TempDir,
}

impl TemporaryRepository {
    /// Creates an empty repository whose first branch is `main`.
    pub fn new() -> Self {
        let repository = Self {
            directory: TempDir::with_prefix("repository-rules-").unwrap(),
        };
        repository.git(&["init", "--quiet", "--initial-branch=main"]);
        repository
    }

    /// The directory of the working tree.
    pub fn path(&self) -> &Path {
        self.directory.path()
    }

    /// A repository value that runs Git in this directory and reads its working tree.
    pub fn repository(&self) -> Repository {
        Repository::new(self.path().to_string_lossy(), ".")
    }

    /// Writes bytes to a path in the working tree, creating its directories.
    pub fn write(&self, contents: impl AsRef<[u8]>, path: &str) {
        let file = self.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }

    /// Runs Git in the working tree as a test identity without hooks or signing, and returns
    /// its output.
    pub fn git(&self, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(arguments)
            .current_dir(self.path())
            .stderr(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "git {arguments:?} failed");
        String::from_utf8(output.stdout).unwrap()
    }
}

/// The lines of a check that finds nothing.
pub const NO_LINES: [usize; 0] = [];

/// A named input and the lines its findings are expected on.
pub struct Sample {
    pub name: &'static str,
    pub text: &'static str,
    pub lines: &'static [usize],
}
