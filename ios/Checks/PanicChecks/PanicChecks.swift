import CRorkMarkdown
import CoreText
import Darwin

/// What one export did when it panicked, compared with what the export promises for a panic.
struct PanicCheck: Sendable {
    let export: String
    let failures: [String]

    var passed: Bool { failures.isEmpty }
}

/// Panics once in each export of a core built with the panic-injection feature and checks the
/// postconditions that each export promises for a panic.
///
/// Every check sets `RMD_INJECT_PANIC` to one export's name for one call and removes it right
/// after. A core built without the feature never panics, so every check fails with a message that
/// says which status came back instead of `RMD_PANIC`.
enum PanicChecks {
    static let variable = "RMD_INJECT_PANIC"

    static func run() -> [PanicCheck] {
        [abiVersion(), create()]
            + parserCalls.map { poisoningCall(named: $0.name, $0.call) }
            + [bufferBytes(), bufferFree(), lastError(), free()]
            + [fontStateCreate(), fontStateAddFont()]
            + [fontStateSetFallbackProvider(), fontStateSetBreakIterator()]
            + [graphemeClusterEnds(), displayListCreate()]
            + [displayListLineGroupCount(), displayListLineGroupBytes()]
            + [displayListClosestPosition(), displayListCaretRect()]
            + [displayListSelectionRects(), displayListLineRects()]
            + [displayListGraphemeEdges(), displayListFormulasShownAsSource()]
            + [displayListFree()]
            + [tableRowCreate(), tableRowFree(), layoutFragmentCreateRow()]
            + [layoutFragmentCreate(), layoutFragmentContents()]
            + [layoutFragmentParagraph(), layoutFragmentDecorations(), layoutFragmentFree()]
            + [documentContentCreate(), documentContentUpdate()]
            + [documentContentShowPlainText(), documentContentShowWaitingText()]
            + [documentContentElement(), documentContentFree()]
            + [textElementContents(), textElementIsEqual(), textElementsExport()]
            + [textElementFree()]
            + [layoutStyleCreate(), layoutStyleFree()]
            + [attributedTextCreate(), attributedTextContents(), attributedTextFree()]
            + [textElementCardInsets()]
            + [fontStateFree()]
            + [formulaAccessibilityCreate(), formulaAccessibilityExpression()]
            + [formulaAccessibilitySpokenForm(), formulaAccessibilityText()]
            + [formulaAccessibilityFree(), textCounts(), estimatedHeight()]
            + [
                tableMeasuresCreate(), tableMeasuresContents(), tableMeasuresRow(),
                tableMeasuresFree(),
            ]
    }

    private typealias ParserCall = (OpaquePointer?, inout OpaquePointer?) -> RmdStatus

    private static let text: [UInt8] = Array("Hello, *world*".utf8)

    private static let paragraphText = "Hello, world"

    private static let paragraph: [UInt8] = Array(paragraphText.utf8)

    private static var unwritten: OpaquePointer? { OpaquePointer(bitPattern: 0x10) }

    private static let identity = RmdFontMatrix(a: 1, b: 0, c: 0, d: 1)

    private static let visibleArea = RmdRect(x: 0, y: 0, width: 1_000, height: 1_000)

    private static var parserCalls: [(name: String, call: ParserCall)] {
        [
            (
                "rmd_parser_append",
                { parser, buffer in rmd_parser_append(parser, text, text.count, &buffer) }
            ),
            ("rmd_parser_finish", { parser, buffer in rmd_parser_finish(parser, &buffer) }),
            (
                "rmd_parser_reset",
                { parser, buffer in rmd_parser_reset(parser, 2, text, text.count, &buffer) }
            ),
            ("rmd_parser_snapshot", { parser, buffer in rmd_parser_snapshot(parser, &buffer) }),
        ]
    }

    private static func abiVersion() -> PanicCheck {
        var check = Expectations(export: "rmd_abi_version")
        let version = panicking(in: check.export) { rmd_abi_version() }
        check.expect(version == 0, "returned \(version) instead of 0")
        check.expect(
            rmd_abi_version() == RMD_ABI_VERSION,
            "did not return the ABI version once the panic was over"
        )
        return check.result
    }

