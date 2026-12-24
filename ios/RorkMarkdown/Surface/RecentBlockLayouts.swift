import UIKit

/// The blocks that replies laid out before their first frame, for other views of the same text.
///
/// SwiftUI can create two views for one row of a list in the same frame, one that measures the row
/// and one that shows it. The first layouts of a frame share ``ReplyLayout/synchronousBudget``, so
/// the first view can leave no time for the second. The second view takes the finished blocks from
/// here instead of estimating their heights, so both views have the same height.
///
/// A reply finds only blocks that its own layout would give it, as ``Conditions`` and
/// ``Blocks/block(units:codeColors:cardInsets:tableRoom:)`` describe. The next frame drops them
/// all, so a view that goes away frees its text as soon as it does without them.
@MainActor
package final class RecentBlockLayouts {
    /// The blocks that every SwiftUI view of the app shares.
    package static let shared = RecentBlockLayouts { NextFrame.main.schedule($0) }

    /// What the layouts of all blocks of a reply depend on.
    ///
    /// The scale of the display is not part of it, because only drawing reads the scale.
    struct Conditions {
        /// The width in points that the text wraps at.
        let width: CGFloat
        let style: LayoutStyle

        /// Whether the core lays out the text, as ``ReplyLayout/laysOutTextWithCore`` describes.
        let laysOutTextWithCore: Bool

        /// The formulas that keep their source, by the offsets of their opening delimiters.
        let sourceFormulas: Set<UInt32>

        /// The renderer that gives the boxes of images their sizes.
        let imageRenderer: ImageRenderer?

        @MainActor
        fileprivate func isSame(as other: Conditions) -> Bool {
            width == other.width && laysOutTextWithCore == other.laysOutTextWithCore
                && sourceFormulas == other.sourceFormulas
                && ImageRenderer.isSame(imageRenderer, other.imageRenderer) && style == other.style
        }
    }

    /// A block whose every unit is laid out.
    struct Block {
        let units: [ReplyLayout.LaidOutUnit]

        /// The columns of a table, or `nil` for another block.
        let table: MeasuredTable?

        /// The part of the reply's width that a table could take, or `nil` for another block.
        let tableRoom: TableRoom?

        /// The colors of the lines of a code block.
        let codeColors: CodeColors

        /// Where the card of a code block or a table inside lists and quotes lies.
        let cardInsets: BlockText.CardInsets
    }

    /// The blocks that were laid out under the same conditions.
    @MainActor
    final class Blocks {
        fileprivate let conditions: Conditions

        /// The blocks by the identifiers that they have in their replies, because a view that shows
        /// the same text gives its blocks the same ones.
        private var blocks: [UInt64: [Block]] = [:]

        fileprivate init(_ conditions: Conditions) {
            self.conditions = conditions
        }

        /// Adds a block that a reply laid out under these conditions.
        func keep(_ block: Block) {
            if let id = block.units.first?.shown.block.id {
                blocks[id, default: []].append(block)
            }
        }

        /// Finds a block whose layout depended on equal values.
        ///
        /// - Parameters:
        ///   - units: Every unit of the block.
        ///   - codeColors: The colors of the lines of a code block.
        ///   - cardInsets: Where the card of the block lies.
        ///   - tableRoom: The part of the reply's width that a table can take, or `nil` for another
        ///     block.
        /// - Returns: The block, or `nil` if no view laid out such a block in this frame.
        func block(
            units: ArraySlice<LayoutUnit>,
            codeColors: CodeColors,
            cardInsets: BlockText.CardInsets,
            tableRoom: TableRoom?
        ) -> Block? {
            units.first.flatMap { blocks[$0.block.id] }?.first { block in
                block.units.count == units.count && block.cardInsets == cardInsets
                    && block.tableRoom == tableRoom
                    && zip(block.units, units).allSatisfy { Self.isSame($0.shown, $1) }
                    && block.codeColors == codeColors
            }
        }

        /// Returns whether two units have the same text and records.
        ///
        /// A string of a record, such as the address of a link, can come from another part of the
        /// source, and two strings with different scalars can be equal.
        private static func isSame(_ first: LayoutUnit, _ second: LayoutUnit) -> Bool {
            first == second
                && zip(first.block.records, second.block.records).allSatisfy { first, second in
                    first.strings.elementsEqual(second.strings) { $0.utf8.elementsEqual($1.utf8) }
                }
        }

        fileprivate func release() {
            let layouts = blocks.values.joined().flatMap { $0.units.map(\.layout) }
            blocks = [:]
            ReplyLayout.release(layouts)
        }
    }

    private let nextFrame: ReplyLayout.FrameScheduler
    private var kept: [Blocks] = []

    /// Creates an empty store.
    ///
    /// - Parameter nextFrame: Runs work at the start of the next frame, which drops the blocks.
    package init(nextFrame: @escaping ReplyLayout.FrameScheduler) {
        self.nextFrame = nextFrame
    }

    /// Returns the blocks laid out in this frame under the same conditions, to which the caller
    /// adds the blocks that it lays out.
    func blocks(under conditions: Conditions) -> Blocks {
        if let blocks = kept.first(where: { $0.conditions.isSame(as: conditions) }) {
            return blocks
        }
        if kept.isEmpty {
            nextFrame { [weak self] in
                self?.removeAll()
            }
        }
        let blocks = Blocks(conditions)
        kept.append(blocks)
        return blocks
    }

    private func removeAll() {
        let dropped = kept
        kept = []
        for blocks in dropped {
            blocks.release()
        }
    }
}
