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
    let highlightOnCard = try #require(card.highlight).layer
    for (highlight, host) in [
        (surface.highlight.layer, surface.layer),
        (highlightOnCard, card.contentView.layer),
    ] {
        let layers = try #require(host.sublayers)
        let place = try #require(layers.firstIndex { $0 === highlight })
        let tiles = layers.indices.filter { layers[$0] is TileLayer }
        #expect(!tiles.isEmpty && tiles.allSatisfy { $0 > place })
        #expect(highlight.path != nil && highlight.fillColor?.alpha ?? 1 < 1)
    }
    #expect(surface.selectionDisplay?.highlightView.layer.mask?.bounds.isEmpty == true)

    surface.clearSelection()
    #expect(surface.highlight.layer.path == nil && highlightOnCard.path == nil)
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
    let highlight = try #require(card.highlight).layer
    let onCard = try #require(highlight.path).boundingBox
    let above = try #require(surface.highlight.layer.path).boundingBox
    let start = card.contentView.convert(onCard, to: surface)
    try #require(onCard.width > card.bounds.width)

    card.scrollView.contentOffset.x += isRightToLeft ? -60 : 60
    surface.layoutIfNeeded()
    #expect(highlight.path?.boundingBox == onCard)
    #expect(surface.highlight.layer.path?.boundingBox == above)
    let moved = card.contentView.convert(onCard, to: surface)
    #expect(abs(moved.minX - start.minX) == 60)
}

@MainActor
@Test("A card that shows another block has no highlight of the block before")
func reusedCardHasNoHighlight() async throws {
    let screen = try await SelectedSurface(text: table)
    let card = try #require(screen.surface.cards.first)
    card.prepareForReuse()
    #expect(card.highlight?.layer.path == nil)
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
    let highlighted = try #require(surface.highlight.upperLayer.path).boundingBox
    #expect(highlighted.contains(image.frame.insetBy(dx: 1, dy: 1)))
    #expect(image.frame.insetBy(dx: -1, dy: -1).contains(highlighted))
    #expect(surface.highlight.upperLayer.superlayer === image.superview?.layer)
    #expect(surface.highlight.upperLayer.zPosition > image.layer.zPosition)
    #expect(surface.highlight.layer.path?.contains(center) == false)

    surface.clearSelection()
    #expect(surface.highlight.upperLayer.path == nil)
}

@MainActor
@Test("The highlight of a picture in a table lies above its view")
func highlightOfAPictureInATable() async throws {
    let screen = try await SelectedSurface(
        text: "| A | B |\n| - | - |\n| ![a](a.png) | Words |",
        images: ImageRenderer(BoxRenderer())
    )
    let card = try #require(screen.surface.cards.first)
    let view = try #require(screen.surface.imageHosts.values.first).view
    let image = view.convert(view.bounds, to: card.contentView)
    let highlight = try #require(card.highlight)
    let shown = try #require(highlight.upperLayer.path)
    #expect(shown.boundingBox.insetBy(dx: -1, dy: -1).contains(image))
    #expect(highlight.layer.path?.contains(CGPoint(x: image.midX, y: image.midY)) == false)
    let container = try #require(view.superview)
    #expect(highlight.upperLayer.zPosition > container.layer.zPosition)
    #expect(container.layer.zPosition > 0)
}

@MainActor
@Test("The highlight lies above an opaque background of the text, also on a card")
func highlightLiesAboveAnOpaqueBackground() async throws {
    var style = TextSize.standard.style
    style.codeSpan.background = .yellow
    style.table.headerBackground = .yellow
    let screen = try await SelectedSurface(
        text: "Use `a` or b.\n\n| A |\n|---|\n| c |",
        style: style
    )
    let surface = screen.surface
    let onCard = try #require(surface.cards.first?.highlight)
    for highlight in [surface.highlight, onCard] {
        let upper = try #require(highlight.upperLayer.path)
        let lower = try #require(highlight.layer.path)
        let hidden = CGPoint(x: upper.boundingBox.midX, y: upper.boundingBox.midY)
        #expect(upper.contains(hidden) && !lower.contains(hidden))
    }
}

@MainActor
@Test("Lines that a scroll shows get the highlight, also if UIKit asks for the selection before")
func highlightFollowsAScroll() async throws {
    let text = (0..<200).map { "Paragraph \($0)" }.joined(separator: "\n\n")
    let screen = try await SelectedSurface(text: text, viewportHeight: 300)
    let surface = screen.surface
    let scrollView = screen.hosted.scrollView
    scrollView.contentOffset.y = 3_000
    let whole = try #require(surface.selectedTextRange)
    #expect(!surface.selectionRects(for: whole).isEmpty)
    surface.setNeedsLayout()
    surface.layoutIfNeeded()
    let highlighted = try #require(surface.highlight.layer.path).boundingBox
    #expect(highlighted.minY <= 3_000 && highlighted.maxY >= 3_300)
}

@MainActor
@Test("The highlight takes a new tint color")
func highlightTakesTheTintColor() async throws {
    let screen = try await SelectedSurface(text: "Words")
    let layer = screen.surface.highlight.layer
    let earlier = try #require(layer.fillColor)
    screen.hosted.window.tintColor = .red
    #expect(layer.fillColor != earlier)
    #expect(layer.fillColor?.components?.first == 1)
}

/// A view on screen whose whole text is selected.
@MainActor
private struct SelectedSurface {
    let hosted: HostedSurface
    var surface: MarkdownSurfaceView { hosted.surface }

    init(
        text: String,
        style: LayoutStyle = TextSize.standard.style,
        images: ImageRenderer? = nil,
        viewportHeight: CGFloat? = nil
    ) async throws {
        hosted = try await HostedSurface(text: text, style: style, viewportHeight: viewportHeight)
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
