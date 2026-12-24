import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// Returns a reply whose images a renderer draws, once it is laid out.
@MainActor
private func imageReply(
    _ text: String,
    renderer: some MarkdownImageRenderer
) async -> ReplyDocument {
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true
    )
    document.layout.setImageRenderer(ImageRenderer(renderer))
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    return document
}

extension ReplyLayout {
    fileprivate var allImages: [PlacedImage] {
        images(in: CGRect(x: 0, y: 0, width: width, height: height))
    }
}

@MainActor
@Test("A renderer with other sizes moves the boxes and keeps the text at the anchor in place")
func newRendererLaysOutImages() async throws {
    let text = "Before\n\n![a](a.png)\n\nBetween ![b](b.png)\n\nAfter"
    let document = await imageReply(text, renderer: BoxRenderer())
    let reply = document.layout
    let units = reply.allUnits()
    let last = try #require(units.last)
    reply.anchor = last.top + 3
    var shifts: [CGFloat] = []
    reply.onChange = { shifts.append($0) }

    reply.setImageRenderer(ImageRenderer(BoxRenderer()))
    await reply.laidOut()
    #expect(shifts.isEmpty)
    #expect(reply.allUnits().map(\.serial) == units.map(\.serial))

    let size = CGSize(width: 80, height: 120)
    reply.setImageRenderer(ImageRenderer(BoxRenderer(size: size)))
    #expect(reply.allImages.map(\.frame.height) == [60, 60])
    await reply.laidOut()

    let moved = reply.allUnits()
    #expect(reply.allImages.map(\.frame.size) == [size, size])
    #expect(moved.last?.serial == last.serial)
    #expect(moved.first?.serial == units.first?.serial)
    #expect(moved.last?.top == last.top + 120)
    #expect(shifts.reduce(0, +) == 120)

    reply.setImageRenderer(nil)
    await reply.laidOut()
    #expect(reply.allImages.isEmpty)
    #expect(reply.allUnits().map(\.layout.text) == ["Before", "a", "Between b", "After"])
}

@MainActor
@Test("The height of a reply counts the images that are not laid out yet")
func estimatesCountImages() async {
    let size = CGSize(width: 300, height: 200)
    let text = Array(repeating: "![a](a.png)", count: 20).joined(separator: "\n\n")
    let document = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true,
        schedule: { _ in }
    )
    document.update(text: text, isComplete: true)
    document.layout.setImageRenderer(ImageRenderer(BoxRenderer(size: size)))
    let estimate = document.layout.height
    let exact = await imageReply(text, renderer: BoxRenderer(size: size)).layout.height
    #expect(abs(estimate - exact) < exact / 20)
}

@MainActor
@Test("A new renderer draws a list that a replacement made shorter than its laid-out part")
func newRendererDrawsShortenedList() {
    func show(itemCount: Int, in reply: ReplyLayout) {
        let list = TestDocument([
            .list(
                TestList(
                    items: (1...itemCount).map { _ in (nil, [.paragraph([.image("a.png", "a")])]) }
                )
            )
        ])
        var replacement = PatchChanges()
        replacement.isFullReplacement = true
        reply.apply(replacement, blocks: list.blocks, source: list.source, plainTextFrom: nil)
    }
    let reply = ReplyLayout(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: true,
        schedule: { _ in }
    )
    reply.synchronousBudget = .zero
    show(itemCount: 400, in: reply)
    reply.ensureLayout(in: 0..<300)
    reply.anchor = 6_000
    reply.ensureLayout(in: 6_000..<6_300)
    show(itemCount: 10, in: reply)
    reply.setImageRenderer(ImageRenderer(BoxRenderer()))
    reply.anchor = 0
    reply.ensureLayout(in: 0..<300)
    #expect(!reply.allImages.isEmpty)
}

@MainActor
@Test("A copied image is its alternative text")
func copiedImageIsItsAlternativeText() async throws {
    let source = "A ![red cat](a.png) sleeps.\n\n![](b.png)\n\n| ![x](c.png) |\n| --- |"
    let reply = await imageReply(source, renderer: BoxRenderer()).layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    #expect(reply.copiedText(from: start, to: end) == "A red cat sleeps.\n\n\n\nx")
    let image = (
        ReplyTextPosition(unit: start.unit, offset: 2),
        ReplyTextPosition(unit: start.unit, offset: 3)
    )
    #expect(reply.copiedText(from: image.0, to: image.1) == "red cat")
}

