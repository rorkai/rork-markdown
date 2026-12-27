import Foundation
@_spi(TextEngine) import RorkMarkdown
import SwiftUI
import Testing

@MainActor
private func makeDocument(text: String) -> MarkdownDocument {
    MarkdownDocument(
        theme: MarkdownTheme(environment: EnvironmentValues()),
        width: LayoutSample.width,
        text: text
    )
}

@MainActor
@Test("A document reports each change of its height with the height before it")
func documentReportsHeightChanges() async {
    let document = makeDocument(text: "# Plan\n\nFirst step")
    await document.storage.layout.waitForLayout()
    let start = document.height
    var changes: [MarkdownLayoutChange] = []
    document.layoutChangeHandler = { changes.append($0) }

    document.append("\n\nSecond step, which is long enough to wrap onto a second line of text")
    document.finish()
    await document.storage.layout.waitForLayout()
    document.width = LayoutSample.width / 2
    await document.storage.layout.waitForLayout()

    #expect(changes.count >= 2)
    #expect(changes.first?.oldHeight == start)
    #expect(changes.last?.newHeight == document.height)
    #expect(changes.allSatisfy { $0.oldHeight != $0.newHeight })
    #expect(zip(changes, changes.dropFirst()).allSatisfy { $0.newHeight == $1.oldHeight })
}

@MainActor
@Test("A Markdown view of a document is as tall as the document whatever the environment's font")
func markdownViewTakesDocumentHeight() async {
    let document = makeDocument(text: "# Plan\n\nFirst step")
    await document.storage.layout.waitForLayout()
    let host = UIHostingController(rootView: Markdown(document).font(.largeTitle))
    let proposal = CGSize(width: LayoutSample.width, height: 10_000)
    let first = host.sizeThatFits(in: proposal).height
    #expect(first >= document.height && first < document.height + 1)

    document.append("\n\nSecond step")
    document.finish()
    await document.storage.layout.waitForLayout()
    let grown = host.sizeThatFits(in: proposal).height
    #expect(grown > first)
    #expect(grown >= document.height && grown < document.height + 1)
}

@MainActor
@Test(
    "A Markdown view measured at another width leaves its document's width and height as they are"
)
func markdownViewMeasuresWithoutResizingTheDocument() async {
    let document = makeDocument(text: "# Plan\n\nA first step that wraps when the view is narrow")
    await document.storage.layout.waitForLayout()
    let width = document.width
    let height = document.height
    var changes = 0
    document.layoutChangeHandler = { _ in changes += 1 }
    let host = UIHostingController(rootView: Markdown(document))

    let narrow = host.sizeThatFits(in: CGSize(width: 80, height: 10_000)).height

    #expect(document.width == width)
    #expect(document.height == height)
    #expect(changes == 0)
    #expect(narrow >= height && narrow < height + 1)
}

/// Returns the surfaces in a view's hierarchy, the view's own first.
@MainActor
func surfaces(in view: UIView) -> [MarkdownSurfaceView] {
    if let surface = view as? MarkdownSurfaceView {
        return [surface]
    }
    return view.subviews.flatMap { surfaces(in: $0) }
}

@MainActor
@Test("A Markdown view laid out at another width leaves its document's width to the host")
func markdownViewLeavesDocumentWidthToTheHost() async throws {
    let document = makeDocument(text: "# Plan\n\nA first step that wraps when the view is narrow")
    await document.storage.layout.waitForLayout()
    let width = document.width
    let window = try makeWindow()
    window.isHidden = false
    let host = UIHostingController(rootView: Markdown(document))
    host.view.frame = CGRect(x: 0, y: 0, width: width / 2, height: 400)
    window.addSubview(host.view)

    host.view.layoutIfNeeded()
    let surface = try #require(surfaces(in: host.view).first)
    surface.layoutIfNeeded()

    #expect(surface.bounds.width < width)
    #expect(document.width == width)
}

@MainActor
@Test("A document's height is an estimate until its layout finishes")
func documentHeightIsEstimatedUntilLaidOut() async {
    let document = makeDocument(text: "# Plan\n\nFirst step\n\n- One\n- Two")
    #expect(document.isHeightEstimated)
    await document.storage.layout.waitForLayout()
    #expect(!document.isHeightEstimated)
}
