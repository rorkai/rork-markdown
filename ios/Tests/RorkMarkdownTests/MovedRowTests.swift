import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

/// Returns text with a paragraph for each of a number of lines.
private func text(_ name: String, lineCount: Int) -> String {
    (0..<lineCount).map { "\(name) \($0)" }.joined(separator: "\n\n")
}

/// Returns the frames of the layers that drew a part of a view's document.
@MainActor
private func drawnFrames(of surface: MarkdownSurfaceView) -> Set<CGRect> {
    Set((surface.layer.sublayers ?? []).filter { $0.contents != nil }.map(\.frame))
}

/// Returns whether each paragraph of a view's document on screen has a layer that drew it.
@MainActor
func showsTextOnScreen(_ surface: MarkdownSurfaceView) -> Bool {
    guard let window = surface.window, let layout = surface.layout else {
        return false
    }
    let visible = window.convert(window.bounds, to: surface).intersection(surface.bounds)
    guard !visible.isNull else {
        return true
    }
    let drawn = drawnFrames(of: surface)
    return layout.fragments(in: visible).allSatisfy { fragment in
        drawn.contains { $0.contains(CGPoint(x: 1, y: fragment.top + fragment.layout.height / 2)) }
    }
}

/// Waits until the main run loop has gone to sleep a number of times, after all other observers.
@MainActor
func mainRunLoopSleeps(times: Int) async {
    for _ in 0..<times {
        await withCheckedContinuation { continuation in
            let observer = CFRunLoopObserverCreateWithHandler(
                nil,
                CFRunLoopActivity.beforeWaiting.rawValue,
                false,
                .max
            ) { _, _ in
                continuation.resume()
            }
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        }
    }
}

/// Waits until the display has shown a number of frames, after the actions that already wait for one.
@MainActor
func showFrames(_ count: Int) async {
    for _ in 0..<count {
        await withCheckedContinuation { continuation in
            NextFrame.main.schedule {
                continuation.resume()
            }
        }
    }
}

/// A long document in a cell far above the visible area of a scroll view.
///
/// The window lies inside the safe area of the screen, because UIKit starts a layout pass of its
/// own for a view whose safe area changes with its place.
@MainActor
private struct DistantCell {
    let window: UIWindow
    let scrollView: UIScrollView
    let cell: UIView
    let surface: MarkdownSurfaceView
    let document: DocumentStorage

    init(adjustsScroll: Bool, name: String = "Line") async throws {
        document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
        document.update(text: text(name, lineCount: 200), isComplete: true)
        await document.layout.waitForLayout()
        window = try makeWindow()
        window.frame = window.frame.insetBy(dx: 0, dy: 100)
        let height = document.layout.height
        cell = UIView(frame: CGRect(x: 0, y: -3_000, width: LayoutSample.width, height: height))
        surface = MarkdownSurfaceView(frame: cell.bounds)
        surface.keepsVisibleContentInPlace = adjustsScroll
        surface.layout = document.layout
        cell.addSubview(surface)
        scrollView = UIScrollView(frame: window.bounds)
        scrollView.addSubview(cell)
        window.addSubview(scrollView)
        window.isHidden = false
        CATransaction.flush()
    }

    /// Moves the cell, with an animation of a minute if `isAnimated` is `true`, and waits until
    /// the view has seen the move.
    func moveCell(to top: CGFloat, left: CGFloat = 0, isAnimated: Bool = false) async {
        if isAnimated {
            let animation = CABasicAnimation(keyPath: "position")
            animation.fromValue = cell.layer.position
            animation.duration = 60
            cell.layer.add(animation, forKey: "move")
        }
        cell.frame.origin = CGPoint(x: left, y: top)
        CATransaction.flush()
        await mainRunLoopSleeps(times: 2)
    }

    /// Gives the scroll view a new height with an animation of a minute, and waits until the view
    /// has seen the change.
    func resizeScrollView(to height: CGFloat) async {
        let animation = CABasicAnimation(keyPath: "bounds.size")
        animation.fromValue = scrollView.layer.bounds.size
        animation.duration = 60
        scrollView.layer.add(animation, forKey: "resize")
        scrollView.frame.size.height = height
        CATransaction.flush()
        await mainRunLoopSleeps(times: 2)
    }