/// Shows an image from a cache in red, and a gray placeholder until the cache has it.
private struct CachedRenderer: MarkdownImageRenderer {
    @MainActor
    final class Cache {
        var images: Set<String> = []
    }

    let cache: Cache

    nonisolated func size(of image: MarkdownImage, in context: MarkdownImageContext) -> CGSize? {
        CGSize(width: 100, height: 100)
    }

    func makeBody(image: MarkdownImage) -> some View {
        cache.images.contains(image.source) ? Color.red : Color.gray
    }

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.cache === rhs.cache
    }
}

/// Returns the colors that the layers of a view fill, at any depth below it.
@MainActor
private func fillColors(in layer: CALayer) -> [CGColor] {
    guard !layer.isHidden else {
        return []
    }
    return [layer.backgroundColor].compactMap(\.self)
        + (layer.sublayers ?? []).flatMap(fillColors(in:))
}

@MainActor
@Test("An image from a cache shows in the pass that brings its reply back on screen")
func cachedImageShowsAtOnce() async throws {
    let cache = CachedRenderer.Cache()
    let document = await imageReply(
        "![a](a.png) ![b](b.png)\n\nText",
        renderer: CachedRenderer(cache: cache)
    )
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    window.addSubview(surface)
    window.isHidden = false
    surface.reply = document.layout
    surface.layoutIfNeeded()
    let red = UIColor(Color.red).resolvedColor(with: surface.traitCollection).cgColor
    func redCount() -> Int {
        fillColors(in: surface.layer).count { color in
            zip(color.components ?? [], red.components ?? []).allSatisfy { abs($0 - $1) < 0.01 }
        }
    }
    #expect(redCount() == 0)

    cache.images = ["a.png", "b.png"]
    surface.reply = nil
    surface.layoutIfNeeded()
    surface.reply = document.layout
    surface.layoutIfNeeded()
    #expect(redCount() == 2)
}

@MainActor
@Test("Images near the screen get their views in spare time, and images far from it have none")
func imagesOffScreenGetViewsInSpareTime() async throws {
    let queue = SpareTimeQueue(now: { 0 })
    let paragraphs = (0..<20).map { "![\($0)](\($0).png)" }
    let size = CGSize(width: 100, height: 200)
    let document = await imageReply(
        paragraphs.joined(separator: "\n\n"),
        renderer: BoxRenderer(size: size)
    )
    let window = try makeWindow()
    window.isHidden = false
    let scrollView = UIScrollView(frame: window.bounds)
    window.addSubview(scrollView)
    scrollView.contentSize = CGSize(width: LayoutSample.width, height: document.layout.height)
    let surface = MarkdownSurfaceView(
        frame: CGRect(origin: .zero, size: scrollView.contentSize)
    )
    surface.spareTimeQueue = queue
    surface.reply = document.layout
    scrollView.addSubview(surface)
    func shownImages() -> [CGFloat] {
        surface.layoutIfNeeded()
        return imageViews(in: surface).filter { !$0.isHidden }.map(\.frame.minY).sorted()
    }
    let tops = document.layout.allImages.map { $0.frame.minY.rounded() }
    let onScreen = tops.filter { $0 < 800 }
    #expect(shownImages().map { $0.rounded() } == onScreen)

    for _ in 0..<50 where queue.hasWaitingWork {
        queue.startTurn()
        queue.doWaitingWork()
    }
    let near = tops.filter { $0 < 1_200 }
    #expect(near.count > onScreen.count)
    #expect(shownImages().map { $0.rounded() } == near)

    scrollView.contentOffset.y = scrollView.contentSize.height - 800
    #expect(shownImages().allSatisfy { $0 > 1_200 })
}

/// Returns the hosting views below a view.
@MainActor
private func imageViews(in view: UIView) -> [UIView] {
    view.subviews.flatMap { subview in
        String(describing: type(of: subview)).hasPrefix("_UIHostingView")
            ? [subview] : imageViews(in: subview)
    }
}

