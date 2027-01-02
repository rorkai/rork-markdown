import SwiftUI
import Testing
import UIKit

@testable @_spi(TextEngine) import RorkMarkdown

/// The tests that turn a list whose reader is in a row with documents, but not in one of them.
///
/// The documents are the texts of a message, and the app shows steps of its work beside them. The tests run one
/// at a time, because all views of the process share the time for first layouts.
@Suite(.serialized)
@MainActor
struct PlaceBetweenDocumentsTests {
    /// The steps are above, between and below the documents of the row.
    ///
    /// Near the start of steps, a tall screen shows the text below them and a low one does not.
    @Test(
        "The steps of a message stay at the top in a turn there and back",
        arguments: ListKind.allCases,
        [
            PlaceInSteps(steps: 0, distance: 100), PlaceInSteps(steps: 1, distance: 100),
            PlaceInSteps(steps: 1, distance: 300), PlaceInSteps(steps: 2, distance: 100),
        ]
    )
    func stepsStayAtTheTop(kind: ListKind, place: PlaceInSteps) async throws {
        let list = try await ListOfSteps(
            [.steps(500), .text(2), .steps(500), .text(3), .steps(900)],
            kind: kind
        )
        try await list.scroll(toSteps: place.steps, below: place.distance)
        for _ in 0..<2 {
            await list.turn()
            #expect(abs(try list.distance(belowSteps: place.steps) - place.distance) < 1)
        }
    }

    /// The message gets so much shorter that the steps would lie below it at their earlier place.
    @Test(
        "Steps near the end of a long message stay at the top in a turn there and back",
        arguments: ListKind.allCases
    )
    func stepsNearTheEndStayAtTheTop(kind: ListKind) async throws {
        let list = try await ListOfSteps([.text(12), .steps(500), .text(1)], kind: kind)
        try await list.scroll(toSteps: 0, below: 100)
        for _ in 0..<2 {
            await list.turn()
            #expect(abs(try list.distance(belowSteps: 0) - 100) < 1)
        }
    }

    @Test(
        "The same part of steps that take another height is at the top after a turn there and back",
        arguments: ListKind.allCases
    )
    func partOfStepsStaysAtTheTop(kind: ListKind) async throws {
        let list = try await ListOfSteps(
            [.text(2), .stepsWithText(area: 320_000), .text(3)],
            kind: kind
        )
        try await list.scroll(toSteps: 0, below: 400)
        let part = try list.partAbove(ofSteps: 0)
        for _ in 0..<2 {
            await list.turn()
            #expect(abs(try list.partAbove(ofSteps: 0) - part) < 0.005)
        }
    }

    /// The top cuts the first line of the text, so the second line is the place.
    ///
    /// On the wide screen, its words are in the first line, and the top is in the steps above the text. The bar
    /// at the top can get its next height just before the phone turns back. An app can also move a collection
    /// view and put it back, while a table view shows its other rows at once and takes that for a scroll.
    @Test(
        "The line below the top comes back after a turn that shows the steps above it",
        arguments: ListKind.allCases
    )
    func lineBelowTheTopComesBack(kind: ListKind) async throws {
        let list = try await ListOfSteps([.steps(900), .text(6)], kind: kind)
        try await list.scroll(toSteps: 0, below: 912)
        await list.turn()
        try #require(list.distance(belowSteps: 0) < 900)
        list.showBar(withHeight: 40)
        if kind == .collectionView {
            list.moveUpAndBack(by: 200)
        }
        await list.turn()
        #expect(abs(try list.distance(belowSteps: 0) - 912) < 1)
    }

    @Test("Steps between texts that are side by side stay at the top in a turn there and back")
    func stepsBetweenTextsSideBySideStayAtTheTop() async throws {
        let list = try await ListOfSteps([.texts(3, 1), .steps(500), .texts(1, 3)])
        try await list.scroll(toSteps: 0, below: 100)
        for _ in 0..<2 {
            await list.turn()
            #expect(abs(try list.distance(belowSteps: 0) - 100) < 1)
        }
    }

