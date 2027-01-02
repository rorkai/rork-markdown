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

/// A document in a cell on screen that lays out only the text in its view and estimates the rest.
///
/// A layout pass of a taller view therefore changes the height of the document.
@MainActor
private final class EstimatedDocumentInACell {
    let cell = MeasuredCell(frame: CGRect(x: 0, y: 0, width: 320, height: 800))
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 320, height: 100))
    /// Holds the work of the next frame.
    let frames = Frames()
    private let document: DocumentStorage
    private let window: UIWindow

    init() throws {
        window = try makeWindow()
        document = DocumentStorage(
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
        surface.layout = document.layout
        cell.contentView.addSubview(surface)
        window.addSubview(cell)
        window.isHidden = false
        surface.layoutIfNeeded()
        frames.run()
    }

    /// Replaces the text of the document without a layout pass.
    func setText(_ text: String) {
        document.update(text: text, isComplete: true)
    }

    /// Lays out more of the document.
    ///
    /// - Returns: Whether that changed the height of the document.
    func show(height: CGFloat) -> Bool {
        let earlier = surface.intrinsicContentSize.height
        surface.frame.size.height = height
        surface.layoutIfNeeded()
        return surface.intrinsicContentSize.height != earlier
    }
}

@MainActor
@Test(
    "A cell measures each height that a layout pass gives its document, and once more at the next frame"
)
func cellMeasuresAHeightThatALayoutPassChanged() throws {
    let row = try EstimatedDocumentInACell()
    let earlier = row.cell.measurements

    #expect(row.show(height: 300))
    #expect(row.show(height: 600))
    #expect(row.cell.measurements == earlier + 2)
    row.frames.run()
    #expect(row.cell.measurements == earlier + 3)

    #expect(!row.show(height: 599))
    row.frames.run()
    #expect(row.cell.measurements == earlier + 3)
}

@MainActor
@Test(
    "A cell measures its document again each time new text ends at the old height after an estimate"
)
func cellMeasuresAHeightThatReturnedToItsOldValue() throws {
    let row = try EstimatedDocumentInACell()
    let paragraphs = ["It is still a little ill, if its till is filled.", "The gauge was clean."]
    let texts = paragraphs.map { Array(repeating: $0, count: 5).joined(separator: "\n\n") }
    row.setText(texts[1])
    _ = row.show(height: 300)
    row.frames.run()
    let height = row.surface.intrinsicContentSize.height

    for number in 0..<12 {
        row.setText(texts[number % 2])
        try #require(row.surface.intrinsicContentSize.height != height)
        #expect(row.show(height: 300))
        try #require(row.surface.intrinsicContentSize.height == height)
        let earlier = row.cell.measurements
        row.frames.run()
        #expect(row.cell.measurements == earlier + 1)
    }
}

@MainActor
@Test("Only the cell that holds a document at the next frame measures it again")
func onlyTheCellThatHoldsTheDocumentMeasuresIt() throws {
    let row = try EstimatedDocumentInACell()
    let other = MeasuredCell(frame: row.cell.frame)
    row.cell.superview?.addSubview(other)

    #expect(row.show(height: 300))
    other.contentView.addSubview(row.surface)
    #expect(row.show(height: 600))
    let earlier = (row.cell.measurements, other.measurements)
    row.frames.run()
    #expect(row.cell.measurements == earlier.0)
    #expect(other.measurements == earlier.1 + 1)
}