@MainActor
@Test("VoiceOver reaches an image after its sentence, or its link when it is in one")
func voiceOverReachesImages() async throws {
    let document = await imageReply(
        """
        Tap ![Share](a.png) or [![Save](b.png)](https://example.com).

        ![A cat](c.png)

        ![](d.png)

        [![](e.png)](https://example.com/e)

        # ![Logo](f.png)
        """,
        renderer: BoxRenderer()
    )
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    surface.reply = document.layout
    func labels() -> [String] {
        (surface.accessibilityElements ?? []).map {
            ($0 as? UIAccessibilityElement)?.accessibilityLabel ?? "view"
        }
    }
    let link = "https://example.com/e"
    let sentence = ["Tap Share or Save.", "Save"]
    #expect(labels() == sentence + ["Share", "A cat", link, "Logo", "Logo"])
    let elements = (surface.accessibilityElements ?? []).compactMap {
        $0 as? UIAccessibilityElement
    }
    let headings = elements.filter { $0.accessibilityTraits.contains(.header) }
    #expect(headings.map(\.accessibilityLabel) == ["Logo"])
    let links = elements.filter { $0.accessibilityTraits.contains(.link) }
    #expect(links.map(\.accessibilityLabel) == ["Save", link])
    #expect(links.allSatisfy { $0.accessibilityTraits == [.link, .image] })

    window.addSubview(surface)
    window.isHidden = false
    surface.layoutIfNeeded()
    #expect(
        labels() == sentence + ["view", "view", "view", link, "Logo", "view"]
    )
    let views = (surface.accessibilityElements ?? []).compactMap { $0 as? UIView }
    let boxes = document.layout.allImages.filter { $0.image.linkDestination == nil }
        .map { $0.frame.minY.rounded() }
    #expect(views.map { $0.frame.minY.rounded() } == boxes)
}

@MainActor
@Test("The page is the parent of the controllers of image views while it shows them")
func pageIsParentOfImageControllers() async throws {
    let document = await imageReply("![a](a.png) ![b](b.png)", renderer: BoxRenderer())
    let window = try makeWindow()
    let page = UIViewController()
    window.rootViewController = page
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: window.bounds)
    page.view.addSubview(surface)
    surface.reply = document.layout
    surface.layoutIfNeeded()
    #expect(page.children.count == 2)

    surface.removeFromSuperview()
    #expect(page.children.isEmpty)
    page.view.addSubview(surface)
    #expect(page.children.count == 2)

    let sidebar = UIViewController()
    window.addSubview(sidebar.view)
    sidebar.view.addSubview(surface)
    surface.setNeedsLayout()
    surface.layoutIfNeeded()
    #expect(page.children.isEmpty)
    #expect(sidebar.children.count == 2)

    surface.reply = nil
    surface.layoutIfNeeded()
    #expect(sidebar.children.isEmpty)
}

@MainActor
@Test("An image view's controller stays while something it presents is open")
func presentedControllerKeepsItsPresenter() async throws {
    let document = await imageReply("![a](a.png)", renderer: BoxRenderer())
    let window = try makeWindow()
    let page = UIViewController()
    window.rootViewController = page
    window.isHidden = false
    weak var presenter: UIViewController?
    var cover: UIViewController? = UIViewController()
    try autoreleasepool {
        let surface = MarkdownSurfaceView(frame: window.bounds)
        page.view.addSubview(surface)
        surface.reply = document.layout
        surface.layoutIfNeeded()
        presenter = page.children.first
        surface.removeFromSuperview()
        try #require(presenter).present(#require(cover), animated: false)
    }
    #expect(presenter != nil)
    #expect(page.children.isEmpty)

    autoreleasepool {
        cover = nil
    }
    #expect(presenter == nil)
}

@MainActor
@Test("The controller of an image view in a navigation bar is not a page of the navigation stack")
func navigationStackKeepsItsPages() async throws {
    let document = await imageReply("![a](a.png)", renderer: BoxRenderer())
    let window = try makeWindow()
    let page = UIViewController()
    let navigation = UINavigationController(rootViewController: page)
    window.rootViewController = navigation
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 200, height: 40))
    navigation.navigationBar.addSubview(surface)
    surface.reply = document.layout
    surface.layoutIfNeeded()
    #expect(imageViews(in: surface).count == 1)
    #expect(navigation.viewControllers == [page])
}

@MainActor
@Test("A linked image opens its link, and no selection starts on an image")
func linkedImageOpensItsLink() async throws {
    let document = await imageReply(
        "[![Save](b.png)](https://example.com) and text",
        renderer: BoxRenderer()
    )
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    window.addSubview(surface)
    window.isHidden = false
    surface.reply = document.layout
    surface.layoutIfNeeded()
    let box = try #require(document.layout.allImages.first).frame
    let center = CGPoint(x: box.midX, y: box.midY)
    #expect(surface.link(at: center)?.destination == "https://example.com")
    let interaction = UITextInteraction(for: .nonEditable)
    #expect(!surface.interactionShouldBegin(interaction, at: center))
    let beside = CGPoint(x: box.maxX + 20, y: box.maxY)
    #expect(surface.interactionShouldBegin(interaction, at: beside))
}
