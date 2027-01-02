@testable import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// The sizes that the views of the images tell, by the alternative texts of the images.
@MainActor
@Observable
private final class Pictures {
    var sizes: [String: CGSize] = [:]
}

private struct PictureRenderer: MarkdownImageRenderer {
    let pictures: Pictures
    var size = MarkdownImageSize.unknown

    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize {
        size
    }

    func makeBody(image: MarkdownImage) -> some View {
        PictureView(pictures: pictures, name: image.alternativeText)
    }

    nonisolated static func == (first: Self, second: Self) -> Bool {
        first.pictures === second.pictures && first.size == second.size
    }
}

private struct PictureView: View {
    let pictures: Pictures
    let name: String

    var body: some View {
        Color.gray.markdownImageSize(pictures.sizes[name])
    }
}

/// A document in a scroll view on a screen, whose images show ``Pictures``.
@MainActor
private final class PicturePage {
    let pictures = Pictures()
    let document: DocumentStorage
    let scrollView: UIScrollView
    private let window: UIWindow
    private let surface: MarkdownSurfaceView

    init(_ text: String, size: MarkdownImageSize = .unknown) async throws {
        document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
        let renderer = PictureRenderer(pictures: pictures, size: size)
        document.layout.setImageRenderer(ImageRenderer(renderer))
        document.update(text: text, isComplete: true)
        await document.layout.waitForLayout()
        window = try makeWindow()
        scrollView = UIScrollView(frame: window.bounds)
        scrollView.contentInsetAdjustmentBehavior = .never
        window.addSubview(scrollView)
        window.isHidden = false
        surface = MarkdownSurfaceView(
            frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: window.bounds.height)
        )
        surface.keepsVisibleContentInPlace = true
        surface.layout = document.layout
        scrollView.addSubview(surface)
        await settle()
    }

    /// The sizes of the boxes from top to bottom.
    var boxes: [CGSize] {
        let layout = document.layout
        let area = CGRect(x: 0, y: 0, width: layout.width, height: layout.height)
        return layout.images(in: area).map(\.frame.size)
    }

    /// Returns where a fragment starts below the top of the screen.
    func top(ofFragmentNumber index: Int) -> CGFloat {
        document.layout.allFragments()[index].top - scrollView.contentOffset.y
    }

    func scroll(to offset: CGFloat) async {
        scrollView.contentOffset.y = offset
        await settle()
    }

    func widen(to width: CGFloat) async {
        surface.frame.size.width = width
        await settle()
    }

    /// Lays out the views and commits their frames until nothing is left to do.
    func settle() async {
        for _ in 0..<20 {
            surface.frame.size.height = surface.intrinsicContentSize.height
            scrollView.contentSize = surface.frame.size
            window.layoutIfNeeded()
            CATransaction.flush()
            await document.layout.waitForLayout()
        }
    }
}

@MainActor
@Test("A box follows each size that its view tells, and the text on screen stays in place")
func boxFollowsItsPicture() async throws {
    let paragraphs = (0..<60).map { "Paragraph \($0)" }
    let page = try await PicturePage(
        (["![a](a.png)", "Between ![b](b.png) words"] + paragraphs).joined(separator: "\n\n")
    )
    #expect(page.boxes.map(\.width) == [LayoutSample.width, page.boxes[1].height])
    #expect(abs(page.boxes[0].height * 1.5 - LayoutSample.width) < 0.01)

    await page.scroll(to: page.document.layout.allFragments()[2].top + 5)
    let top = page.top(ofFragmentNumber: 2)
    for size in [CGSize(width: 40, height: 40), CGSize(width: 240, height: 500)] {
        page.pictures.sizes = ["a": size]
        await page.settle()
        #expect(page.boxes[0] == size)
        #expect(abs(page.top(ofFragmentNumber: 2) - top) < 0.5)
    }
}

@MainActor
@Test("Views of one address with pictures of two shapes rest, also after they come back")
func viewsWithOneAddressComeToRest() async throws {
    let paragraphs = (0..<60).map { "Paragraph \($0)" }
    let page = try await PicturePage(
        (["![a](x.png)", "![b](x.png)"] + paragraphs).joined(separator: "\n\n")
    )
    page.pictures.sizes = [
        "a": CGSize(width: 100, height: 50),
        "b": CGSize(width: 50, height: 100),
    ]
    await page.settle()
    let boxes = page.boxes
    #expect(Set(boxes.map(\.width)).count == 1)
    #expect(page.pictures.sizes.values.contains(boxes[0]))

    var changes = 0
    page.document.layout.onChange = { _ in changes += 1 }
    await page.scroll(to: 1500)
    await page.scroll(to: 0)
    #expect(changes == 0)
    #expect(page.boxes == boxes)
}

