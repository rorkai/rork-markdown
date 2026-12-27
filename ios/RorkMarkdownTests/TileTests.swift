import RorkMarkdown
import Testing
import UIKit

@MainActor
@Test("Tiles draw the ink of a fragment whose box lies far below the visible area")
func inkFarAboveItsFragmentDraws() async throws {
    let marks = String(repeating: "\u{0301}", count: 160)
    let viewport: CGFloat = 320
    let hosted = try await HostedSurface(
        text: "An introduction.\n\nA\(marks) rises far above its line.",
        viewportHeight: viewport
    )
    let fragments = hosted.document.layout.allFragments()
    try #require(fragments.count == 2)
    let ink = try #require(fragments[1].layout.verticalInkExtent)
    try #require(fragments[1].top > 2 * viewport)
    try #require(fragments[1].top + ink.lowerBound < viewport / 4)
    let scale = hosted.surface.traitCollection.displayScale
    let width = Int(hosted.surface.bounds.width * scale)
    let pixels = hosted.renderedPixels()
    let rows =
        Int((fragments[0].top + fragments[0].layout.height + 8) * scale)..<Int(viewport * scale)
    let inkRows = rows.count { row in
        (0..<width).contains { pixels[(row * width + $0) * 4 + 3] >= 24 }
    }
    #expect(inkRows > rows.count / 2)
}

@MainActor
@Test("A line whose ink is many screens tall draws in tiles of at most the tile height")
func tilesOfVeryTallInkStayBounded() async throws {
    let marks = String(repeating: "\u{0301}", count: 2_000)
    let hosted = try await HostedSurface(
        text: "An introduction.\n\nA\(marks) rises far above its line.",
        viewportHeight: 320
    )
    let fragments = hosted.document.layout.allFragments()
    try #require(fragments.count == 2 && fragments[1].layout is CoreBlockLayout)
    let ink = try #require(fragments[1].layout.verticalInkExtent)
    try #require(ink.upperBound - ink.lowerBound > 8 * DocumentLayout.maximumTileHeight)
    try #require(!hosted.tiles.isEmpty)
    #expect(hosted.tiles.allSatisfy { $0.bounds.height <= DocumentLayout.maximumTileHeight })
}

@MainActor
@Test("A change above the visible area moves every tile below it by the same number of pixels")
func tilesBelowAChangeMoveTogether() async throws {
    let window = try makeWindow()
    let scale = window.traitCollection.displayScale
    var style = TextSize.standard.style
    style.blockSpacing += 1.5 / scale
    style.headingPadding[0].top += 1.5 / scale
    let paragraphs: [TestBlock] = (2...12).map {
        .paragraph([.text("Paragraph \($0). " + LayoutSamples.latin)])
    }
    let short = TestDocument([.paragraph([.text("An opening.")])] + paragraphs)
    let long = TestDocument([.heading(1, [.text("An opening.")])] + paragraphs)
    let layout = DocumentLayout(width: LayoutSample.width, style: style)
    layout.show(short)
    await layout.waitForLayout()
    let scrollView = UIScrollView(frame: window.bounds)
    window.addSubview(scrollView)
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: scrollView.bounds)
    surface.layout = layout
    scrollView.addSubview(surface)
    surface.frame.size.height = layout.height
    scrollView.contentSize = surface.frame.size
    scrollView.contentOffset.y = scrollView.bounds.height / 2
    surface.layoutIfNeeded()
    func pixelTops() -> [CGFloat] {
        (surface.layer.sublayers ?? []).dropFirst()
            .filter { !($0.delegate is UIView) && $0.frame.minY > scrollView.contentOffset.y }
            .map { ($0.frame.minY * scale).rounded() }
            .sorted()
    }
    let before = pixelTops()
    layout.update(from: short, to: long)
    await layout.waitForLayout()
    surface.frame.size.height = layout.height
    surface.layoutIfNeeded()
    let origin = layout.pixelOrigin * scale
    try #require(abs(origin - origin.rounded()) >= 0.25, "\(origin)")
    let after = pixelTops()
    try #require(before.count > 2 && before.count <= after.count)
    let moves = zip(before, after).map { $1 - $0 }
    #expect(Set(moves).count == 1 && moves[0] > 0, "\(moves)")
}

@MainActor
@Test("A task box draws again when a change checks it")
func checkedTaskBoxDrawsAgain() async throws {
    let open = "- [ ] Water the plants\n- [x] Buy milk"
    let checked = open.replacing("[ ]", with: "[x]")
    let hosted = try await HostedSurface(text: open)
    let openPixels = hosted.renderedPixels()
    await hosted.update(text: checked, isComplete: true)
    let expected = try await HostedSurface(text: checked).renderedPixels()
    #expect(differentPixels(hosted.renderedPixels(), openPixels) > 50)
    #expect(differentPixels(hosted.renderedPixels(), expected) == 0)
}

@MainActor
@Test("A change of size class draws the tiles again in the colors that it resolves")
func sizeClassChangeDrawsTilesAgain() async throws {
    var style = TextSize.standard.style
    style.body.color = UIColor { $0.horizontalSizeClass == .regular ? .blue : .red }
    let hosted = try await HostedSurface(
        text: "A paragraph in a color that follows the size class.",
        style: style
    )
    try #require(hosted.surface.traitCollection.horizontalSizeClass == .compact)
    func ink() -> (red: Int, blue: Int) {
        let pixels = hosted.renderedPixels()
        let starts = stride(from: 0, to: pixels.count, by: 4)
        return (
            starts.count { pixels[$0] > 64 && pixels[$0 + 2] < 16 },
            starts.count { pixels[$0 + 2] > 64 && pixels[$0] < 16 }
        )
    }
    try #require(ink().red > 100)
    hosted.surface.traitOverrides.horizontalSizeClass = .regular
    hosted.layoutSurface()
    #expect(ink().red == 0)
    #expect(ink().blue > 100)
}
