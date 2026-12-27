import Foundation
import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test("A drag that starts on the text scrolls the enclosing scroll view")
func dragOnTextScrolls() {
    let scrollView = UIScrollView()
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 200, height: 200))
    scrollView.addSubview(surface)
    #expect(surface.gestureRecognizerShouldBegin(scrollView.panGestureRecognizer))
}

@Test("A fragment of a code block scrolled past its end draws no columns")
func fragmentScrolledPastItsEndDrawsNoColumns() {
    let fragment = CGRect(x: 0, y: 0, width: 320, height: 640)
    #expect(MarkdownSurfaceView.cardColumns(of: fragment, near: 15_000..<15_320).isEmpty)
    #expect(MarkdownSurfaceView.cardColumns(of: fragment, near: 0..<320).map(\.index) == [0])
}

@MainActor
@Test("A view adds the interaction that selects text at the frame after it joins a window")
func textInteractionFollowsAtNextFrame() throws {
    let frames = Frames()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.layout = document.layout
    surface.allowsTextSelection = true
    #expect(frames.scheduled == 0)
    window.addSubview(surface)
    #expect(!surface.interactions.contains { $0 is UITextInteraction })
    frames.run()
    #expect(surface.interactions.contains { $0 is UITextInteraction })
}

@MainActor
@Test("A view on screen adds the interaction that selects text as soon as selection turns on")
func textInteractionReturnsAtOnce() throws {
    let frames = Frames()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        nextFrame: { frames.schedule($0) }
    )
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.layout = document.layout
    surface.allowsTextSelection = true
    window.addSubview(surface)
    frames.run()
    surface.allowsTextSelection = false
    #expect(!surface.interactions.contains { $0 is UITextInteraction })
    surface.allowsTextSelection = true
    #expect(surface.interactions.contains { $0 is UITextInteraction })
}

@MainActor
@Test("A long document builds a card for a code block at each frame while its first screen waits")
func longDocumentBuildsCodeCardsBeforeFirstScreen() async throws {
    let jobs = HeldJobs()
    let frames = Frames()
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: jobs.schedule,
        nextFrame: { frames.schedule($0) },
        largeTextLength: 64
    )
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    window.addSubview(surface)
    window.isHidden = false
    surface.layout = document.layout
    surface.layoutIfNeeded()
    document.update(
        text: String(repeating: "```swift\nlet a = 1\n```\n\n", count: 40),
        isComplete: true
    )
    await jobs.held()
    surface.layoutIfNeeded()
    #expect(document.layout.waitsForFirstScreen)
    frames.run()
    #expect(surface.subviews.flatMap(\.subviews).filter(\.isHidden).count == 1)
    for _ in 0..<4 {
        frames.run()
    }
    #expect(surface.subviews.flatMap(\.subviews).filter(\.isHidden).count == 4)
}

@MainActor
@Test("A code block shows the hidden card that the window's pool kept from a view that left")
func codeBlockTakesPooledCardOfViewThatLeft() async throws {
    let window = try makeWindow()
    window.isHidden = false
    weak var card: CardView?
    do {
        let first = await surfaceShowingCode(in: window)
        let shown = try #require(codeCards(in: first).first)
        card = shown
        first.layout = nil
        first.removeFromSuperview()
    }
    #expect(card?.isHidden == true)
    #expect(card?.superview == nil)
    let second = await surfaceShowingCode(in: window)
    #expect(codeCards(in: second).count == 1)
    #expect(codeCards(in: second).first === card)
    #expect(card?.isHidden == false)
}

@MainActor
@Test("Eight views that a reload clears and fills again show their code on the cards they had")
func reloadedViewsKeepTheirCodeCards() async throws {
    let window = try makeWindow()
    window.isHidden = false
    var surfaces: [MarkdownSurfaceView] = []
    for _ in 0..<8 {
        surfaces.append(await surfaceShowingCode(in: window))
    }
    let layouts = surfaces.compactMap(\.layout)
    let before = surfaces.flatMap(codeCards(in:))
    #expect(before.count == 8)
    for surface in surfaces {
        surface.layout = nil
    }
    for (surface, layout) in zip(surfaces, layouts) {
        surface.layout = layout
        surface.layoutIfNeeded()
    }
    let shown = surfaces.flatMap { codeCards(in: $0).filter { !$0.isHidden } }
    #expect(shown.count == 8)
    let built = shown.filter { card in !before.contains { $0 === card } }
    #expect(built.isEmpty)
}

