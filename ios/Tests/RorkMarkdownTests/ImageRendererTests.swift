import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// Returns a document whose images a renderer draws, once it is laid out.
@MainActor
private func imageDocument(
    _ text: String,
    renderer: some MarkdownImageRenderer
) async -> DocumentStorage {
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style
    )
    document.layout.setImageRenderer(ImageRenderer(renderer))
    document.update(text: text, isComplete: true)
    await document.layout.waitForLayout()
    return document
}

extension DocumentLayout {
    fileprivate var allImages: [PlacedImage] {
        images(in: CGRect(x: 0, y: 0, width: width, height: height))
    }
}

@MainActor
@Test("A renderer with other sizes moves the boxes and keeps the text at the anchor in place")
func newRendererLaysOutImages() async throws {
    let text = "Before\n\n![a](a.png)\n\nBetween ![b](b.png)\n\nAfter"
    let document = await imageDocument(text, renderer: BoxRenderer())
    let layout = document.layout
    let fragments = layout.allFragments()
    let last = try #require(fragments.last)
    layout.anchor = last.top + 3
    var shifts: [CGFloat] = []
    layout.onChange = { shifts.append($0) }

    layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    await layout.waitForLayout()
    #expect(shifts.isEmpty)
    #expect(layout.allFragments().map(\.serial) == fragments.map(\.serial))

    let size = CGSize(width: 80, height: 120)
    layout.setImageRenderer(ImageRenderer(BoxRenderer(size: size)))
    #expect(layout.allImages.map(\.frame.height) == [60, 60])
    await layout.waitForLayout()

    let moved = layout.allFragments()
    #expect(layout.allImages.map(\.frame.size) == [size, size])
    #expect(moved.last?.serial == last.serial)
    #expect(moved.first?.serial == fragments.first?.serial)
    #expect(moved.last?.top == last.top + 120)
    #expect(shifts.reduce(0, +) == 120)

    layout.setImageRenderer(nil)
    await layout.waitForLayout()
    #expect(layout.allImages.isEmpty)
    #expect(layout.allFragments().map(\.layout.text) == ["Before", "a", "Between b", "After"])
}

@MainActor
@Test("The height of a document counts the images that are not laid out yet")
func estimatesCountImages() async {
    let size = CGSize(width: 300, height: 200)
    let text = Array(repeating: "![a](a.png)", count: 20).joined(separator: "\n\n")
    let document = DocumentStorage(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: { _ in }
    )
    document.update(text: text, isComplete: true)
    document.layout.setImageRenderer(ImageRenderer(BoxRenderer(size: size)))
    let estimate = document.layout.height
    let exact = await imageDocument(text, renderer: BoxRenderer(size: size)).layout.height
    #expect(abs(estimate - exact) < exact / 20)
}

@MainActor
@Test("A new renderer draws a list that a replacement made shorter than its laid-out part")
func newRendererDrawsShortenedList() {
    func list(itemCount: Int) -> TestDocument {
        TestDocument([
            .list(
                TestList(
                    items: (1...itemCount).map { _ in (nil, [.paragraph([.image("a.png", "a")])]) }
                )
            )
        ])
    }
    let layout = DocumentLayout(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        schedule: { _ in }
    )
    layout.synchronousBudget = .zero
    let long = list(itemCount: 400)
    layout.show(long)
    layout.ensureLayout(in: 0..<300)
    layout.anchor = 6_000
    layout.ensureLayout(in: 6_000..<6_300)
    layout.update(from: long, to: list(itemCount: 10))
    layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    layout.anchor = 0
    layout.ensureLayout(in: 0..<300)
    #expect(!layout.allImages.isEmpty)
}

@MainActor
@Test("A copied image is its alternative text")
func copiedImageIsItsAlternativeText() async throws {
    let source = "A ![red cat](a.png) sleeps.\n\n![](b.png)\n\n| ![x](c.png) |\n| --- |"
    let layout = await imageDocument(source, renderer: BoxRenderer()).layout
    let start = try #require(layout.textStart)
    let end = try #require(layout.textEnd)
    #expect(layout.copy(from: start, to: end).plainText == "A red cat sleeps.\n\n\n\nx")
    let image = (
        DocumentTextPosition(fragment: start.fragment, offset: 2),
        DocumentTextPosition(fragment: start.fragment, offset: 3)
    )
    #expect(layout.copy(from: image.0, to: image.1).plainText == "red cat")
}

