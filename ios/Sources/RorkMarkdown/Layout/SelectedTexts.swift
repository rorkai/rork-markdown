import CRorkMarkdown
import UIKit

/// What a selection keeps of the texts that it lies in.
///
/// A document keeps no lines in the core, which lays an element out again when a finger asks for a
/// place there. The results stay here for the next question and go away with the selection that the
/// object belongs to. One object serves all documents of a list.
@MainActor
package final class SelectedTexts {
    /// The texts in the core.
    fileprivate let texts: OpaquePointer?

    package init() {
        texts = rmd_selected_texts_create()
    }

    isolated deinit {
        rmd_selected_texts_free(texts)
    }
}

/// The text of a document that a finger landed on.
///
/// The finger means this text also after the text moved below it, when new text arrives or the document
/// gets another width.
@MainActor
package final class TouchedText {
    /// The number of the item with the document in a ``DocumentScrollView``, and 0 in another view.
    package let item: UInt64

    /// The document, which is `nil` once the app let go of it.
    ///
    /// A view keeps the touched text until the next finger lands, which can be long after the document
    /// is gone.
    private(set) weak var document: DocumentLayout?

    /// The text in the core.
    fileprivate let touched: OpaquePointer

    init(item: UInt64, document: DocumentLayout, touched: OpaquePointer) {
        self.item = item
        self.document = document
        self.touched = touched
    }

    isolated deinit {
        rmd_touched_text_free(touched)
    }
}

/// A place between two characters with the line that its caret lies on.
package struct DocumentCaret: Hashable, Sendable {
    /// The place.
    package var position: DocumentTextPosition

    /// Whether the caret belongs to the text before the place and not to the text after it.
    ///
    /// The end of a wrapped line and the start of the next line are the same place, and so are the two
    /// sides of a change of direction.
    package var isUpstream: Bool

    /// Creates a caret, which belongs to the text after its place unless you say otherwise.
    package init(_ position: DocumentTextPosition, isUpstream: Bool = false) {
        self.position = position
        self.isUpstream = isUpstream
    }

    /// Returns the caret at another place, which belongs to the text after it, or this caret when the
    /// place is its own.
    package func moved(to position: DocumentTextPosition) -> DocumentCaret {
        position == self.position ? self : DocumentCaret(position)
    }
}

/// The places that the core finds in the text of a document.
///
/// Each call takes the cards that its answer can depend on. It also takes the texts of the selection,
/// to keep what it lays out, or `nil` to keep nothing.
@MainActor
extension CoreDocumentLayout {
    /// Returns the caret closest to a point of the document, or `nil` in a document without text.
    func caret(
        closestTo point: CGPoint,
        cards: [RmdTouchCard],
        keeping texts: SelectedTexts?
    ) -> DocumentCaret? {
        let caret = ask(RmdCaret()) {
            rmd_document_layout_caret_at(
                $0,
                texts?.texts,
                point.x,
                point.y,
                cards,
                cards.count,
                $1
            )
        }
        return DocumentCaret(caret)
    }

    /// Returns the character closest to a point of the document, or `nil` without one there.
    func character(
        closestTo point: CGPoint,
        cards: [RmdTouchCard],
        keeping texts: SelectedTexts?
    ) -> DocumentTextRange? {
        let range = ask(RmdDocumentSelection()) {
            rmd_document_layout_character_at(
                $0,
                texts?.texts,
                point.x,
                point.y,
                cards,
                cards.count,
                $1
            )
        }
        return range.textRange
    }

    /// Returns the character that a touch means when a card hides the word that was found for it, or `nil`
    /// when the touch can mean the word.
    func shownCharacter(
        at point: CGPoint,
        insteadOf word: DocumentTextRange,
        cards: [RmdTouchCard],
        keeping texts: SelectedTexts?
    ) -> DocumentTextRange? {
        var word = RmdDocumentSelection(from: word.start, to: word.end)
        return ask(RmdDocumentSelection()) {
            rmd_document_layout_shown_character(
                $0,
                texts?.texts,
                point.x,
                point.y,
                cards,
                cards.count,
                &word,
                $1
            )
        }.textRange
    }

    /// Returns a word that UIKit found, with each formula as a word of its own, or `nil` when the document
    /// no longer has the position.
    ///
    /// An end that is `nil` stands for a move that finds no further word.
    func word(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        around position: DocumentTextPosition,
        isForward: Bool,
        keeping texts: SelectedTexts?
    ) -> (start: DocumentTextPosition?, end: DocumentTextPosition?)? {
        var position = RmdDocumentPosition(position)
        var word = RmdDocumentSelection(from: start, to: end)
        return ask(RmdDocumentSelection()) {
            rmd_document_layout_word_beside_formulas(
                $0,
                texts?.texts,
                &position,
                isForward,
                &word,
                $1
            )
        }.ends
    }

    /// Returns the line that a caret lies on or the paragraph around it, or `nil` for a place that is not
    /// laid out.
    func text(
        around caret: DocumentCaret,
        isLine: Bool,
        keeping texts: SelectedTexts?
    ) -> DocumentTextRange? {
        var caret = RmdCaret(caret)
        return ask(RmdDocumentSelection()) {
            rmd_document_layout_text_around($0, texts?.texts, &caret, isLine, $1)
        }.textRange
    }

    /// Notes the text closest to a point where a finger landed, which ``TouchedText`` frees, or returns
    /// `nil` in a document without text.
    func touchedText(at point: CGPoint, cards: [RmdTouchCard]) -> OpaquePointer? {
        ask(nil) {
            rmd_document_layout_touched_text($0, point.x, point.y, cards, cards.count, $1)
        }
    }

