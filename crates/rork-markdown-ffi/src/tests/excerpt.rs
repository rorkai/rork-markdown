//! Tests of the export that writes a selection.

use super::content::{TestContent, free, take_patch};
use super::*;

fn export(
    units: &[*const RmdLayoutUnit],
    range: (u32, u32),
    format: RmdExportFormat,
) -> (RmdStatus, *mut RmdBuffer) {
    let (start, end) = range;
    // SAFETY: Each unit is null or has not been freed, and `output` passes aligned storage.
    output(|buffer| unsafe {
        rmd_layout_units_export(units.as_ptr(), units.len(), start, end, format, buffer)
    })
}

/// Lays out a document, calls `body` with the first unit of its first part, and frees the unit.
fn with_unit(text: &str, body: impl FnOnce(*const RmdLayoutUnit)) {
    let mut host = Host::with_flags(RMD_PARSER_MATH_ALL);
    let mut content = TestContent::new();
    take_patch(host.append(text.as_bytes()));
    assert_eq!(content.update(&mut host).0, RMD_OK);
    let (status, unit) = content.unit(0, 0);
    assert_eq!(status, RMD_OK);
    drop(content);
    body(unit);
    free(unit);
}

#[test]
fn a_selection_becomes_markdown_and_html() {
    let _exclusive = exclusive();
    with_unit("Some **bold text** here.\n\n", |unit| {
        let written = |range, format| {
            let (status, buffer) = export(&[unit], range, format);
            (status, String::from_utf8(take(buffer).unwrap()).unwrap())
        };
        let ok = |text: &str| (RMD_OK, text.to_owned());
        assert_eq!(written((12, 20), RMD_EXPORT_MARKDOWN), ok("**text** h"));
        assert_eq!(
            written((12, 20), RMD_EXPORT_HTML),
            ok("<strong>text</strong> h")
        );
        assert_eq!(written((0, 4), RMD_EXPORT_MARKDOWN), ok("Some"));
        assert_eq!(written((0, 4), RMD_EXPORT_HTML), ok(""));
        assert_eq!(written((4, 4), RMD_EXPORT_MARKDOWN), ok(""));
    });
}

#[test]
fn a_part_of_code_keeps_its_line_break_in_html() {
    let _exclusive = exclusive();
    with_unit("~~~\none\ntwo\n~~~\n\n", |unit| {
        let (status, buffer) = export(&[unit], (4, 8), RMD_EXPORT_HTML);
        assert_eq!(status, RMD_OK);
        assert_eq!(take(buffer).unwrap(), b"<pre><code>one\n</code></pre>");
    });
}

#[test]
fn an_empty_range_inside_a_formula_selects_nothing() {
    let _exclusive = exclusive();
    with_unit("**The \\(x\\) value**\n\n", |unit| {
        for format in [RMD_EXPORT_MARKDOWN, RMD_EXPORT_HTML] {
            let (status, buffer) = export(&[unit], (8, 8), format);
            assert_eq!(status, RMD_OK);
            assert_eq!(take(buffer).unwrap(), b"");
        }
    });
}

#[test]
fn an_export_refuses_arguments_that_name_no_selection() {
    let _exclusive = exclusive();
    let refused = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    with_unit("Some text.\n\n", |unit| {
        assert_eq!(export(&[unit], (4, 3), RMD_EXPORT_MARKDOWN), refused);
        assert_eq!(export(&[unit], (0, 4), 2), refused);
        assert_eq!(
            export(&[unit, ptr::null()], (0, 4), RMD_EXPORT_HTML),
            refused
        );
        let (units, format) = ([unit], RMD_EXPORT_HTML);
        // SAFETY: The unit is valid, and the output may be null.
        let status = unsafe { rmd_layout_units_export(units.as_ptr(), 1, 0, 4, format, None) };
        assert_eq!(status, RMD_INVALID_ARGUMENT);
    });
    // SAFETY: The array may be null, because the call checks it.
    let missing = output(|buffer| unsafe {
        rmd_layout_units_export(ptr::null(), 1, 0, 4, RMD_EXPORT_HTML, buffer)
    });
    assert_eq!(missing, refused);
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_leaves_no_buffer() {
    let _exclusive = exclusive();
    with_unit("Some text.\n\n", |unit| {
        let outcome = inject(Function::LayoutUnitsExport, || {
            export(&[unit], (0, 4), RMD_EXPORT_MARKDOWN)
        });
        assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    });
}
