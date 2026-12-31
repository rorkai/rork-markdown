import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

/// A list that takes another size as when a phone turns, also while a keyboard comes and goes.
///
/// The even items are short questions, and the odd ones have eight paragraphs that fill many lines.
@MainActor
final class TurningList {
    static let margins = NSDirectionalEdgeInsets(top: 20, leading: 16, bottom: 20, trailing: 16)

    let window: UIWindow
    let list = MarkdownScrollView(frame: .zero)
    let documents: [MarkdownDocument]
    /// Whether a view lays out as soon as an animation gives it another frame, as when a phone
    /// turns.
    var laysOutAtOnce = true

    private let bar: CGFloat
    private let frames: ListFrames
    private let idleQueue = IdleQueue(now: { 0 })

    /// Creates a list on a screen of 320 by 640 points, which `isWide` turns to its side.
    ///
    /// The bar covers the top of the list on the tall screen, and `others` lie below the documents.
    init(
        isWide: Bool = false,
        bar: CGFloat = 0,
        rows: Int = 6,
        isShort: Bool = false,
        isComplete: Bool = true,
        others: [MarkdownScrollView.Item] = []
    ) async throws {
        self.bar = bar
        frames = ListFrames(of: list)
        let sentences = String(repeating: "The gauge was clean at the visit. ", count: 12)
        documents = (0..<rows).map { row in
            let paragraphs = (0..<8).map { "Paragraph \($0) of document \(row). " + sentences }
            let isQuestion = isShort || row.isMultiple(of: 2)
            return MarkdownDocument(
                isQuestion
                    ? "Question \(row) about the gauge at the lake?"
                    : paragraphs.joined(separator: "\n\n"),
                isComplete: isComplete
            )
        }
        window = try makeWindow()
        window.frame = CGRect(x: 0, y: 0, width: 640, height: 640)
        list.idleQueue = idleQueue
        list.contentInsetAdjustmentBehavior = .never
        list.frame = CGRect(x: 0, y: 0, width: isWide ? 640 : 320, height: isWide ? 320 : 640)
        list.contentInset.top = isWide ? 0 : bar
        window.addSubview(list)
        window.isHidden = false
        list.apply(items + others)
        await settle()
    }

    /// The items of the documents.
    var items: [MarkdownScrollView.Item] {
        documents.enumerated().map { .init(id: $0, document: $1, margins: Self.margins) }
    }

    /// Returns an item with a text of an app that fills more than a screen.
    static func view(_ id: Int) -> MarkdownScrollView.Item {
        let text = String(repeating: "A text of the app without any formatting. ", count: 90)
        let configuration = UIHostingConfiguration { Text(text) }.margins(.all, 0)
        return .init(id: id, view: configuration, estimatedHeight: 40)
    }

    /// Waits until every item near the screen has its exact height.
    func settle() async {
        var rounds = 0
        repeat {
            rounds += 1
            window.layoutIfNeeded()
            let shown = list.documentViews.values.compactMap(\.layout)
            for layout in documents.compactMap({ $0.storage?.layout }) + shown {
                await layout.waitForLayout()
            }
            await mainRunLoopSleeps(times: 1)
            window.layoutIfNeeded()
            idleQueue.startTurn()
            idleQueue.doWaitingWork()
            frames.showAll()
        } while list.isWaiting && rounds < 500
        #expect(!list.isWaiting)
        window.layoutIfNeeded()
    }

    /// The largest offset.
    var end: CGFloat {
        list.contentSize.height + list.contentInset.bottom - list.bounds.height
    }

    var distanceFromEnd: CGFloat {
        end - list.contentOffset.y
    }

    /// Scrolls to an offset that depends on the heights of the items, which can change on the way.
    func scroll(to offset: () throws -> CGFloat) async rethrows {
        for _ in 0..<4 {
            list.contentOffset.y = try offset()
            await settle()
        }
    }

    /// Scrolls to a distance below the top of an item.
    func scroll(toItem id: Int, below distance: CGFloat) async throws {
        try await scroll {
            try #require(list.frame(ofItem: id)).minY + distance - list.contentInset.top
        }
    }

    func scrollToEnd(above distance: CGFloat = 0) async {
        await scroll { end - distance }
    }

    /// Turns the list, whose bar shows only on the tall screen.
    func turn() {
        list.frame.size = CGSize(width: list.frame.height, height: list.frame.width)
        list.contentInset.top = list.frame.width > list.frame.height ? 0 : bar
        window.layoutIfNeeded()
    }

    /// Runs a change in an animation that is still at its start when the call returns.
    func startAnimation(_ change: @escaping () -> Void) {
        let options: UIView.AnimationOptions = laysOutAtOnce ? .layoutSubviews : []
        UIView.animate(withDuration: 3_600, delay: 0, options: options) { [self] in
            change()
            window.layoutIfNeeded()
        }
        window.layoutIfNeeded()
    }

    /// Ends all animations.
    func endAnimations() async {
        var layers = [window.layer as CALayer]
        while let layer = layers.popLast() {
            layer.removeAllAnimations()
            layers += layer.sublayers ?? []
        }
        await settle()
    }

    /// Runs a change in an animation and waits until the list has settled after it.
    func animate(_ change: @escaping () -> Void) async {
        startAnimation(change)
        await endAnimations()
    }

    func firstLine() throws -> MarkdownScrollView.Line {
        try list.firstLine()
    }

    func distance(of line: MarkdownScrollView.Line) throws -> MarkdownScrollView.Distance {
        try list.distance(of: line)
    }