    /// Ends the animations of the cell and the scroll view and waits until the view has seen that.
    func endAnimation() async {
        cell.layer.removeAllAnimations()
        scrollView.layer.removeAllAnimations()
        CATransaction.flush()
        await mainRunLoopSleeps(times: 2)
    }
}

@MainActor
@Test(
    "A cell that moves its view after the view's layout pass shows the text in the same commit",
    arguments: [true, false]
)
func movedViewShowsItsTextInTheSameCommit(adjustsScroll: Bool) async throws {
    let distant = try await DistantCell(adjustsScroll: adjustsScroll)
    distant.surface.setNeedsLayout()
    distant.surface.layoutIfNeeded()

    distant.cell.frame.origin.y = 0
    CATransaction.flush()

    #expect(showsTextOnScreen(distant.surface))
}

@MainActor
@Test(
    "A cell off screen that a scroll view moves after a scroll shows its text in the same commit",
    arguments: [true, false]
)
func cellMovedAfterAScrollShowsItsTextInTheSameCommit(adjustsScroll: Bool) async throws {
    let distant = try await DistantCell(adjustsScroll: adjustsScroll)
    await distant.moveCell(to: -2 * distant.cell.frame.height)

    distant.scrollView.contentOffset.y += 10
    distant.cell.frame.origin.y = 0
    CATransaction.flush()

    #expect(showsTextOnScreen(distant.surface))
}

@MainActor
@Test(
    "A cell that moves its view without a layout pass of the view shows the text",
    arguments: [true, false]
)
func movedViewShowsItsTextWithoutALayoutPass(adjustsScroll: Bool) async throws {
    let distant = try await DistantCell(adjustsScroll: adjustsScroll)

    distant.cell.frame.origin.y = 0
    CATransaction.flush()
    await mainRunLoopSleeps(times: 2)

    #expect(showsTextOnScreen(distant.surface))
}

@MainActor
@Test("A view that moves off screen keeps its text only while an animation moves it")
func movedViewDropsItsTextAfterTheAnimation() async throws {
    let distant = try await DistantCell(adjustsScroll: false)
    let below = distant.window.bounds.height * 2
    await distant.moveCell(to: 0)
    let shown = drawnFrames(of: distant.surface)
    await distant.moveCell(to: below, isAnimated: true)
    let shownDuringAnimation = drawnFrames(of: distant.surface)
    await distant.endAnimation()
    let shownAfterAnimation = drawnFrames(of: distant.surface)
    await distant.moveCell(to: 0)
    await distant.moveCell(to: below)

    #expect(!shown.isEmpty)
    #expect(shown.isSubset(of: shownDuringAnimation))
    #expect(shownAfterAnimation.isEmpty)
    #expect(drawnFrames(of: distant.surface).isEmpty)
}

@MainActor
@Test("An animated move keeps the text on screen and shows the text at its end when it ends")
func animatedMoveKeepsTheTextOnScreen() async throws {
    let distant = try await DistantCell(adjustsScroll: false)
    await distant.moveCell(to: 0)
    let visible = distant.window.convert(distant.window.bounds, to: distant.surface)
    let shown = drawnFrames(of: distant.surface).filter { $0.intersects(visible) }
    await distant.moveCell(to: -2_500, isAnimated: true)
    let shownDuringAnimation = drawnFrames(of: distant.surface)
    await distant.endAnimation()

    #expect(!shown.isEmpty)
    #expect(shown.isSubset(of: shownDuringAnimation))
    #expect(showsTextOnScreen(distant.surface))
    #expect(!shown.isSubset(of: drawnFrames(of: distant.surface)))
}

