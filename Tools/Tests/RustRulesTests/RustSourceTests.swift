import RepositoryRules
import RustRules
import Testing

@Suite("Comments and rustdoc in Rust")
struct RustSourceTests {
    static let rejected = [
        RustSample(
            name: "A comment in a body and a comment after code",
            source: """
                /// Returns the length of the text in bytes.
                pub fn length(text: &str) -> usize {
                    // Count the bytes.
                    text.len() // in bytes
                }
                """,
            lines: [3, 4]
        ),
        RustSample(
            name: "Block comments, rustdoc in block form included",
            source: """
                /* Copyright 2026 Example Authors */

                /** Returns zero. */
                pub fn zero() -> u8 {
                    0 /* none */
                }
                """,
            lines: [1, 3, 5]
        ),
        RustSample(
            name: "A four-slash comment and a nested block comment",
            source: """
                //// Not rustdoc.
                /* outer
                /* inner */
                // still inside the outer comment
                */
                fn plain() {}
                // after the block
                """,
            lines: [1, 2, 7]
        ),
        RustSample(
            name: "SAFETY comments away from unsafe code",
            source: """
                fn read(pointer: *const u8) -> u8 {
                    // SAFETY: The pointer is valid.

                    unsafe { *pointer }
                }

                fn plain() -> u8 {
                    // SAFETY: Nothing here is unsafe.
                    1
                }

                fn trailing(pointer: *const u8) -> u8 {
                    unsafe { *pointer } // SAFETY: The pointer is valid.
                }

                fn unlabelled(pointer: *const u8) -> u8 {
                    // SAFETY:The pointer is valid.
                    unsafe { *pointer }
                }
                """,
            lines: [2, 8, 13, 17]
        ),
        RustSample(
            name: "Notes in rustdoc",
            source: """
                //! Parsing: one pass

                /// Parses a reply — fast; streaming: supported.
                pub fn parse() {}
                """,
            lines: [1, 3, 3]
        ),
        RustSample(
            name: "A comment after literals that hold quote characters",
            source: """
                fn text() -> &'static str {
                    let _quote = '"';
                    let _escaped = '\\'';
                    "// text" // a comment
                }
                """,
            lines: [4]
        ),
    ]

    static let accepted = [
        RustSample(
            name: "Rustdoc and SAFETY comments above unsafe code",
            source: """
                //! Reads bytes that a caller owns.

                /// Returns the first byte.
                ///
                /// # Safety
                ///
                /// `pointer` points to at least one readable byte.
                pub unsafe fn first(pointer: *const u8) -> u8 {
                    // SAFETY: The caller guarantees that `pointer` points to a readable byte, as the
                    // safety section of this function requires.
                    unsafe { *pointer }
                }

                /// Frees a value that `Box::into_raw` returned.
                ///
                /// # Safety
                ///
                /// `raw` came from `Box::into_raw` and nothing frees it again.
                pub unsafe fn free(raw: *mut u8) {
                    // SAFETY: The caller guarantees that `raw` came from `Box::into_raw`.
                    drop(unsafe { Box::from_raw(raw) });
                }
                """,
            path: "crates/example/src/lib.rs"
        ),
        RustSample(
            name: "Comment markers inside literals, lifetimes and raw identifiers",
            source: """
                /// Returns text that looks like comments.
                pub fn markers<'a>(name: &'a str) -> &'a str {
                    let _ = ('"', b'/', '\\u{1F600}', 'é');
                    let r#type = "an escaped \\" quote // still text";
                    let _ = (r#"/* "raw" */"#, br"// raw bytes", c"/// C string", b"/* bytes */");
                    let _ = "a line
                // inside a string";
                    let _ = r##"a "# that does not end the string // text"##;
                    'outer: loop {
                        break 'outer;
                    }
                    let _ = r#type;
                    name
                }
                """
        ),
    ]

    @Test("Rejects comments that are not rustdoc or SAFETY comments", arguments: rejected)
    func rejects(_ sample: RustSample) {
        #expect(
            RustSource.findings(in: sample.source, path: sample.path).map(\.line) == sample.lines
        )
    }

    @Test("Accepts rustdoc and SAFETY comments above unsafe code", arguments: accepted)
    func accepts(_ sample: RustSample) {
        #expect(RustSource.findings(in: sample.source, path: sample.path).isEmpty)
    }
}

struct RustSample: Sendable, CustomTestStringConvertible {
    var name: String
    var source: String
    var path = "crates/example/src/lib.rs"
    var lines: [Int] = []

    var testDescription: String { name }
}
