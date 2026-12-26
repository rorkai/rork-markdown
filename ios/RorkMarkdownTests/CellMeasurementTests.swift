import Testing
import UIKit

@testable import RorkMarkdown

/// Counts how often something asks the cell to measure its content again.
private final class MeasuredCell: UICollectionViewCell {
    private(set) var measurements = 0

    override func invalidateIntrinsicContentSize() {
        measurements += 1
        super.invalidateIntrinsicContentSize()
    }
}

/// A reply in a cell on screen that lays out only the text in its view and estimates the rest.
///
/// A layout pass of a taller view therefore changes the height of the reply.
@MainActor
private final class EstimatedReplyInACell {
    let cell = MeasuredCell(frame: CGRect(x: 0, y: 0, width: 320, height: 800))
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 320, height: 100))
    /// Holds the work of the next frame.
    let frames = Frames()
    private let document: ReplyDocument
    private let window: UIWindow

    init() throws {
        window = try makeWindow()
        document = ReplyDocument(
            width: 320,
            style: TextSize.standard.style,
            schedule: HeldJobs().schedule,
            nextFrame: { [frames] in frames.schedule($0) }
        )
        document.layout.synchronousBudget = .zero
        let paragraph = "The gauge was clean at the visit, and the water stood far below its mark."
        document.update(
            text: Array(repeating: paragraph, count: 40).joined(separator: "\n\n"),
            isComplete: true
        )
        surface.reply = document.layout
        cell.contentView.addSubview(surface)
        window.addSubview(cell)
        window.isHidden = false
        surface.layoutIfNeeded()
        frames.run()
    }

    /// Lays out more of the reply.
    ///
    /// - Returns: Whether that changed the height of the reply.
    func show(height: CGFloat) -> Bool {
        let earlier = surface.intrinsicContentSize.height
        surface.frame.size.height = height
        surface.layoutIfNeeded()
        return surface.intrinsicContentSize.height != earlier
    }
}

@MainActor
@Test("A cell measures its reply once more at the next frame if layout passes changed its height")
func cellMeasuresAHeightThatALayoutPassChanged() throws {
    let row = try EstimatedReplyInACell()
    let earlier = row.cell.measurements

    #expect(row.show(height: 300))
    #expect(row.show(height: 600))
    #expect(row.cell.measurements == earlier)
    row.frames.run()
    #expect(row.cell.measurements == earlier + 1)

    #expect(!row.show(height: 599))
    row.frames.run()
    #expect(row.cell.measurements == earlier + 1)
}

@MainActor
@Test("Only the cell that holds a reply at the next frame measures it again")
func onlyTheCellThatHoldsTheReplyMeasuresIt() throws {
    let row = try EstimatedReplyInACell()
    let other = MeasuredCell(frame: row.cell.frame)
    row.cell.superview?.addSubview(other)
    let earlier = (row.cell.measurements, other.measurements)

    #expect(row.show(height: 300))
    other.contentView.addSubview(row.surface)
    #expect(row.show(height: 600))
    row.frames.run()
    #expect(row.cell.measurements == earlier.0)
    #expect(other.measurements == earlier.1 + 1)
}

/// A cell that is as tall as the reply in it.
private final class ReplyCell: UICollectionViewCell {
    let surface = MarkdownSurfaceView(frame: .zero)

    override init(frame: CGRect) {
        super.init(frame: frame)
        surface.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(surface)
        NSLayoutConstraint.activate([
            surface.topAnchor.constraint(equalTo: contentView.topAnchor),
            surface.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            surface.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            surface.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ReplyCell is created in code only.")
    }
}

@MainActor
@Test("A row measured at an estimated height gets the exact height once its view is on screen")
func rowMeasuredAtAnEstimateGetsTheExactHeight() async throws {
    let window = try makeWindow()
    let frames = Frames()
    let jobs = HeldJobs()
    let reply = ReplyDocument(
        width: 320,
        style: TextSize.standard.style,
        schedule: { [jobs] in jobs.schedule($0) },
        nextFrame: { [frames] in frames.schedule($0) }
    )
    reply.layout.synchronousBudget = .zero
    let paragraph = "The gauge was clean at the visit, and the water stood far below its mark."
    reply.update(
        text: Array(repeating: paragraph, count: 6).joined(separator: "\n\n"),
        isComplete: true
    )
    let list = UICollectionView(
        frame: CGRect(x: 0, y: 100, width: 320, height: 640),
        collectionViewLayout: UICollectionViewCompositionalLayout.list(
            using: .init(appearance: .plain)
        )
    )
    let cell = UICollectionView.CellRegistration<ReplyCell, Int> { cell, _, _ in
        cell.surface.reply = reply.layout
    }
    let source = UICollectionViewDiffableDataSource<Int, Int>(collectionView: list) {
        $0.dequeueConfiguredReusableCell(using: cell, for: $1, item: $2)
    }
    var rows = NSDiffableDataSourceSnapshot<Int, Int>()
    rows.appendSections([0])
    rows.appendItems([0])
    await source.apply(rows, animatingDifferences: false)
    list.layoutIfNeeded()
    let row = IndexPath(item: 0, section: 0)
    let measured = try #require(list.cellForItem(at: row)).frame.height
    jobs.isHolding = false
    jobs.startNext()
    await reply.layout.laidOut()
    try #require(abs(measured - reply.layout.height) > 10)

    window.addSubview(list)
    window.isHidden = false
    window.layoutIfNeeded()
    frames.run()
    window.layoutIfNeeded()

    let newView = MarkdownSurfaceView(frame: .zero)
    newView.reply = reply.layout
    let shown = try #require(list.cellForItem(at: row)).frame.height
    #expect(abs(shown - newView.intrinsicContentSize.height) < 1)
}