@MainActor
@Test("A row that slides off the screen sideways keeps its text until it is gone")
func rowThatSlidesOffTheScreenKeepsItsText() async throws {
    let distant = try await DistantCell(adjustsScroll: false)
    await distant.moveCell(to: 0)
    let shown = drawnFrames(of: distant.surface)
    await distant.moveCell(to: 0, left: distant.window.bounds.width, isAnimated: true)

    #expect(!shown.isEmpty)
    #expect(shown.isSubset(of: drawnFrames(of: distant.surface)))
}

@MainActor
@Test(
    "A scroll view that an animation makes shorter keeps its text until the animation ends",
    arguments: [true, false]
)
func shorterScrollViewKeepsItsTextUntilTheAnimationEnds(adjustsScroll: Bool) async throws {
    let distant = try await DistantCell(adjustsScroll: adjustsScroll)
    let height = distant.scrollView.frame.height
    distant.scrollView.contentSize.height = distant.cell.frame.height
    await distant.moveCell(to: 0)
    let shown = drawnFrames(of: distant.surface)
    await distant.resizeScrollView(to: height / 4)
    distant.surface.setNeedsLayout()
    CATransaction.flush()
    let shownDuringAnimation = drawnFrames(of: distant.surface)
    let visibleHeight = distant.document.layout.visibleHeight
    await distant.endAnimation()

    #expect(!shown.isEmpty)
    #expect(shown.isSubset(of: shownDuringAnimation))
    #expect(abs(visibleHeight - height / 4) < 1)
    #expect(!shown.isSubset(of: drawnFrames(of: distant.surface)))
}

@MainActor
@Test("A scroll view that shrinks again before it has finished growing keeps its text")
func scrollViewThatShrinksWhileItGrowsKeepsItsText() async throws {
    let distant = try await DistantCell(adjustsScroll: true)
    let height = distant.scrollView.frame.height
    distant.scrollView.contentSize.height = distant.cell.frame.height
    distant.scrollView.frame.size.height = height / 4
    await distant.moveCell(to: 0)
    await distant.resizeScrollView(to: height)
    await distant.resizeScrollView(to: height / 4)

    #expect(showsTextOnScreen(distant.surface))
}

@MainActor
@Test(
    "A scroll view that jumps while an animation makes it shorter shows the text at the new place"
)
func shorterScrollViewShowsTheTextItJumpsTo() async throws {
    let distant = try await DistantCell(adjustsScroll: true)
    distant.scrollView.contentSize.height = distant.cell.frame.height
    await distant.moveCell(to: 0)
    await distant.resizeScrollView(to: distant.scrollView.frame.height / 4)
    distant.scrollView.contentOffset.y = 3_000
    CATransaction.flush()

    #expect(showsTextOnScreen(distant.surface))
}

@MainActor
@Test("A jump while an animation makes the scroll view shorter lays out all the text on screen")
func shorterScrollViewLaysOutTheTextItJumpsTo() async throws {
    let distant = try await DistantCell(adjustsScroll: false)
    let jobs = HeldJobs()
    let document = TestDocument((0..<200).map { .paragraph([.text("Line \($0)")]) })
    let layout = makePendingLayout(document, jobs: jobs)
    layout.synchronousBudget = .zero
    distant.surface.layout = layout
    distant.surface.frame.size.height = layout.height
    distant.scrollView.contentSize.height = layout.height
    await distant.moveCell(to: 0)
    let height = distant.scrollView.frame.height
    await distant.resizeScrollView(to: height / 4)
    distant.scrollView.contentOffset.y = 3_000
    CATransaction.flush()

    let top = distant.surface.convert(CGPoint.zero, from: distant.window).y
    #expect(!layout.needsLayout(in: top..<top + height))
    #expect(showsTextOnScreen(distant.surface))
}

@MainActor
@Test("A row that moves into the part that an animation has yet to cover shows its text there")
func rowMovingIntoAShrinkingScrollViewShowsItsText() async throws {
    let distant = try await DistantCell(adjustsScroll: false)
    let height = distant.scrollView.frame.height
    await distant.moveCell(to: 3 * height)
    await distant.resizeScrollView(to: height / 4)
    await distant.moveCell(to: height / 2)

    #expect(!drawnFrames(of: distant.surface).isEmpty)
    #expect(showsTextOnScreen(distant.surface))
}

