import CRorkMarkdown
import CoreGraphics

/// The cells of a table row on lines that do not wrap, whose widths decide the columns of the table.
///
/// It is `Sendable`, with its pointer `nonisolated(unsafe)`, because the core never changes a row
/// once it creates it, and every call on one except the free call may run on any thread at the same
/// time as others. `deinit`, which frees it, runs after the last of them has ended.
final class CoreTableRow: Sendable {
    /// The core's row, which is valid as long as this object.
    nonisolated(unsafe) let pointer: OpaquePointer

    /// Takes ownership of a row from `rmd_table_row_create`.
    init(taking row: OpaquePointer) {
        pointer = row
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_table_row_free(&pointer)
    }

    /// Reads the widths of the text in the cells.
    ///
    /// - Parameter count: The number of cells.
    /// - Returns: The widths of each cell in the order of the text.
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core does not give them.
    func measures(cellCount count: Int) throws(CoreFontState.Failure) -> [TableCellMeasures] {
        var status = RMD_OK
        let widths = [RmdCellWidths](unsafeUninitializedCapacity: count) { widths, initialized in
            var written = 0
            status = rmd_table_row_widths(pointer, widths.baseAddress, widths.count, &written)
            initialized = status == RMD_OK ? min(written, widths.count) : 0
        }
        guard status == RMD_OK else {
            throw .status(status)
        }
        return widths.map {
            TableCellMeasures(
                text: CGFloat($0.text),
                word: CGFloat($0.word),
                piece: CGFloat($0.piece)
            )
        }
    }
}
