import CRorkMarkdown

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
}