@MainActor
@Test("A cell that still slides away keeps its text when the scroll view has its new size")
func slidingCellKeepsItsTextWhenTheScrollViewIsResized() async throws {
    let distant = try await DistantCell(adjustsScroll: true)
    distant.scrollView.contentSize.height = distant.cell.frame.height
    await distant.moveCell(to: 0)
    let shown = drawnFrames(of: distant.surface)
    await distant.resizeScrollView(to: distant.scrollView.frame.height / 4)
    await distant.moveCell(to: -3_000, isAnimated: true)
    distant.scrollView.layer.removeAllAnimations()
    CATransaction.flush()
    await mainRunLoopSleeps(times: 2)

    #expect(!shown.isEmpty)
    #expect(shown.isSubset(of: drawnFrames(of: distant.surface)))
}

@MainActor
@Test("A scroll view that an animation makes shorter and wider shows the text around the reader")
func widerScrollViewShowsTheTextAroundTheReader() async throws {
    let paragraph = String(repeating: "The gauge was clean at the visit. ", count: 10)
    let distant = try await DistantCell(adjustsScroll: true, name: paragraph)
    distant.scrollView.contentSize.height = distant.cell.frame.height
    await distant.moveCell(to: 0)
    distant.scrollView.contentOffset.y = 3_000
    CATransaction.flush()
    await distant.resizeScrollView(to: distant.scrollView.frame.height / 4)
    distant.surface.frame.size.width *= 2
    distant.surface.layoutIfNeeded()
    await distant.document.layout.waitForLayout()
    distant.surface.frame.size.height = distant.surface.intrinsicContentSize.height
    CATransaction.flush()

    #expect(distant.scrollView.contentOffset.y < 2_000)
    #expect(showsTextOnScreen(distant.surface))
}

@MainActor
@Test("A view that moves while its page slides in shows its text before the page stops")
func movedViewShowsItsTextInASlidingPage() async throws {
    let distant = try await DistantCell(adjustsScroll: false)
    let slide = CABasicAnimation(keyPath: "position.x")
    slide.byValue = LayoutSample.width
    slide.duration = 60
    distant.scrollView.layer.add(slide, forKey: "slide")
    await distant.moveCell(to: 0)

    #expect(showsTextOnScreen(distant.surface))
}

@MainActor
@Test(
    "A document that moves above the screen from it or from below keeps the reader's place",
    arguments: [0.0, 1_500.0]
)
func documentThatMovedAboveTheScreenKeepsThePlace(distanceBelowTop: CGFloat) async throws {
    let distant = try await DistantCell(adjustsScroll: true)
    let height = distant.cell.frame.height
    distant.scrollView.contentSize.height = height + 3_000
    distant.scrollView.contentOffset.y = height + 500
    await distant.moveCell(to: height + 500 + distanceBelowTop)
    await distant.moveCell(to: 0)
    let offset = distant.scrollView.contentOffset.y

    let longerText = text("Line", lineCount: 210)
    distant.document.update(text: longerText, isComplete: true)
    await distant.document.layout.waitForLayout()
    distant.cell.frame.size.height = distant.document.layout.height
    distant.surface.frame.size.height = distant.surface.intrinsicContentSize.height
    distant.surface.layoutIfNeeded()

    let growth = distant.document.layout.height - height
    #expect(growth > 0)
    #expect(abs(distant.scrollView.contentOffset.y - offset - growth) < 1)
}

/// The texts of the rows of a ``StackOfRows``, in order.
@MainActor
@Observable
private final class Rows {
    var texts: [String] = []
}

private struct StackOfRows: View {
    let rows: Rows

    var body: some View {
        ScrollView {
            VStack {
                ForEach(rows.texts, id: \.self) { Markdown($0) }
            }
        }
    }
}

/// Texts that are each taller than the window.
private let rowTexts = (1...5).map { text("Row \($0) line", lineCount: 60 + $0 * 5) }

