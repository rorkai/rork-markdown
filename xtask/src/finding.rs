use std::fmt;

/// A problem that a check found on one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The path of the file relative to the repository root, `title` or `body` for the text of a
    /// pull request, or a name with a space, such as `commit 1a2b3c4`, for a commit message.
    pub path: String,

    /// The line of the problem, counted from 1.
    pub line: usize,

    /// What is wrong and how to fix it, in sentences that a reader without context can act on.
    pub message: String,
}

impl Finding {
    /// Creates a finding.
    pub fn new(path: impl Into<String>, line: usize, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{}: {}", self.path, self.line, self.message)
    }
}
