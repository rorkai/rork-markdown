import UIKit

@testable import RorkMarkdown

extension TestDocument {
    /// The parts that a reply stacks for the document, from top to bottom.
    ///
    /// A list or a quote with code blocks or tables inside can give several parts, and every other
    /// block gives one.
    var parts: [LayoutUnits] {
        change.parts.map { LayoutUnits($0.units) }
    }

    /// The units of all parts, from top to bottom.
    var units: [LayoutUnit] {
        change.parts.flatMap(\.units)
    }
}

extension BlockText {
    /// Builds the text of a unit.
    init(unit: LayoutUnit, style: LayoutStyle, width: CGFloat) {
        self.init(records: unit.records, style: style, width: width)
    }
}

extension CoreBlockLayout {
    /// Lays out a unit or a table cell in a style that nothing else shares.
    convenience init(
        records: UnitRecords,
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        inset: CGFloat = 0,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0,
        sourceFormulas: Set<UInt32> = [],
        wrapsLines: Bool = true,
        imageRenderer: ImageRenderer? = nil,
        simplification: Simplification = .none
    ) throws(CoreFontState.Failure) {
        try self.init(
            records: records,
            style: CoreLayoutStyle(style),
            width: width,
            fonts: fonts,
            inset: inset,
            codeColors: codeColors,
            firstCodeLine: firstCodeLine,
            sourceFormulas: sourceFormulas,
            wrapsLines: wrapsLines,
            imageRenderer: imageRenderer,
            simplification: simplification
        )
    }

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
            records: unit.records,
            style: style,
            width: width,
            fonts: fonts,
            sourceFormulas: sourceFormulas,
            imageRenderer: imageRenderer,
            simplification: simplification
        )
    }
}

extension ReplyLayout {
    /// Shows a document in a reply without blocks.
    func show(_ document: TestDocument, isComplete: Bool = false) {
        precondition(height == 0, "The reply shows blocks already.")
        apply(document.change, startsOver: false, isComplete: isComplete)
    }

    /// Starts the reply over with a document, as new text that does not continue the old text does.
    func restart(with document: TestDocument) {
        apply(document.change, startsOver: true)
    }

    /// Shows a document in which some blocks differ from those of the document that the reply
    /// shows, and changes only these blocks.
    func update(
        from earlier: TestDocument,
        to document: TestDocument,
        isComplete: Bool = false
    ) {
        apply(document.change(since: earlier), startsOver: false, isComplete: isComplete)
    }

    /// Reveals a streamed document up to an offset, and shows what that changes.
    func show(_ stream: StreamedDocument, upTo offset: Int) {
        apply(stream.reveal(upTo: offset), startsOver: false)
    }

    /// Shows text that the core could not parse.
    func showPlainText(_ text: String) throws {
        apply(try CoreReplyLayout().showPlainText(text), startsOver: true)
    }
}
