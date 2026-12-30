import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

private let table = """
    Words above the table

    | First column with a long title | Second column with a long title | Third column |
    |---|---|---|
    | One | Two | Three |
    """

@MainActor
@Test("The highlight lies above the background of a block and below its text")
func highlightLiesBelowTheText() async throws {
    let screen = try await SelectedSurface(text: table)
    let surface = screen.surface
    let card = try #require(surface.cards.first)
    let highlightOnCard = try #require(card.highlight)
    for (highlight, host) in [
        (surface.highlight, surface.layer), (highlightOnCard, card.contentView.layer),
    ] {
        let layers = try #require(host.sublayers)
        let place = try #require(layers.firstIndex { $0 === highlight })
        let tiles = layers.indices.filter { layers[$0] is TileLayer }
        #expect(!tiles.isEmpty && tiles.allSatisfy { $0 > place })
        #expect(highlight.path != nil && highlight.fillColor?.alpha ?? 1 < 1)
    }
    let rectsOfUIKit = try #require(surface.selectionDisplay?.highlightView.selectionRects)
    #expect(rectsOfUIKit.count == 2 && rectsOfUIKit.allSatisfy(\.rect.isEmpty))

    surface.clearSelection()
    #expect(surface.highlight.path == nil && highlightOnCard.path == nil)
}

@MainActor
@Test(
    "The highlight on a card scrolls with the text, and the rest of it stays",
    arguments: [false, true]
)
func highlightScrollsWithACard(isRightToLeft: Bool) async throws {
    let words = isRightToLeft ? "עמודה עם כותרת ארוכה" : "A column with a long title"
    let text = "\(words)\n\n| \(words) | \(words) | \(words) |\n|---|---|---|\n| א | b | c |"
    let screen = try await SelectedSurface(text: text)
    let surface = screen.surface
    let card = try #require(surface.cards.first)
    let highlight = try #require(card.highlight)
    let onCard = try #require(highlight.path).boundingBox
    let above = try #require(surface.highlight.path).boundingBox
    let start = card.contentView.convert(onCard, to: surface)
    try #require(onCard.width > card.bounds.width)

    card.scrollView.contentOffset.x += isRightToLeft ? -60 : 60
    surface.layoutIfNeeded()
    #expect(highlight.path?.boundingBox == onCard)
    #expect(surface.highlight.path?.boundingBox == above)
    let moved = card.contentView.convert(onCard, to: surface)
    #expect(abs(moved.minX - start.minX) == 60)
}

@MainActor
@Test("A card that shows another block has no highlight of the block before")
func reusedCardHasNoHighlight() async throws {
    let screen = try await SelectedSurface(text: table)
    let card = try #require(screen.surface.cards.first)
    card.prepareForReuse()
    #expect(card.highlight?.path == nil)
}

@MainActor
@Test("The highlight of an image lies above its view, and only there")
func highlightOfAnImageLiesAboveIt() async throws {
    let screen = try await SelectedSurface(
        text: "Words\n\n![A map](https://example.com/map.png)\n\nMore words",
        images: ImageRenderer(BoxRenderer())
    )
    let surface = screen.surface
    let image = try #require(surface.imageHosts.values.first).view
    let center = CGPoint(x: image.frame.midX, y: image.frame.midY)
    #expect(surface.imageHighlight.path?.boundingBox == image.frame)
    #expect(surface.imageHighlight.superlayer === image.superview?.layer)
    #expect(surface.imageHighlight.zPosition > image.layer.zPosition)
    #expect(surface.highlight.path?.contains(center) == false)

    surface.clearSelection()
    #expect(surface.imageHighlight.path == nil)
}

/// A view on screen whose whole text is selected.
@MainActor
private struct SelectedSurface {
    let hosted: HostedSurface
    var surface: MarkdownSurfaceView { hosted.surface }

    init(text: String, images: ImageRenderer? = nil) async throws {
        hosted = try await HostedSurface(text: text)
        if let images {
            hosted.document.layout.setImageRenderer(images)
            await hosted.document.layout.waitForLayout()
            surface.layoutIfNeeded()
        }
        surface.allowsTextSelection = true
        await showFrames(2)
        try #require(surface.becomeFirstResponder())
        surface.selectionDisplay?.isActivated = true
        surface.inputDelegate?.selectionWillChange(surface)
        surface.selectedTextRange = surface.textRange(
            from: surface.beginningOfDocument,
            to: surface.endOfDocument
        )
        surface.inputDelegate?.selectionDidChange(surface)
        await showFrames(2)
    }
}
