import CNeighbor
import CRorkMarkdown
import CoreText

/// Calls the core and a second Rust library from one app.
///
/// The app reaches the core through the `RorkMarkdown` package product, the way any app adds
/// it, and links the second library from its own xcframework. Both libraries carry a Rust
/// runtime, so each call shows that its library still runs its own.
enum LinkCheck {
    /// The document that the check streams through the core, in three pieces that each end in the
    /// middle of a line.
    static let pieces = [
        "# Release notes\n\nThe build now ", "finishes sooner.\n\n- Faster ",
        "start\n- Smaller app",
    ]

    /// Runs every step and describes the ones that failed.
    ///
    /// - Returns: One clause per failed step, such as "rmd_parser_finish returned status 3", or an
    ///   empty array when every step worked.
    static func failures() -> [String] {
        var failures = roundTrip(42)
        failures += streamDocument()
        failures += layoutParagraph()
        failures += roundTrip(7)
        return failures
    }

    private static func roundTrip(_ value: UInt32) -> [String] {
        let returned = neighbor_round_trip(value)
        return returned == value ? [] : ["the second library returned \(returned) for \(value)"]
    }

    private static func streamDocument() -> [String] {
        guard rmd_abi_version() == RMD_ABI_VERSION else {
            return ["the core reports ABI version \(rmd_abi_version()), not \(RMD_ABI_VERSION)"]
        }
        var parser: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK, parser != nil else {
            return ["rmd_parser_create did not return a parser"]
        }
        defer { _ = rmd_parser_free(&parser) }
        var failures: [String] = []
        for piece in pieces {
            let bytes = Array(piece.utf8)
            failures += patch("rmd_parser_append") { buffer in
                rmd_parser_append(parser, bytes, bytes.count, &buffer)
            }
        }
        failures += patch("rmd_parser_finish", allowsNoChange: true) { buffer in
            rmd_parser_finish(parser, &buffer)
        }
        return failures
    }

    /// Lays out a paragraph with the system font, whose tables the core reads through
    /// `CTFontCopyTable`, and checks the header of the display list's one line group.
    private static func layoutParagraph() -> [String] {
        var state: OpaquePointer?
        guard rmd_font_state_create(&state) == RMD_OK else {
            return ["rmd_font_state_create did not return a font state"]
        }
        defer { _ = rmd_font_state_free(&state) }
        var source = systemFontSource()
        var index: UInt16 = 99
        let added = rmd_font_state_add_font(
            state,
            &source,
            17,
            0,
            nil,
            0,
            nil,
            0,
            RmdFontMatrix(a: 1, b: 0, c: 0, d: 1),
            nil,
            0,
            false,
            nil,
            nil,
            0,
            &index
        )
        guard added == RMD_OK, index == 0 else {
            return ["rmd_font_state_add_font returned status \(added) and index \(index)"]
        }
        let text = Array(pieces.joined().utf8)
        let runs = [RmdStyleRun(start: 0, end: UInt32(text.count), font: 0, style: 0)]
        var style = RmdParagraphStyle(
            width: 320,
            direction: RMD_WRITING_DIRECTION_NATURAL,
            first_line_head_indent: 0,
            head_indent: 0,
            tail_indent: 0,
            tab_stops: nil,
            tab_stop_count: 0,
            default_tab_interval: 0,
            minimum_line_height: 0,
            line_spacing: 0,
            paragraph_spacing_before: 0,
            paragraph_spacing: 0,
            language: nil,
            language_len: 0
        )
        var displayList: OpaquePointer?
        let status = rmd_display_list_create(
            state,
            text,
            text.count,
            runs,
            runs.count,
            nil,
            nil,
            0,
            &style,
            &displayList
        )
        guard status == RMD_OK else {
            return ["rmd_display_list_create returned status \(status)"]
        }
        defer { _ = rmd_display_list_free(&displayList) }
        var count = 0
        var bytes: UnsafePointer<UInt8>?
        var length = 0
        guard rmd_display_list_line_group_count(displayList, &count) == RMD_OK, count > 0,
            rmd_display_list_line_group_bytes(displayList, 0, &bytes, &length) == RMD_OK,
            let bytes
        else {
            return ["the display list held no line group that could be read"]
        }
        let header = Array(UnsafeBufferPointer(start: bytes, count: min(length, 8)))
        guard header == Array("RMDL".utf8) + [1, 0, 0, 0], Int(bitPattern: bytes) % 4 == 0 else {
            return ["the first line group starts with \(header), not version 1.0 of RMDL"]
        }
        return []
    }

    /// Returns a source that reads the tables of the system font, and whose context is a
    /// retained `CTFont`.
    private static func systemFontSource() -> RmdFontSource {
        let font = CTFontCreateUIFontForLanguage(.system, 17, nil)
        return RmdFontSource(
            context: font.map { Unmanaged.passRetained($0).toOpaque() },
            copy_table: { context, tag, table in
                guard let context, let table else {
                    return
                }
                let font = Unmanaged<CTFont>.fromOpaque(context).takeUnretainedValue()
                guard let data = CTFontCopyTable(font, tag, []) else {
                    return
                }
                table.pointee = RmdFontTable(
                    bytes: CFDataGetBytePtr(data),
                    len: CFDataGetLength(data),
                    owner: Unmanaged.passRetained(data).toOpaque()
                )
            },
            copy_outline: nil,
            release_owner: { owner in
                if let owner {
                    Unmanaged<CFData>.fromOpaque(owner).release()
                }
            },
            release_context: { context in
                if let context {
                    Unmanaged<CTFont>.fromOpaque(context).release()
                }
            }
        )
    }

    private static func patch(
        _ export: String,
        allowsNoChange: Bool = false,
        _ call: (inout OpaquePointer?) -> RmdStatus
    ) -> [String] {
        var buffer: OpaquePointer?
        let status = call(&buffer)
        if allowsNoChange, status == RMD_NO_CHANGE {
            return []
        }
        guard status == RMD_OK else {
            return ["\(export) returned status \(status)"]
        }
        defer { _ = rmd_buffer_free(&buffer) }
        var bytes: UnsafePointer<UInt8>?
        var length = 0
        guard rmd_buffer_bytes(buffer, &bytes, &length) == RMD_OK, bytes != nil, length > 0 else {
            return ["\(export) returned an empty patch"]
        }
        return []
    }
}
