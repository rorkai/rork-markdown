//! Checks each limit of the math crate at its bound and one past it.

use rork_markdown_math::{Formula, Limit, Mode};

fn limit(tex: &str) -> Option<Limit> {
    Formula::parse(tex, Mode::Display)
        .err()
        .map(|error| error.limit())
}

#[test]
fn the_source_holds_8192_utf16_code_units() {
    assert_eq!(limit(&"x".repeat(8_192)), None);
    assert_eq!(limit(&"x".repeat(8_193)), Some(Limit::Source));
    assert_eq!(limit(&"😀".repeat(4_096)), None);
    assert_eq!(
        limit(&format!("{}x", "😀".repeat(4_096))),
        Some(Limit::Source)
    );
}

#[test]
fn groups_nest_32_deep() {
    let nested = |depth: usize| format!("{}x{}", "{".repeat(depth), "}".repeat(depth));
    assert_eq!(limit(&nested(32)), None);
    assert_eq!(limit(&nested(33)), Some(Limit::Nesting));
    assert_eq!(limit(&"{".repeat(8_000)), Some(Limit::Nesting));
    assert_eq!(limit(&"x^{".repeat(2_700)), Some(Limit::Nesting));
    assert_eq!(limit(&"x^".repeat(4_000)), None);
    assert_eq!(limit(&"\\sqrt".repeat(1_600)), Some(Limit::Nesting));
    assert_eq!(limit(&"\\left(".repeat(1_300)), Some(Limit::Nesting));
    assert_eq!(limit(&"\\begin{matrix}".repeat(580)), Some(Limit::Nesting));
    assert_eq!(
        limit(&format!("{}x", "\\text".repeat(1_300))),
        Some(Limit::Nesting)
    );
    let fractions = |depth: usize| format!("{}x{}", "{1\\over ".repeat(depth), "}".repeat(depth));
    assert_eq!(limit(&fractions(16)), None);
    assert_eq!(limit(&fractions(17)), Some(Limit::Nesting));
}

#[test]
fn an_alignment_holds_1024_rows_of_256_columns() {
    let matrix = |rows: usize, columns: usize| {
        let row = vec!["x"; columns].join("&");
        format!(
            "\\begin{{matrix}}{}\\end{{matrix}}",
            vec![row; rows].join("\\\\")
        )
    };
    assert_eq!(limit(&matrix(1_024, 1)), None);
    assert_eq!(limit(&matrix(1_025, 1)), Some(Limit::Rows));
    assert_eq!(limit(&matrix(1_024, 1).replace("\\end", "\\\\\\end")), None);
    assert_eq!(limit(&matrix(1, 256)), None);
    assert_eq!(limit(&matrix(1, 257)), Some(Limit::Columns));
}

#[test]
fn mathml_holds_one_mebibyte() {
    let small = Formula::parse("\\begin{matrix}&&\\\\\\\\\\end{matrix}", Mode::Inline).unwrap();
    assert!(small.to_mathml().is_ok());
    let padded = format!(
        "\\begin{{matrix}}{}{}\\end{{matrix}}",
        "&".repeat(255),
        "\\\\".repeat(1_023)
    );
    let formula = Formula::parse(&padded, Mode::Inline).unwrap();
    assert_eq!(
        formula.to_mathml().map_err(|error| error.limit()),
        Err(Limit::MathMlBytes)
    );
}