@MainActor
@Test("A pool whose window went away builds no spare card in a view outside every window")
func poolOfReleasedWindowBuildsNoSpareCard() throws {
    let queue = IdleQueue(now: { 0 })
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 320, height: 200))
    weak var released: UIWindow?
    let pool = try autoreleasepool {
        let window = try makeWindow()
        released = window
        return CardPool.pool(for: window)
    }
    try #require(released == nil)
    pool.buildSpareCards(in: surface, queue: queue, showedCard: false)
    for _ in 0..<3 {
        queue.startTurn()
        queue.doWaitingWork()
    }
    #expect(codeCards(in: surface).isEmpty)
    #expect(pool.cards.isEmpty)
}

@MainActor
@Test(
    "A view starts loading the copy symbols of its document's code blocks when it gets the document"
)
func viewLoadsCopySymbolsWithItsDocument() throws {
    var style = TextSize.standard.style
    style.codeHeader?.font = .systemFont(ofSize: 91)
    let size = try #require(style.codeHeader?.symbolSize)
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 320, height: 200))
    #expect(!CardView.hasSymbols(pointSize: size))
    surface.layout = document.layout
    #expect(CardView.hasSymbols(pointSize: size))
}

@MainActor
@Test("A link whose address still arrives looks like a link but opens nothing and reads as text")
func linkWithoutAddress() async throws {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 200)
    )
    func labels(with trait: UIAccessibilityTraits) -> [String] {
        (surface.accessibilityElements ?? []).compactMap { $0 as? UIAccessibilityElement }
            .filter { $0.accessibilityTraits.contains(trait) }.compactMap(\.accessibilityLabel)
    }

    document.update(text: "[Docs](https://exam", isComplete: false)
    await document.layout.waitForLayout()
    surface.layout = document.layout
    #expect(labels(with: .staticText) == ["Docs"])
    #expect(labels(with: .link).isEmpty)
    #expect(document.layout.link(at: CGPoint(x: 5, y: 10)) == nil)

    document.update(text: "[Docs](https://example.com) now", isComplete: false)
    await document.layout.waitForLayout()
    surface.accessibilityElements = nil
    #expect(labels(with: .link) == ["Docs"])
    #expect(document.layout.link(at: CGPoint(x: 5, y: 10))?.destination == "https://example.com")
}

private let longWord = String(repeating: "wide", count: 40)

@MainActor
@Test(
    "A sideways scroll from VoiceOver pages the card of its element up to the ends of the content",
    arguments: [
        "```\n\(longWord)\n```",
        ["| wide column ", "| --- ", "| cell "]
            .map { String(repeating: $0, count: 20) }.joined(separator: "|\n"),
        "$$\(longWord)$$",
        "A fraction $\\frac{\(longWord)}{2}$",
    ]
)
func voiceOverPagesACard(text: String) async throws {
    let hosted = try await HostedSurface(
        text: text,
        mathDelimiters: .all
    )
    let card = try #require(hosted.surface.cards.first)
    let page = card.scrollView.bounds.width
    let end = card.scrollView.contentSize.width - page
    try #require(end > page)
    let last = hosted.surface.accessibilityElements?.last
    let element = try #require(
        ((last as? TableAccessibilityElement)?.accessibilityElement(at: 0) ?? last)
            as? UIAccessibilityElement
    )

    #expect(card.pageOffset(.left) == page)
    #expect(!element.accessibilityScroll(.right))
    #expect(!element.accessibilityScroll(.up))
    #expect(!element.accessibilityScroll(.down))
    #expect(!card.scrollView.isScrollAnimating)
    #expect(element.accessibilityScroll(.left))
    #expect(card.scrollView.isScrollAnimating != UIAccessibility.isReduceMotionEnabled)

    card.scrollView.setContentOffset(CGPoint(x: 10, y: 0), animated: false)
    #expect(card.pageOffset(.left) == page)
    #expect(card.pageOffset(.right) == 0)
    card.scrollView.setContentOffset(CGPoint(x: end - 10, y: 0), animated: false)
    #expect(card.pageOffset(.left) == end)
    card.scrollView.setContentOffset(CGPoint(x: end, y: 0), animated: false)
    #expect(!element.accessibilityScroll(.left))
    #expect(!card.scrollView.isScrollAnimating)
    let previous = try #require(card.pageOffset(.right))
    #expect(abs(previous.remainder(dividingBy: page)) < 0.01)
    #expect(element.accessibilityScroll(.right))
}

