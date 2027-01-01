import RorkMarkdown
import RorkMarkdownScrollView
import SwiftUI
import UIKit

/// The days of a trip, whose rows come, go and change their order under a tap on a button.
///
/// The library does not offer the scroll view to apps yet.
struct RowList: View {
    @State private var controller = RowListController()

    var body: some View {
        ControllerView(controller: controller)
            .ignoresSafeArea()
            .safeAreaInset(edge: .bottom) {
                HStack {
                    button("Add", "plus") { $0.append() }
                    button("Insert", "text.insert") { $0.insert() }
                    button("Remove", "minus") { $0.remove() }
                    button("Swap", "arrow.up.arrow.down") { $0.swap() }
                    button("Edit", "pencil") { $0.edit() }
                    button("Reverse", "arrow.trianglehead.2.clockwise") { $0.reverse() }
                }
                .padding(8)
                .glassEffect()
            }
    }

    private func button(
        _ title: String,
        _ image: String,
        action: @escaping (RowListController) -> Void
    ) -> some View {
        Button(title, systemImage: image) { action(controller) }
            .labelStyle(.iconOnly)
            .frame(width: 44, height: 44)
    }
}

private struct ControllerView: UIViewControllerRepresentable {
    let controller: RowListController

    func makeUIViewController(context: Context) -> RowListController {
        controller
    }

    func updateUIViewController(_ controller: RowListController, context: Context) {}
}

/// Shows one text on a background for each day.
///
/// The launch argument `-rows` sets the number of days at the start.
final class RowListController: UIViewController {
    let list = MarkdownScrollView(frame: .zero)
    private var rows: [MarkdownScrollView.Section] = []
    private var latestNumber = 0

    private static let plans = [
        "Ferry to the island at **9:40**, then a walk along the harbor.",
        """
        The lighthouse trail, *12 km* in all.

        - Water for five hours
        - A jacket for the cliffs
        """,
        "A free day. The [market](https://example.com/market) opens at seven.",
        "Bikes to the north beach. Return them by `18:00`, or the shop keeps the deposit.",
        "Rain all day, so the museum and a long lunch.",
    ]

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        list.frame = view.bounds
        list.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        list.isSelectable = true
        view.addSubview(list)
        let count = UserDefaults.standard.integer(forKey: "rows")
        rows = (0..<(count == 0 ? 12 : count)).map { _ in newRow() }
        show()
    }

    func append() {
        rows.append(newRow())
        show()
    }

    /// Adds a row below the first one on the screen that shows its top.
    func insert() {
        rows.insert(newRow(), at: min(rows.count, firstVisibleRow + 1))
        show()
    }

    func remove() {
        let row = firstVisibleRow + 1
        if rows.indices.contains(row) {
            rows.remove(at: row)
            show()
        }
    }

    /// Exchanges the second row on the screen with the one two places below it.
    func swap() {
        let row = firstVisibleRow + 1
        if rows.indices.contains(row + 2) {
            rows.swapAt(row, row + 2)
            show()
        }
    }

    /// Gives the second row on the screen another text.
    func edit() {
        let row = firstVisibleRow + 1
        if rows.indices.contains(row) {
            var edited = newRow()
            edited.id = rows[row].id
            edited.items = [
                .init(
                    id: rows[row].items[0].id,
                    document: MarkdownDocument("The plan changed. " + Self.plans[latestNumber % 5]),
                    margins: edited.items[0].margins
                )
            ]
            rows[row] = edited
            show()
        }
    }

    func reverse() {
        rows.reverse()
        show()
    }

    private func show() {
        list.apply(rows, animatingDifferences: true)
    }

    private var firstVisibleRow: Int {
        let top = list.contentOffset.y + list.adjustedContentInset.top
        let item = list.visibleItems.first { $0.frame.minY >= top }
        return rows.firstIndex { $0.id == item?.id } ?? 0
    }

    private func newRow() -> MarkdownScrollView.Section {
        latestNumber += 1
        let plan = Self.plans[(latestNumber - 1) % Self.plans.count]
        let text = MarkdownDocument("### Day \(latestNumber)\n\n" + plan)
        var row = MarkdownScrollView.Section(
            id: latestNumber,
            items: [
                .init(
                    id: latestNumber,
                    document: text,
                    margins: .init(top: 12, leading: 16, bottom: 12, trailing: 16)
                )
            ]
        )
        row.margins = .init(top: 6, leading: 16, bottom: 6, trailing: 16)
        var background = UIBackgroundConfiguration.clear()
        let colors: [UIColor] = [.systemTeal, .systemOrange, .systemIndigo, .systemGreen]
        background.backgroundColor = colors[latestNumber % 4].withAlphaComponent(0.15)
        background.cornerRadius = 14
        row.background = background
        return row
    }
}