    @Test("A text at the top stays there if a cell without a text is beside it")
    func textStaysAtTheTopBesideAnotherCell() async throws {
        let row = try await RowWithWaitingText(paragraphs: 30, heightOfCellBeside: 20_000)
        row.scroll(toPartOfText: 0.25)
        row.turn()
        await row.layOutText()
        #expect(abs(row.partAboveOfText - 0.25) < 0.01)
    }

    @Test("A finger that stays on a table view in a turn can leave the message with the steps")
    func fingerLeavesTheMessageInATurn() async throws {
        let list = try await ListOfSteps([.text(1), .steps(900)], kind: .tableView)
        try await list.scroll(toSteps: 0, below: 700)
        list.touch()
        await list.turn(whileItTurns: { await $0.drag(by: 300) })
        #expect(try list.distanceOfRowBelowMessage() < -50)
    }

    @Test("The row below a message with steps is at the top if the message goes away in a turn")
    func rowBelowARemovedMessageIsAtTheTop() async throws {
        let list = try await ListOfSteps([.text(1), .steps(900)])
        try await list.scroll(toSteps: 0, below: 100)
        await list.turn { $0.removeMessage() }
        #expect(abs(try list.distanceOfRowBelowMessage()) < 1)
    }

    /// The text above the steps still waits for its height as the phone turns back.
    @Test("Steps stay at the top if the phone turns back before the turn has ended")
    func stepsStayIfThePhoneTurnsBackInATurn() async throws {
        let row = try await RowWithWaitingText(paragraphs: 60)
        row.scroll(toSteps: 100)
        row.turn()
        await row.showFrames(2)
        try #require(row.waitsForHeight)
        row.turn()
        await row.layOutText()
        #expect(abs(row.distanceBelowSteps - 100) < 1)
    }

    /// The turn has no animation, so only the text that waits for its layout keeps the turn going.
    @Test("Steps stay at the top until a long text above them has its exact height")
    func stepsStayUntilTheTextAboveHasItsHeight() async throws {
        let row = try await RowWithWaitingText(paragraphs: 60)
        row.scroll(toSteps: 100)
        row.turn()
        await row.showFrames(40)
        try #require(row.waitsForHeight)
        #expect(abs(row.distanceBelowSteps - 100) < 1)
        let height = row.heightOfWaitingText
        await row.layOutText()
        try #require(abs(row.heightOfWaitingText - height) > 20)
        #expect(abs(row.distanceBelowSteps - 100) < 1)
    }

    /// The row keeps its height, because the longer text beside the other one decides it.
    @Test("Steps stay at the top while the shorter of two texts above them takes its exact height")
    func stepsStayWhileTheShorterTextTakesItsHeight() async throws {
        let row = try await RowWithWaitingText(paragraphs: 30, paragraphsBeside: 60)
        row.scroll(toSteps: 450)
        row.turn()
        await row.showFrames(40)
        try #require(row.waitsForHeight)
        #expect(abs(row.distanceBelowSteps - 450) < 1)
        let (height, heightOfTexts) = (row.heightOfWaitingText, row.heightOfTexts)
        await row.layOutText()
        try #require(abs(row.heightOfWaitingText - height) > 20)
        try #require(row.heightOfTexts == heightOfTexts)
        #expect(abs(row.distanceBelowSteps - 450) < 1)
    }

    @Test("Steps stay at the top if the app hides a text that covers them")
    func stepsStayUnderAHiddenText() async throws {
        let row = try await RowWithWaitingText(paragraphs: 30, paragraphsBeside: 60)
        row.hideTextBeside()
        row.scroll(toSteps: 450)
        row.turn()
        await row.layOutText()
        #expect(abs(row.distanceBelowSteps - 450) < 1)
    }

    /// The longer text begins higher, because both are centered.
    @Test("Steps stay at the top if a row goes away as the texts above them change their order")
    func stepsStayIfARowGoesAwayAsTheTextsChangeTheirOrder() async throws {
        let row = try await RowWithWaitingText(paragraphs: 30, paragraphsBeside: 31)
        row.scroll(toSteps: 100)
        row.turn()
        await row.showFrames(2)
        try #require(row.heightOfWaitingText == row.heightOfTexts)
        await row.layOutText(andRemoveRowBelow: true)
        try #require(row.heightOfWaitingText < row.heightOfTexts)
        #expect(abs(row.distanceBelowSteps - 100) < 1)
    }