@MainActor
@Test("VoiceOver touches a link on its text, also when the link runs over two lines")
func activationPointIsOnTheLink() async throws {
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 200)
    )
    var linksOnTwoLines = 0
    for count in 1...20 {
        let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
        let words = String(repeating: "word ", count: count)
        document.update(text: words + "[one two](https://example.com)", isComplete: true)
        await document.layout.waitForLayout()
        surface.layout = document.layout
        let link = try #require(
            (surface.accessibilityElements ?? []).compactMap { $0 as? UIAccessibilityElement }
                .first { $0.accessibilityTraits.contains(.link) }
        )
        let origin = UIAccessibility.convertToScreenCoordinates(surface.bounds, in: surface).origin
        let point = link.accessibilityActivationPoint
        let local = CGPoint(x: point.x - origin.x, y: point.y - origin.y)
        #expect(surface.link(at: local) != nil)
        linksOnTwoLines += document.layout.allFragments()[0].layout.links[0].frames.count - 1
    }
    #expect(linksOnTwoLines > 0)
}

@MainActor
private func surfaceShowingCode(in window: UIWindow) async -> MarkdownSurfaceView {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "```swift\nlet a = 1\n```", isComplete: true)
    await document.layout.waitForLayout()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.idleQueue = IdleQueue(now: { 0 })
    window.addSubview(surface)
    surface.layout = document.layout
    surface.layoutIfNeeded()
    return surface
}

@MainActor
private func codeCards(in surface: MarkdownSurfaceView) -> [CardView] {
    surface.subviews.flatMap(\.subviews).compactMap { $0 as? CardView }
}

@MainActor
@Test(
    "Tiles start and end on device pixels when the width of a document ends between them"
)
func tilesEndOnPixels() async throws {
    let width = LayoutSample.width + 0.2
    let document = DocumentStorage(width: width, style: TextSize.standard.style)
    document.update(
        text: """
            ## Picnic list

            This is a simple list for a **short** picnic on the weekend:
            """,
        isComplete: true
    )
    await document.layout.waitForLayout()
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: width, height: window.bounds.height)
    )
    window.addSubview(surface)
    window.isHidden = false
    surface.layout = document.layout
    surface.layoutIfNeeded()
    let scale = surface.traitCollection.displayScale
    let isOnPixel = { (value: CGFloat) in abs(value * scale - (value * scale).rounded()) < 0.001 }
    let documentBounds = CGRect(x: 0, y: 0, width: 1, height: document.layout.height)
    let fragments = document.layout.fragments(in: documentBounds)
    #expect(fragments.contains { !isOnPixel($0.layout.drawingBounds.maxX) })
    let tiles = (surface.layer.sublayers ?? []).dropFirst().filter { !($0.delegate is UIView) }
    #expect(tiles.count == fragments.count)
    for tile in tiles {
        #expect(isOnPixel(tile.frame.minX) && isOnPixel(tile.frame.maxX), "\(tile.frame)")
    }
}

/// Returns whether a view that fills a window has the pixels that a new view draws for its
/// document.
@MainActor
private func showsWhatNewViewDraws(
    _ surface: MarkdownSurfaceView,
    in window: UIWindow
) -> Bool {
    let newSurface = MarkdownSurfaceView(frame: window.bounds)
    newSurface.layout = surface.layout
    window.addSubview(newSurface)
    newSurface.layoutIfNeeded()
    CATransaction.flush()
    defer { newSurface.removeFromSuperview() }
    return Data(layerPixels(of: surface)) == Data(layerPixels(of: newSurface))
}

