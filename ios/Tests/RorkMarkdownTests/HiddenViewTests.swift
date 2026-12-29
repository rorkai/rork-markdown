import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

/// The tests of views that UIKit or an app hides while the reader scrolls.
///
/// They run one at a time, because the view that holds a selection is one for the whole process.
@Suite(.serialized)
@MainActor
struct HiddenViewTests {
    /// The app hides the view itself, the view around it, or the one around that.
    ///
    /// It shows the view again in the frame of the scroll or in the one after it.
    @Test(
        "A hidden view off screen takes no layout pass for a scroll and shows its text once it is back",
        arguments: [0, 1, 2]
    )
    func hiddenViewWaitsUntilItShows(depth: Int) async throws {
        let list = try await NoteList()
        let surface = try #require(list.firstSurface)
        let views = Array(sequence(first: surface as UIView, next: \.superview).prefix(3))
        let hidden = views[depth]
        for showsWithScroll in [true, false] {
            hidden.isHidden = true
            list.scroll(to: 6_000)
            #expect(!list.asksForLayoutPass(of: surface))

            hidden.isHidden = !showsWithScroll
            list.scroll(to: 40, frames: 1)
            hidden.isHidden = false
            CATransaction.flush()
            #expect(list.firstRowShowsItsText)
        }
    }

    @Test("A hidden view measures the text that its document gets")
    func hiddenViewMeasuresNewText() async throws {
        let list = try await NoteList()
        let view = try #require(list.firstMarkdownView)
        list.scroll(to: 6_000)
        view.isHidden = true
        view.document?.append(NoteList.text)
        await list.firstSurface?.layout?.waitForLayout()
        let other = MarkdownDocument(NoteList.text + NoteList.text)
        await other.prepareForDisplay(
            width: view.bounds.width,
            configuration: view.configuration,
            compatibleWith: view.traitCollection
        )
        let size = CGSize(width: view.bounds.width, height: 100)
        let fitted = view.systemLayoutSizeFitting(
            size,
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        )
        #expect(abs(view.sizeThatFits(size).height - other.height) < 1)
        #expect(fitted == view.sizeThatFits(size))
    }

    @Test(
        "A cell that comes back with the same document shows its text in that frame",
        arguments: [false, true]
    )
    func cellThatComesBackShowsItsText(prefetchesCells: Bool) async throws {
        let list = try await NoteList(prefetchesCells: prefetchesCells)
        let surface = try #require(list.firstSurface)
        for _ in 0..<3 {
            list.scroll(to: 6_000)
            #expect(!list.asksForLayoutPass(of: surface))
            list.scroll(to: 40, frames: 1)
            #expect(list.firstRowShowsItsText)
        }
    }

    @Test("A cell that comes back keeps its selection, its elements of VoiceOver and its menu")
    func cellThatComesBackKeepsItsState() async throws {
        let list = try await NoteList()
        let surface = try #require(list.firstSurface)
        surface.allowsTextSelection = true
        let end = try #require(surface.position(from: surface.beginningOfDocument, offset: 5))
        surface.selectedTextRange = surface.textRange(from: surface.beginningOfDocument, to: end)
        let menu = try HeldLink(in: surface)
        let selected = list.state(of: surface)
        let elements = list.elements(of: surface)
        let preview = try #require(menu.preview())

        list.scroll(to: 6_000)
        list.scroll(to: 0)

        #expect(list.firstSurface === surface)
        #expect(list.state(of: surface) == selected)
        #expect(!elements.isEmpty)
        #expect(list.elements(of: surface).elementsEqual(elements, by: ===))
        #expect(menu.belongs(to: surface))
        #expect(menu.preview()?.target.center == preview.target.center)
    }
}

/// The menu of the first link of a view while the reader holds the link.
@MainActor
private struct HeldLink {
    private let interaction: UIContextMenuInteraction
    private let menu: LinkMenu
    private let configuration: UIContextMenuConfiguration

    /// Opens the menu.
    init(in surface: MarkdownSurfaceView) throws {
        let link = try #require(surface.layout?.allFragments().first?.layout.links.first)
        let line = try #require(link.frames.first)
        let point = CGPoint(x: line.midX, y: line.midY)
        _ = surface.hitTest(point, with: nil)
        let interactions = surface.interactions.compactMap { $0 as? UIContextMenuInteraction }
        interaction = try #require(interactions.first { $0.delegate is LinkMenu })
        menu = try #require(interaction.delegate as? LinkMenu)
        configuration = try #require(
            menu.contextMenuInteraction(interaction, configurationForMenuAtLocation: point)
        )
    }

    /// Returns whether a view still opens this menu.
    func belongs(to surface: MarkdownSurfaceView) -> Bool {
        interaction.view === surface && interaction.delegate === menu
    }

    /// Returns the preview that the menu goes back to when it closes.
    func preview() -> UITargetedPreview? {
        menu.contextMenuInteraction(
            interaction,
            configuration: configuration,
            dismissalPreviewForItemWithIdentifier: configuration.identifier
        )
    }
}

/// A collection view with a document in its first row, a short one far below it, and plain rows.
///
/// Only the first row uses its kind of cell, so UIKit hides the cell when the row leaves the screen and
/// gives it to the row again.
@MainActor
private final class NoteList {
    static let text =
        "See the [plan](https://example.com/plan) first.\n\n"
        + (0..<60).map { "Step \($0)" }.joined(separator: "\n\n") + "\n\n"

