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
