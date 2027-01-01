import CRorkMarkdown
import UIKit

/// What the core finds under a touch.
extension CoreDocumentLayout {
    /// Finds the link at a point of the document, or else the closest one beside it.
    ///
    /// - Parameters:
    ///   - point: The point in points from the top-left corner of the document.
    ///   - reach: How close in points the text of a link beside the point has to be, or 0 for only
    ///     the link at the point.
    ///   - cards: The cards and the views of renderers up to that far above and below the point.
    /// - Returns: The link with its fragment, or `nil` when there is none.
    func link(at point: CGPoint, within reach: CGFloat, cards: [RmdTouchCard]) -> PlacedLink? {
        let touched = read(RmdTouchedLink()) {
            rmd_document_layout_link_at($0, point.x, point.y, reach, cards, cards.count, $1)
        }
        guard touched.fragment.version != 0,
            let fragment = fragment({ rmd_document_layout_fragment($0, touched.fragment, $1) }),
            let link = fragment.layout.links.first(where: {
                $0.range.lowerBound == Int(touched.text_start)
            })
        else {
            return nil
        }
        return PlacedLink(link: link, fragment: fragment)
    }

    /// Finds the box of a task that a touch at a point means.
    ///
    /// - Parameters:
    ///   - point: The point in points from the top-left corner of the document.
    ///   - cards: The cards and the views of renderers at its height.
    /// - Returns: The box, or `nil` when the touch means none.
    func taskBox(at point: CGPoint, cards: [RmdTouchCard]) -> PlacedTaskBox? {
        var reach = RmdTaskReach(
            shortest_side: PlacedTaskBox.shortestTouchSide,
            past_left: PlacedTaskBox.reachPastEdge,
            past_right: PlacedTaskBox.reachPastEdge
        )
        let touched = read(RmdTouchedTaskBox()) {
            rmd_document_layout_task_box_at($0, point.x, point.y, &reach, cards, cards.count, $1)
        }
        return touched.fragment.version == 0 ? nil : PlacedTaskBox(touched)
    }

    /// Returns whether a block has a link to an address, also when it is not laid out yet.
    func hasLink(to destination: String) -> Bool {
        var address = destination
        return address.withUTF8 { address in
            read(false) {
                rmd_document_layout_has_link($0, address.baseAddress, address.count, $1)
            }
        }
    }
}

extension RmdTouchCard {
    /// Creates the card of a whole block, or a view in its place.
    ///
    /// - Parameters:
    ///   - block: The id of the block.
    ///   - frame: Where the card lies in the document.
    ///   - columns: The part between its borders, in points from the left edge of the document.
    ///   - offset: How far the reader scrolled the card.
    init(block: UInt64, frame: CGRect, columns: Range<CGFloat>, offset: CGFloat) {
        self.init(
            fragment: RmdFragmentId(block: block, version: 0, element: 0),
            line: 0,
            is_formula_part: false,
            frame: RmdFrame(frame),
            left: columns.lowerBound,
            right: columns.upperBound,
            offset: offset
        )
    }

    /// Creates the card of a part of a formula in a fragment, which the reader scrolled by an
    /// offset.
    init(_ formula: FormulaCard, in fragment: PlacedFragment, offset: CGFloat) {
        self.init(
            fragment: RmdFragmentId(fragment.id),
            line: formula.line,
            is_formula_part: true,
            frame: RmdFrame(formula.frame.offsetBy(dx: 0, dy: fragment.top)),
            left: formula.columns.lowerBound,
            right: formula.columns.upperBound,
            offset: offset
        )
    }
}

extension PlacedTaskBox {
    init(_ touched: RmdTouchedTaskBox) {
        self.init(
            markerStart: Int(touched.marker_start),
            isChecked: touched.is_checked,
            frame: CGRect(touched.frame),
            touchArea: CGRect(touched.touch_area)
        )
    }
}

extension RmdFrame {
    init(_ rect: CGRect) {
        self.init(left: rect.minX, top: rect.minY, right: rect.maxX, bottom: rect.maxY)
    }
}

extension CGRect {
    init(_ frame: RmdFrame) {
        self.init(
            x: frame.left,
            y: frame.top,
            width: frame.right - frame.left,
            height: frame.bottom - frame.top
        )
    }
}