    /// What a reader finds in a view again after its row was off screen.
    struct State: Equatable {
        let selectedText: String?
        let selectionFrames: [CGRect]
        let labels: [String?]
        let elementFrames: [CGRect]
    }

    /// The row of the short document, which is on screen at the content offset 6,000.
    private static let shortRow = 90

    private let window: UIWindow
    private let view: UICollectionView
    private let source: UICollectionViewDiffableDataSource<Int, Int>

    /// Creates the list with the exact height of its long document, because in the test runner a
    /// collection view measures its cells again only twice.
    init(prefetchesCells: Bool = false) async throws {
        let document = MarkdownDocument(Self.text)
        window = try makeWindow()
        await document.prepareForDisplay(
            width: window.bounds.width,
            configuration: MarkdownView().configuration,
            compatibleWith: window.traitCollection
        )
        view = UICollectionView(
            frame: window.bounds,
            collectionViewLayout: UICollectionViewCompositionalLayout.list(
                using: UICollectionLayoutListConfiguration(appearance: .plain)
            )
        )
        view.contentInsetAdjustmentBehavior = .never
        view.isPrefetchingEnabled = prefetchesCells
        let note = UICollectionView.CellRegistration<NoteCell, Int> { cell, _, _ in
            cell.markdownView.document = document
        }
        let row = UICollectionView.CellRegistration<UICollectionViewListCell, Int> { cell, _, row in
            guard row != Self.shortRow else {
                cell.contentConfiguration = UIHostingConfiguration { Markdown("A short note") }
                return
            }
            var content = cell.defaultContentConfiguration()
            content.text = "Row \(row)"
            cell.contentConfiguration = content
        }
        source = UICollectionViewDiffableDataSource(collectionView: view) { view, indexPath, item in
            item == 0
                ? view.dequeueConfiguredReusableCell(using: note, for: indexPath, item: item)
                : view.dequeueConfiguredReusableCell(using: row, for: indexPath, item: item)
        }
        window.addSubview(view)
        window.isHidden = false
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<200))
        await source.apply(snapshot, animatingDifferences: false)
        for _ in 0..<300 where !isReady {
            window.layoutIfNeeded()
            await firstSurface?.layout?.waitForLayout()
            CATransaction.flush()
            await showFrames(1)
        }
        try #require(isReady)
    }

    /// Whether the first row is on screen and shows all text of its visible part.
    var firstRowShowsItsText: Bool {
        let cell = view.cellForItem(at: IndexPath(item: 0, section: 0))
        guard let surface = cell.flatMap({ surfaces(in: $0).first }), let layout = surface.layout
        else {
            return false
        }
        let visible = view.convert(view.bounds, to: surface).intersection(surface.bounds)
        return !layout.fragments(in: visible).isEmpty && showsTextOnScreen(surface)
    }

    /// Whether the first row shows its text and has the exact height of its document.
    private var isReady: Bool {
        guard let surface = firstSurface, surface.layout?.isHeightEstimated == false else {
            return false
        }
        return surface.bounds.height == surface.intrinsicContentSize.height
            && firstRowShowsItsText
    }

    var firstMarkdownView: MarkdownView? {
        cell?.markdownView
    }

    var firstSurface: MarkdownSurfaceView? {
        cell.flatMap { surfaces(in: $0).first }
    }

    private var cell: NoteCell? {
        view.subviews.lazy.compactMap { $0 as? NoteCell }.first
    }

    /// Scrolls to a content offset in a number of frames.
    func scroll(to offset: CGFloat, frames: Int = 10) {
        let start = view.contentOffset.y
        for frame in 1...frames {
            view.contentOffset.y = start + (offset - start) * CGFloat(frame) / CGFloat(frames)
            CATransaction.flush()
        }
    }

    /// Returns whether a scroll by a point makes a view ask for a layout pass.
    func asksForLayoutPass(of surface: MarkdownSurfaceView) -> Bool {
        view.contentOffset.y += 1
        return surface.layer.needsLayout()
    }

    func elements(of surface: MarkdownSurfaceView) -> [UIAccessibilityElement] {
        (surface.accessibilityElements ?? []).compactMap { $0 as? UIAccessibilityElement }
    }

    func state(of surface: MarkdownSurfaceView) -> State {
        let elements = elements(of: surface)
        return State(
            selectedText: surface.selectedTextRange.flatMap(surface.text(in:)),
            selectionFrames: surface.selectedTextRange.map {
                surface.selectionRects(for: $0).map(\.rect)
            } ?? [],
            labels: elements.map(\.accessibilityLabel),
            elementFrames: elements.map(\.accessibilityFrame)
        )
    }
}

/// A cell that sizes itself by its Markdown view, as in the guide for UIKit.
///
/// It has no safe area, because a view under the status bar does not compare its height with its row.
private final class NoteCell: UICollectionViewCell {
    let markdownView = MarkdownView()

    override var safeAreaInsets: UIEdgeInsets { .zero }

    override init(frame: CGRect) {
        super.init(frame: frame)
        markdownView.frame = contentView.bounds
        markdownView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        contentView.addSubview(markdownView)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("The cell is created in code only.")
    }

    override func preferredLayoutAttributesFitting(
        _ layoutAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutAttributes {
        layoutAttributes.size.height = markdownView.sizeThatFits(layoutAttributes.size).height
        return layoutAttributes
    }
}
