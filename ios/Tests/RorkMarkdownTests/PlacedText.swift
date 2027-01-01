import UIKit

@testable import RorkMarkdown

/// A fragment in the document of the core that answers questions about its text.
///
/// Points and rectangles count from the top-left corner of the fragment, before any card scrolls.
/// Offsets count UTF-16 code units in the text of the fragment.
@MainActor
struct PlacedText {
    let document: CoreDocumentLayout
    let fragment: PlacedFragment

    /// The lines that the answers need, which would otherwise be laid out for each of them.
    private let texts = SelectedTexts()

    var layout: any LayoutFragment {
        fragment.layout
    }

    init(_ fragment: PlacedFragment, of document: CoreDocumentLayout) {
        self.document = document
        self.fragment = fragment
    }

    /// Returns the caret closest to a point, or `nil` when that lies in another fragment.
    ///
    /// The caret belongs to the text before its offset when `isUpstream` is true.
    func caret(closestTo point: CGPoint) -> (offset: Int, isUpstream: Bool)? {
        let found = document.caret(closestTo: placed(point), cards: [], keeping: texts)
        return offset(of: found).map { ($0, found?.isUpstream == true) }
    }

    /// Returns the offset of the caret closest to a point, or `nil` when that lies in another
    /// fragment.
    func offset(closestTo point: CGPoint) -> Int? {
        caret(closestTo: point)?.offset
    }

    /// Returns the offset of the caret one line below the caret at an offset, or `nil` when that lies
    /// in another fragment.
    func offset(belowLineOf offset: Int) -> Int? {
        self.offset(
            of: document.caret(
                caret(at: offset),
                movedBy: 1,
                isByLines: true,
                cards: [],
                keeping: texts
            )
        )
    }

    /// Returns the character closest to a point, or `nil` when that lies in another fragment.
    func characterRange(at point: CGPoint) -> Range<Int>? {
        let found = document.character(closestTo: placed(point), cards: [], keeping: texts)
        guard let found, found.start.fragment == fragment.id else {
            return nil
        }
        return found.start.offset..<found.end.offset
    }

    /// Returns the caret at an offset, which belongs to the text after it unless you say otherwise, or
    /// `.null` without lines.
    func caretRect(at offset: Int, isUpstream: Bool = false) -> CGRect {
        let caret = caret(at: offset, isUpstream: isUpstream)
        return document.rect(of: caret, cards: [], keeping: texts)?
            .offsetBy(dx: 0, dy: -fragment.top) ?? .null
    }

    private func placed(_ point: CGPoint) -> CGPoint {
        CGPoint(x: point.x, y: point.y + fragment.top)
    }

    private func caret(at offset: Int, isUpstream: Bool = false) -> DocumentCaret {
        let position = DocumentTextPosition(fragment: fragment.id, offset: offset)
        return DocumentCaret(position, isUpstream: isUpstream)
    }

    private func offset(of caret: DocumentCaret?) -> Int? {
        caret.flatMap { $0.position.fragment == fragment.id ? $0.position.offset : nil }
    }
}

extension DocumentLayout {
    /// Returns a fragment of the document as a text that answers questions about its places.
    func text(of fragment: PlacedFragment) -> PlacedText {
        PlacedText(fragment, of: core)
    }
}