    /// A list leaves its window when a navigation controller shows another page, for example.
    ///
    /// The turn then asks for 30 more frames at most.
    @Test("A turn ends if the list leaves its window while a text waits for its height")
    func turnEndsIfTheListLeavesItsWindow() async throws {
        let row = try await RowWithWaitingText(paragraphs: 60)
        row.scroll(toSteps: 100)
        row.turn()
        await row.showFrames(40)
        try #require(row.isInTurn)
        row.view.removeFromSuperview()
        await row.showFrames(31)
        #expect(row.waitsForHeight)
        #expect(!row.isInTurn)
    }

    @Test(
        "A scroll ends the place in the steps while a text waits for its height",
        arguments: [false, true]
    )
    func scrollEndsThePlaceInTheSteps(isFinger: Bool) async throws {
        let row = try await RowWithWaitingText(paragraphs: 60)
        row.scroll(toSteps: 100)
        row.turn()
        await row.showFrames(2)
        try #require(row.waitsForHeight)
        row.view.isTouched = isFinger
        row.scroll(toSteps: 160)
        row.view.isTouched = false
        await row.showFrames(4)
        #expect(abs(row.distanceBelowSteps - 160) < 1)
    }
}

/// A place in the steps of a message, by the number of the steps and the distance below their start.
struct PlaceInSteps {
    let steps: Int
    let distance: CGFloat
}

/// A message with texts and steps, one below the other.
private struct MessageWithSteps: View {
    enum Part: Hashable {
        /// A document with a number of paragraphs.
        case text(Int)

        /// Two documents side by side, with a number of paragraphs each.
        case texts(Int, Int)

        /// Steps with a height.
        case steps(CGFloat)

        /// Steps that cover an area, as a text does that wraps at the width.
        case stepsWithText(area: CGFloat)
    }

    let parts: [Part]
    let name: String

    /// The documents of the texts that are as wide as the message, by their places in the message.
    let documents: [Int: MarkdownDocument]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(parts.indices, id: \.self) { index in
                switch parts[index] {
                case .text:
                    if let document = documents[index] {
                        Markdown(document)
                    }
                case .texts(let first, let second):
                    HStack {
                        Markdown(Self.text(first, name: "\(name), left of part \(index)"))
                        Markdown(Self.text(second, name: "\(name), right of part \(index)"))
                    }
                case .steps(let height):
                    Steps(height: height, area: 0)
                case .stepsWithText(let area):
                    Steps(height: 0, area: area)
                }
            }
        }
        .dynamicTypeSize(.large)
    }

    /// Returns a text with a number of paragraphs, each of which begins with the name.
    static func text(_ paragraphs: Int, name: String) -> String {
        let sentences = String(repeating: "The gauge was clean at the visit. ", count: 9)
        return (0..<paragraphs).map { "\(name), paragraph \($0). " + sentences }
            .joined(separator: "\n\n")
    }
}

/// A list on a screen of 320 by 640 points whose third row is a message with steps, between short texts.
@MainActor
private final class ListOfSteps: NSObject, UITableViewDataSource, UICollectionViewDataSource {
    private static let row = 2
    private var rowCount = 12

    private let view: UIScrollView
    private let parts: [MessageWithSteps.Part]
    private let window: UIWindow
    private var hasMessage = true

    /// The documents of each row, by their places in its message.
    private var documents: [[Int: MarkdownDocument]] = []

    init(_ parts: [MessageWithSteps.Part], kind: ListKind = .collectionView) async throws {
        self.parts = parts
        window = try makeWindow()
        let frame = CGRect(x: 0, y: 0, width: 320, height: 640)
        switch kind {
        case .collectionView:
            var look = UICollectionLayoutListConfiguration(appearance: .plain)
            look.showsSeparators = false
            view = UICollectionView(
                frame: frame,
                collectionViewLayout: UICollectionViewCompositionalLayout.list(using: look)
            )
        case .tableView:
            view = TouchedTable(frame: frame)
        }
        super.init()
        view.contentInsetAdjustmentBehavior = .never
        if let table = view as? UITableView {
            table.separatorStyle = .none
            table.register(TableCell.self, forCellReuseIdentifier: "row")
            table.dataSource = self
        } else if let list = view as? UICollectionView {
            list.register(ListCell.self, forCellWithReuseIdentifier: "row")
            list.dataSource = self
        }
        await prepareDocuments()
        window.addSubview(view)
        window.isHidden = false
        await settle()
    }

