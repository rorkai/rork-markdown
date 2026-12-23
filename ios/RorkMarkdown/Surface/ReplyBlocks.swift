/// The blocks of a reply as the parts that its layout stacks from top to bottom.
///
/// A list or a quote with code blocks or tables inside gives a part for each of its pieces, as
/// ``BlockPiece`` describes. Every other block is one part.
struct ReplyBlocks {
    private struct Place {
        var id: UInt64
        var block: Int
        var piece: Int
    }

    private let blocks: [PatchBlock]
    private let splitBlocks: SplitBlocks

    /// The places of the last parts, from the end of the reply upward.
    ///
    /// A streamed change lies near the end, so the list only grows as far as someone asks.
    private var lastPlaces: [Place] = []

    /// The index of the first block whose parts are in ``lastPlaces``.
    private var firstPlacedBlock: Int

    /// The number of parts.
    var count: Int {
        blocks.count + splitBlocks.addedPartCount
    }

    /// Lists the parts of the blocks.
    ///
    /// - Parameters:
    ///   - blocks: The blocks in document order.
    ///   - splitBlocks: The blocks among them that split, and no others.
    init(_ blocks: [PatchBlock], splitBlocks: SplitBlocks) {
        self.blocks = blocks
        self.splitBlocks = splitBlocks
        firstPlacedBlock = blocks.count
    }

    /// Returns where a part lies, in a time that grows with its distance from the end.
    private mutating func place(at index: Int) -> Place {
        guard splitBlocks.addedPartCount > 0 else {
            return Place(id: blocks[index].id, block: index, piece: 0)
        }
        let indexFromEnd = count - 1 - index
        while lastPlaces.count <= indexFromEnd {
            firstPlacedBlock -= 1
            let id = blocks[firstPlacedBlock].id
            for piece in (0..<(splitBlocks[id]?.count ?? 1)).reversed() {
                lastPlaces.append(
                    Place(
                        id: Self.id(ofPiece: piece, in: id),
                        block: firstPlacedBlock,
                        piece: piece
                    )
                )
            }
        }
        return lastPlaces[indexFromEnd]
    }

    /// Returns the id of a part.
    mutating func id(at index: Int) -> UInt64 {
        place(at: index).id
    }

    /// Returns the block that holds a part.
    mutating func block(at index: Int) -> PatchBlock {
        blocks[place(at: index).block]
    }

    /// Returns the piece that a part is, or `nil` for a whole block.
    mutating func piece(at index: Int) -> BlockPiece? {
        let place = place(at: index)
        return splitBlocks[blocks[place.block].id]?[place.piece]
    }

    /// Splits a part into layout units.
    mutating func units(at index: Int, source: [UInt16]) -> LayoutUnits {
        LayoutUnits(of: block(at: index), piece: piece(at: index), source: source)
    }

    /// Returns the id that names a piece of a block in the reply.
    ///
    /// The first piece keeps the id of its block. The core counts the ids of blocks up from 1, so
    /// they never reach the bits that hold the position of the piece.
    static func id(ofPiece piece: Int, in block: UInt64) -> UInt64 {
        block | UInt64(piece) << blockBits
    }

    /// Returns the id of the block that holds a part.
    static func block(ofPart id: UInt64) -> UInt64 {
        id & (1 << blockBits - 1)
    }

    /// Returns whether a part is the piece right after another one in the same block.
    static func isPart(_ part: UInt64, rightAfter other: UInt64) -> Bool {
        part == other + 1 << blockBits
    }

    private static let blockBits: UInt64 = 40
}

/// The pieces of each block of a reply that splits at a code block or a table inside a list or a
/// quote.
struct SplitBlocks: Sendable {
    private var pieces: [UInt64: [BlockPiece]] = [:]

    /// How many more parts than blocks the reply has.
    private(set) var addedPartCount = 0

    /// The pieces of a block by its id, or `nil` for a block that stays whole.
    subscript(id: UInt64) -> [BlockPiece]? {
        get {
            pieces[id]
        }
        set {
            addedPartCount += (newValue?.count ?? 1) - (pieces[id]?.count ?? 1)
            pieces[id] = newValue
        }
    }
}

/// The layout units of a reply's blocks, which a parse off the main actor makes ahead.
package struct ReplyPlan: Sendable {
    /// The blocks that split.
    let splitBlocks: SplitBlocks

    /// The parts that the layout stacks, in document order.
    let parts: [(id: UInt64, units: LayoutUnits)]

    /// Splits blocks into their parts and the parts into units.
    ///
    /// - Parameters:
    ///   - blocks: The blocks in document order.
    ///   - source: The reply's source as UTF-16 code units.
    package init(blocks: [PatchBlock], source: [UInt16]) {
        var splitBlocks = SplitBlocks()
        for block in blocks {
            splitBlocks[block.id] = BlockPiece.pieces(of: block, source: source)
        }
        self.splitBlocks = splitBlocks
        var parts = ReplyBlocks(blocks, splitBlocks: splitBlocks)
        self.parts = (0..<parts.count).map { index in
            (id: parts.id(at: index), units: parts.units(at: index, source: source))
        }
    }
}