/// A cell that is as tall as the document in it.
private final class DocumentCell: UICollectionViewListCell {
    let surface = MarkdownSurfaceView(frame: .zero)
    /// Whether the cell drops each request to measure its content again.
    ///
    /// A list does that once it has measured its cells again twice since the last commit (iOS 26.5
    /// and 27.2 simulators, 2026-12-26). If the cell tries another width, it still does so, as in a
    /// list that measures its cells but gives them another height.
    var ignoresRequests = false
    /// The points that the cell adds to the height of the document in its preferred attributes.
    var extraHeight: CGFloat = 0
    /// Whether the cell lays its document out at another width after it has measured its content.
    var triesAnotherWidth = false
    /// Whether the cell lays the document out at its own width again before the measurement ends.
    var restoresWidthAtOnce = true
    private(set) var requests = 0
    /// The requests after which UIKit animates the new height.
    private(set) var animatedRequests = 0
    private(set) var measurements = 0

    override func preferredLayoutAttributesFitting(
        _ layoutAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutAttributes {
        measurements += 1
        let attributes = super.preferredLayoutAttributesFitting(layoutAttributes)
        attributes.size.height += extraHeight
        if triesAnotherWidth {
            layoutAtAnotherWidth()
        }
        return attributes
    }

    private func layoutAtAnotherWidth() {
        contentView.bounds.size.width = bounds.width / 2
        contentView.layoutIfNeeded()
        contentView.bounds.size.width = bounds.width
        if restoresWidthAtOnce {
            contentView.layoutIfNeeded()
        }
    }

    override func invalidateIntrinsicContentSize() {
        requests += 1
        animatedRequests += UIView.areAnimationsEnabled ? 1 : 0
        if !ignoresRequests {
            super.invalidateIntrinsicContentSize()
        } else if triesAnotherWidth {
            layoutAtAnotherWidth()
        }
    }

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
        fatalError("DocumentCell is created in code only.")
    }
}

/// A list with a document that has estimated heights, in its only row or in its header.
@MainActor
private final class DocumentInAList {
    let list: UICollectionView
    /// Holds the work of the next frame.
    let frames = Frames()
    private let jobs = HeldJobs()
    private let storage: DocumentStorage
    private let window: UIWindow
    private let source: UICollectionViewDiffableDataSource<Int, Int>
    private let isInHeader: Bool

    init(inHeader isInHeader: Bool = false) async throws {
        self.isInHeader = isInHeader
        var configuration = UICollectionLayoutListConfiguration(appearance: .plain)
        configuration.headerMode = isInHeader ? .supplementary : .none
        list = UICollectionView(
            frame: CGRect(x: 0, y: 100, width: 320, height: 640),
            collectionViewLayout: UICollectionViewCompositionalLayout.list(using: configuration)
        )
        window = try makeWindow()
        storage = DocumentStorage(
            width: 320,
            style: TextSize.standard.style,
            schedule: { [jobs] in jobs.schedule($0) },
            nextFrame: { [frames] in frames.schedule($0) }
        )
        let layout = storage.layout
        layout.synchronousBudget = .zero
        let paragraph = "The gauge was clean at the visit, and the water stood far below its mark."
        storage.update(
            text: Array(repeating: paragraph, count: 40).joined(separator: "\n\n"),
            isComplete: true
        )
        let registration = UICollectionView.CellRegistration<DocumentCell, Int> { cell, _, _ in
            cell.surface.layout = isInHeader ? nil : layout
        }
        let header = UICollectionView.SupplementaryRegistration<DocumentCell>(
            elementKind: UICollectionView.elementKindSectionHeader
        ) { cell, _, _ in
            cell.surface.layout = layout
        }
        source = UICollectionViewDiffableDataSource(collectionView: list) {
            $0.dequeueConfiguredReusableCell(using: registration, for: $1, item: $2)
        }
        source.supplementaryViewProvider = { list, _, path in
            list.dequeueConfiguredReusableSupplementary(using: header, for: path)
        }
        var rows = NSDiffableDataSourceSnapshot<Int, Int>()
        rows.appendSections([0])
        rows.appendItems([0])
        await source.apply(rows, animatingDifferences: false)
        list.layoutIfNeeded()
    }

    /// The points that the cell is taller than its document, or shorter if the number is negative.
    var extraHeight: CGFloat {
        get throws {
            try cell.frame.height - ceil(storage.layout.height)
        }
    }