    /// Creates the documents and lays them out for the tall screen, so that each row has its exact height as soon
    /// as it appears.
    ///
    /// The test runner has no app, so a collection view measures its rows again only twice in its life (iOS 26.5
    /// and 27.2 simulators, 2026-12-26). A turn needs both, so no row may appear with an estimated height.
    private func prepareDocuments() async {
        for row in 0..<rowCount {
            var documentsOfRow: [Int: MarkdownDocument] = [:]
            for (index, part) in (row == Self.row ? parts : [.text(1)]).enumerated() {
                if case .text(let paragraphs) = part {
                    let name = "Row \(row), part \(index)"
                    let text = MessageWithSteps.text(paragraphs, name: name)
                    let document = MarkdownDocument(text)
                    await document.prepareForDisplay(
                        width: view.bounds.width,
                        configuration: MarkdownView().configuration,
                        compatibleWith: UITraitCollection(preferredContentSizeCategory: .large)
                    )
                    documentsOfRow[index] = document
                }
            }
            documents.append(documentsOfRow)
        }
    }

    private func message(ofRow row: Int) -> MessageWithSteps {
        MessageWithSteps(
            parts: row == Self.row && hasMessage ? parts : [.text(1)],
            name: "Row \(row)",
            documents: documents[row]
        )
    }

    func collectionView(_ view: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        rowCount
    }

    func collectionView(
        _ view: UICollectionView,
        cellForItemAt indexPath: IndexPath
    ) -> UICollectionViewCell {
        let cell = view.dequeueReusableCell(withReuseIdentifier: "row", for: indexPath)
        cell.contentConfiguration = content(ofRow: indexPath.item)
        return cell
    }

    func tableView(_ view: UITableView, numberOfRowsInSection section: Int) -> Int {
        rowCount
    }

    func tableView(_ view: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = view.dequeueReusableCell(withIdentifier: "row", for: indexPath)
        cell.contentConfiguration = content(ofRow: indexPath.row)
        return cell
    }

    private func content(ofRow row: Int) -> some UIContentConfiguration {
        let message = message(ofRow: row)
        return UIHostingConfiguration { message }.margins(.all, 0)
    }

    /// Returns the frame of steps in the content, by their number in the row.
    private func frame(ofSteps number: Int) throws -> CGRect {
        let steps = Self.views(StepsView.self, in: view).map { $0.convert($0.bounds, to: view) }
            .sorted { $0.minY < $1.minY }
        try #require(steps.count > number)
        return steps[number]
    }

    /// Returns how far below the start of some steps the visible area begins, without the part under a bar.
    func distance(belowSteps number: Int) throws -> CGFloat {
        view.contentOffset.y + view.contentInset.top - (try frame(ofSteps: number)).minY
    }

    /// Covers the top of the list with a bar, and moves the offset as UIKit does, so that the content below the
    /// bar stays where it is.
    func showBar(withHeight height: CGFloat) {
        let top = view.contentOffset.y
        view.contentInset.top = height
        view.contentOffset.y = top - height
    }

    /// Returns the part of some steps that lies above the visible area.
    func partAbove(ofSteps number: Int) throws -> CGFloat {
        try distance(belowSteps: number) / frame(ofSteps: number).height
    }

    /// Scrolls until the visible area begins at a distance below the start of some steps.
    func scroll(toSteps number: Int, below distance: CGFloat) async throws {
        for _ in 0..<3 {
            let row = IndexPath(item: Self.row, section: 0)
            if let table = view as? UITableView, table.cellForRow(at: row) == nil {
                table.scrollToRow(at: row, at: .top, animated: false)
            } else if let list = view as? UICollectionView, list.cellForItem(at: row) == nil {
                list.scrollToItem(at: row, at: .top, animated: false)
            } else {
                view.contentOffset.y = try frame(ofSteps: number).minY + distance
            }
            measureRowsOfTable()
            await settle()
        }
        try #require(abs(self.distance(belowSteps: number) - distance) < 1)
    }

