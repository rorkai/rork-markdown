import UIKit

@testable import RorkMarkdown

extension TestDocument {
    /// The parts that a reply stacks for the document, from top to bottom.
    ///
    /// A list or a quote with code blocks or tables inside can give several parts, and every other
    /// block gives one.
    var parts: [LayoutUnits] {
        ReplyPlan(blocks: blocks, source: source).parts.map(\.units)
    }

    /// The units of all parts, from top to bottom.
    var units: [LayoutUnit] {
        parts.flatMap { part in (0..<part.count).map { part[$0] } }
    }
}

extension BlockText {
    /// Builds the text of a unit.
    init(unit: LayoutUnit, style: LayoutStyle, width: CGFloat) {
        self.init(
            block: unit.block,
            source: unit.source,
            style: style,
            width: width,
            children: unit.children,
            cuts: unit.cuts
        )
    }
}

extension CoreBlockLayout {
    /// Lays out a unit.
    convenience init(
        unit: LayoutUnit,
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        sourceFormulas: Set<UInt32> = [],
        imageRenderer: ImageRenderer? = nil,
        simplification: Simplification = .none
    ) throws {
        try self.init(
            block: unit.block,
            source: unit.source,
            style: style,
            width: width,
            fonts: fonts,
            children: unit.children,
            cuts: unit.cuts,
            sourceFormulas: sourceFormulas,
            imageRenderer: imageRenderer,
            simplification: simplification
        )
    }
}

extension ReplyLayout {
    /// Shows a document in place of the text that the reply shows.
    func show(_ document: TestDocument, isComplete: Bool = false) {
        var changes = PatchChanges()
        changes.isFullReplacement = true
        apply(
            changes,
            blocks: document.blocks,
            source: document.source,
            plainTextFrom: nil,
            isComplete: isComplete
        )
    }

    /// Starts the reply over with a document, as new text that does not continue the old text does.
    func restart(with document: TestDocument) {
        var changes = PatchChanges()
        changes.isFullReplacement = true
        changes.startsNewGeneration = true
        apply(changes, blocks: document.blocks, source: document.source, plainTextFrom: nil)
    }

    /// Shows a document in which some blocks differ from those of the document that the reply
    /// shows, and changes only these blocks.
    func update(from earlier: TestDocument, to document: TestDocument) {
        apply(
            document.changes(since: earlier),
            blocks: document.blocks,
            source: document.source,
            plainTextFrom: nil
        )
    }

    /// Reveals a streamed document up to an offset, and shows what that changes.
    func show(_ stream: StreamedDocument, upTo offset: Int) {
        let changes = stream.reveal(upTo: offset)
        apply(changes, blocks: stream.blocks, source: stream.source, plainTextFrom: nil)
    }

    /// Shows text that the core could not parse.
    func showPlainText(_ text: String) {
        var changes = PatchChanges()
        changes.isFullReplacement = true
        apply(changes, blocks: [], source: Array(text.utf16), plainTextFrom: 0)
    }
}
