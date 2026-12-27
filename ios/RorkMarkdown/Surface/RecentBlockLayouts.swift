package import UIKit

/// The blocks that documents laid out before their first frame, for other views of the same text,
/// and the documents that ``Markdown/prepareForDisplay(_:width:environment:)`` laid out.
///
/// SwiftUI can create two views for one row of a list in the same frame, one that measures the row
/// and one that shows it. The first layouts of a frame share ``DocumentLayout/synchronousBudget``,
/// so the first view can leave no time for the second. The second view takes the finished blocks
/// from here instead of estimating their heights, so both views have the same height.
///
/// A document finds only blocks that its own layout would give it, as ``Conditions`` and
/// ``Blocks/block(elements:codeColors:cardInsets:availableTableWidth:)`` describe. The next frame
/// drops them all, so a view that goes away frees its text as soon as it does without them.
///
/// A document that was laid out ahead stays until it is on screen, because a collection view can
/// create a cell some frames before it shows the row, and then show another cell. The documents
/// that wait take at most ``byteLimit`` bytes together, and the oldest go first. One that no view
/// shows within ``lifetime`` goes too, and a memory warning drops them all.
@MainActor
package final class RecentBlockLayouts {
    /// The blocks that every SwiftUI view of the app shares.
    package static let shared = RecentBlockLayouts(byteLimit: 32 << 20) {
        NextFrame.main.schedule($0)
    }

    /// How long a document that was laid out ahead waits for a view.
    package static let lifetime = Duration.seconds(5)

    /// What the layouts of all blocks of a document depend on.
    ///
    /// The scale of the display is not part of it, because only drawing reads the scale.
    struct Conditions {
        /// The width in points that the text wraps at.
        let width: CGFloat
        let style: LayoutStyle

        /// The formulas that keep their source, by the offsets of their opening delimiters.
        let sourceFormulas: Set<UInt32>

        /// The renderer that gives the boxes of images their sizes.
        let imageRenderer: ImageRenderer?

        @MainActor
        fileprivate func isSame(as other: Conditions) -> Bool {
            width == other.width && sourceFormulas == other.sourceFormulas
                && ImageRenderer.isSame(imageRenderer, other.imageRenderer) && style == other.style
        }
    }

    /// A block whose every element is laid out.
    struct Block {
        let fragments: [DocumentLayout.ElementLayoutResult]

        /// The columns of a table, or `nil` for another block.
        let table: MeasuredTable?

        /// The part of the document's width that a table could take, or `nil` for another block.
        let availableTableWidth: AvailableTableWidth?

        /// The colors of the lines of a code block.
        let codeColors: CodeColors

        /// Where the card of a code block or a table inside lists and quotes lies.
        let cardInsets: CardInsets
    }

    /// The blocks that were laid out under the same conditions.
    @MainActor
    final class Blocks {
        fileprivate let conditions: Conditions

        /// The place of a block in its text, which is the same in every view of the text.
        private struct Place: Hashable {
            /// The identifier of the block.
            let block: UInt64

            /// The number of the first record, because the code blocks and tables inside a list or
            /// a quote have the identifier of that list or quote.
            let firstRecord: Int

            init(_ element: TextElement) {
                block = element.block
                firstRecord = element.firstRecord
            }
        }

        /// The blocks by their places.
        private var blocks: [Place: [Block]] = [:]

        fileprivate init(_ conditions: Conditions) {
            self.conditions = conditions
        }

        /// Creates blocks that a document laid out ahead under the same conditions.
        init(_ preparedBlocks: [Block], under conditions: Conditions) {
            self.conditions = conditions
            preparedBlocks.forEach(keep)
        }

        /// About how many bytes of memory the blocks keep.
        fileprivate var byteCount: Int {
            blocks.values.joined().reduce(0) { bytes, block in
                block.fragments.reduce(bytes) {
                    $0 + $1.shown.retainedBytes + $1.layout.retainedBytes
                }
            }
        }

        fileprivate func share(_ other: Blocks) {
            blocks.merge(other.blocks) { $0 + $1 }
        }

        /// Adds a block that a document laid out under these conditions.
        func keep(_ block: Block) {
            if let first = block.fragments.first?.shown {
                blocks[Place(first), default: []].append(block)
            }
        }

        /// Finds a block whose layout depended on equal values.
        ///
        /// - Parameters:
        ///   - elements: Every element of the block.
        ///   - codeColors: The colors of the lines of a code block.
        ///   - cardInsets: Where the card of the block lies.
        ///   - availableTableWidth: The part of the document's width that a table can take, or
        ///     `nil` for another block.
        /// - Returns: The block, or `nil` if no view laid out such a block in this frame.
        func block(
            elements: ArraySlice<TextElement>,
            codeColors: CodeColors,
            cardInsets: CardInsets,
            availableTableWidth: AvailableTableWidth?
        ) -> Block? {
            elements.first.flatMap { blocks[Place($0)] }?.first { block in
                block.fragments.count == elements.count && block.cardInsets == cardInsets
                    && block.availableTableWidth == availableTableWidth
                    && zip(block.fragments, elements).allSatisfy { $0.shown == $1 }
                    && block.codeColors == codeColors
            }
        }

        fileprivate func release() {
            let layouts = blocks.values.joined().flatMap { $0.fragments.map(\.layout) }
            blocks = [:]
            DocumentLayout.release(layouts)
        }
    }

    /// A finished document that was parsed and laid out before a view shows it.
    package struct PreparedText {
        let text: String
        let mathDelimiters: MarkdownMathDelimiters
        let parsed: DocumentStorage.ParsedText
        let blocks: Blocks

        /// The style of ``blocks``, which a view finds only while something holds it.
        let style: SharedLayoutStyle?

        @MainActor
        fileprivate func isText(
            _ other: String,
            with mathDelimiters: MarkdownMathDelimiters
        ) -> Bool {
            self.mathDelimiters == mathDelimiters && DocumentStorage.hasSameBytes(text, other)
        }
    }

    /// A document that waits for a view.
    private struct WaitingText {
        let text: PreparedText
        let byteCount: Int
        let number: Int
    }

    /// The largest value of ``byteCount``.
    package let byteLimit: Int

    /// About how many bytes of memory the documents that wait for a view keep.
    package private(set) var byteCount = 0

    private let nextFrame: DocumentLayout.FrameScheduler
    private let wait: DocumentLayout.HighlightPause
    private var kept: [Blocks] = []

    /// The documents that wait for a view, from the oldest to the newest.
    private var waiting: [WaitingText] = []
    private var waitingCount = 0

    /// The numbers of the waiting documents whose blocks the views of this frame share.
    private var sharedTexts: Set<Int> = []

    /// The numbers of the waiting documents that a view showed in this frame.
    private var shownTexts: Set<Int> = []

    /// Whether the next frame drops what the views of this frame share and the documents that they
    /// show.
    private var isDropScheduled = false

    /// Creates an empty store.
    ///
    /// - Parameters:
    ///   - byteLimit: The memory in bytes that the documents that wait for a view may take.
    ///   - notificationCenter: The center that posts the memory warnings.
    ///   - wait: Waits for ``lifetime`` after a document was laid out ahead.
    ///   - nextFrame: Runs work at the start of the next frame, which drops the blocks that the
    ///     views of a frame share.
    package init(
        byteLimit: Int,
        notificationCenter: NotificationCenter = .default,
        wait: @escaping DocumentLayout.HighlightPause = { try? await Task.sleep(for: $0) },
        nextFrame: @escaping DocumentLayout.FrameScheduler
    ) {
        self.byteLimit = byteLimit
        self.wait = wait
        self.nextFrame = nextFrame
        notificationCenter.addObserver(
            self,
            selector: #selector(removeAllWaitingTexts),
            name: UIApplication.didReceiveMemoryWarningNotification,
            object: nil
        )
    }

    /// Keeps a document that was laid out ahead until a view shows it.
    ///
    /// It takes the place of the same document laid out under the same conditions. A document that
    /// alone takes more than ``byteLimit`` is not kept.
    package func keep(_ text: PreparedText) {
        removeWaitingTexts {
            $0.text.isText(text.text, with: text.mathDelimiters)
                && $0.text.blocks.conditions.isSame(as: text.blocks.conditions)
        }
        let size = text.text.utf8.count + text.blocks.byteCount
        guard size <= byteLimit else {
            text.blocks.release()
            return
        }
        waitingCount += 1
        let number = waitingCount
        waiting.append(WaitingText(text: text, byteCount: size, number: number))
        byteCount += size
        while byteCount > byteLimit, let oldest = waiting.first {
            removeWaitingTexts { $0.number == oldest.number }
        }
        Task { [weak self, wait] in
            await wait(Self.lifetime)
            self?.removeWaitingTexts { $0.number == number }
        }
    }

    /// Returns a document that was laid out ahead, and shares its blocks with the views of this
    /// frame.
    ///
    /// - Returns: The document, or `nil` if it does not wait for a view.
    func text(_ text: String, mathDelimiters: MarkdownMathDelimiters) -> PreparedText? {
        let found = waiting.filter { $0.text.isText(text, with: mathDelimiters) }
        for text in found where sharedTexts.insert(text.number).inserted {
            blocks(under: text.text.blocks.conditions).share(text.text.blocks)
        }
        return found.first?.text
    }

    /// Lets go of a document in the next frame, because it is on screen now.
    ///
    /// - Parameters:
    ///   - text: The text of the document.
    ///   - mathDelimiters: The TeX delimiters that the view reads as math.
    ///   - conditions: The conditions of the view. The same document laid out under others goes on
    ///     waiting.
    func viewDidShow(
        _ text: String,
        mathDelimiters: MarkdownMathDelimiters,
        under conditions: Conditions
    ) {
        for waiting in waiting
        where waiting.text.isText(text, with: mathDelimiters)
            && waiting.text.blocks.conditions.isSame(as: conditions)
        {
            shownTexts.insert(waiting.number)
            scheduleDrop()
        }
    }

    private func removeWaitingTexts(where isRemoved: (WaitingText) -> Bool) {
        let removed = waiting.filter(isRemoved)
        waiting.removeAll(where: isRemoved)
        for text in removed {
            byteCount -= text.byteCount
            text.text.blocks.release()
        }
    }

    /// Drops every document that waits for a view.
    @objc package func removeAllWaitingTexts() {
        removeWaitingTexts { _ in true }
    }

    /// Returns the blocks laid out in this frame under the same conditions, to which the caller
    /// adds the blocks that it lays out.
    func blocks(under conditions: Conditions) -> Blocks {
        if let blocks = kept.first(where: { $0.conditions.isSame(as: conditions) }) {
            return blocks
        }
        scheduleDrop()
        let blocks = Blocks(conditions)
        kept.append(blocks)
        return blocks
    }

    private func scheduleDrop() {
        guard !isDropScheduled else {
            return
        }
        isDropScheduled = true
        nextFrame { [weak self] in
            self?.frameDidEnd()
        }
    }

    /// Drops what the views of a frame shared, and the documents that one of them showed.
    private func frameDidEnd() {
        isDropScheduled = false
        let dropped = kept
        kept = []
        sharedTexts = []
        for blocks in dropped {
            blocks.release()
        }
        let shown = shownTexts
        shownTexts = []
        removeWaitingTexts { shown.contains($0.number) }
    }
}
