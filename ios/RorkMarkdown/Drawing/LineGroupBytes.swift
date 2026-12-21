/// The bytes of a line group, which stay where they are and never change while any copy of
/// this value exists.
///
/// The bytes either belong to an owner that keeps them allocated, such as the core's display
/// list, or to a copy that this value makes. It is `@unchecked Sendable` because the bytes never
/// change once the value exists, and the owner or the copy frees them only after the last copy
/// of the value is gone, so threads that read them at the same time read the same bytes.
package struct LineGroupBytes: RandomAccessCollection, @unchecked Sendable {
    /// What keeps ``buffer`` allocated, which no code reads.
    private let owner: AnyObject

    /// The bytes, which a reader reaches only through this value, so ``owner`` outlives every
    /// read.
    private let buffer: UnsafeBufferPointer<UInt8>

    /// Copies bytes into storage of their own.
    ///
    /// - Parameter bytes: The bytes of a line group.
    package init(_ bytes: [UInt8]) {
        let copy = Copy(bytes)
        owner = copy
        buffer = UnsafeBufferPointer(copy.buffer)
    }

    /// Reads bytes where they are, which must stay allocated and unchanged for as long as an
    /// owner exists.
    ///
    /// - Parameters:
    ///   - buffer: The bytes of a line group.
    ///   - owner: An object that frees `buffer` no earlier than its own `deinit`, which may run on
    ///     any thread.
    init(borrowing buffer: UnsafeBufferPointer<UInt8>, owner: AnyObject) {
        self.owner = owner
        self.buffer = buffer
    }

    package var startIndex: Int {
        0
    }

    package var endIndex: Int {
        buffer.count
    }

    /// Returns the byte at a position, and stops the program for a position outside the bytes,
    /// as an array does.
    package subscript(position: Int) -> UInt8 {
        precondition(
            position >= 0 && position < buffer.count,
            """
            The byte position is \(position), but the line group holds \(buffer.count) bytes. \
            Use a position from 0 up to the number of bytes, not including it.
            """
        )
        return buffer[position]
    }

    /// Storage for a copy of the bytes, which it frees when it is deinitialized.
    private final class Copy {
        let buffer: UnsafeMutableBufferPointer<UInt8>

        init(_ bytes: [UInt8]) {
            buffer = .allocate(capacity: bytes.count)
            _ = buffer.initialize(fromContentsOf: bytes)
        }

        deinit {
            buffer.deallocate()
        }
    }
}