    /// Makes a table view ask for the heights of its rows again, which it can have taken before the texts had
    /// their exact heights.
    private func measureRowsOfTable() {
        UIView.performWithoutAnimation {
            (view as? UITableView)?.performBatchUpdates(nil)
        }
    }

    /// Moves the offset up by a distance and back before the list shows another frame.
    func moveUpAndBack(by distance: CGFloat) {
        view.contentOffset.y -= distance
        view.contentOffset.y += distance
    }

    /// Removes the message, so that the row below it takes its place.
    func removeMessage() {
        hasMessage = false
        rowCount -= 1
        documents.remove(at: Self.row)
        let row = IndexPath(item: Self.row, section: 0)
        UIView.performWithoutAnimation {
            (view as? UITableView)?.deleteRows(at: [row], with: .none)
            (view as? UICollectionView)?.deleteItems(at: [row])
        }
    }

    /// Returns how far below the top of the visible area the row below the message begins, also once the
    /// message has gone.
    func distanceOfRowBelowMessage() throws -> CGFloat {
        let row = IndexPath(item: hasMessage ? Self.row + 1 : Self.row, section: 0)
        return try #require(view.frameOfRow(at: row)).minY - view.contentOffset.y
    }

    /// Turns the list with an animation, and returns once it has ended and the texts have their heights.
    ///
    /// - Parameters:
    ///   - change: Changes the list in the turn, before its rows have the new width.
    ///   - action: Acts on the list while it turns, once its rows have the new width.
    func turn(
        change: @escaping (ListOfSteps) -> Void = { _ in },
        whileItTurns action: (ListOfSteps) async -> Void = { _ in }
    ) async {
        UIView.animate(withDuration: 3_600) {
            self.view.frame.size = CGSize(
                width: self.view.frame.height,
                height: self.view.frame.width
            )
            change(self)
            self.window.layoutIfNeeded()
        }
        CATransaction.flush()
        await showFrames(4)
        await action(self)
        var layers = [view.layer]
        while let layer = layers.popLast() {
            layer.removeAllAnimations()
            layers += layer.sublayers ?? []
        }
        await settle()
    }

    /// Puts a finger on the table view.
    func touch() {
        (view as? TouchedTable)?.isTouched = true
    }

    /// Moves the finger up by a distance and lifts it.
    func drag(by distance: CGFloat) async {
        (view as? TouchedTable)?.finger.distance = -distance
        view.contentOffset.y += distance
        await showFrames(2)
        (view as? TouchedTable)?.isTouched = false
        await showFrames(4)
    }

    private func showFrames(_ count: Int) async {
        for _ in 0..<count {
            window.layoutIfNeeded()
            CATransaction.flush()
            await nextFrame()
        }
    }

    /// Shows frames until the texts on screen have their layouts and their rows the heights.
    ///
    /// Text off screen waits for its height at a larger width until the animation of the turn has ended.
    private func settle() async {
        for _ in 0..<4 {
            await showFrames(1)
            for surface in Self.views(MarkdownSurfaceView.self, in: view) {
                await surface.layout?.waitForLayout()
            }
        }
        await showFrames(1)
        window.layoutIfNeeded()
    }

    /// Returns the views of a type in a view, without those in cells that the list hides for later.
    private static func views<View: UIView>(_ type: View.Type, in view: UIView) -> [View] {
        view.subviews.filter { !$0.isHidden }.flatMap { subview in
            (subview as? View).map { [$0] } ?? views(type, in: subview)
        }
    }
}