@MainActor
@Test("A picture in a table shows at its own size or takes an equal part of the text")
func picturesInATableGetTheirSizes() async throws {
    let page = try await PicturePage(
        """
        | Status of the build | Picture |
        | --- | --- |
        | ![a](a.png) | Words |
        | More words | Words |
        | Words | ![b](b.png) |
        """
    )
    let layout = page.document.layout
    #expect(page.boxes[0].height == max(20, page.boxes[0].width))
    #expect(page.boxes[0] == page.boxes[1])

    let rows = layout.allFragments().map(\.serial)
    page.pictures.sizes = ["a": CGSize(width: 76, height: 20)]
    await page.settle()
    #expect(page.boxes[0] == CGSize(width: 76, height: 20))
    let changed = zip(rows, layout.allFragments().map(\.serial)).map { $0 != $1 }
    #expect(changed == [false, true, false, false])

    page.pictures.sizes["b"] = CGSize(width: 900, height: 600)
    await page.settle()
    let photo = page.boxes[1]
    #expect(photo.width > LayoutSample.width / 3 && photo.width < LayoutSample.width / 2)
    #expect(abs(photo.height * 1.5 - photo.width) < 0.01)

    layout.setImageRenderer(nil)
    await page.settle()
    #expect(page.boxes.isEmpty)
    #expect(layout.allFragments()[1].layout.text == "a\tWords")
}

@MainActor
@Test("A new view of an image that starts with its preview again changes nothing")
func newViewRepeatsTheSizesOfTheEarlierOne() {
    let image = PlacedImage(
        ImageAttachment(
            offset: 0,
            identity: 7,
            image: MarkdownImage(source: "a.png", alternativeText: ""),
            renderer: ImageRenderer(BoxRenderer()),
            frame: .zero
        ),
        fragmentTop: 0
    )
    let (preview, full) = (CGSize(width: 40, height: 40), CGSize(width: 400, height: 300))
    var sizes = PictureSizes()
    var repeats = true
    sizes.take(preview, of: image, repeats: &repeats)
    let known = sizes.known
    sizes.take(full, of: image, repeats: &repeats)
    #expect(sizes.known !== known)

    let latest = sizes.known
    repeats = true
    sizes.take(.zero, of: image, repeats: &repeats)
    sizes.take(preview, of: image, repeats: &repeats)
    #expect(repeats)
    sizes.take(full, of: image, repeats: &repeats)
    #expect(!repeats)
    #expect(sizes.known === latest)
    sizes.take(CGSize(width: 300, height: 400), of: image, repeats: &repeats)
    #expect(sizes.known !== latest)
}

@MainActor
@Test("A picture keeps its own size in a wider line and in a text that replaces the first one")
func pictureKeepsItsOwnSize() async throws {
    let page = try await PicturePage("![a](a.png)")
    page.pictures.sizes = ["a": CGSize(width: 400, height: 100)]
    await page.settle()
    #expect(page.boxes == [CGSize(width: LayoutSample.width, height: LayoutSample.width / 4)])

    await page.widen(to: 600)
    #expect(page.boxes == [CGSize(width: 400, height: 100)])

    for (text, waits) in [("Other text", false), ("A third text", true)] {
        let text = "\(text)\n\n![a](a.png)\n\n![b](b.png)"
        if waits {
            page.document.layout.waitForBlocks(of: text)
        }
        page.pictures.sizes = [:]
        page.document.update(text: text, isComplete: true)
        await page.settle()
        #expect(page.boxes == [CGSize(width: 400, height: 100), CGSize(width: 480, height: 320)])
    }
}

@MainActor
@Test("A box with a fixed size takes that of its picture once the renderer leaves it to the view")
func fixedBoxBecomesUnknown() async throws {
    let (fixed, own) = (CGSize(width: 90, height: 60), CGSize(width: 40, height: 40))
    let page = try await PicturePage("![a](a.png)", size: .fixed(fixed))
    page.pictures.sizes = ["a": own]
    await page.settle()
    #expect(page.boxes == [fixed])

    page.document.layout.setImageRenderer(
        ImageRenderer(PictureRenderer(pictures: page.pictures, size: .unknown))
    )
    await page.settle()
    #expect(page.boxes == [own])
}