    private static func create() -> PanicCheck {
        var check = Expectations(export: "rmd_parser_create")
        var parser = unwritten
        let status = panicking(in: check.export) { rmd_parser_create(0, &parser) }
        check.expect(status, RMD_PANIC)
        check.expect(parser == nil, "left a parser in its output")
        check.expect(rmd_parser_create(0, &parser) == RMD_OK, "failed once the panic was over")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "made a parser that rmd_parser_free refused"
        )
        return check.result
    }

    private static func poisoningCall(named name: String, _ call: ParserCall) -> PanicCheck {
        var check = Expectations(export: name)
        var parser: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK else {
            return check.failing("rmd_parser_create failed before the check")
        }
        var buffer = unwritten
        let status = panicking(in: name) { call(parser, &buffer) }
        check.expect(status, RMD_PANIC)
        check.expect(buffer == nil, "left a buffer in its output")
        for other in parserCalls {
            var later = unwritten
            let laterStatus = other.call(parser, &later)
            check.expect(
                laterStatus == RMD_POISONED && later == nil,
                "\(other.name) returned \(describe(laterStatus)) on the poisoned parser"
            )
        }
        let message = lastError(of: parser)
        check.expect(message?.contains(name) == true, "left the last error \(message ?? "unread")")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "left a parser that rmd_parser_free refused"
        )
        check.expect(parser == nil, "left a parser that rmd_parser_free did not clear")
        return check.result
    }

    private static func bufferBytes() -> PanicCheck {
        var check = Expectations(export: "rmd_buffer_bytes")
        var parser: OpaquePointer?
        var buffer: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK,
            rmd_parser_append(parser, text, text.count, &buffer) == RMD_OK
        else {
            return check.failing("rmd_parser_create or rmd_parser_append failed before the check")
        }
        var bytes = UnsafePointer<UInt8>(bitPattern: 0x10)
        var length = 99
        let status = panicking(in: check.export) { rmd_buffer_bytes(buffer, &bytes, &length) }
        check.expect(status, RMD_PANIC)
        check.expect(bytes == nil && length == 0, "left \(length) bytes in its outputs")
        var second: OpaquePointer?
        check.expect(
            rmd_parser_append(parser, text, text.count, &second) == RMD_BUSY,
            "let the parser make a second buffer while the first was out"
        )
        check.expect(
            rmd_buffer_bytes(buffer, &bytes, &length) == RMD_OK && bytes != nil && length > 0,
            "left a buffer that rmd_buffer_bytes could not read once the panic was over"
        )
        check.expect(rmd_buffer_free(&buffer) == RMD_OK, "left a buffer that would not free")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "left a parser that rmd_parser_free refused"
        )
        return check.result
    }

    private static func bufferFree() -> PanicCheck {
        var check = Expectations(export: "rmd_buffer_free")
        var parser: OpaquePointer?
        var buffer: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK,
            rmd_parser_append(parser, text, text.count, &buffer) == RMD_OK
        else {
            return check.failing("rmd_parser_create or rmd_parser_append failed before the check")
        }
        let status = panicking(in: check.export) { rmd_buffer_free(&buffer) }
        check.expect(status, RMD_PANIC)
        check.expect(buffer == nil, "left the caller's buffer pointer set")
        check.expect(rmd_buffer_free(&buffer) == RMD_OK, "failed on a cleared pointer")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "left a parser that rmd_parser_free refused"
        )
        return check.result
    }

    private static func lastError() -> PanicCheck {
        var check = Expectations(export: "rmd_parser_last_error")
        var parser: OpaquePointer?
        var buffer: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK,
            [RMD_OK, RMD_NO_CHANGE].contains(rmd_parser_finish(parser, &buffer)),
            rmd_buffer_free(&buffer) == RMD_OK,
            rmd_parser_append(parser, text, text.count, &buffer) == RMD_INVALID_ARGUMENT,
            let stored = lastError(of: parser), !stored.isEmpty
        else {
            return check.failing("could not store a failure message before the check")
        }
        var message = [UInt8](repeating: 0xAA, count: 512)
        let capacity = message.count
        var length = 99
        let status = panicking(in: check.export) {
            rmd_parser_last_error(parser, &message, capacity, &length)
        }
        check.expect(status, RMD_PANIC)
        check.expect(length == 0, "reported a length of \(length)")
        check.expect(message.allSatisfy { $0 == 0xAA }, "wrote into the caller's array")
        var later: OpaquePointer?
        let laterStatus = rmd_parser_append(parser, text, text.count, &later)
        check.expect(
            laterStatus == RMD_POISONED,
            "left the parser unpoisoned, so rmd_parser_append returned \(describe(laterStatus))"
        )
        let kept = lastError(of: parser)
        check.expect(kept == stored, "replaced the stored message with \(kept ?? "nothing")")
        check.expect(
            rmd_parser_free(&parser) == RMD_OK,
            "left a parser that rmd_parser_free refused"
        )
        return check.result
    }

    private static func free() -> PanicCheck {
        var check = Expectations(export: "rmd_parser_free")
        var parser: OpaquePointer?
        var buffer: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK,
            rmd_parser_append(parser, text, text.count, &buffer) == RMD_OK
        else {
            return check.failing("rmd_parser_create or rmd_parser_append failed before the check")
        }
        let status = panicking(in: check.export) { rmd_parser_free(&parser) }
        check.expect(status, RMD_PANIC)
        check.expect(parser == nil, "left the caller's parser pointer set")
        check.expect(rmd_parser_free(&parser) == RMD_OK, "failed on a cleared pointer")
        var bytes: UnsafePointer<UInt8>?
        var length = 0
        check.expect(
            rmd_buffer_bytes(buffer, &bytes, &length) == RMD_OK && length > 0,
            "left a buffer from the freed parser that could not be read"
        )
        check.expect(rmd_buffer_free(&buffer) == RMD_OK, "left a buffer that would not free")
        return check.result
    }

    private static func fontStateCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_font_state_create")
        var state = unwritten
        let status = panicking(in: check.export) { rmd_font_state_create(&state) }
        check.expect(status, RMD_PANIC)
        check.expect(state == nil, "left a font state in its output")
        check.expect(rmd_font_state_create(&state) == RMD_OK, "failed once the panic was over")
        check.expect(
            rmd_font_state_free(&state) == RMD_OK,
            "made a font state that rmd_font_state_free refused"
        )
        return check.result
    }

    private static func fontStateAddFont() -> PanicCheck {
        var check = Expectations(export: "rmd_font_state_add_font")
        var state: OpaquePointer?
        guard rmd_font_state_create(&state) == RMD_OK else {
            return check.failing("rmd_font_state_create failed before the check")
        }
        var source = systemFontSource()
        var index: UInt16 = 99
        let status = panicking(in: check.export) {
            addSystemFont(state, &source, &index)
        }
        check.expect(status, RMD_PANIC)
        check.expect(index == 0, "left the index \(index) in its output")
        var later = systemFontSource()
        check.expect(
            addSystemFont(state, &later, &index)
                == RMD_OK
                && index == 0,
            "kept the font it panicked on or refused the next one"
        )
        var displayList: OpaquePointer?
        check.expect(
            layoutParagraph(state, into: &displayList) == RMD_OK,
            "left a font state that could not lay out"
        )
        _ = rmd_display_list_free(&displayList)
        check.expect(
            rmd_font_state_free(&state) == RMD_OK,
            "left a font state that rmd_font_state_free refused"
        )
        return check.result
    }

    private static func fontStateSetFallbackProvider() -> PanicCheck {
        var check = Expectations(export: "rmd_font_state_set_fallback_provider")
        var state = fontState()
        guard state != nil else {
            return check.failing("could not add a font before the check")
        }
        let releases = UnsafeMutablePointer<Int>.allocate(capacity: 2)
        releases.initialize(repeating: 0, count: 2)
        defer { releases.deallocate() }
        func provider(_ index: Int) -> RmdFallbackProvider {
            RmdFallbackProvider(
                context: UnsafeMutableRawPointer(releases + index),
                fallback_font: nil,
                cascade_font: nil,
                release_context: { context in
                    context?.assumingMemoryBound(to: Int.self).pointee += 1
                }
            )
        }
        var earlier = provider(0)
        guard rmd_font_state_set_fallback_provider(state, &earlier) == RMD_OK else {
            _ = rmd_font_state_free(&state)
            return check.failing("rmd_font_state_set_fallback_provider failed before the check")
        }
        var replacement = provider(1)
        let status = panicking(in: check.export) {
            rmd_font_state_set_fallback_provider(state, &replacement)
        }
        check.expect(status, RMD_PANIC)
        check.expect(releases[1] == 1, "released the provider it panicked on \(releases[1]) times")
        check.expect(releases[0] == 0, "released the provider it had before the panic")
        var displayList: OpaquePointer?
        check.expect(
            layoutParagraph(state, into: &displayList) == RMD_OK,
            "left a font state that could not lay out"
        )
        _ = rmd_display_list_free(&displayList)
        check.expect(
            rmd_font_state_free(&state) == RMD_OK && releases[0] == 1,
            "did not release the earlier provider once with the font state"
        )
        return check.result
    }

    private static func fontStateSetBreakIterator() -> PanicCheck {
        var check = Expectations(export: "rmd_font_state_set_break_iterator")
        var state = fontState()
        guard state != nil else {
            return check.failing("could not add a font before the check")
        }
        let releases = UnsafeMutablePointer<Int>.allocate(capacity: 2)
        releases.initialize(repeating: 0, count: 2)
        defer { releases.deallocate() }
        func iterator(_ index: Int) -> RmdBreakIterator {
            RmdBreakIterator(
                context: UnsafeMutableRawPointer(releases + index),
                line_breaks: nil,
                release_context: { context in
                    context?.assumingMemoryBound(to: Int.self).pointee += 1
                }
            )
        }
        var earlier = iterator(0)
        guard rmd_font_state_set_break_iterator(state, &earlier) == RMD_OK else {
            _ = rmd_font_state_free(&state)
            return check.failing("rmd_font_state_set_break_iterator failed before the check")
        }
        var replacement = iterator(1)
        let status = panicking(in: check.export) {
            rmd_font_state_set_break_iterator(state, &replacement)
        }
        check.expect(status, RMD_PANIC)
        check.expect(releases[1] == 1, "released the iterator it panicked on \(releases[1]) times")
        check.expect(releases[0] == 0, "released the iterator it had before the panic")
        var displayList: OpaquePointer?
        check.expect(
            layoutParagraph(state, into: &displayList) == RMD_OK,
            "left a font state that could not lay out"
        )
        _ = rmd_display_list_free(&displayList)
        check.expect(
            rmd_font_state_free(&state) == RMD_OK && releases[0] == 1,
            "did not release the earlier iterator once with the font state"
        )
        return check.result
    }

    private static func displayListCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_create")
        var state = fontState()
        guard state != nil else {
            return check.failing("could not add a font before the check")
        }
        var displayList = unwritten
        let status = panicking(in: check.export) { layoutParagraph(state, into: &displayList) }
        check.expect(status, RMD_PANIC)
        check.expect(displayList == nil, "left a display list in its output")
        check.expect(
            layoutParagraph(state, into: &displayList) == RMD_OK && displayList != nil,
            "left a font state that could not lay out"
        )
        _ = rmd_display_list_free(&displayList)
        _ = rmd_font_state_free(&state)
        return check.result
    }

    private static func displayListLineGroupCount() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_line_group_count")
        var displayList = layoutDisplayList()
        guard displayList != nil else {
            return check.failing("could not lay out a paragraph before the check")
        }
        var count = 99
        let status = panicking(in: check.export) {
            rmd_display_list_line_group_count(displayList, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left the count \(count) in its output")
        check.expect(
            rmd_display_list_line_group_count(displayList, &count) == RMD_OK && count == 1,
            "counted \(count) line groups once the panic was over"
        )
        _ = rmd_display_list_free(&displayList)
        return check.result
    }

    private static func displayListLineGroupBytes() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_line_group_bytes")
        var displayList = layoutDisplayList()
        guard displayList != nil else {
            return check.failing("could not lay out a paragraph before the check")
        }
        var bytes = UnsafePointer<UInt8>(bitPattern: 0x10)
        var length = 99
        let status = panicking(in: check.export) {
            rmd_display_list_line_group_bytes(displayList, 0, &bytes, &length)
        }
        check.expect(status, RMD_PANIC)
        check.expect(bytes == nil && length == 0, "left \(length) bytes in its outputs")
        check.expect(
            rmd_display_list_line_group_bytes(displayList, 0, &bytes, &length) == RMD_OK
                && bytes != nil && length >= 56,
            "left a line group that could not be read once the panic was over"
        )
        _ = rmd_display_list_free(&displayList)
        return check.result
    }

    private static func displayListClosestPosition() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_closest_position")
        var displayList = layoutDisplayList()
        guard displayList != nil else {
            return check.failing("could not lay out a paragraph before the check")
        }
        let point = RmdPoint(x: 1_000, y: 1)
        var position = RmdTextPosition(offset: 99, affinity: RMD_AFFINITY_UPSTREAM)
        let status = panicking(in: check.export) {
            rmd_display_list_closest_position(displayList, point, &position)
        }
        check.expect(status, RMD_PANIC)
        check.expect(
            position.offset == 0 && position.affinity == RMD_AFFINITY_DOWNSTREAM,
            "left the offset \(position.offset) in its output"
        )
        check.expect(
            rmd_display_list_closest_position(displayList, point, &position) == RMD_OK
                && position.offset == UInt32(paragraphText.utf16.count),
            "found the offset \(position.offset) once the panic was over"
        )
        _ = rmd_display_list_free(&displayList)
        return check.result
    }

    private static func displayListCaretRect() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_caret_rect")
        var displayList = layoutDisplayList()
        guard displayList != nil else {
            return check.failing("could not lay out a paragraph before the check")
        }
        let position = RmdTextPosition(offset: 1, affinity: RMD_AFFINITY_DOWNSTREAM)
        var rect = RmdRect(x: 99, y: 99, width: 99, height: 99)
        let status = panicking(in: check.export) {
            rmd_display_list_caret_rect(displayList, position, &rect)
        }
        check.expect(status, RMD_PANIC)
        check.expect(
            rect.x == 0 && rect.y == 0 && rect.width == 0 && rect.height == 0,
            "left a rectangle in its output"
        )
        check.expect(
            rmd_display_list_caret_rect(displayList, position, &rect) == RMD_OK
                && rect.x > 0 && rect.height > 0,
            "gave no caret once the panic was over"
        )
        _ = rmd_display_list_free(&displayList)
        return check.result
    }

    private static func displayListSelectionRects() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_selection_rects")
        var displayList = layoutDisplayList()
        guard displayList != nil else {
            return check.failing("could not lay out a paragraph before the check")
        }
        var rects = [RmdSelectionRect](repeating: RmdSelectionRect(), count: 4)
        var count = 99
        let status = panicking(in: check.export) {
            rmd_display_list_selection_rects(
                displayList,
                0,
                5,
                visibleArea,
                &rects,
                rects.count,
                &count
            )
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left the count \(count) in its output")
        check.expect(
            rmd_display_list_selection_rects(
                displayList,
                0,
                5,
                visibleArea,
                &rects,
                rects.count,
                &count
            ) == RMD_OK && count == 1,
            "gave \(count) rectangles once the panic was over"
        )
        _ = rmd_display_list_free(&displayList)
        return check.result
    }

    private static func displayListLineRects() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_line_rects")
        var displayList = layoutDisplayList()
        guard displayList != nil else {
            return check.failing("could not lay out a paragraph before the check")
        }
        var rects = [RmdRect](repeating: RmdRect(), count: 4)
        var count = 99
        let status = panicking(in: check.export) {
            rmd_display_list_line_rects(displayList, 0, 5, visibleArea, &rects, rects.count, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left the count \(count) in its output")
        check.expect(
            rmd_display_list_line_rects(displayList, 0, 5, visibleArea, &rects, rects.count, &count)
                == RMD_OK && count == 1,
            "gave \(count) rectangles once the panic was over"
        )
        _ = rmd_display_list_free(&displayList)
        return check.result
    }

    private static func displayListGraphemeEdges() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_grapheme_edges")
        var displayList = layoutDisplayList()
        guard displayList != nil else {
            return check.failing("could not lay out a paragraph before the check")
        }
        var edges = [RmdGraphemeEdges](repeating: RmdGraphemeEdges(), count: 32)
        var count = 99
        let status = panicking(in: check.export) {
            rmd_display_list_grapheme_edges(displayList, 0, 0, &edges, edges.count, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left the count \(count) in its output")
        check.expect(
            rmd_display_list_grapheme_edges(displayList, 0, 0, &edges, edges.count, &count)
                == RMD_OK && count == paragraphText.count,
            "gave \(count) grapheme clusters once the panic was over"
        )
        _ = rmd_display_list_free(&displayList)
        return check.result
    }

    private static func graphemeClusterEnds() -> PanicCheck {
        var check = Expectations(export: "rmd_grapheme_cluster_ends")
        var ends = [UInt32](repeating: 0, count: 32)
        var count = 99
        let status = panicking(in: check.export) {
            rmd_grapheme_cluster_ends(text, text.count, &ends, ends.count, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left the count \(count) in its output")
        check.expect(
            rmd_grapheme_cluster_ends(text, text.count, &ends, ends.count, &count) == RMD_OK
                && count == text.count,
            "gave \(count) clusters once the panic was over"
        )
        return check.result
    }

    private static func displayListFormulasShownAsSource() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_formulas_shown_as_source")
        var displayList = layoutDisplayList()
        guard displayList != nil else {
            return check.failing("could not lay out a paragraph before the check")
        }
        var identities = [UInt32](repeating: 0, count: 4)
        var count = 99
        let status = panicking(in: check.export) {
            rmd_display_list_formulas_shown_as_source(
                displayList,
                &identities,
                identities.count,
                &count
            )
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left the count \(count) in its output")
        count = 99
        check.expect(
            rmd_display_list_formulas_shown_as_source(
                displayList,
                &identities,
                identities.count,
                &count
            ) == RMD_OK && count == 0,
            "gave \(count) formulas once the panic was over"
        )
        _ = rmd_display_list_free(&displayList)
        return check.result
    }

    private static func displayListFree() -> PanicCheck {
        var check = Expectations(export: "rmd_display_list_free")
        var displayList = layoutDisplayList()
        guard displayList != nil else {
            return check.failing("could not lay out a paragraph before the check")
        }
        let status = panicking(in: check.export) { rmd_display_list_free(&displayList) }
        check.expect(status, RMD_PANIC)
        check.expect(displayList == nil, "left the caller's display list pointer set")
        check.expect(rmd_display_list_free(&displayList) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }

    private static func layoutFragmentCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_layout_fragment_create")
        var state = fontState()
        guard state != nil else {
            return check.failing("could not create a font state before the check")
        }
        var fragment = unwritten
        let status = panicking(in: check.export) { layoutFragment(state, into: &fragment) }
        check.expect(status, RMD_PANIC)
        check.expect(fragment == nil, "left a layout fragment in its output")
        check.expect(
            layoutFragment(state, into: &fragment) == RMD_OK,
            "failed with the same font state once the panic was over"
        )
        _ = rmd_layout_fragment_free(&fragment)
        _ = rmd_font_state_free(&state)
        return check.result
    }

    private static func tableRowCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_table_row_create")
        var state = fontState()
        guard state != nil else {
            return check.failing("could not create a font state before the check")
        }
        var row = unwritten
        let status = panicking(in: check.export) { layoutRow(state, into: &row) }
        check.expect(status, RMD_PANIC)
        check.expect(row == nil, "left a table row in its output")
        check.expect(
            layoutRow(state, into: &row) == RMD_OK,
            "failed with the same font state once the panic was over"
        )
        _ = rmd_table_row_free(&row)
        _ = rmd_font_state_free(&state)
        return check.result
    }

    private static func tableRowFree() -> PanicCheck {
        var check = Expectations(export: "rmd_table_row_free")
        var row = layoutRow()
        guard row != nil else {
            return check.failing("could not lay out a table row before the check")
        }
        let status = panicking(in: check.export) { rmd_table_row_free(&row) }
        check.expect(status, RMD_PANIC)
        check.expect(row == nil, "left the caller's table row pointer set")
        check.expect(rmd_table_row_free(&row) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }

    private static func layoutFragmentCreateRow() -> PanicCheck {
        var check = Expectations(export: "rmd_layout_fragment_create_row")
        var state = fontState()
        guard state != nil else {
            return check.failing("could not create a font state before the check")
        }
        func placeRow(into fragment: inout OpaquePointer?) -> RmdStatus {
            withUnsafePointer(to: RmdCellPlacement(left: 0, width: 200, text_width: .infinity)) {
                var placement = RmdRowPlacement()
                placement.cells = $0
                placement.cell_count = 1
                return withRow {
                    rmd_layout_fragment_create_row(state, &$0, nil, &placement, &fragment)
                }
            }
        }
        var fragment = unwritten
        let status = panicking(in: check.export) { placeRow(into: &fragment) }
        check.expect(status, RMD_PANIC)
        check.expect(fragment == nil, "left a layout fragment in its output")
        check.expect(
            placeRow(into: &fragment) == RMD_OK && fragment != nil,
            "failed with the same font state once the panic was over"
        )
        _ = rmd_layout_fragment_free(&fragment)
        _ = rmd_font_state_free(&state)
        return check.result
    }

    private static func layoutFragmentContents() -> PanicCheck {
        var check = Expectations(export: "rmd_layout_fragment_contents")
        var fragment = makeFragment()
        guard fragment != nil else {
            return check.failing("could not lay out an element before the check")
        }
        var contents = RmdLayoutFragmentContents()
        contents.line_count = 99
        let status = panicking(in: check.export) {
            rmd_layout_fragment_contents(fragment, &contents)
        }
        check.expect(status, RMD_PANIC)
        check.expect(contents.line_count == 0, "left \(contents.line_count) lines in its output")
        check.expect(
            rmd_layout_fragment_contents(fragment, &contents) == RMD_OK && contents.line_count == 1,
            "gave \(contents.line_count) lines once the panic was over"
        )
        _ = rmd_layout_fragment_free(&fragment)
        return check.result
    }

    private static func layoutFragmentParagraph() -> PanicCheck {
        var check = Expectations(export: "rmd_layout_fragment_paragraph")
        var fragment = makeFragment()
        guard fragment != nil else {
            return check.failing("could not lay out an element before the check")
        }
        var paragraph = RmdFragmentParagraph()
        paragraph.display_list = unwritten
        let status = panicking(in: check.export) {
            rmd_layout_fragment_paragraph(fragment, 0, &paragraph)
        }
        check.expect(status, RMD_PANIC)
        check.expect(paragraph.display_list == nil, "left a display list in its output")
        check.expect(
            rmd_layout_fragment_paragraph(fragment, 0, &paragraph) == RMD_OK
                && paragraph.text_length == UInt32(paragraphText.utf16.count),
            "gave \(paragraph.text_length) code units once the panic was over"
        )
        _ = rmd_layout_fragment_free(&fragment)
        return check.result
    }

    private static func layoutFragmentDecorations() -> PanicCheck {
        var check = Expectations(export: "rmd_layout_fragment_decorations")
        var fragment = makeFragment()
        guard fragment != nil else {
            return check.failing("could not lay out an element before the check")
        }
        var count = 99
        let status = panicking(in: check.export) {
            rmd_layout_fragment_decorations(fragment, 0, 1, 2, nil, 0, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left the count \(count) in its output")
        check.expect(
            rmd_layout_fragment_decorations(fragment, 0, 1, 2, nil, 0, &count) == RMD_OK
                && count == 1,
            "gave \(count) strikethroughs once the panic was over"
        )
        _ = rmd_layout_fragment_free(&fragment)
        return check.result
    }

    private static func layoutFragmentFree() -> PanicCheck {
        var check = Expectations(export: "rmd_layout_fragment_free")
        var fragment = makeFragment()
        guard fragment != nil else {
            return check.failing("could not lay out an element before the check")
        }
        let status = panicking(in: check.export) { rmd_layout_fragment_free(&fragment) }
        check.expect(status, RMD_PANIC)
        check.expect(fragment == nil, "left the caller's layout fragment pointer set")
        check.expect(rmd_layout_fragment_free(&fragment) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }

    private static func documentContentCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_document_content_create")
        var content = unwritten
        let status = panicking(in: check.export) { rmd_document_content_create(&content) }
        check.expect(status, RMD_PANIC)
        check.expect(content == nil, "left document content in its output")
        check.expect(
            rmd_document_content_create(&content) == RMD_OK,
            "failed once the panic was over"
        )
        _ = rmd_document_content_free(&content)
        return check.result
    }

    private static func documentContentUpdate() -> PanicCheck {
        var check = Expectations(export: "rmd_document_content_update")
        var parser: OpaquePointer?
        var content: OpaquePointer?
        guard rmd_parser_create(0, &parser) == RMD_OK,
            rmd_document_content_create(&content) == RMD_OK
        else {
            return check.failing("could not create a parser and document content before the check")
        }
        var change = RmdDocumentContentChange()
        change.part_count = 99
        let status = panicking(in: check.export) {
            rmd_document_content_update(content, parser, &change)
        }
        check.expect(status, RMD_PANIC)
        check.expect(change.part_count == 0, "left \(change.part_count) parts in its output")
        check.expect(
            rmd_document_content_update(content, parser, &change) == RMD_POISONED,
            "did not poison the parser"
        )
        check.expect(
            lastError(of: parser)?.contains(check.export) == true,
            "left a last error that does not name the export"
        )
        _ = rmd_document_content_free(&content)
        _ = rmd_parser_free(&parser)
        return check.result
    }

    private static func documentContentShowPlainText() -> PanicCheck {
        documentContentCall(named: "rmd_document_content_show_plain_text") { content, change in
            rmd_document_content_show_plain_text(content, text, text.count, &change)
        }
    }

    private static func documentContentShowWaitingText() -> PanicCheck {
        documentContentCall(named: "rmd_document_content_show_waiting_text") { content, change in
            rmd_document_content_show_waiting_text(content, &change)
        }
    }

    /// Checks a call that changes document content and empties it when it panics.
    private static func documentContentCall(
        named export: String,
        _ call: (OpaquePointer?, inout RmdDocumentContentChange) -> RmdStatus
    ) -> PanicCheck {
        var check = Expectations(export: export)
        var content = plainTextContent()
        guard content != nil else {
            return check.failing("could not lay out plain text before the check")
        }
        var change = RmdDocumentContentChange()
        change.part_count = 99
        let status = panicking(in: export) { call(content, &change) }
        check.expect(status, RMD_PANIC)
        check.expect(change.part_count == 0, "left \(change.part_count) parts in its output")
        var element = unwritten
        check.expect(
            rmd_document_content_element(content, 0, 0, &element) == RMD_INVALID_ARGUMENT,
            "left a part in the content"
        )
        check.expect(call(content, &change) == RMD_OK, "failed once the panic was over")
        _ = rmd_document_content_free(&content)
        return check.result
    }

    private static func documentContentElement() -> PanicCheck {
        var check = Expectations(export: "rmd_document_content_element")
        var content = plainTextContent()
        guard content != nil else {
            return check.failing("could not lay out plain text before the check")
        }
        var element = unwritten
        let status = panicking(in: check.export) {
            rmd_document_content_element(content, 0, 0, &element)
        }
        check.expect(status, RMD_PANIC)
        check.expect(element == nil, "left an element in its output")
        check.expect(
            rmd_document_content_element(content, 0, 0, &element) == RMD_OK,
            "failed once the panic was over"
        )
        _ = rmd_text_element_free(&element)
        _ = rmd_document_content_free(&content)
        return check.result
    }

    private static func documentContentFree() -> PanicCheck {
        var check = Expectations(export: "rmd_document_content_free")
        var content = plainTextContent()
        guard content != nil else {
            return check.failing("could not lay out plain text before the check")
        }
        let status = panicking(in: check.export) { rmd_document_content_free(&content) }
        check.expect(status, RMD_PANIC)
        check.expect(content == nil, "left the caller's document content pointer set")
        check.expect(rmd_document_content_free(&content) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }

    private static func textElementContents() -> PanicCheck {
        var check = Expectations(export: "rmd_text_element_contents")
        var element = plainTextElement()
        guard element != nil else {
            return check.failing("could not take an element before the check")
        }
        var contents = RmdTextElementContents()
        contents.record_count = 99
        let status = panicking(in: check.export) { rmd_text_element_contents(element, &contents) }
        check.expect(status, RMD_PANIC)
        check.expect(contents.record_count == 0, "left \(contents.record_count) records")
        check.expect(
            rmd_text_element_contents(element, &contents) == RMD_OK && contents.record_count > 0,
            "gave no records once the panic was over"
        )
        _ = rmd_text_element_free(&element)
        return check.result
    }

    private static func textElementIsEqual() -> PanicCheck {
        var check = Expectations(export: "rmd_text_element_is_equal")
        var element = plainTextElement()
        guard element != nil else {
            return check.failing("could not take an element before the check")
        }
        var isEqual = true
        let status = panicking(in: check.export) {
            rmd_text_element_is_equal(element, element, &isEqual)
        }
        check.expect(status, RMD_PANIC)
        check.expect(!isEqual, "left true in its output")
        check.expect(
            rmd_text_element_is_equal(element, element, &isEqual) == RMD_OK && isEqual,
            "did not find an element equal to itself once the panic was over"
        )
        _ = rmd_text_element_free(&element)
        return check.result
    }

    private static func textElementsExport() -> PanicCheck {
        var check = Expectations(export: "rmd_text_elements_export")
        var element = plainTextElement()
        let elements = [element]
        var buffer = unwritten
        let status = panicking(in: check.export) {
            rmd_text_elements_export(elements, 1, 0, 5, RMD_EXPORT_MARKDOWN, &buffer)
        }
        check.expect(status, RMD_PANIC)
        check.expect(buffer == nil, "left a buffer in its output")
        check.expect(
            rmd_text_elements_export(elements, 1, 0, 5, RMD_EXPORT_MARKDOWN, &buffer) == RMD_OK,
            "failed once the panic was over"
        )
        _ = rmd_buffer_free(&buffer)
        _ = rmd_text_element_free(&element)
        return check.result
    }

    private static func textElementFree() -> PanicCheck {
        var check = Expectations(export: "rmd_text_element_free")
        var element = plainTextElement()
        guard element != nil else {
            return check.failing("could not take an element before the check")
        }
        let status = panicking(in: check.export) { rmd_text_element_free(&element) }
        check.expect(status, RMD_PANIC)
        check.expect(element == nil, "left the caller's element pointer set")
        check.expect(rmd_text_element_free(&element) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }

    /// Returns document content that holds the text of the checks as plain text.
    private static func plainTextContent() -> OpaquePointer? {
        var content: OpaquePointer?
        var change = RmdDocumentContentChange()
        guard rmd_document_content_create(&content) == RMD_OK,
            rmd_document_content_show_plain_text(content, text, text.count, &change) == RMD_OK
        else {
            return nil
        }
        return content
    }

    /// Returns the first element of the text of the checks.
    private static func plainTextElement() -> OpaquePointer? {
        var content = plainTextContent()
        var element: OpaquePointer?
        _ = rmd_document_content_element(content, 0, 0, &element)
        _ = rmd_document_content_free(&content)
        return element
    }

    private static func layoutStyleCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_layout_style_create")
        var values = RmdLayoutStyleValues()
        var style = unwritten
        let status = panicking(in: check.export) { rmd_layout_style_create(&values, &style) }
        check.expect(status, RMD_PANIC)
        check.expect(style == nil, "left a style in its output")
        return check.result
    }

    private static func layoutStyleFree() -> PanicCheck {
        var check = Expectations(export: "rmd_layout_style_free")
        var style = layoutStyle()
        guard style != nil else {
            return check.failing("could not create a style before the check")
        }
        let status = panicking(in: check.export) { rmd_layout_style_free(&style) }
        check.expect(status, RMD_PANIC)
        check.expect(style == nil, "left the caller's style pointer set")
        check.expect(rmd_layout_style_free(&style) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }

    private static func attributedTextCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_attributed_text_create")
        var text = unwritten
        let status = panicking(in: check.export) { buildAttributedText(into: &text) }
        check.expect(status, RMD_PANIC)
        check.expect(text == nil, "left a text in its output")
        check.expect(buildAttributedText(into: &text) == RMD_OK, "failed once the panic was over")
        _ = rmd_attributed_text_free(&text)
        return check.result
    }

    private static func attributedTextContents() -> PanicCheck {
        var check = Expectations(export: "rmd_attributed_text_contents")
        var text: OpaquePointer?
        guard buildAttributedText(into: &text) == RMD_OK else {
            return check.failing("could not build a text before the check")
        }
        var contents = RmdAttributedTextContents()
        contents.thematic_break_count = 99
        let status = panicking(in: check.export) { rmd_attributed_text_contents(text, &contents) }
        check.expect(status, RMD_PANIC)
        check.expect(
            contents.thematic_break_count == 0,
            "left \(contents.thematic_break_count) thematic breaks in its output"
        )
        check.expect(
            rmd_attributed_text_contents(text, &contents) == RMD_OK
                && contents.thematic_break_count == 1,
            "gave \(contents.thematic_break_count) thematic breaks once the panic was over"
        )
        _ = rmd_attributed_text_free(&text)
        return check.result
    }

    private static func attributedTextFree() -> PanicCheck {
        var check = Expectations(export: "rmd_attributed_text_free")
        var text: OpaquePointer?
        guard buildAttributedText(into: &text) == RMD_OK else {
            return check.failing("could not build a text before the check")
        }
        let status = panicking(in: check.export) { rmd_attributed_text_free(&text) }
        check.expect(status, RMD_PANIC)
        check.expect(text == nil, "left the caller's text pointer set")
        check.expect(rmd_attributed_text_free(&text) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }

    private static func textElementCardInsets() -> PanicCheck {
        var check = Expectations(export: "rmd_text_element_card_insets")
        var state = fontState()
        var style = layoutStyle()
        var element = thematicBreakElement()
        var options = textOptions()
        var insets = [Double](repeating: 0, count: 2)
        var count = 99
        let status = panicking(in: check.export) {
            rmd_text_element_card_insets(element, state, style, &options, &insets, 2, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left \(count) insets in its output")
        check.expect(
            rmd_text_element_card_insets(element, state, style, &options, &insets, 2, &count)
                == RMD_OK && count == 0,
            "failed for a block outside lists and quotes once the panic was over"
        )
        _ = rmd_text_element_free(&element)
        _ = rmd_layout_style_free(&style)
        _ = rmd_font_state_free(&state)
        return check.result
    }

    /// Returns a style whose texts all have the font at index 0 of the font state.
    private static func layoutStyle() -> OpaquePointer? {
        var values = RmdLayoutStyleValues()
        var style: OpaquePointer?
        _ = rmd_layout_style_create(&values, &style)
        return style
    }

    /// Returns the element of a thematic break.
    private static func thematicBreakElement() -> OpaquePointer? {
        let markdown: [UInt8] = Array("---\n".utf8)
        var parser: OpaquePointer?
        var patch: OpaquePointer?
        var content: OpaquePointer?
        var change = RmdDocumentContentChange()
        var element: OpaquePointer?
        _ = rmd_parser_create(0, &parser)
        _ = rmd_parser_append(parser, markdown, markdown.count, &patch)
        _ = rmd_document_content_create(&content)
        _ = rmd_document_content_update(content, parser, &change)
        _ = rmd_document_content_element(content, 0, 0, &element)
        _ = rmd_document_content_free(&content)
        _ = rmd_buffer_free(&patch)
        _ = rmd_parser_free(&parser)
        return element
    }

    /// Builds the text of a thematic break with objects that are freed before the call returns.
    private static func buildAttributedText(into text: inout OpaquePointer?) -> RmdStatus {
        var state = fontState()
        var style = layoutStyle()
        var element = thematicBreakElement()
        defer {
            _ = rmd_text_element_free(&element)
            _ = rmd_layout_style_free(&style)
            _ = rmd_font_state_free(&state)
        }
        var options = textOptions()
        return rmd_attributed_text_create(state, style, element, &options, &text)
    }

    /// Returns the options of a text that is 100 points wide.
    private static func textOptions() -> RmdAttributedTextOptions {
        var options = RmdAttributedTextOptions()
        options.width = 100
        options.wrapping_width = 100
        options.font = { _, font, _, _ in font == 0 }
        options.bullet_bounds = { _, _, _ in }
        options.cell = RMD_NO_INDEX
        return options
    }

    private static func fontStateFree() -> PanicCheck {
        var check = Expectations(export: "rmd_font_state_free")
        var state = fontState()
        var displayList: OpaquePointer?
        guard state != nil, layoutParagraph(state, into: &displayList) == RMD_OK else {
            return check.failing("could not lay out a paragraph before the check")
        }
        let status = panicking(in: check.export) { rmd_font_state_free(&state) }
        check.expect(status, RMD_PANIC)
        check.expect(state == nil, "left the caller's font state pointer set")
        check.expect(rmd_font_state_free(&state) == RMD_OK, "failed on a cleared pointer")
        var count = 0
        check.expect(
            rmd_display_list_line_group_count(displayList, &count) == RMD_OK && count == 1,
            "left a display list from the freed font state that could not be read"
        )
        _ = rmd_display_list_free(&displayList)
        return check.result
    }

    /// Adds the font that `source` reads to `state` at 17 points, with no variations, features
    /// or character set and the identity matrix.
    private static func addSystemFont(
        _ state: OpaquePointer?,
        _ source: inout RmdFontSource,
        _ index: inout UInt16
    ) -> RmdStatus {
        rmd_font_state_add_font(
            state,
            &source,
            17,
            0,
            nil,
            0,
            nil,
            0,
            identity,
            nil,
            0,
            false,
            nil,
            nil,
            0,
            &index
        )
    }

    /// Returns a source that reads the tables of the system font through `CTFontCopyTable`, and
    /// whose context is a retained `CTFont`.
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

    /// Returns a font state that holds the system font at index 0, or nil when either call fails.
    private static func fontState() -> OpaquePointer? {
        var state: OpaquePointer?
        guard rmd_font_state_create(&state) == RMD_OK else {
            return nil
        }
        var source = systemFontSource()
        var index: UInt16 = 99
        guard
            addSystemFont(state, &source, &index)
                == RMD_OK,
            index == 0
        else {
            _ = rmd_font_state_free(&state)
            return nil
        }
        return state
    }

    /// Returns the display list of the paragraph, laid out with a font state that is freed
    /// before the call returns.
    private static func layoutDisplayList() -> OpaquePointer? {
        var state = fontState()
        defer { _ = rmd_font_state_free(&state) }
        var displayList: OpaquePointer?
        return layoutParagraph(state, into: &displayList) == RMD_OK ? displayList : nil
    }

    private static func layoutParagraph(
        _ state: OpaquePointer?,
        into displayList: inout OpaquePointer?
    ) -> RmdStatus {
        let runs = [RmdStyleRun(start: 0, end: UInt32(paragraph.count), font: 0, style: 0)]
        var style = RmdParagraphStyle(
            width: 200,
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
        return rmd_display_list_create(
            state,
            paragraph,
            paragraph.count,
            runs,
            runs.count,
            nil,
            nil,
            0,
            &style,
            &displayList
        )
    }

    /// Returns the layout fragment of the struck paragraph, whose font state is freed before the
    /// call returns.
    private static func makeFragment() -> OpaquePointer? {
        var state = fontState()
        defer { _ = rmd_font_state_free(&state) }
        var fragment: OpaquePointer?
        return layoutFragment(state, into: &fragment) == RMD_OK ? fragment : nil
    }

    private static func layoutFragment(
        _ state: OpaquePointer?,
        into fragment: inout OpaquePointer?
    ) -> RmdStatus {
        withLayoutInput { rmd_layout_fragment_create(state, &$0, &fragment) }
    }

    /// Returns a table row whose only cell holds the struck paragraph, and whose font state is freed
    /// before the call returns.
    private static func layoutRow() -> OpaquePointer? {
        var state = fontState()
        defer { _ = rmd_font_state_free(&state) }
        var row: OpaquePointer?
        return layoutRow(state, into: &row) == RMD_OK ? row : nil
    }

    private static func layoutRow(
        _ state: OpaquePointer?,
        into row: inout OpaquePointer?
    ) -> RmdStatus {
        withRow { rmd_table_row_create(state, &$0, &row) }
    }

    /// Calls a closure with a table row whose only cell holds the struck paragraph.
    private static func withRow(_ body: (inout RmdLayoutInput) -> RmdStatus) -> RmdStatus {
        var cell = RmdCellText()
        cell.end = UInt32(paragraphText.utf16.count)
        return withUnsafePointer(to: cell) { cell in
            withLayoutInput { input in
                input.cells = cell
                input.cell_count = 1
                return body(&input)
            }
        }
    }

    /// Calls a closure with an element that holds the struck paragraph.
    private static func withLayoutInput(_ body: (inout RmdLayoutInput) -> RmdStatus) -> RmdStatus {
        let text = Array(paragraphText.utf16)
        var run = RmdTextRun()
        run.end = UInt32(text.count)
        run.background = RMD_NO_INDEX
        run.link = RMD_NO_INDEX
        run.is_struck = true
        var paragraphs = RmdStyledParagraphs()
        paragraphs.style.width = .infinity
        paragraphs.style.direction = RMD_WRITING_DIRECTION_NATURAL
        paragraphs.end = run.end
        return text.withUnsafeBufferPointer { text in
            withUnsafePointer(to: run) { run in
                withUnsafePointer(to: paragraphs) { paragraphs in
                    var input = RmdLayoutInput()
                    input.text = text.baseAddress
                    input.text_length = text.count
                    input.runs = run
                    input.run_count = 1
                    input.styled_paragraphs = paragraphs
                    input.styled_paragraph_count = 1
                    return body(&input)
                }
            }
        }
    }

    private static let formula: [UInt8] = Array("\\frac{a}{b}".utf8)

    private static func formulaAccessibility() -> OpaquePointer? {
        var accessibility: OpaquePointer?
        _ = rmd_formula_accessibility_create(formula, formula.count, false, true, &accessibility)
        return accessibility
    }

    private static func formulaAccessibilityCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_formula_accessibility_create")
        var accessibility = unwritten
        let status = panicking(in: check.export) {
            rmd_formula_accessibility_create(formula, formula.count, false, true, &accessibility)
        }
        check.expect(status, RMD_PANIC)
        check.expect(accessibility == nil, "left an object in its output")
        check.expect(
            rmd_formula_accessibility_create(formula, formula.count, false, true, &accessibility)
                == RMD_OK,
            "failed once the panic was over"
        )
        check.expect(
            rmd_formula_accessibility_free(&accessibility) == RMD_OK,
            "made an object that rmd_formula_accessibility_free refused"
        )
        return check.result
    }

    private static func formulaAccessibilityExpression() -> PanicCheck {
        var check = Expectations(export: "rmd_formula_accessibility_expression")
        var accessibility = formulaAccessibility()
        guard accessibility != nil else {
            return check.failing("rmd_formula_accessibility_create failed before the check")
        }
        var nodes = UnsafePointer<RmdMathExpressionNode>(bitPattern: 0x10)
        var count = 99
        let status = panicking(in: check.export) {
            rmd_formula_accessibility_expression(accessibility, &nodes, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(nodes == nil && count == 0, "left \(count) nodes in its outputs")
        check.expect(
            rmd_formula_accessibility_expression(accessibility, &nodes, &count) == RMD_OK
                && nodes != nil && count == 4,
            "gave \(count) nodes once the panic was over"
        )
        _ = rmd_formula_accessibility_free(&accessibility)
        return check.result
    }

    private static func formulaAccessibilitySpokenForm() -> PanicCheck {
        var check = Expectations(export: "rmd_formula_accessibility_spoken_form")
        var accessibility = formulaAccessibility()
        guard accessibility != nil else {
            return check.failing("rmd_formula_accessibility_create failed before the check")
        }
        var tokens = UnsafePointer<RmdSpokenToken>(bitPattern: 0x10)
        var count = 99
        let status = panicking(in: check.export) {
            rmd_formula_accessibility_spoken_form(accessibility, &tokens, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(tokens == nil && count == 0, "left \(count) tokens in its outputs")
        check.expect(
            rmd_formula_accessibility_spoken_form(accessibility, &tokens, &count) == RMD_OK
                && tokens != nil && count == 5,
            "gave \(count) tokens once the panic was over"
        )
        _ = rmd_formula_accessibility_free(&accessibility)
        return check.result
    }

    private static func formulaAccessibilityText() -> PanicCheck {
        var check = Expectations(export: "rmd_formula_accessibility_text")
        var accessibility = formulaAccessibility()
        guard accessibility != nil else {
            return check.failing("rmd_formula_accessibility_create failed before the check")
        }
        var bytes = UnsafePointer<UInt8>(bitPattern: 0x10)
        var length = 99
        let status = panicking(in: check.export) {
            rmd_formula_accessibility_text(accessibility, &bytes, &length)
        }
        check.expect(status, RMD_PANIC)
        check.expect(bytes == nil && length == 0, "left \(length) bytes in its outputs")
        check.expect(
            rmd_formula_accessibility_text(accessibility, &bytes, &length) == RMD_OK
                && bytes != nil && length == 4,
            "gave \(length) bytes once the panic was over"
        )
        _ = rmd_formula_accessibility_free(&accessibility)
        return check.result
    }

    private static func formulaAccessibilityFree() -> PanicCheck {
        var check = Expectations(export: "rmd_formula_accessibility_free")
        var accessibility = formulaAccessibility()
        guard accessibility != nil else {
            return check.failing("rmd_formula_accessibility_create failed before the check")
        }
        let status = panicking(in: check.export) {
            rmd_formula_accessibility_free(&accessibility)
        }
        check.expect(status, RMD_PANIC)
        check.expect(accessibility == nil, "left the caller's pointer set")
        check.expect(
            rmd_formula_accessibility_free(&accessibility) == RMD_OK,
            "failed on a cleared pointer"
        )
        return check.result
    }

    private static func textCounts() -> PanicCheck {
        var check = Expectations(export: "rmd_text_counts")
        var counts = RmdTextCounts(half_ems: 99, lines: 99, paragraphs: 99)
        let status = panicking(in: check.export) {
            rmd_text_counts(text, text.count, &counts)
        }
        check.expect(status, RMD_PANIC)
        check.expect(
            counts.half_ems == 0 && counts.lines == 0 && counts.paragraphs == 0,
            "left counts in its output"
        )
        check.expect(
            rmd_text_counts(text, text.count, &counts) == RMD_OK
                && counts.half_ems == text.count && counts.lines == 1,
            "counted \(counts.half_ems) half ems once the panic was over"
        )
        return check.result
    }

    private static func estimatedHeight() -> PanicCheck {
        var check = Expectations(export: "rmd_estimated_height")
        let metrics = RmdTextMetrics(
            point_size: 20,
            line_height: 25,
            paragraph_spacing: 10,
            block_spacing: 15
        )
        let counts = RmdTextCounts(half_ems: 100, lines: 1, paragraphs: 1)
        var height = 99.0
        let status = panicking(in: check.export) {
            rmd_estimated_height(metrics, counts, 400, 0, &height)
        }
        check.expect(status, RMD_PANIC)
        check.expect(height == 0, "left the height \(height) in its output")
        check.expect(
            rmd_estimated_height(metrics, counts, 400, 0, &height) == RMD_OK && height == 85,
            "gave the height \(height) once the panic was over"
        )
        return check.result
    }

    private static func tableMeasuresCreate() -> PanicCheck {
        var check = Expectations(export: "rmd_table_measures_create")
        var measures = unwritten
        let status = panicking(in: check.export) { measureTable(into: &measures) }
        check.expect(status, RMD_PANIC)
        check.expect(measures == nil, "left the measures of a table in its output")
        check.expect(
            measureTable(into: &measures) == RMD_OK && measures != nil,
            "failed once the panic was over"
        )
        _ = rmd_table_measures_free(&measures)
        return check.result
    }

    private static func tableMeasuresContents() -> PanicCheck {
        var check = Expectations(export: "rmd_table_measures_contents")
        var measures: OpaquePointer?
        guard measureTable(into: &measures) == RMD_OK else {
            return check.failing("could not measure a table before the check")
        }
        var contents = RmdTableContents()
        contents.largest_frame_row_count = 99
        let status = panicking(in: check.export) {
            rmd_table_measures_contents(measures, &contents)
        }
        check.expect(status, RMD_PANIC)
        check.expect(contents.largest_frame_row_count == 1, "left a count in its output")
        check.expect(
            rmd_table_measures_contents(measures, &contents) == RMD_OK
                && contents.largest_frame_row_count > 1,
            "failed once the panic was over"
        )
        _ = rmd_table_measures_free(&measures)
        return check.result
    }

    private static func tableMeasuresRow() -> PanicCheck {
        var check = Expectations(export: "rmd_table_measures_row")
        var measures: OpaquePointer?
        guard measureTable(into: &measures) == RMD_OK else {
            return check.failing("could not measure a table before the check")
        }
        var count = 99
        let status = panicking(in: check.export) {
            rmd_table_measures_row(measures, 0, nil, 0, &count)
        }
        check.expect(status, RMD_PANIC)
        check.expect(count == 0, "left the count \(count) in its output")
        check.expect(
            rmd_table_measures_row(measures, 0, nil, 0, &count) == RMD_OK && count == 0,
            "gave the widths of \(count) cells once the panic was over"
        )
        _ = rmd_table_measures_free(&measures)
        return check.result
    }

    private static func tableMeasuresFree() -> PanicCheck {
        var check = Expectations(export: "rmd_table_measures_free")
        var measures: OpaquePointer?
        guard measureTable(into: &measures) == RMD_OK else {
            return check.failing("could not measure a table before the check")
        }
        let status = panicking(in: check.export) { rmd_table_measures_free(&measures) }
        check.expect(status, RMD_PANIC)
        check.expect(measures == nil, "left the caller's pointer to the measures set")
        check.expect(rmd_table_measures_free(&measures) == RMD_OK, "failed on a cleared pointer")
        return check.result
    }

    /// Measures a table whose only row has no cells.
    private static func measureTable(into measures: inout OpaquePointer?) -> RmdStatus {
        var element = plainTextElement()
        var options = RmdTableOptions()
        options.right = 370
        options.direction = RMD_WRITING_DIRECTION_NATURAL
        options.point_size = 17
        options.measure_cells = { _, _, _ in nil }
        let status = rmd_table_measures_create([element], 1, &options, &measures)
        _ = rmd_text_element_free(&element)
        return status
    }

    private static func panicking<Result>(in export: String, _ body: () -> Result) -> Result {
        setenv(variable, export, 1)
        defer { unsetenv(variable) }
        return body()
    }

    private static func lastError(of parser: OpaquePointer?) -> String? {
        var length = 0
        guard rmd_parser_last_error(parser, nil, 0, &length) == RMD_OK else {
            return nil
        }
        var message = [UInt8](repeating: 0, count: length)
        let capacity = message.count
        guard rmd_parser_last_error(parser, &message, capacity, &length) == RMD_OK else {
            return nil
        }
        return String(decoding: message, as: UTF8.self)
    }
}

private struct Expectations {
    let export: String
    private var failures: [String] = []

    init(export: String) {
        self.export = export
    }

    var result: PanicCheck { PanicCheck(export: export, failures: failures) }

    mutating func expect(_ condition: Bool, _ failure: @autoclosure () -> String) {
        if !condition {
            failures.append(failure())
        }
    }

    mutating func expect(_ status: RmdStatus, _ expected: RmdStatus) {
        expect(
            status == expected,
            "returned \(describe(status)) instead of \(describe(expected))"
        )
    }

    func failing(_ failure: String) -> PanicCheck {
        PanicCheck(export: export, failures: failures + [failure])
    }
}

func describe(_ status: RmdStatus) -> String {
    switch status {
    case RMD_OK: "RMD_OK"
    case RMD_NO_CHANGE: "RMD_NO_CHANGE"
    case RMD_BUSY: "RMD_BUSY"
    case RMD_INVALID_ARGUMENT: "RMD_INVALID_ARGUMENT"
    case RMD_SNAPSHOT_SERVED: "RMD_SNAPSHOT_SERVED"
    case RMD_POISONED: "RMD_POISONED"
    case RMD_PANIC: "RMD_PANIC"
    case RMD_UNSUPPORTED: "RMD_UNSUPPORTED"
    case RMD_LAYOUT_FAILED: "RMD_LAYOUT_FAILED"
    default: "status \(status)"
    }
}
