import Foundation
@_spi(TextEngine) import RorkMarkdown
import SwiftUI
import Testing

@MainActor
private func makeDocument(text: String) -> (MarkdownDocument, DocumentLayout) {
    let document = MarkdownDocument(text, isComplete: false)
    let theme = MarkdownTheme(environment: EnvironmentValues())
    document.width = LayoutSample.width
    return (document, document.setAppearance(DocumentAppearance(theme: theme)).layout)
}

@MainActor
@Test("A document reports each change of its height with the height before it")
func documentReportsHeightChanges() async {
    let (document, layout) = makeDocument(text: "# Plan\n\nFirst step")
    await layout.waitForLayout()
    let start = document.height
    var hasEnded = false
    var changes: [MarkdownLayoutChange] = []
    document.layoutChangeHandler = { [unowned document] change in
        changes.append(change)
        #expect(document.isComplete == hasEnded, "The document reported its end too late.")
    }

    document.append("\n\nSecond step, which is long enough to wrap onto a second line of text")
    hasEnded = true
    document.finish()
    await layout.waitForLayout()
    document.width = LayoutSample.width / 2
    await layout.waitForLayout()
    hasEnded = false
    document.append("\n\nThird step")
    await layout.waitForLayout()

    #expect(changes.count >= 2)
    #expect(changes.first?.oldHeight == start)
    #expect(changes.last?.newHeight == document.height)
    #expect(changes.allSatisfy { $0.oldHeight != $0.newHeight })
    #expect(zip(changes, changes.dropFirst()).allSatisfy { $0.newHeight == $1.oldHeight })
}

@MainActor
@Test("A document takes its width and its look from the view that shows it")
func documentTakesWidthAndLookFromItsView() async throws {
    let document = MarkdownDocument("A first step that wraps when the view is narrow")
    #expect(document.height == 0)
    let window = try makeWindow()
    window.isHidden = false
    let host = UIHostingController(rootView: AnyView(Markdown(document)))
    host.view.frame = CGRect(x: 0, y: 0, width: 300, height: 400)
    window.addSubview(host.view)

    host.view.layoutIfNeeded()
    let wide = document.height
    #expect(document.width == 300)
    #expect(wide > 0)

    host.view.frame.size.width = 120
    host.view.layoutIfNeeded()
    await document.storage?.layout.waitForLayout()
    let narrow = document.height
    #expect(document.width == 120)
    #expect(narrow > wide)

    host.rootView = AnyView(Markdown(document).font(.largeTitle))
    host.view.layoutIfNeeded()
    await document.storage?.layout.waitForLayout()
    #expect(document.height > narrow)
}

/// Lays out the views of a window and commits their frames until nothing is left to do.
@MainActor
private func settle(_ window: UIWindow, _ document: MarkdownDocument) async {
    for _ in 0..<20 {
        window.layoutIfNeeded()
        CATransaction.flush()
        await document.storage?.layout.waitForLayout()
    }
}

@MainActor
@Test("The view that came last shows a document, and the one before shows it again after that")
func oneViewAtATimeShowsADocument() async throws {
    let document = MarkdownDocument("A first step that wraps when the view is narrow")
    let window = try makeWindow()
    window.isHidden = false
    let hosts = [300, 120].map { width in
        let host = UIHostingController(rootView: Markdown(document))
        host.view.frame = CGRect(x: 0, y: 0, width: width, height: 400)
        return host
    }
    window.addSubview(hosts[0].view)
    await settle(window, document)
    let first = try #require(markdownSurface(in: hosts[0].view))
    let wideHeight = document.height
    let layout = try #require(document.storage?.layout)
    var changes = 0
    layout.onChange = { _ in
        changes += 1
        if changes == 200 {
            hosts[1].view.removeFromSuperview()
        }
    }

    window.addSubview(hosts[1].view)
    await settle(window, document)
    let second = try #require(markdownSurface(in: hosts[1].view))
    #expect(changes < 20, "The two views changed the document \(changes) times.")
    #expect(document.width == 120 && document.height > wideHeight)
    #expect(second.layout === layout && first.layout == nil)
    #expect(first.height(forProposedWidth: 300) == wideHeight)

    hosts[0].rootView = Markdown(document)
    first.setNeedsLayout()
    await settle(window, document)
    #expect(second.layout === layout && first.layout == nil, "An update took the document back.")

    hosts[1].view.removeFromSuperview()
    await settle(window, document)
    #expect(first.layout === layout && second.layout == nil)
    #expect(document.width == 300 && document.height == wideHeight)
}

@MainActor
@Test("A document that no view has shown keeps the text that arrives and whether it is final")
func documentKeepsTextUntilAViewShowsIt() {
    let document = MarkdownDocument("# Pl")
    document.append("an")
    #expect(document.text == "# Plan")
    #expect(!document.isComplete, "A complete document did not open again for more text.")

    let theme = MarkdownTheme(environment: EnvironmentValues())
    let storage = document.setAppearance(DocumentAppearance(theme: theme))
    #expect(storage.text == "# Plan")
    #expect(!storage.isComplete)

    document.finish()
    #expect(storage.isComplete)
    document.text = "# Another plan"
    #expect(storage.text == "# Another plan")
    #expect(storage.isComplete, "New text opened a complete document.")
    document.append("s")
    #expect(storage.text == "# Another plans")
    #expect(!storage.isComplete && !document.isComplete)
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
@Test("A document's height is an estimate until its layout finishes")
func documentHeightIsEstimatedUntilLaidOut() async {
    let (document, layout) = makeDocument(text: "# Plan\n\nFirst step\n\n- One\n- Two")
    #expect(document.isHeightEstimated)
    await layout.waitForLayout()
    #expect(!document.isHeightEstimated)
}
