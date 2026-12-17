import CRorkMarkdown
package import CoreText
package import UIKit

/// The font instances that the core lays out paragraphs with, called through its C ABI.
///
/// The core reads a font's tables through `CTFontCopyTable` the first time a layout needs one,
/// which can be on any thread, and it keeps each table until the state is freed. Every method may
/// run on any thread at the same time as the others.
package final class CoreFontState: Sendable {
    /// A call that the core refused or that failed inside the core.
    package enum Failure: Error, Equatable {
        /// The core returned a status other than `RMD_OK`.
        case status(UInt32)

        /// The core returned a line group that the display list reader rejects.
        case lineGroup(LineGroupError)
    }

    /// A stretch of a paragraph's text that takes one font instance and one text style.
    package struct StyleRun: Equatable, Sendable {
        /// The run's range in the paragraph's UTF-8 text, which starts and ends between two
        /// grapheme clusters.
        package var range: Range<Int>

        /// The index that ``CoreFontState/add(_:)`` gave the run's font.
        package var fontInstance: UInt16

        /// The index of the run's text style in the theme, which the display list keeps.
        package var textStyle: UInt16

        /// Creates a run.
        package init(range: Range<Int>, fontInstance: UInt16, textStyle: UInt16) {
            self.range = range
            self.fontInstance = fontInstance
            self.textStyle = textStyle
        }
    }

    /// How the lines of a paragraph fill its width and stack, as `NSParagraphStyle` names them.
    package struct ParagraphStyle: Equatable, Sendable {
        /// The width in points that lines break to fit, or infinity for lines that end only where
        /// a line must end.
        package var width: Float

        /// The direction of the paragraph.
        package var baseWritingDirection: NSWritingDirection

        /// The least height of a line box, in points.
        package var minimumLineHeight: Float

        /// The space in points between the bottom of one line box and the top of the next.
        package var lineSpacing: Float

        /// Creates a style.
        package init(
            width: Float,
            baseWritingDirection: NSWritingDirection = .natural,
            minimumLineHeight: Float = 0,
            lineSpacing: Float = 0
        ) {
            self.width = width
            self.baseWritingDirection = baseWritingDirection
            self.minimumLineHeight = minimumLineHeight
            self.lineSpacing = lineSpacing
        }
    }

    private nonisolated(unsafe) let state: OpaquePointer

    /// Creates a state without fonts.
    ///
    /// - Throws: ``Failure/status(_:)`` if the core was built for another version of the C ABI or
    ///   cannot create a state.
    package init() throws(Failure) {
        guard rmd_abi_version() == RMD_ABI_VERSION else {
            throw .status(RMD_UNSUPPORTED)
        }
        var state: OpaquePointer?
        let status = rmd_font_state_create(&state)
        guard status == RMD_OK, let state else {
            throw .status(status)
        }
        self.state = state
    }

    deinit {
        var state: OpaquePointer? = state
        _ = rmd_font_state_free(&state)
    }

    /// Adds a font instance and returns the index that style runs and display lists name it by.
    ///
    /// The instance takes the font's point size and the value of each variation axis that
    /// `CTFontCopyVariation` reports. Core Text sets the optical size axis of the system font from
    /// the point size on its own, and `CTFontCopyVariation` reports that value too. It leaves out
    /// an axis at its default, which the core also keeps at its default (iOS 27.2 simulator,
    /// 2026-12-17). The state retains the font until it is freed.
    ///
    /// - Throws: ``Failure/status(_:)`` if the font has no `cmap` table, or if the state already
    ///   holds 65,536 fonts.
    package func add(_ font: CTFont) throws(Failure) -> UInt16 {
        var source = RmdFontSource(
            context: Unmanaged.passRetained(font).toOpaque(),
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
            release_table: { owner in
                owner.map { Unmanaged<CFData>.fromOpaque($0).release() }
            },
            release_context: { context in
                context.map { Unmanaged<CTFont>.fromOpaque($0).release() }
            }
        )
        let variation = CTFontCopyVariation(font) as? [NSNumber: NSNumber] ?? [:]
        let variations = variation.map {
            RmdVariation(tag: $0.key.uint32Value, value: $0.value.floatValue)
        }
        .sorted { $0.tag < $1.tag }
        var index: UInt16 = 0
        let status = rmd_font_state_add_font(
            state,
            &source,
            Float(CTFontGetSize(font)),
            variations,
            variations.count,
            nil,
            0,
            RmdFontMatrix(a: 1, b: 0, c: 0, d: 1),
            &index
        )
        guard status == RMD_OK else {
            throw .status(status)
        }
        return index
    }

    /// Lays out a paragraph and returns the line groups of its display list, from the top.
    ///
    /// The runs cover the text in order without gaps, and each names a font that ``add(_:)``
    /// added to this state. Empty text gives no line groups.
    ///
    /// - Throws: ``Failure/status(_:)`` if the core refuses the runs or the style, or if a font
    ///   cannot shape the text. ``Failure/lineGroup(_:)`` if the core returns a line group that
    ///   breaks the format.
    package func displayList(
        for text: String,
        runs: [StyleRun],
        style: ParagraphStyle
    ) throws(Failure) -> [LineGroup] {
        let coreRuns = runs.map { run in
            RmdStyleRun(
                start: UInt32(clamping: run.range.lowerBound),
                end: UInt32(clamping: run.range.upperBound),
                font: run.fontInstance,
                style: run.textStyle
            )
        }
        var coreStyle = RmdParagraphStyle(
            width: style.width,
            direction: Self.direction(style.baseWritingDirection),
            minimum_line_height: style.minimumLineHeight,
            line_spacing: style.lineSpacing,
            language: nil,
            language_len: 0
        )
        var text = text
        var displayList: OpaquePointer?
        defer {
            _ = rmd_display_list_free(&displayList)
        }
        let status = text.withUTF8 { bytes in
            rmd_display_list_create(
                state,
                bytes.baseAddress,
                bytes.count,
                coreRuns,
                coreRuns.count,
                &coreStyle,
                &displayList
            )
        }
        guard status == RMD_OK, let displayList else {
            throw .status(status)
        }
        var count = 0
        let countStatus = rmd_display_list_line_group_count(displayList, &count)
        guard countStatus == RMD_OK else {
            throw .status(countStatus)
        }
        var lineGroups: [LineGroup] = []
        lineGroups.reserveCapacity(count)
        for index in 0..<count {
            var bytes: UnsafePointer<UInt8>?
            var length = 0
            let bytesStatus = rmd_display_list_line_group_bytes(displayList, index, &bytes, &length)
            guard bytesStatus == RMD_OK, let bytes else {
                throw .status(bytesStatus)
            }
            do {
                lineGroups.append(
                    try LineGroup(bytes: Array(UnsafeBufferPointer(start: bytes, count: length)))
                )
            } catch {
                throw .lineGroup(error)
            }
        }
        return lineGroups
    }

    /// Returns the C ABI's value for a writing direction.
    private static func direction(_ direction: NSWritingDirection) -> RmdWritingDirection {
        switch direction {
        case .leftToRight:
            RMD_WRITING_DIRECTION_LEFT_TO_RIGHT
        case .rightToLeft:
            RMD_WRITING_DIRECTION_RIGHT_TO_LEFT
        default:
            RMD_WRITING_DIRECTION_NATURAL
        }
    }
}
