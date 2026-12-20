import RorkMarkdown

/// A test document that arrives a few characters at a time, with the blocks and changes that a
/// parser streaming it would report.
///
/// Each step reveals more of the source. A block keeps only its records that start in the
/// revealed text, with their ranges cut where the text ends, so the last block grows at its end
/// as it would while a reply streams. A cut text segment carries the width of the text it shows. Like a patch consumer, a step changes the records of the
/// last block in place, so its time grows with the text it reveals and not with the block.
struct StreamedDocument {
    let document: TestDocument

    /// The number of UTF-16 code units revealed so far.
    private(set) var length = 0

    /// The blocks of the revealed text in document order.
    private(set) var blocks: [PatchBlock] = []

    /// The records of the last block whose range or subtree reaches past the revealed text.
    private var cutRecords: [Int] = []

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
            if index < blocks.count {
                guard Int(root.end) > previous else {
                    continue
                }
                if let first = grow(at: index, to: end) {
                    changes.changedBlocks[block.id] = first
                }
            } else {
                blocks.append(PatchBlock(id: block.id, records: []))
                cutRecords = []
                _ = grow(at: index, to: end)
                changes.changedBlocks[block.id] = 0
            }
        }
        return changes
    }

    /// Adds the records of a block that start before an offset, cuts the ranges and sizes that
    /// reach past it, and returns the first record that changed as a patch would report it.
    ///
    /// A patch reports neither the new range end nor the new size of a record that holds the
    /// cut, so the first change is the last segment when its end moved, or else the first new
    /// record.
    private mutating func grow(at index: Int, to end: Int) -> Int? {
        let full = document.blocks[index].records
        let oldCount = blocks[index].records.count
        var newCount = oldCount
        while newCount < full.count, Int(full[newCount].start) < end {
            newCount += 1
        }
        let cut = UInt32(end)
        var first = newCount > oldCount ? oldCount : nil
        if oldCount > 0 {
            let last = oldCount - 1
            let isSegment = full[last].kind == .text || full[last].kind == .replaced
            if isSegment, min(full[last].end, cut) != blocks[index].records[last].end {
                first = last
            }
        }
        var stillCut: [Int] = []
        for position in cutRecords + Array(oldCount..<newCount) {
            var record = full[position]
            record.end = min(record.end, cut)
            record.size = UInt32(min(Int(record.size), newCount - position))
            if record.kind == .text, record.end < full[position].end {
                let shown = position < oldCount ? blocks[index].records[position] : nil
                let counted = shown.map { Int($0.end) } ?? Int(record.start)
                let added = String(
                    decoding: document.source[counted..<Int(record.end)],
                    as: UTF16.self
                )
                record.values[2] =
                    (shown?.values[2] ?? 0) + UInt32(TextCounts(of: added).halfEms)
                var lineEndings = shown?.values[3] ?? 0
                for index in counted..<Int(record.end) {
                    let unit = document.source[index]
                    let afterReturn =
                        index > Int(record.start) && document.source[index - 1] == 0x0D
                    if unit == 0x0D || (unit == 0x0A && !afterReturn) {
                        lineEndings += 1
                    }
                }
                record.values[3] = lineEndings
            }
            if position < oldCount {
                blocks[index].records[position] = record
            } else {
                blocks[index].records.append(record)
            }
            if full[position].end > cut || position + Int(full[position].size) > newCount {
                stillCut.append(position)
            }
        }
        cutRecords = stillCut
        return first
    }
}
