import CRorkMarkdown
import Synchronization
import SwiftUI
import UIKit

/// The style of a document with the core's copies of what it reads.
///
/// The core keeps it for each block that is laid out in it, and gives it back with the block.
final class CoreDocumentStyle: Sendable {
    /// The style of every text but the rows of a table in a quote.
    let text: CoreLayoutStyle

    /// The backgrounds of the blocks, apart from the style because a call to a method of it copies
    /// the whole style.
    let blockBackground: BlockValues<BlockBackground?>

    private let madeQuotedTable = Mutex<CoreLayoutStyle?>(nil)

    init(_ style: LayoutStyle) {
        text = CoreLayoutStyle(style)
        blockBackground = style.blockBackground
    }

    /// The style of a table in a quote, whose text takes the look of the quote.
    ///
    /// The first call makes it, because few documents have such a table.
    var quotedTable: CoreLayoutStyle {
        madeQuotedTable.withLock { made in
            let style = made ?? CoreLayoutStyle(text.style.quotingTables())
            made = style
            return style
        }
    }

    /// Returns the style that the core keeps under a pointer.
    static func at(_ pointer: UnsafeMutableRawPointer) -> CoreDocumentStyle {
        Unmanaged<CoreDocumentStyle>.fromOpaque(pointer).takeUnretainedValue()
    }

    /// Returns the core's style of a document that places its blocks in this one.
    ///
    /// The caller frees it with `rmd_document_style_free`. The core keeps this object for as long
    /// as any document has the style.
    func makePointer() -> OpaquePointer {
        var values = RmdDocumentStyleValues(text.style)
        var pointer: OpaquePointer?
        let retained = Unmanaged.passRetained(self).toOpaque()
        let status = rmd_document_style_create(&values, retained, Self.release, &pointer)
        guard status == RMD_OK, let pointer else {
            preconditionFailure("The core refused the distances of a style.")
        }
        return pointer
    }

    private static let release: RmdReleaseCallback = { style in
        if let style {
            Unmanaged<CoreDocumentStyle>.fromOpaque(style).release()
        }
    }
}

extension RmdDocumentStyleValues {
    /// Reads the distances of a style that place blocks and estimate their heights.
    fileprivate init(_ style: LayoutStyle) {
        let font = style.body.font
        let padding = style.blockPadding
        let spacing = style.spacingBelow
        let background = style.blockBackground
        func block(_ kind: RecordKind?, headingLevel: Int? = nil) -> RmdBlockStyle {
            RmdBlockStyle(
                padding: RmdPadding(padding.value(kind: kind, headingLevel: headingLevel)),
                spacing_below: spacing.value(kind: kind, headingLevel: headingLevel),
                has_background: background.value(kind: kind, headingLevel: headingLevel) != nil
            )
        }
        func heading(_ level: Int) -> RmdBlockStyle {
            block(.heading, headingLevel: level)
        }
        self.init(
            body: RmdTextMetrics(
                point_size: font.pointSize,
                line_height: font.lineHeight,
                paragraph_spacing: style.paragraphSpacing,
                block_spacing: style.blockSpacing
            ),
            table: RmdTextMetrics(rowsOf: style),
            quoted_table: RmdTextMetrics(rowsOf: style.quotingTables()),
            code: RmdTextMetrics(
                point_size: style.code.font.pointSize,
                line_height: style.code.lineDistance,
                paragraph_spacing: 0,
                block_spacing: 0
            ),
            cell_padding: RmdPadding(style.table.cellPadding),
            row_border_width: style.table.card.borderWidth,
            letter_height: font.ascender.rounded(.down) + (-font.descender).rounded(.down),
            thematic_break_height: style.thematicBreakHeight,
            code_header_baseline: style.codeHeader.map { Double($0.baseline) } ?? .nan,
            drawing_shift: DocumentLayout.drawingShift,
            headings: (heading(1), heading(2), heading(3), heading(4), heading(5), heading(6)),
            code_block: block(.code),
            formula: block(.math),
            table_block: block(.table),
            thematic_break: block(.thematicBreak),
            other: block(nil),
            text_size: UInt32(DynamicTypeSize.allCases.firstIndex(of: style.dynamicTypeSize) ?? 0)
        )
    }
}

extension RmdTextMetrics {
    /// Reads the sizes of the rows of a table.
    fileprivate init(rowsOf style: LayoutStyle) {
        self.init(
            point_size: style.tableText.font.pointSize,
            line_height: style.tableText.lineDistance,
            paragraph_spacing: style.table.cellPadding.top + style.table.cellPadding.bottom,
            block_spacing: 0
        )
    }
}