/// Shows an image from a cache in red, and a gray placeholder until the cache has it.
private struct CachedRenderer: MarkdownImageRenderer {
    @MainActor
    final class Cache {
        var images: Set<String> = []
    }

    let cache: Cache

    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize {
        .fixed(CGSize(width: 100, height: 100))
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
@Test("An image from a cache shows in the pass that brings its document back on screen")
func cachedImageShowsAtOnce() async throws {
    let cache = CachedRenderer.Cache()
    let document = await imageDocument(
        "![a](a.png) ![b](b.png)\n\nText",
        renderer: CachedRenderer(cache: cache)
    )
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    window.addSubview(surface)
    window.isHidden = false
    surface.layout = document.layout
    surface.layoutIfNeeded()
    let red = UIColor(Color.red).resolvedColor(with: surface.traitCollection).cgColor
    func redCount() -> Int {
        fillColors(in: surface.layer).count { color in
            zip(color.components ?? [], red.components ?? []).allSatisfy { abs($0 - $1) < 0.01 }
        }
    }
    #expect(redCount() == 0)

    cache.images = ["a.png", "b.png"]
    surface.layout = nil
    surface.layoutIfNeeded()
    surface.layout = document.layout
    surface.layoutIfNeeded()
    #expect(redCount() == 2)
}

@MainActor
@Test("Images near the screen get their views in spare time, and images far from it have none")
func imagesOffScreenGetViewsInSpareTime() async throws {
    let queue = IdleQueue(now: { 0 })
    let paragraphs = (0..<20).map { "![\($0)](\($0).png)" }
    let size = CGSize(width: 100, height: 200)
    let document = await imageDocument(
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
    surface.idleQueue = queue
    surface.layout = document.layout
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
    let document = await imageDocument(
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
    surface.layout = document.layout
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
    let document = await imageDocument("![a](a.png) ![b](b.png)", renderer: BoxRenderer())
    let window = try makeWindow()
    let page = UIViewController()
    window.rootViewController = page
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: window.bounds)
    page.view.addSubview(surface)
    surface.layout = document.layout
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

    surface.layout = nil
    surface.layoutIfNeeded()
    #expect(sidebar.children.isEmpty)
}

@MainActor
@Test("An image view's controller stays while something it presents is open")
func presentedControllerKeepsItsPresenter() async throws {
    let document = await imageDocument("![a](a.png)", renderer: BoxRenderer())
    let window = try makeWindow()
    let page = UIViewController()
    window.rootViewController = page
    window.isHidden = false
    weak var presenter: UIViewController?
    var cover: UIViewController? = UIViewController()
    try autoreleasepool {
        let surface = MarkdownSurfaceView(frame: window.bounds)
        page.view.addSubview(surface)
        surface.layout = document.layout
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
    let document = await imageDocument("![a](a.png)", renderer: BoxRenderer())
    let window = try makeWindow()
    let page = UIViewController()
    let navigation = UINavigationController(rootViewController: page)
    window.rootViewController = navigation
    window.isHidden = false
    let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 200, height: 40))
    navigation.navigationBar.addSubview(surface)
    surface.layout = document.layout
    surface.layoutIfNeeded()
    #expect(imageViews(in: surface).count == 1)
    #expect(navigation.viewControllers == [page])
}

@MainActor
@Test("A linked image opens its link, and no selection starts on an image")
func linkedImageOpensItsLink() async throws {
    let document = await imageDocument(
        "[![Save](b.png)](https://example.com) and text",
        renderer: BoxRenderer()
    )
    let window = try makeWindow()
    let surface = MarkdownSurfaceView(frame: window.bounds)
    window.addSubview(surface)
    window.isHidden = false
    surface.layout = document.layout
    surface.layoutIfNeeded()
    let box = try #require(document.layout.allImages.first).frame
    let center = CGPoint(x: box.midX, y: box.midY)
    #expect(surface.link(at: center)?.destination == "https://example.com")
    let interaction = UITextInteraction(for: .nonEditable)
    #expect(!surface.interactionShouldBegin(interaction, at: center))
    let beside = CGPoint(x: box.maxX + 20, y: box.maxY)
    #expect(surface.interactionShouldBegin(interaction, at: beside))
}

/// A change that a test makes the first time that the main actor asks for the size of an image.
@MainActor
private final class ChangeFromARenderer {
    var change: (() -> Void)?

    func make() {
        let change = change
        self.change = nil
        change?()
    }
}

private struct ChangingRenderer: MarkdownImageRenderer {
    let source: ChangeFromARenderer

    nonisolated static func == (first: ChangingRenderer, second: ChangingRenderer) -> Bool {
        first.source === second.source
    }

    /// Returns one size for every image, and makes the change of the test.
    ///
    /// Isolation holds because the renderer looks at the thread first, as jobs also ask for sizes.
    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize {
        if Thread.isMainThread {
            MainActor.assumeIsolated { source.make() }
        }
        return .fixed(CGSize(width: 40, height: 60))
    }

    func makeBody(image: MarkdownImage) -> some View {
        EmptyView()
    }
}

/// A call that asks for the size of an image on the main actor.
enum CallThatAsksForImages: CaseIterable {
    case newText
    case firstLayout
    case newWidth
    case proposedWidth
}

@MainActor
@Test(
    "An app can change a document while it gives the size of an image",
    arguments: CallThatAsksForImages.allCases,
    [false, true]
)
func imageSizeChangesTheDocument(call: CallThatAsksForImages, replacesText: Bool) async {
    let text = "One\n\n![a](a.png)\n\n- Two\n\n  ![b](b.png)\n\n"
    let source = ChangeFromARenderer()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    let layout = document.layout
    layout.setImageRenderer(ImageRenderer(ChangingRenderer(source: source)))
    layout.estimatesNewWidths = true
    if call != .newText {
        document.update(text: text, isComplete: false)
    }
    if call == .newWidth || call == .proposedWidth {
        layout.ensureLayout(in: 0..<20)
        layout.didDraw()
    }
    source.change = {
        _ = layout.height(forProposedWidth: 100)
        if replacesText {
            document.update(text: "Three\n\n![c](c.png)\n", isComplete: false)
        } else {
            document.append("Three\n\n![c](c.png)\n")
        }
        _ = layout.height(forProposedWidth: 150)
    }
    switch call {
    case .newText: document.update(text: text, isComplete: false)
    case .firstLayout: layout.ensureLayout(in: 0..<400)
    case .newWidth: layout.setWidth(200)
    case .proposedWidth: _ = layout.height(forProposedWidth: 200)
    }
    #expect(source.change == nil)
    await layout.waitForLayout()
    #expect(document.text == (replacesText ? "" : text) + "Three\n\n![c](c.png)\n")
    let width: CGFloat =
        switch call {
        case .newText, .firstLayout: 150
        case .newWidth: 200
        case .proposedWidth: LayoutSample.width
        }
    #expect(layout.width == width)

    let other = DocumentStorage(width: layout.width, style: TextSize.standard.style)
    other.layout.setImageRenderer(layout.imageRenderer)
    other.update(text: document.text, isComplete: false)
    await other.layout.waitForLayout()
    #expect(layout.allFragments().map(\.top) == other.layout.allFragments().map(\.top))
    #expect(layout.height == other.layout.height)
}

@MainActor
@Test("Of two changes that an app makes during a third one, the later one wins")
func laterChangeWins() async {
    let source = ChangeFromARenderer()
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    let layout = document.layout
    layout.setImageRenderer(ImageRenderer(ChangingRenderer(source: source)))
    source.change = {
        document.update(text: "From the renderer", isComplete: false)
    }
    layout.onHeightChange = { _ in
        layout.onHeightChange = nil
        document.update(text: "From the new height", isComplete: false)
    }
    document.update(text: "![a](a.png)", isComplete: false)
    await layout.waitForLayout()
    #expect(source.change == nil && layout.onHeightChange == nil)
    #expect(layout.allFragments().map(\.layout.text) == [document.text])
    #expect(document.text == "From the new height")
}

@MainActor
@Test("The estimated height of a paragraph of images counts each of them")
func paragraphOfImagesHasAnEstimatedHeight() async {
    let images = (0..<12).map { "![\($0)](\($0).png)" }.joined(separator: "\n")
    let document = await imageDocument(
        "Before\n\n" + images + "\n\n" + images,
        renderer: BoxRenderer(size: CGSize(width: LayoutSample.width, height: 50))
    )
    let layout = document.layout
    layout.didDraw()
    layout.estimatesNewWidths = true
    let height = layout.height(forProposedWidth: LayoutSample.width - 1)
    #expect(height > 24 * 50)
}