    /// Returns the largest height without text on the screen where the animations start.
    ///
    /// - Parameter covered: The height at the lower edge that a keyboard covers there.
    /// - Returns: The height in points.
    func largestGapAtStart(aboveKeyboard covered: CGFloat) -> CGFloat {
        let all = list.visibleHeightsAtStart
        return largestGap(in: all.lowerBound...all.upperBound - covered)
    }

    /// Returns the largest height without text in a part of the content, at the start of the animations.
    func largestGap(in screen: ClosedRange<CGFloat>) -> CGFloat {
        CATransaction.flush()
        let drawn = list.documentViews.values.flatMap { view in
            let top = list.topAtStart(of: view)
            return (view.layer.sublayers ?? []).filter { $0.contents != nil }
                .map { top + $0.frame.minY..<top + $0.frame.maxY }
        }
        var (gap, end) = (CGFloat(0), screen.lowerBound)
        for heights in drawn.sorted(by: { $0.lowerBound < $1.lowerBound })
        where heights.overlaps(screen.lowerBound..<screen.upperBound) {
            gap = max(gap, heights.lowerBound - end)
            end = max(end, heights.upperBound)
        }
        return max(gap, screen.upperBound - end)
    }

    /// Returns how much of an item lies above the visible part, as a part of its height.
    func partAbove(ofItem id: Int) throws -> CGFloat {
        let frame = try #require(list.frame(ofItem: id))
        return (list.contentOffset.y + list.contentInset.top - frame.minY) / frame.height
    }
}

/// Where the lines are that a reader sees, also at the start of an animation.
extension MarkdownScrollView {
    /// The first characters of a line.
    struct Line {
        fileprivate let item: UInt64
        fileprivate let fragment: LayoutFragmentID
        fileprivate let start: Int
    }

    /// The distance of a line from an edge of the view where the animations start and where they
    /// end.
    struct Distance {
        let start: CGFloat
        let end: CGFloat
    }

    /// Returns the first line below the bar that a bar or an edge does not cut.
    func firstLine() throws -> Line {
        let place = contentOffset.y + adjustedContentInset.top
        for item in layout.items(in: place..<(place + 400)) {
            guard let view = documentViews[item.id], let text = view.layout else {
                continue
            }
            let top = place - view.frame.minY
            for fragment in text.fragments(in: CGRect(x: 0, y: top, width: 1, height: 400)) {
                let lines = fragment.layout.lines
                if let index = lines.firstIndex(where: { fragment.top + $0.bounds.minY >= top }) {
                    let start = fragment.layout.offset(closestTo: 0, onLine: index)
                    return Line(item: item.id, fragment: fragment.id, start: start)
                }
            }
        }
        throw NoLine()
    }

    struct NoLine: Error {}

    /// Returns the distance of a line from the top of the list.
    func distance(of line: Line) throws -> Distance {
        let view = try #require(documentViews[line.item])
        let fragment = try #require(
            view.layout?.allFragments().first { $0.id == line.fragment }
        )
        let top = fragment.top + fragment.layout.caretRect(at: line.start).minY
        return Distance(
            start: topAtStart(of: view) + top - visibleHeightsAtStart.lowerBound,
            end: view.frame.minY + top - contentOffset.y
        )
    }

    /// The distance of the end of the last item from the lower edge of the list.
    var distanceOfLastItem: Distance {
        get throws {
            let last = try #require(order.last)
            let view = try #require(documentViews[last] ?? contentViews[last])
            return Distance(
                start: visibleHeightsAtStart.upperBound - topAtStart(of: view) - view.bounds.height,
                end: bounds.maxY - view.frame.maxY
            )
        }
    }

    /// The offset where the animations start.
    var offsetAtStart: CGFloat {
        visibleHeightsAtStart.lowerBound
    }

    /// The heights of the content that the list shows where the animations start.
    fileprivate var visibleHeightsAtStart: ClosedRange<CGFloat> {
        let shift = layer.startOfAnimations(of: "bounds.origin", \.cgPointValue.y)
        let growth = layer.startOfAnimations(of: "bounds.size", \.cgSizeValue.height)
        let offset = bounds.minY + shift
        return offset...(offset + max(0, bounds.height + growth))
    }

    /// Returns where a view in the content starts where the animations start.
    func topAtStart(of view: UIView) -> CGFloat {
        edgeAtStart(of: view, \.height, \.y, \.cgSizeValue.height, \.cgPointValue.y)
    }

    /// Returns the left edge of a view in the content where the animations start.
    func leftAtStart(of view: UIView) -> CGFloat {
        edgeAtStart(of: view, \.width, \.x, \.cgSizeValue.width, \.cgPointValue.x)
    }

    private func edgeAtStart(
        of view: UIView,
        _ length: KeyPath<CGSize, CGFloat>,
        _ coordinate: KeyPath<CGPoint, CGFloat>,
        _ animatedLength: KeyPath<NSValue, CGFloat>,
        _ animatedCoordinate: KeyPath<NSValue, CGFloat>
    ) -> CGFloat {
        let layers = sequence(first: view.layer) { $0.superlayer }.prefix { $0 !== self.layer }
        return layers.reduce(0) { edge, layer in
            let growth = layer.startOfAnimations(of: "bounds.size", animatedLength)
            let shift = layer.startOfAnimations(of: "position", animatedCoordinate)
            let part = layer.anchorPoint[keyPath: coordinate]
            return edge + layer.position[keyPath: coordinate] + shift
                - (layer.bounds.size[keyPath: length] + growth) * part
        }
    }
}

extension Keyboard {
    /// Covers more of a list, or less with a negative height.
    @MainActor
    func cover(_ height: CGFloat, of screen: TurningList) {
        switch self {
        case .height: screen.list.frame.size.height -= height
        case .inset: screen.list.contentInset.bottom += height
        }
        screen.window.layoutIfNeeded()
    }
}
