@testable import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// A table on a screen whose images show views of 90 by 60 points, or wider ones for the address
/// `wide`.
@MainActor
private struct ImageTable {
    let hosted: HostedSurface
    var surface: MarkdownSurfaceView { hosted.surface }

    init(_ text: String, size: TextSize = .standard) async throws {
        hosted = try await HostedSurface(text: text, style: size.style)
        let layout = hosted.document.layout
        layout.setImageRenderer(ImageRenderer(SizedRenderer()))
        await layout.waitForLayout()
        show()
    }

    /// Shows the latest layout with the views of all images near the screen.
    func show() {
        hosted.fitContent()
        for _ in 0..<20 {
            hosted.layoutSurface()
            surface.doNextPiece()
        }
    }

    func image(_ source: String) throws -> PlacedImage {
        let area = CGRect(x: 0, y: 0, width: surface.bounds.width, height: surface.bounds.height)
        let images = hosted.document.layout.images(in: area)
        return try #require(images.first { $0.image.source == source })
    }

    /// Returns where the view of an image shows in the surface, also beside the card that hides it.
    func frame(of source: String) throws -> CGRect {
        let view = try #require(surface.imageHosts[image(source).id]).view
        return view.convert(view.bounds, to: surface)
    }
}

private struct SizedRenderer: MarkdownImageRenderer {
    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize {
        .fixed(CGSize(width: image.source == "wide" ? 600 : 90, height: 60))
    }

    func makeBody(image: MarkdownImage) -> some View {
        Button {
        } label: {
            Color.orange
        }
    }
}

@MainActor
@Test(
    "The pictures of a table scroll with its text and take touches only where it shows them",
    arguments: ["Some more words", "كلمات أخرى كثيرة هنا"]
)
func picturesMoveWithTheirTable(words: String) async throws {
    let table = try await ImageTable(
        """
        \(words)

        | \(words) | \(words) | \(words) | \(words) | \(words) |
        | --- | --- | --- | --- | --- |
        | ![a](first) | \(words) | \(words) | \(words) | [![b](last)](https://example.com) |
        """
    )
    let surface = table.surface
    let card = try #require(surface.cards.first)
    let end = card.scrollView.contentSize.width - card.scrollView.bounds.width
    #expect(end > 90)
    for offset in [0, end / 2, end] {
        card.scrollView.contentOffset.x = offset
        surface.layoutIfNeeded()
        for source in ["first", "last"] {
            let placed = try table.image(source).frame
            let shown = try table.frame(of: source)
            #expect(abs(shown.minX - (placed.minX - card.contentOffset)) < 0.5)
            #expect(abs(shown.minY - placed.minY) < 0.5)
            #expect(shown.size == CGSize(width: 90, height: 60))

            let center = CGPoint(x: shown.midX, y: shown.midY)
            let isVisible = card.frame.contains(center)
            let view = try #require(surface.imageHosts[table.image(source).id]).view
            let touched = surface.hitTest(center, with: nil)
            #expect((touched?.isDescendant(of: view) ?? false) == isVisible)
            let interaction = UITextInteraction(for: .nonEditable)
            #expect(surface.interactionShouldBegin(interaction, at: center) != isVisible)
        }
    }
    card.scrollView.contentOffset.x = try table.image("last").frame.minX - card.contentLeft - 20
    let last = try table.frame(of: "last")
    let center = CGPoint(x: last.midX, y: last.midY)
    #expect(card.frame.contains(center))
    #expect(surface.link(at: center)?.destination == "https://example.com")
}

@MainActor
@Test("A line break in a cell leaves the picture above it alone")
func lineBreakLeavesAPictureAlone() async throws {
    let table = try await ImageTable("| ![a](first)<br>Text | ![b](second) c |\n| - | - |")
    #expect(try table.image("first").image.isAlone)
    #expect(try !table.image("second").image.isAlone)
}

@MainActor
@Test("A table that leaves the screen takes the views of its pictures along")
func picturesLeaveWithTheirTable() async throws {
    let paragraphs = Array(repeating: "Words", count: 80).joined(separator: "\n\n")
    let table = try await ImageTable("| A |\n| - |\n| ![a](first) |\n\n\(paragraphs)")
    let id = try table.image("first").id
    let card = try #require(table.surface.cards.first)
    let view = try #require(table.surface.imageHosts[id]).view
    #expect(view.isDescendant(of: card))

    let scrollView = table.hosted.scrollView
    scrollView.contentOffset.y = scrollView.contentSize.height - scrollView.bounds.height
    table.surface.layoutIfNeeded()
    #expect(table.surface.imageHosts.isEmpty && view.superview == nil)

    scrollView.contentOffset.y = 0
    table.surface.layoutIfNeeded()
    let shownCard = try #require(table.surface.cards.first)
    #expect(table.surface.imageHosts[id]?.view.isDescendant(of: shownCard) == true)
}

@MainActor
@Test("VoiceOver reads the pictures of a cell with its words and touches the picture")
func voiceOverReadsPicturesInCells() async throws {
    let table = try await ImageTable(
        """
        | Check | State |
        | --- | --- |
        | ![Passed](first) | All of the many checks ran ![quickly](second) |
        | [![Log](third)](https://example.com) | ![](fourth) |
        """
    )
    let elements = (table.surface.accessibilityElements ?? []).compactMap {
        $0 as? TableAccessibilityElement
    }
    let element = try #require(elements.first)
    let cells = (0..<element.accessibilityElementCount())
        .compactMap { element.accessibilityElement(at: $0) as? UIAccessibilityElement }
    let labels = ["Check", "State", "Passed", "All of the many checks ran quickly", "Log", ""]
    #expect(cells.map(\.accessibilityLabel) == labels)
    let traits: [UIAccessibilityTraits] = [
        .staticText, .staticText, .image, .staticText, [.link, .image], .image,
    ]
    #expect(cells.map(\.accessibilityTraits) == traits)

    let origin = UIAccessibility.convertToScreenCoordinates(
        table.surface.bounds,
        in: table.surface
    ).origin
    for (cell, source) in zip(cells.dropFirst(2), ["first", "second", "third", "fourth"]) {
        let point = cell.accessibilityActivationPoint
        let inSurface = CGPoint(x: point.x - origin.x, y: point.y - origin.y)
        #expect(try table.frame(of: source).contains(inSurface))
    }
}

@MainActor
@Test("VoiceOver brings the picture of a cell that is wider than the screen into view")
func focusShowsThePictureOfAWideCell() async throws {
    let table = try await ImageTable(
        "| ![](wide) |\n| --: |\n| ![A map](first) |",
        size: .largest
    )
    let element = try #require(
        table.surface.accessibilityElements?.lazy.compactMap { $0 as? TableAccessibilityElement }
            .first
    )
    let cell = try #require(
        element.accessibilityDataTableCellElement(forRow: 1, column: 0) as? UIAccessibilityElement
    )
    let card = try #require(table.surface.cards.first)
    #expect(try !card.frame.intersects(table.frame(of: "first")))
    cell.accessibilityElementDidBecomeFocused()
    #expect(try card.frame.contains(table.frame(of: "first")))
}