/// A row in a collection view with a long text above steps, whose layout waits until the test starts it.
///
/// The text repeats one word, and the space that it leaves at the ends of lines depends on the width. Its
/// estimated height at another width therefore differs from its exact one. Another text can be beside it, and
/// its layout does not wait.
@MainActor
private final class RowWithWaitingText: NSObject, UICollectionViewDataSource,
    UICollectionViewDelegateFlowLayout
{
    private static let heightOfSteps: CGFloat = 900

    let view: TouchedList
    private let documents: [DocumentStorage]
    private let surfaces: [MarkdownSurfaceView]
    private let jobs = HeldJobs(isHolding: false)
    private let window: UIWindow
    private var rowCount = 12

    /// The height of a cell without a text that is beside the texts, in place of the steps.
    private let heightOfCellBeside: CGFloat?

    init(
        paragraphs: Int,
        paragraphsBeside: Int? = nil,
        heightOfCellBeside: CGFloat? = nil
    ) async throws {
        self.heightOfCellBeside = heightOfCellBeside
        let style = TextSize.standard.style
        let counts = [paragraphs] + (paragraphsBeside.map { [$0] } ?? [])
        let width = 320 / CGFloat(heightOfCellBeside == nil ? counts.count : 2)
        documents =
            [DocumentStorage(width: width, style: style, schedule: jobs.schedule)]
            + counts.dropFirst().map { _ in DocumentStorage(width: width, style: style) }
        surfaces = counts.map { _ in MarkdownSurfaceView() }
        window = try makeWindow()
        let layout = UICollectionViewFlowLayout()
        layout.minimumLineSpacing = 0
        layout.minimumInteritemSpacing = 0
        view = TouchedList(
            frame: CGRect(x: 0, y: 0, width: 320, height: 640),
            collectionViewLayout: layout
        )
        super.init()
        view.contentInsetAdjustmentBehavior = .never
        view.register(UICollectionViewCell.self, forCellWithReuseIdentifier: "row")
        view.dataSource = self
        view.delegate = self
        let words = String(repeating: "passenger ", count: 42)
        for (index, count) in counts.enumerated() {
            surfaces[index].keepsVisibleContentInPlace = true
            surfaces[index].layout = documents[index].layout
            let text = (0..<count).map { "Paragraph \($0). " + words }
            documents[index].update(text: text.joined(separator: "\n\n"), isComplete: true)
            await documents[index].layout.waitForLayout()
        }
        window.addSubview(view)
        window.isHidden = false
        layOut()
    }

    func collectionView(_ view: UICollectionView, numberOfItemsInSection section: Int) -> Int {
        rowCount
    }

    func collectionView(
        _ view: UICollectionView,
        cellForItemAt indexPath: IndexPath
    ) -> UICollectionViewCell {
        let cell = view.dequeueReusableCell(withReuseIdentifier: "row", for: indexPath)
        if indexPath.item == 0 {
            surfaces.forEach(cell.contentView.addSubview)
        }
        return cell
    }

    func collectionView(
        _ view: UICollectionView,
        layout: UICollectionViewLayout,
        sizeForItemAt indexPath: IndexPath
    ) -> CGSize {
        if let heightOfCellBeside, indexPath.item < 2 {
            return CGSize(
                width: view.bounds.width / 2,
                height: indexPath.item == 0 ? heightOfTexts : heightOfCellBeside
            )
        }
        return CGSize(
            width: view.bounds.width,
            height: indexPath.item == 0 ? heightOfTexts + Self.heightOfSteps : 400
        )
    }

    /// The height of the text whose layout waits.
    var heightOfWaitingText: CGFloat {
        documents[0].layout.height
    }

    /// The height of the longer text that shows, below which the steps begin.
    var heightOfTexts: CGFloat {
        zip(documents, surfaces).filter { !$1.isHidden }.map(\.0.layout.height).max() ?? 0
    }

    /// Whether a part of the text has no exact height for the width yet.
    var waitsForHeight: Bool {
        documents[0].layout.awaitsHeightsForWidth
    }

    /// Whether the reader's place still belongs to a turn, which asks for every frame.
    var isInTurn: Bool {
        surfaces[0].scrollAnchor?.isInTurn == true
    }

    /// How far below the start of the steps the visible area begins.
    var distanceBelowSteps: CGFloat {
        view.contentOffset.y - heightOfTexts
    }

    /// The part of the waiting text that is above the visible area.
    var partAboveOfText: CGFloat {
        surfaces[0].convert(view.bounds.origin, from: view).y / heightOfWaitingText
    }

    func scroll(toPartOfText part: CGFloat) {
        view.contentOffset.y += (part - partAboveOfText) * heightOfWaitingText
        layOut()
    }

    func scroll(toSteps distance: CGFloat) {
        view.contentOffset.y = heightOfTexts + distance
        layOut()
    }

    /// Hides the text beside the other one, which keeps its place in the cell.
    func hideTextBeside() {
        surfaces[1].isHidden = true
        layOut()
    }

    /// Turns the collection view without an animation and holds the layout of the text at the new width back.
    func turn() {
        jobs.isHolding = true
        view.frame.size = CGSize(width: view.frame.height, height: view.frame.width)
        layOut()
    }

    /// Lays the text out at the new width and gives the row the exact height.
    ///
    /// - Parameter removesRowBelow: Whether the app removes the row below before the list knows the height.
    func layOutText(andRemoveRowBelow removesRowBelow: Bool = false) async {
        jobs.isHolding = false
        while jobs.isHoldingAJob {
            jobs.startNext()
        }
        await documents[0].layout.waitForLayout()
        if removesRowBelow {
            rowCount -= 1
            placeTexts()
            UIView.performWithoutAnimation {
                view.deleteItems(at: [IndexPath(item: 1, section: 0)])
            }
        }
        layOut()
        await showFrames(4)
    }

    /// Shows a number of frames, as the display does, with the height that the texts have by then.
    func showFrames(_ count: Int) async {
        for document in documents.dropFirst() {
            await document.layout.waitForLayout()
        }
        for _ in 0..<count {
            await nextFrame()
            layOut()
        }
    }

    private func layOut() {
        placeTexts()
        for surface in surfaces {
            surface.layoutIfNeeded()
        }
        placeTexts()
        view.collectionViewLayout.invalidateLayout()
        window.layoutIfNeeded()
        CATransaction.flush()
    }

    /// Gives the texts the same width and their heights, with the shorter one in the middle of the longer one.
    private func placeTexts() {
        let width = view.bounds.width / CGFloat(heightOfCellBeside == nil ? surfaces.count : 2)
        for (index, surface) in surfaces.enumerated() {
            let height = documents[index].layout.height
            surface.frame = CGRect(
                x: width * CGFloat(index),
                y: (heightOfTexts - height) / 2,
                width: width,
                height: height
            )
        }
    }
}

