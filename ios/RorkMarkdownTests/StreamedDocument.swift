import RorkMarkdown

/// A test document that arrives a few characters at a time, with the blocks and changes that a
/// parser streaming it would report.
///
/// Each step reveals more of the source. A block keeps only its records that start in the
/// revealed text, with their ranges cut where the text ends, so the last block grows at its end
/// as it would while a reply streams.
struct StreamedDocument {
    let document: TestDocument

    /// The number of UTF-16 code units revealed so far.
    private(set) var length = 0

    /// The blocks of the revealed text in document order.
    private(set) var blocks: [PatchBlock] = []

    init(_ document: TestDocument) {
        self.document = document
    }

    /// The revealed source.
    var source: [UInt16] {
        Array(document.source[..<length])
    }

    /// Whether the whole document is revealed.
    var isComplete: Bool {
        length >= document.source.count
    }

    /// Reveals the source up to an offset, moved forward out of a surrogate pair, and returns the
    /// changes since the last step.
    mutating func reveal(upTo offset: Int) -> PatchChanges {
        let full = document.source
        var end = min(max(offset, length), full.count)
        while end < full.count, end > 0, UTF16.isTrailSurrogate(full[end]) {
            end += 1
        }
        let previous = length
        length = end
        var changes = PatchChanges()
        for index in max(0, blocks.count - 1)..<document.blocks.count {
            let block = document.blocks[index]
            guard let root = block.records.first, Int(root.start) < end else {
                break
            }
            let records = Self.cut(block.records, at: end)
            if index < blocks.count {
                guard Int(root.end) > previous else {
                    continue
                }
                if let first = Self.firstChange(from: blocks[index].records, to: records) {
                    changes.changedBlocks[block.id] = first
                }
                blocks[index].records = records
            } else {
                blocks.append(PatchBlock(id: block.id, records: records))
                changes.changedBlocks[block.id] = 0
            }
        }
        return changes
    }

    private static func cut(_ records: [PatchRecord], at end: Int) -> [PatchRecord] {
        var kept = Array(records.prefix { Int($0.start) < end })
        for index in kept.indices {
            kept[index].end = min(kept[index].end, UInt32(end))
            kept[index].size = UInt32(min(Int(kept[index].size), kept.count - index))
        }
        return kept
    }

    /// Returns the first record that changed other than through the range end or size of a record
    /// that holds the cut, as a patch would report it.
    private static func firstChange(from old: [PatchRecord], to new: [PatchRecord]) -> Int? {
        guard let last = old.indices.last else {
            return new.isEmpty ? nil : 0
        }
        if old[last].kind == .text || old[last].kind == .replaced, new[last].end != old[last].end {
            return last
        }
        return new.count > old.count ? old.count : nil
    }
}
