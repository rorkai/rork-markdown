/// Splits a document into the appends that the `appends` function of the Rust benchmark crate
/// returns, of 24 to 42 bytes each.
///
/// An append that would end inside a UTF-8 sequence takes the rest of the sequence too. The sizes
/// come from the crate's xorshift generator and seed, so `ios/Checks/StreamChecks` and the
/// benchmark app stream a document in the same appends as the crate's programs.
enum DocumentAppends {
    /// Returns the appends of a document's UTF-8 bytes, in order.
    static func split(_ text: [UInt8]) -> [[UInt8]] {
        var random = Random(seed: 0x2545_F491_4F6C_DD1D)
        var appends: [[UInt8]] = []
        var start = 0
        while start < text.count {
            var end = min(start + random.between(24, 42), text.count)
            while end < text.count, text[end] & 0xC0 == 0x80 {
                end += 1
            }
            appends.append(Array(text[start..<end]))
            start = end
        }
        return appends
    }
}

/// The xorshift generator of the Rust benchmark crate.
private struct Random {
    private var state: UInt64

    init(seed: UInt64) {
        state = seed | 1
    }

    mutating func next() -> UInt64 {
        var value = state
        value ^= value >> 12
        value ^= value << 25
        value ^= value >> 27
        state = value
        return value &* 0x2545_F491_4F6C_DD1D
    }

    /// Returns a number from `low` to `high`, both included.
    mutating func between(_ low: Int, _ high: Int) -> Int {
        low + Int(next() % UInt64(high - low + 1))
    }
}