    var cell: DocumentCell {
        get throws {
            let kind = UICollectionView.elementKindSectionHeader
            let view =
                isInHeader
                ? list.visibleSupplementaryViews(ofKind: kind).first
                : list.cellForItem(at: IndexPath(item: 0, section: 0))
            return try #require(view as? DocumentCell)
        }
    }

    /// Puts the list on screen and runs the first frames.
    func comeOnScreen() {
        window.addSubview(list)
        window.isHidden = false
        window.layoutIfNeeded()
        showFrames()
    }

    /// Adds a paragraph to the document and lays the list out, without the work of the next frame.
    func grow() async {
        let text = storage.text + "\n\nThe gauge was clean at the visit."
        storage.update(text: text, isComplete: true)
        await storage.layout.waitForLayout()
        window.layoutIfNeeded()
    }

    /// Gives the document its exact height at once and lays the list out, without the work of the next
    /// frame.
    func layoutAtOnce() {
        storage.layout.ensureLayout(in: 0..<storage.layout.height)
        window.layoutIfNeeded()
    }

    /// Gives the document its exact height.
    func layoutRest() async {
        jobs.isHolding = false
        jobs.startNext()
        await storage.layout.waitForLayout()
    }

    /// Runs the work of the next frame and lays the list out.
    func showFrame() {
        frames.run()
        window.layoutIfNeeded()
    }

    /// Shows frames until no work waits for the next one, which takes less than 20 frames.
    func showFrames() {
        for _ in 0..<20 where frames.scheduled > 0 {
            showFrame()
        }
        #expect(frames.scheduled == 0)
    }
}

@MainActor
@Test("A row measured at an estimated height gets the exact height once its view is on screen")
func rowMeasuredAtAnEstimateGetsTheExactHeight() async throws {
    let row = try await DocumentInAList()
    await row.layoutRest()
    try #require(abs(row.extraHeight) > 10)

    row.comeOnScreen()
    #expect(abs(try row.extraHeight) < 1)
}

@MainActor
@Test("A row on screen gets the exact height that its document takes between two layout passes")
func rowOnScreenGetsALaterExactHeight() async throws {
    let row = try await DocumentInAList()
    row.comeOnScreen()
    let estimate = try row.cell.frame.height
    await row.layoutRest()
    row.showFrame()
    row.showFrames()
    #expect(abs(try row.cell.frame.height - estimate) > 10)
    #expect(abs(try row.extraHeight) < 1)
}

@MainActor
@Test("A header that is a list cell gets the exact height of its document")
func headerOfAListCellGetsTheExactHeight() async throws {
    let header = try await DocumentInAList(inHeader: true)
    await header.layoutRest()
    try #require(abs(header.extraHeight) > 10)

    header.comeOnScreen()
    #expect(abs(try header.extraHeight) < 1)
}

@MainActor
@Test("A row gets the exact height although its list ignores the requests of one frame")
func rowGetsTheExactHeightAfterAnIgnoredRequest() async throws {
    let row = try await DocumentInAList()
    row.comeOnScreen()
    try row.cell.ignoresRequests = true
    await row.layoutRest()
    row.showFrame()
    row.showFrame()
    try #require(abs(row.extraHeight) > 10)

    try row.cell.ignoresRequests = false
    row.showFrames()
    #expect(abs(try row.extraHeight) < 1)
}

@MainActor
@Test("A view stops asking once a cell that adds space around the document has its height")
func viewAcceptsTheSpaceThatACellAdds() async throws {
    let row = try await DocumentInAList()
    row.comeOnScreen()
    let cell = try row.cell
    cell.extraHeight = 40
    let earlier = cell.requests
    await row.layoutRest()
    row.showFrame()
    row.showFrames()
    #expect(abs(try row.extraHeight - 40) < 1)
    #expect(cell.requests == earlier + 1)
}

