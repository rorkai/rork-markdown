@testable import RorkMarkdown
import Testing
import UIKit

/// Surfaces that lie one above the other in a scroll view and share an ``IdleQueue``.
///
/// Each shows a text with a number of images that are a point wide and high, so that all of them fit on a
/// few lines.
@MainActor
private struct TinyImages {
    private let time: TestTime
    private let queue: IdleQueue
    private let scrollView: UIScrollView
    private(set) var surfaces: [MarkdownSurfaceView] = []

    /// How many images have a view in each surface.
    var viewCounts: [Int] { surfaces.map(\.imageHosts.count) }

    /// Whether the queue has nothing left to do and no surface in the window asks for a layout.
    var isAtRest: Bool {
        !queue.hasWaitingWork
            && !surfaces.contains { $0.window != nil && $0.layer.needsLayout() }
    }

    init() throws {
        let time = TestTime()
        self.time = time
        queue = IdleQueue(now: { time.now })
        let window = try makeWindow()
        window.isHidden = false
        scrollView = UIScrollView(frame: window.bounds)
        window.addSubview(scrollView)
    }

    /// Returns a text with some images that is laid out.
    static func text(_ count: Int) async -> DocumentStorage {
        let size = CGSize(width: 1, height: 1)
        return await imageDocument(
            (0..<count).map { "![](\($0))" }.joined(),
            renderer: BoxRenderer(size: size)
        )
    }

    /// Shows a surface again that left the window.
    func bringBack(_ index: Int) {
        scrollView.addSubview(surfaces[index])
    }

    /// Scrolls the surfaces up.
    func scroll(to offset: CGFloat) {
        scrollView.contentOffset.y = offset
    }

    /// Adds a surface for each text, 200 points below the one before.
    ///
    /// - Parameters:
    ///   - texts: The texts from top to bottom.
    ///   - top: Where the first of them starts, in points from the top of the screen, or `nil` for the
    ///     place below the last surface.
    mutating func add(_ texts: DocumentStorage..., at top: CGFloat? = nil) {
        let top = top ?? CGFloat(surfaces.count) * 200
        for (index, text) in texts.enumerated() {
            let surface = MarkdownSurfaceView(
                frame: CGRect(
                    x: 0,
                    y: top + CGFloat(index) * 200,
                    width: scrollView.bounds.width,
                    height: 200
                )
            )
            surface.idleQueue = queue
            surface.layout = text.layout
            scrollView.addSubview(surface)
            surfaces.append(surface)
        }
    }

    /// Starts a new frame and lays out the surfaces in the window that ask for it.
    func showNextFrame() {
        time.now += 0.01
        queue.startTurn()
        for surface in surfaces where surface.window != nil {
            surface.layoutIfNeeded()
        }
    }

    /// Shows frames and does a piece of the waiting work after each, until nothing is left to do.
    func rest() {
        for _ in 0..<2_000 where !isAtRest {
            showNextFrame()
            queue.doWaitingWork()
        }
    }
}

/// A list can show many texts for the first time in one frame.
@MainActor
@Test("A frame makes the views of forty images, and the other images on screen wait for spare time")
func frameMakesViewsOfFortyImages() async throws {
    let texts = [await TinyImages.text(30), await TinyImages.text(30), await TinyImages.text(40)]
    var images = try TinyImages()
    images.add(texts[0], texts[1])
    images.showNextFrame()
    #expect(images.viewCounts == [30, 10])

    images.surfaces[1].setNeedsLayout()
    images.showNextFrame()
    #expect(images.viewCounts == [30, 10])

    images.rest()
    #expect(images.viewCounts == [30, 30])

    images.add(texts[2])
    images.showNextFrame()
    #expect(images.viewCounts == [30, 30, 40])
}

@MainActor
@Test("A text and all texts together have a limit for the views of their images")
func viewsOfImagesHaveALimit() async throws {
    let texts = [await TinyImages.text(500), await TinyImages.text(500), await TinyImages.text(20)]
    var images = try TinyImages()
    images.add(texts[0])
    images.rest()
    #expect(images.viewCounts == [400])

    images.add(texts[1])
    images.rest()
    images.add(texts[2])
    images.rest()
    #expect(images.viewCounts == [400, 400, 0])
    #expect(images.isAtRest)

    images.surfaces[0].removeFromSuperview()
    images.rest()
    #expect(images.viewCounts == [400, 400, 20])

    images.bringBack(0)
    images.rest()
    #expect(images.viewCounts == [380, 400, 20])
}

@MainActor
@Test("Images on the screen get their views before those of other texts below it")
func imagesOnTheScreenComeFirst() async throws {
    let texts = [await TinyImages.text(500), await TinyImages.text(500), await TinyImages.text(20)]
    var images = try TinyImages()
    images.add(texts[0], texts[1], at: 820)
    images.rest()
    #expect(images.viewCounts == [400, 400])

    images.add(texts[2], at: 0)
    images.rest()
    #expect(images.viewCounts.last == 20)
    #expect(images.viewCounts.reduce(0, +) == 800)
    #expect(images.isAtRest)
}

@MainActor
@Test("Images on the screen get the room of images that scroll off it")
func imagesOnTheScreenTakeRoomFromImagesThatLeaveIt() async throws {
    let texts = [await TinyImages.text(500), await TinyImages.text(500), await TinyImages.text(20)]
    var images = try TinyImages()
    images.add(texts[0], texts[1])
    images.rest()
    images.add(texts[2])
    images.rest()
    #expect(images.viewCounts == [400, 400, 0])

    images.scroll(to: 210)
    images.rest()
    #expect(images.viewCounts == [380, 400, 20])
}

/// A list keeps the cells of rows that left the screen hidden in its window.
@MainActor
@Test("Images on the screen get the room of images in a hidden text")
func imagesOnTheScreenTakeRoomFromAHiddenText() async throws {
    let texts = [await TinyImages.text(500), await TinyImages.text(500), await TinyImages.text(20)]
    var images = try TinyImages()
    images.add(texts[0], texts[1])
    images.rest()
    images.surfaces[0].isHidden = true
    images.add(texts[2])
    images.rest()
    #expect(images.viewCounts == [380, 400, 20])
}
