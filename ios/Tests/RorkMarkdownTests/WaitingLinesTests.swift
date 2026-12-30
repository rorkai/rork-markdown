import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

/// The tests of the layout passes that a view asks for while text streams into its document.
@MainActor
struct WaitingLinesTests {
    @Test(
        "New text asks for no layout pass before its lines are ready and shows after that",
        arguments: [
            String(repeating: " and past the mill", count: 10), "\n\nTurn left at the mill",
        ]
    )
    func newTextWaitsForItsLines(added: String) async throws {
        let text = "Take the path along the lake"
        let streamed = try await StreamedView(text: text)
        let height = streamed.document.layout.height
        streamed.document.update(text: text + added, isComplete: false)
        #expect(!streamed.surface.layer.needsLayout())

        await streamed.document.layout.waitForLayout()
        CATransaction.flush()
        #expect(streamed.document.layout.height > height)
        #expect(showsTextOnScreen(streamed.surface))
    }

    @Test(
        "A document that ends, starts over or gets a checked task asks for a layout pass at once",
        arguments: [
            ("- [ ] Pack the map", true),
            ("- [ ] Pack the map and", true),
            ("- [ ] Fill the lamp and", false),
            ("- [x] Pack the map", false),
        ]
    )
    func otherChangesAskAtOnce(text: String, isComplete: Bool) async throws {
        let streamed = try await StreamedView(text: "- [ ] Pack the map")
        streamed.document.update(text: text, isComplete: isComplete)
        #expect(streamed.surface.layer.needsLayout())
    }

    @Test("A new code block that a renderer draws asks for a layout pass at once")
    func codeOfRendererAsksAtOnce() async throws {
        let text = "Take the path along the lake"
        let streamed = try await StreamedView(
            text: text,
            renderers: [CodeBlockRenderer(PlainCodeRenderer())]
        )
        streamed.document.update(text: text + "\n\n```swift\nlet mill = 1", isComplete: false)
        #expect(streamed.surface.layer.needsLayout())
    }
}

/// Draws the lines of a code block as plain text.
private struct PlainCodeRenderer: MarkdownStreamingCodeBlockRenderer {
    func makeBody(code: MarkdownStreamingCode) -> some View {
        ForEach(code.lines) { Text($0.text) }
    }
}

/// A view that shows a document whose text has not ended.
@MainActor
private struct StreamedView {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    let surface: MarkdownSurfaceView
    private let window: UIWindow

    init(text: String, renderers: [CodeBlockRenderer] = []) async throws {
        window = try makeWindow()
        surface = MarkdownSurfaceView(frame: window.bounds)
        surface.layout = document.layout
        document.layout.codeBlockRenderers = renderers
        window.addSubview(surface)
        window.isHidden = false
        document.update(text: text, isComplete: false)
        await document.layout.waitForLayout()
        CATransaction.flush()
    }
}
