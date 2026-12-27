import CRorkMarkdown
import CoreGraphics

/// The widths of the text in a table's cells and the columns that the core fitted to them.
///
/// It is `Sendable`, with its pointer `nonisolated(unsafe)`, because the core never changes the
/// measures once it creates them, and every call on them except the free call may run on any thread
/// at the same time as others. `deinit`, which frees them, runs after the last of them has ended.
final class CoreTableMeasures: Sendable {
    /// What the core gives for the whole table.
    nonisolated(unsafe) let contents: RmdTableContents

    /// The core's measures, which are valid as long as this object.
    nonisolated(unsafe) let pointer: OpaquePointer

    /// Takes ownership of measures from `rmd_table_measures_create`.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core does not give what they hold.
    init(taking measures: OpaquePointer) throws(CoreFontState.Failure) {
        var contents = RmdTableContents()
        let status = rmd_table_measures_contents(measures, &contents)
        self.contents = contents
        pointer = measures
        guard status == RMD_OK else {
            throw .status(status)
        }
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_table_measures_free(&pointer)
    }

    /// The columns in the order of the source.
    var columns: CoreValues<CoreTableMeasures, RmdColumn> {
        CoreValues(owner: self, base: contents.columns, count: contents.column_count)
    }

    /// Returns the widths of the text in the cells of a row, or nothing for a row without widths.
    func cells(ofRow row: Int) -> [RmdCellWidths] {
        [RmdCellWidths](unsafeUninitializedCapacity: contents.column_count) { widths, count in
            var written = 0
            let status = rmd_table_measures_row(
                pointer,
                row,
                widths.baseAddress,
                widths.count,
                &written
            )
            count = status == RMD_OK ? min(written, widths.count) : 0
        }
    }
}
