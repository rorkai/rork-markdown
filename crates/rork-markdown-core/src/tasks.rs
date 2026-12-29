//! What a new text of a document changes about its tasks.

/// Returns whether a text differs from an earlier one only in the boxes of tasks, or not at all.
///
/// A box is a space, an `x` or an `X` between `[` and `]`, and any number of them can differ. The
/// comparison does not parse the texts, so such characters in code count too.
///
/// An app checks a task by changing its text. A document that knows this keeps the layout of all
/// other blocks, because their places in the text stay the same.
///
/// # Example
///
/// ```
/// use rork_markdown_core::only_checks_tasks;
///
/// assert!(only_checks_tasks("- [x] Milk\n- [ ] Tea", "- [ ] Milk\n- [ ] Tea"));
/// assert!(!only_checks_tasks("- [x] Milk\n- [ ] Tea and jam", "- [ ] Milk\n- [ ] Tea"));
/// ```
#[must_use]
pub fn only_checks_tasks(text: &str, earlier: &str) -> bool {
    text.len() == earlier.len() && goes_on_from(text, earlier)
}

/// Returns whether a task that the reader saw in an earlier text is unchanged in the latest one.
///
/// The latest text can have more at its end, and tasks after this one can be checked or unchecked.
/// Up to `marker_end`, which is the offset in bytes of the end of the task's marker in the earlier
/// text, both are the same. The comparison does not parse the latest text, which can also have
/// turned the item into something else, such as a heading.
///
/// # Example
///
/// ```
/// use rork_markdown_core::is_task_unchanged;
///
/// let earlier = "- [ ] Milk\n- [ ] Tea";
/// assert!(is_task_unchanged("- [ ] Milk\n- [x] Tea and jam", earlier, 5));
/// assert!(!is_task_unchanged("- [x] Milk\n- [ ] Tea", earlier, 5));
/// ```
#[must_use]
pub fn is_task_unchanged(text: &str, earlier: &str, marker_end: usize) -> bool {
    let through_marker = earlier.as_bytes().get(..marker_end);
    through_marker.is_some_and(|start| text.as_bytes().starts_with(start))
        && goes_on_from(text, earlier)
}

/// Returns whether a text starts with an earlier one, where only the boxes of tasks can differ.
fn goes_on_from(text: &str, earlier: &str) -> bool {
    let (text, earlier) = (text.as_bytes(), earlier.as_bytes());
    text.len() >= earlier.len()
        && (0..earlier.len()).all(|index| {
            text[index] == earlier[index] || is_box(text, index) && is_box(earlier, index)
        })
}

/// Returns whether the byte at an index is what the box of a task holds between its brackets.
fn is_box(text: &[u8], index: usize) -> bool {
    let around = index
        .checked_sub(1)
        .and_then(|start| text.get(start..index + 2));
    matches!(around, Some(b"[ ]" | b"[x]" | b"[X]"))
}

#[cfg(test)]
mod tests {
    use super::{is_task_unchanged, only_checks_tasks};

    #[test]
    fn only_the_boxes_of_tasks_can_differ() {
        let earlier = "[ ] \u{E9}\n- [ ] one\n- [X] two [x";
        for text in [
            earlier,
            "[x] \u{E9}\n- [ ] one\n- [X] two [x",
            "[X] \u{E9}\n- [x] one\n- [ ] two [x",
        ] {
            assert!(only_checks_tasks(text, earlier), "{text:?}");
        }
        for text in [
            "",
            "[ ] \u{E9}\n- [ ] one\n- [X] two [ ",
            "[ ] \u{E9}\n- [-] one\n- [X] two [x",
            "[ ] \u{E9}\n- [ ] two\n- [X] two [x",
            "[ ] \u{E9}\n- [ ] one\n- [X] two [x]",
            "[ ] \u{EA}\n- [ ] one\n- [X] two [x",
        ] {
            assert!(!only_checks_tasks(text, earlier), "{text:?}");
        }
        assert!(only_checks_tasks("", ""));
    }

    #[test]
    fn a_task_is_unchanged_while_the_text_that_the_reader_saw_is_there() {
        let earlier = "Intro\n\n- [ ] one\n- [ ] two";
        let marker_end = "Intro\n\n- [ ] one\n- [ ]".len();
        for (text, is_unchanged) in [
            ("Intro\n\n- [ ] one\n- [ ] two", true),
            ("Intro\n\n- [ ] one\n- [ ] two\n- [x] three", true),
            ("Intro\n\n- [ ] one\n- [ ] two and\n\n[a]: /b", true),
            ("Intro\n\n- [x] one\n- [ ] two", false),
            ("Intro\n\n- [ ] one\n- [x] two", false),
            ("Longer intro\n\n- [ ] one\n- [ ] two", false),
            ("Intro\n\n- [ ] one\n- [ ] call", false),
            ("Intro\n\n- [ ] one\n- [ ]", false),
            ("Another text", false),
        ] {
            assert_eq!(
                is_task_unchanged(text, earlier, marker_end),
                is_unchanged,
                "{text:?}"
            );
        }
        let below = "Intro\n\n- [ ] one\n- [x] two";
        assert!(is_task_unchanged(below, earlier, "Intro\n\n- [ ]".len()));
        assert!(!is_task_unchanged(earlier, earlier, earlier.len() + 1));
    }
}