    /// Returns where a finger would be if it had moved along with the character that it landed on, or
    /// `nil` once the text before that character changed.
    func point(on text: TouchedText, keeping texts: SelectedTexts?) -> CGPoint? {
        var (y, hasPoint) = (0.0, false)
        let x = ask(0.0) {
            rmd_document_layout_touched_point($0, texts?.texts, text.touched, $1, &y, &hasPoint)
        }
        return hasPoint ? CGPoint(x: x, y: y) : nil
    }

    /// Returns where a caret lies, 2 points wide and as tall as its line, or `nil` for a place that is
    /// not laid out.
    func rect(
        of caret: DocumentCaret,
        cards: [RmdTouchCard],
        keeping texts: SelectedTexts?
    ) -> CGRect? {
        var caret = RmdCaret(caret)
        var hasFrame = false
        let frame = ask(RmdFrame()) {
            rmd_document_layout_caret_frame(
                $0,
                texts?.texts,
                &caret,
                2,
                cards,
                cards.count,
                $1,
                &hasFrame
            )
        }
        return hasFrame ? CGRect(frame) : nil
    }

    /// Returns a caret after a move by characters or lines, or `nil` when the text ends before that.
    func caret(
        _ caret: DocumentCaret,
        movedBy count: Int,
        isByLines: Bool,
        cards: [RmdTouchCard],
        keeping texts: SelectedTexts?
    ) -> DocumentCaret? {
        var caret = RmdCaret(caret)
        let moved = ask(RmdCaret()) {
            rmd_document_layout_move_caret(
                $0,
                texts?.texts,
                &caret,
                Int64(count),
                isByLines,
                cards,
                cards.count,
                $1
            )
        }
        return DocumentCaret(moved)
    }

    /// Returns what a selection covers between two heights of the document, also where a card hides it.
    ///
    /// An end that is `nil` lies in another document, and the selection covers all text on that side.
    /// `card` of an area is its index in `cards`, or their number for text on none of them.
    func selectedAreas(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        in heights: Range<CGFloat>,
        cards: [RmdTouchCard],
        keeping texts: SelectedTexts?
    ) -> [RmdSelectedArea] {
        var selection = RmdDocumentSelection(from: start, to: end)
        var capacity = 256
        while true {
            var total = 0
            let areas = [RmdSelectedArea](unsafeUninitializedCapacity: capacity) { buffer, count in
                total = ask(0) {
                    rmd_document_layout_selected_areas(
                        $0,
                        texts?.texts,
                        &selection,
                        heights.lowerBound,
                        heights.upperBound,
                        cards,
                        cards.count,
                        buffer.baseAddress,
                        capacity,
                        $1
                    )
                }
                count = min(total, capacity)
            }
            guard total > capacity else {
                return areas
            }
            capacity = total
        }
    }

    /// Returns a range that holds each character and each formula that it touches as a whole, or `nil`
    /// when the document no longer has one of its ends.
    func wholeCharacters(
        of range: DocumentTextRange,
        keeping texts: SelectedTexts?
    ) -> DocumentTextRange? {
        var selection = RmdDocumentSelection(from: range.start, to: range.end)
        return ask(RmdDocumentSelection()) {
            rmd_document_layout_whole_characters($0, texts?.texts, &selection, $1)
        }.textRange
    }

    /// Remembers the texts that hold the ends of a selection, where an end that is `nil` lies in
    /// another document.
    func hold(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        in texts: SelectedTexts
    ) {
        var selection = RmdDocumentSelection(from: start, to: end)
        ask(()) { layout, _ in
            rmd_document_layout_hold_selection(layout, texts.texts, &selection)
        }
    }

    /// Returns a selection after the text changed, or `nil` when the text before an end is no longer
    /// the one that ``hold(from:to:in:)`` remembered.
    func kept(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        in texts: SelectedTexts
    ) -> (start: DocumentTextPosition?, end: DocumentTextPosition?)? {
        var selection = RmdDocumentSelection(from: start, to: end)
        return ask(RmdDocumentSelection()) {
            rmd_document_layout_kept_selection($0, texts.texts, &selection, $1)
        }.ends
    }

    /// Returns the order of two places, or `nil` when the document no longer has one of them.
    func compare(
        _ first: DocumentTextPosition,
        _ second: DocumentTextPosition
    ) -> ComparisonResult? {
        var hasOrder = false
        let order = read(Int8(0)) {
            rmd_document_layout_position_order(
                $0,
                RmdDocumentPosition(first),
                RmdDocumentPosition(second),
                $1,
                &hasOrder
            )
        }
        return hasOrder ? ComparisonResult(rawValue: Int(order)) : nil
    }
}

extension DocumentCaret {
    /// Creates a caret of the core, or `nil` for the one that stands for no place.
    fileprivate init?(_ caret: RmdCaret) {
        guard caret.position.fragment.version != 0 else {
            return nil
        }
        self.init(DocumentTextPosition(caret.position), isUpstream: caret.is_upstream)
    }
}

extension RmdCaret {
    fileprivate init(_ caret: DocumentCaret) {
        self.init(
            position: RmdDocumentPosition(caret.position),
            is_upstream: caret.isUpstream
        )
    }
}

extension RmdDocumentSelection {
    /// The ends that lie in the document, or `nil` without any.
    fileprivate var ends: (start: DocumentTextPosition?, end: DocumentTextPosition?)? {
        guard has_start || has_end else {
            return nil
        }
        return (
            has_start ? DocumentTextPosition(start) : nil,
            has_end ? DocumentTextPosition(end) : nil
        )
    }

    /// The selection with both ends in the document, or `nil` for the one that stands for none.
    fileprivate var textRange: DocumentTextRange? {
        guard has_start, has_end else {
            return nil
        }
        return (DocumentTextPosition(start), DocumentTextPosition(end))
    }
}