/// Reverses the order of five rows in a scroll view and checks that each shows its text.
@MainActor
private func expectReversedRowsShowTheirText(
    in window: UIWindow,
    reverse: () -> Void
) async throws {
    window.isHidden = false
    window.layoutIfNeeded()
    let surfaces = surfaces(in: window)
    #expect(surfaces.count == rowTexts.count)
    for surface in surfaces {
        await surface.layout?.waitForLayout()
    }
    await mainRunLoopSleeps(times: 5)

    reverse()
    await mainRunLoopSleeps(times: 5)

    for surface in surfaces {
        #expect(showsTextOnScreen(surface))
    }
}

@MainActor
@Test("Rows of a SwiftUI stack that change places show their text", arguments: [true, false])
func reorderedSwiftUIRowsShowTheirText(adjustsScroll: Bool) async throws {
    let window = try makeWindow()
    let rows = Rows()
    rows.texts = rowTexts
    window.rootViewController = UIHostingController(
        rootView: StackOfRows(rows: rows)
            .markdownScrollAdjustment(adjustsScroll ? .automatic : .never)
    )
    try await expectReversedRowsShowTheirText(in: window) {
        rows.texts.reverse()
    }
}

@MainActor
@Test("Rows of a UIKit stack view that change places show their text", arguments: [true, false])
func reorderedStackViewRowsShowTheirText(adjustsScroll: Bool) async throws {
    let window = try makeWindow()
    let controllers = rowTexts.map {
        UIHostingController(
            rootView: Markdown($0).markdownScrollAdjustment(adjustsScroll ? .automatic : .never)
        )
    }
    for controller in controllers {
        controller.sizingOptions = .intrinsicContentSize
    }
    let stack = UIStackView(arrangedSubviews: controllers.map(\.view))
    stack.axis = .vertical
    stack.translatesAutoresizingMaskIntoConstraints = false
    let scrollView = UIScrollView(frame: window.bounds)
    scrollView.addSubview(stack)
    window.addSubview(scrollView)
    let content = scrollView.contentLayoutGuide
    NSLayoutConstraint.activate([
        stack.topAnchor.constraint(equalTo: content.topAnchor),
        stack.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        stack.leadingAnchor.constraint(equalTo: content.leadingAnchor),
        stack.trailingAnchor.constraint(equalTo: content.trailingAnchor),
        stack.widthAnchor.constraint(equalTo: scrollView.frameLayoutGuide.widthAnchor),
    ])
    try await expectReversedRowsShowTheirText(in: window) {
        for controller in controllers {
            stack.insertArrangedSubview(controller.view, at: 0)
        }
    }
}

@MainActor
@Test(
    "A cell that takes the height of a long list in steps shows its text",
    arguments: [true, false]
)
func resizedCellShowsItsText(adjustsScroll: Bool) async throws {
    let items = (1...200).map {
        "- Item \($0). The gauge was **clean** at the visit and needed no repair."
    }
    let window = try makeWindow()
    let collectionView = UICollectionView(
        frame: window.bounds,
        collectionViewLayout: UICollectionViewCompositionalLayout.list(
            using: UICollectionLayoutListConfiguration(appearance: .plain)
        )
    )
    let cell = UICollectionView.CellRegistration<UICollectionViewCell, String> { cell, _, text in
        cell.contentConfiguration = UIHostingConfiguration {
            Markdown(text).markdownScrollAdjustment(adjustsScroll ? .automatic : .never)
        }
    }
    let source = UICollectionViewDiffableDataSource<Int, String>(collectionView: collectionView) {
        $0.dequeueConfiguredReusableCell(using: cell, for: $1, item: $2)
    }
    window.addSubview(collectionView)
    window.isHidden = false
    var snapshot = NSDiffableDataSourceSnapshot<Int, String>()
    snapshot.appendSections([0])
    snapshot.appendItems([items.joined(separator: "\n")])
    await source.apply(snapshot, animatingDifferences: false)
    window.layoutIfNeeded()
    let surface = try #require(surfaces(in: collectionView).first)
    await surface.layout?.waitForLayout()

    await mainRunLoopSleeps(times: 5)

    #expect(showsTextOnScreen(surface))
}