/// Returns when the display shows its next frame.
@MainActor
private func nextFrame() async {
    await withCheckedContinuation { continuation in
        NextFrame.main.schedule {
            continuation.resume()
        }
    }
}

/// The view of an app that shows the steps of its work.
private final class StepsView: UIView {}

private struct Steps: UIViewRepresentable {
    let height: CGFloat

    /// The area that the steps cover at every width, in place of ``height``.
    let area: CGFloat

    func makeUIView(context: Context) -> StepsView {
        StepsView()
    }

    func updateUIView(_ view: StepsView, context: Context) {}

    func sizeThatFits(
        _ proposal: ProposedViewSize,
        uiView: StepsView,
        context: Context
    ) -> CGSize? {
        let width = proposal.replacingUnspecifiedDimensions().width
        return CGSize(width: width, height: height + area / max(1, width))
    }
}

/// The margins of a cell do not depend on its place under the status bar without the safe area.
private final class ListCell: UICollectionViewListCell {
    override var safeAreaInsets: UIEdgeInsets { .zero }
}

private final class TableCell: UITableViewCell {
    override var safeAreaInsets: UIEdgeInsets { .zero }
}

/// A collection view that the test can touch.
private final class TouchedList: UICollectionView {
    var isTouched = false

    override var isTracking: Bool { isTouched }
}

/// A table view with a finger on it that the test moves.
private final class TouchedTable: UITableView {
    let finger = MovedFinger()
    var isTouched = false

    override var isTracking: Bool { isTouched }
    override var panGestureRecognizer: UIPanGestureRecognizer { finger }
}

private final class MovedFinger: UIPanGestureRecognizer {
    /// How far the finger has moved down.
    var distance: CGFloat = 0

    override func translation(in view: UIView?) -> CGPoint {
        CGPoint(x: 0, y: distance)
    }
}