@MainActor
@Test(
    "A row gets the exact height although its cell tries another width when it measures itself",
    arguments: [true, false]
)
func rowGetsTheExactHeightFromACellThatTriesAnotherWidth(restoresAtOnce: Bool) async throws {
    let row = try await DocumentInAList()
    row.comeOnScreen()
    try row.cell.triesAnotherWidth = true
    try row.cell.restoresWidthAtOnce = restoresAtOnce
    await row.layoutRest()
    row.showFrame()
    row.showFrames()
    await row.layoutRest()
    row.showFrames()
    #expect(abs(try row.extraHeight) < 1)
}

@MainActor
@Test(
    "A view measures a cell that keeps another height only ten times",
    arguments: [false, true]
)
func viewStopsAskingACellThatKeepsAnotherHeight(triesAnotherWidth: Bool) async throws {
    let row = try await DocumentInAList()
    row.comeOnScreen()
    let cell = try row.cell
    cell.ignoresRequests = true
    cell.triesAnotherWidth = triesAnotherWidth
    await row.layoutRest()
    let earlier = (requests: cell.requests, measurements: cell.measurements)
    row.showFrame()
    row.showFrames()
    #expect(cell.requests == earlier.requests + 10)
    #expect(cell.measurements == earlier.measurements + 10)
}

@MainActor
@Test("A row takes the new height of a text in the layout pass after it, without an animation")
func rowTakesTheHeightOfAGrownTextAtOnce() async throws {
    let row = try await DocumentInAList()
    await row.layoutRest()
    row.comeOnScreen()
    let (cell, height) = (try row.cell, try row.cell.frame.height)
    let earlier = cell.animatedRequests

    await row.grow()
    #expect(cell.frame.height > height + 10)
    #expect(abs(try row.extraHeight) < 1)
    #expect(cell.animatedRequests == earlier)
    #expect(cell.layer.animationKeys() == nil)
}

@MainActor
@Test("A row takes a new height with the animation that runs around the layout of its document")
func rowTakesANewHeightWithTheAnimationAroundIt() async throws {
    let row = try await DocumentInAList()
    row.comeOnScreen()
    let cell = try row.cell
    let earlier = cell.animatedRequests

    UIView.animate(withDuration: 3_600) {
        row.layoutAtOnce()
    }
    #expect(cell.animatedRequests == earlier + 1)
    #expect(cell.layer.animationKeys() != nil)
}

/// The layout of an app that sets the heights of the rows itself would otherwise get more questions.
@MainActor
@Test("A cell that keeps another height gets no request before the next frame when its text grows")
func cellThatKeepsAnotherHeightGetsNoEarlyRequest() async throws {
    let row = try await DocumentInAList()
    row.comeOnScreen()
    let cell = try row.cell
    cell.ignoresRequests = true
    await row.layoutRest()
    row.showFrame()
    row.showFrames()

    let earlier = (requests: cell.requests, animated: cell.animatedRequests)
    await row.grow()
    #expect(cell.requests == earlier.requests)
    row.showFrame()
    #expect(cell.requests == earlier.requests + 1)
    #expect(cell.animatedRequests == earlier.animated + 1)
}

/// A text can get a line in every frame, before the view has compared the heights for the line before it.
@MainActor
@Test("A row that is behind a text in every frame still gets each height without an animation")
func rowBehindAGrowingTextStillGetsItsHeightAtOnce() async throws {
    let row = try await DocumentInAList()
    await row.layoutRest()
    row.comeOnScreen()
    let cell = try row.cell
    cell.ignoresRequests = true

    for _ in 0..<5 {
        await row.grow()
        let earlier = (requests: cell.requests, animated: cell.animatedRequests)
        row.showFrame()
        #expect(cell.requests == earlier.requests + 1)
        #expect(cell.animatedRequests == earlier.animated)
    }
}