@MainActor
@Test(
    "Tiles that keep their pictures while a paragraph grows show what a new view draws",
    arguments: [
        ("", "Some **bold words** and a [link](https://example.com) with `code` that wrap. "),
        ("> ", "A quote with a [link](https://example.com), ~~struck~~ words, g\u{332}j\u{332}. "),
        ("- [x] ", "A task with <u>underlined gjpqy text</u> and a tail that wraps. "),
        ("", "هذا نص طويل يلتف على عدة أسطر with some Latin في الوسط. "),
        ("", "Marks e\u{301}\u{302}\u{303}\u{304} above a line of words, then 日本語 and 👩‍👩‍👧‍👦🇫🇷. "),
    ]
)
func tilesKeepPicturesOfUnchangedLines(opening: String, sentence: String) async throws {
    let text = opening + String(repeating: sentence, count: 30)
    let window = try makeWindow()
    window.isHidden = false
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.layout = document.layout
    window.addSubview(surface)
    var pictures: [AnyObject] = []
    var keptPictures = 0
    for length in stride(from: text.count * 3 / 4, to: text.count, by: 29) {
        document.update(text: String(text.prefix(length)), isComplete: false)
        await document.layout.waitForLayout()
        surface.layoutIfNeeded()
        #expect(showsWhatNewViewDraws(surface, in: window), "\(length) characters")
        let shown = (surface.layer.sublayers ?? []).compactMap { ($0 as? TileLayer)?.contents }
            .map { $0 as AnyObject }
        keptPictures += shown.count { picture in pictures.contains { $0 === picture } }
        pictures = shown
    }
    #expect(keptPictures > 0)
}

/// The color reads the theme on the main actor, because a view resolves the colors of its tiles
/// only there.
@MainActor
@Test("Every tile of a paragraph draws again after a color changes without a change of the traits")
func tilesFollowColorsThatChangeWithoutTraits() async throws {
    var theme = UIColor.black
    var style = TextSize.standard.style
    style.body.color = UIColor { _ in MainActor.assumeIsolated { theme } }
    let window = try makeWindow()
    window.isHidden = false
    let document = DocumentStorage(width: LayoutSample.width, style: style)
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.layout = document.layout
    window.addSubview(surface)
    let text = String(repeating: "Several words that fill more than one tile. ", count: 35)
    for (length, color) in [(text.count - 8, UIColor.black), (text.count, .red)] {
        theme = color
        document.update(text: String(text.prefix(length)), isComplete: false)
        await document.layout.waitForLayout()
        surface.layoutIfNeeded()
        #expect(showsWhatNewViewDraws(surface, in: window))
    }
}

@MainActor
@Test(
    "Every view that shows a document lays out again after the document grows, until it stops showing it"
)
func everyViewOfADocumentFollowsItsChanges() async {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "First step", isComplete: false)
    await document.layout.waitForLayout()
    let frame = CGRect(x: 0, y: 0, width: LayoutSample.width, height: 200)
    let first = MarkdownSurfaceView(frame: frame)
    let second = MarkdownSurfaceView(frame: frame)
    first.layout = document.layout
    second.layout = document.layout
    first.layoutIfNeeded()
    second.layoutIfNeeded()

    document.update(text: "First step\n\nSecond step", isComplete: false)
    await document.layout.waitForLayout()
    #expect(first.layer.needsLayout())
    #expect(second.layer.needsLayout())

    second.layout = nil
    first.layoutIfNeeded()
    second.layoutIfNeeded()
    document.update(text: "First step\n\nSecond step\n\nThird step", isComplete: false)
    await document.layout.waitForLayout()
    #expect(first.layer.needsLayout())
    #expect(!second.layer.needsLayout())
}

@MainActor
@Test("A scroll moves the document's anchor before the layout pass")
func scrollMovesTheAnchorBeforeTheLayoutPass() async throws {
    let text = Array(repeating: LayoutSamples.latin, count: 40).joined(separator: "\n\n")
    let hosted = try await HostedSurface(text: text)
    hosted.scrollView.contentOffset.y = 900
    #expect(hosted.document.layout.anchor == 900)
    hosted.scrollView.contentOffset.y = 0
    #expect(hosted.document.layout.anchor == 0)
}

@MainActor
@Test("VoiceOver finds the text of a fragment whose ink lies far above its box where the ink lies")
func voiceOverFrameCoversInkFarAboveItsFragment() async throws {
    let marks = String(repeating: "\u{0301}", count: 160)
    let hosted = try await HostedSurface(
        text: "An introduction.\n\nA\(marks) rises far above its line.",
        viewportHeight: 320
    )
    let fragments = hosted.document.layout.allFragments()
    try #require(fragments.count == 2)
    let ink = try #require(fragments[1].layout.verticalInkExtent)
    let element = try #require(
        (hosted.surface.accessibilityElements ?? []).compactMap { $0 as? UIAccessibilityElement }
            .first { $0.accessibilityLabel?.hasSuffix("rises far above its line.") == true }
    )
    let frame = element.accessibilityFrameInContainerSpace
    #expect(frame.minY <= fragments[1].top + ink.lowerBound)
    #expect(frame.maxY >= fragments[1].top + fragments[1].layout.height)
}
