//! Tests of the export that writes a selection.

use super::content::{TestContent, free, take_patch};
use super::*;

fn export(
    elements: &[*const RmdTextElement],
    range: (u32, u32),
    format: RmdExportFormat,
) -> (RmdStatus, *mut RmdBuffer) {
    let (start, end) = range;
    // SAFETY: Each element is null or has not been freed, and `output` passes aligned storage.
    output(|buffer| unsafe {
        rmd_text_elements_export(
            elements.as_ptr(),
            elements.len(),
            start,
            end,
            format,
            buffer,
        )
    })
}

/// Lays out a document, calls `body` with the first element of its first part, and frees the
/// element.
fn with_element(text: &str, body: impl FnOnce(*const RmdTextElement)) {
    let mut host = Host::with_flags(RMD_PARSER_MATH_ALL);
    let mut content = TestContent::new();
    take_patch(host.append(text.as_bytes()));
    assert_eq!(content.update(&mut host).0, RMD_OK);
    let (status, element) = content.element(0, 0);
    assert_eq!(status, RMD_OK);
    drop(content);
    body(element);
    free(element);
}

#[test]
fn a_selection_becomes_markdown_and_html() {
    let _exclusive = exclusive();
    with_element("Some **bold text** here.\n\n", |element| {
        let written = |range, format| {
            let (status, buffer) = export(&[element], range, format);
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
    with_element("~~~\none\ntwo\n~~~\n\n", |element| {
        let (status, buffer) = export(&[element], (4, 8), RMD_EXPORT_HTML);
        assert_eq!(status, RMD_OK);
        assert_eq!(take(buffer).unwrap(), b"<pre><code>one\n</code></pre>");
    });
}

#[test]
fn an_empty_range_inside_a_formula_selects_nothing() {
    let _exclusive = exclusive();
    with_element("**The \\(x\\) value**\n\n", |element| {
        for format in [RMD_EXPORT_MARKDOWN, RMD_EXPORT_HTML] {
            let (status, buffer) = export(&[element], (8, 8), format);
            assert_eq!(status, RMD_OK);
            assert_eq!(take(buffer).unwrap(), b"");
        }
    });
}

#[test]
fn an_export_refuses_arguments_that_name_no_selection() {
    let _exclusive = exclusive();
    let refused = (RMD_INVALID_ARGUMENT, ptr::null_mut());
    with_element("Some text.\n\n", |element| {
        assert_eq!(export(&[element], (4, 3), RMD_EXPORT_MARKDOWN), refused);
        assert_eq!(export(&[element], (0, 4), 2), refused);
        assert_eq!(
            export(&[element, ptr::null()], (0, 4), RMD_EXPORT_HTML),
            refused
        );
        let (elements, format) = ([element], RMD_EXPORT_HTML);
        // SAFETY: The element is valid, and the output may be null.
        let status = unsafe { rmd_text_elements_export(elements.as_ptr(), 1, 0, 4, format, None) };
        assert_eq!(status, RMD_INVALID_ARGUMENT);
    });
    // SAFETY: The array may be null, because the call checks it.
    let missing = output(|buffer| unsafe {
        rmd_text_elements_export(ptr::null(), 1, 0, 4, RMD_EXPORT_HTML, buffer)
    });
    assert_eq!(missing, refused);
}

#[cfg(feature = "panic-injection")]
#[test]
fn an_injected_panic_leaves_no_buffer() {
    let _exclusive = exclusive();
    with_element("Some text.\n\n", |element| {
        let outcome = inject(Function::TextElementsExport, || {
            export(&[element], (0, 4), RMD_EXPORT_MARKDOWN)
        });
        assert_eq!(outcome, (RMD_PANIC, ptr::null_mut()));
    });
}
