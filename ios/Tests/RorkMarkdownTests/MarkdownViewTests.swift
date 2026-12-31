import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

private let sampleText = """
    # Plan

    A **first** step with `code`, a [link](https://example.com) and $x^2$ in a paragraph that wraps.

    > A quote

    - [ ] Milk
    - [x] Bread

    ```swift
    let answer = 42
    ```

    | Item | Price |
    | --- | --- |
    | Milk | 2 |

    ***
    """

private struct SmallHeadings: MarkdownHeadingStyle {
    func makeBody(configuration: Configuration) -> MarkdownBlock {
        configuration.content.font(.headline).foregroundStyle(.red).padding(.leading, 12)
    }
}

/// A window with traits of its own, and room for views below each other.
@MainActor
private func makeWindow(
    category: UIContentSizeCategory,
    weight: UILegibilityWeight = .regular,
    direction: UITraitEnvironmentLayoutDirection = .leftToRight
) throws -> UIWindow {
    let window = try makeWindow()
    window.traitOverrides.preferredContentSizeCategory = category
    window.traitOverrides.legibilityWeight = weight
    window.traitOverrides.layoutDirection = direction
    window.isHidden = false
    return window
}

/// Lays a view out in a window until its document has all of its layout, at the height that the
/// document then has.
@MainActor
private func show(_ view: MarkdownView, in window: UIWindow) async {
    let size = CGSize(width: LayoutSample.width, height: 0)
    if view.window !== window {
        window.addSubview(view)
    }
    view.frame.size = view.sizeThatFits(size)
    await view.document?.storage?.layout.waitForLayout()
    view.frame.size = view.sizeThatFits(size)
    view.layoutIfNeeded()
    CATransaction.flush()
}

/// Returns whether a view measures its text at a width as tall as a prepared document with the same
/// text and look, at the latest once its own layout for that width is ready.
///
/// The first layouts of a frame share a few milliseconds, also across tests, so the first answer can
/// be an estimate.
@MainActor
private func measuresExactly(_ view: MarkdownView, atWidth width: CGFloat) async throws -> Bool {
    let size = CGSize(width: width, height: 0)
    var height = view.sizeThatFits(size).height
    let prepared = MarkdownDocument(view.document?.text ?? "")
    await prepared.prepareForDisplay(
        width: width,
        configuration: view.configuration,
        compatibleWith: view.traitCollection
    )
    for _ in 0..<400 where abs(height - prepared.height) >= 1 {
        try await Task.sleep(for: .milliseconds(5))
        height = view.sizeThatFits(size).height
    }
    return abs(height - prepared.height) < 1
}

/// UIKit moves the offset for the navigation bar before the scroll view has a size.
@MainActor
@Test("A text that grows past the screen below a navigation bar takes the reader along")
func textBelowANavigationBarTakesTheReaderAlong() async throws {
    let document = MarkdownDocument("The first line", isComplete: false)
    let page = UIViewController()
    let scrollView = UIScrollView()
    let view = MarkdownView()
    view.document = document
    page.view.addSubview(scrollView)
    scrollView.addSubview(view)
    scrollView.translatesAutoresizingMaskIntoConstraints = false
    view.translatesAutoresizingMaskIntoConstraints = false
    let content = scrollView.contentLayoutGuide
    NSLayoutConstraint.activate([
        scrollView.topAnchor.constraint(equalTo: page.view.topAnchor),
        scrollView.bottomAnchor.constraint(equalTo: page.view.bottomAnchor),
        scrollView.leadingAnchor.constraint(equalTo: page.view.leadingAnchor),
        scrollView.trailingAnchor.constraint(equalTo: page.view.trailingAnchor),
        view.topAnchor.constraint(equalTo: content.topAnchor),
        view.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        view.leadingAnchor.constraint(equalTo: content.leadingAnchor),
        view.trailingAnchor.constraint(equalTo: content.trailingAnchor),
        view.widthAnchor.constraint(equalTo: scrollView.frameLayoutGuide.widthAnchor),
    ])
    let window = try makeWindow()
    window.rootViewController = UINavigationController(rootViewController: page)
    window.isHidden = false
    window.layoutIfNeeded()
    try #require(scrollView.adjustedContentInset.top > 0)

    for line in 0..<60 {
        document.append("\n\nLine \(line)")
        await document.storage?.layout.waitForLayout()
        window.layoutIfNeeded()
    }
    let end =
        scrollView.contentSize.height + scrollView.adjustedContentInset.bottom
        - scrollView.bounds.height
    try #require(end > 100)
    #expect(abs(scrollView.contentOffset.y - end) < 1)
}

@MainActor
@Test(
    "The view draws what a SwiftUI view with the same look draws",
    arguments: [
        (UIContentSizeCategory.large, UILegibilityWeight.regular),
        (.accessibilityLarge, .bold),
    ]
)
func viewDrawsWhatTheSwiftUIViewDraws(
    category: UIContentSizeCategory,
    weight: UILegibilityWeight
) async throws {
    let window = try makeWindow(category: category, weight: weight)
    let view = MarkdownView()
    view.configuration.font = .preferredFont(forTextStyle: .callout)
    view.configuration.textColor = .secondaryLabel
    view.configuration.blockSpacing = 20
    view.configuration.textAttributes[.link] = AttributeContainer().foregroundColor(.systemOrange)
    view.configuration.headingStyle = SmallHeadings()
    view.document = MarkdownDocument(sampleText)
    await show(view, in: window)
    let drawn = layerPixels(of: view.surface)
    view.removeFromSuperview()

    let link = AttributeContainer().foregroundColor(Color(uiColor: .systemOrange))
    let text = AttributeContainer().foregroundColor(Color(uiColor: .secondaryLabel))
    let host = UIHostingController(
        rootView: Markdown(sampleText)
            .font(.callout)
            .markdownBlockSpacing(20)
            .markdownTextAttributes(link, for: .link)
            .markdownTextAttributes(text, for: .text)
            .markdownHeadingStyle(SmallHeadings())
            .ignoresSafeArea()
    )
    window.addSubview(host.view)
    host.view.frame = view.frame
    host.view.layoutIfNeeded()
    let surface = try #require(markdownSurface(in: host.view))
    await surface.layout?.waitForLayout()
    host.view.layoutIfNeeded()
    CATransaction.flush()

    #expect(surface.bounds.size == view.bounds.size)
    #expect(drawn.contains { $0 != 0 })
    #expect(differentPixels(drawn, layerPixels(of: surface)) == 0)
}

@MainActor
@Test("The text follows the text size, Bold Text and the direction of the view")
func viewFollowsItsTraits() async throws {
    let window = try makeWindow(category: .large)
    let view = MarkdownView()
    let custom = try #require(UIFont(name: "Georgia", size: 15))
    view.configuration.font = UIFontMetrics(forTextStyle: .body).scaledFont(for: custom)
    view.document = MarkdownDocument(
        "- A step that wraps onto a second line at the width of the view"
    )
    await show(view, in: window)
    let layout = try #require(view.document?.storage?.layout)
    #expect(layout.style.body.font.pointSize == 15)
    let height = view.bounds.height

    window.traitOverrides.preferredContentSizeCategory = .accessibilityExtraLarge
    window.updateTraitsIfNeeded()
    await show(view, in: window)
    #expect(layout.style.body.font.pointSize > 25)
    #expect(view.bounds.height > height)

    view.configuration.font = .preferredFont(forTextStyle: .body)
    window.traitOverrides.legibilityWeight = .bold
    window.updateTraitsIfNeeded()
    await show(view, in: window)
    let regular = UITraitCollection(preferredContentSizeCategory: .accessibilityExtraLarge)
    let bold = regular.modifyingTraits { $0.legibilityWeight = .bold }
    let font = layout.style.body.font
    #expect(font == .preferredFont(forTextStyle: .body, compatibleWith: bold))
    #expect(font != .preferredFont(forTextStyle: .body, compatibleWith: regular))

    view.semanticContentAttribute = .forceRightToLeft
    await show(view, in: window)
    #expect(view.document?.appearance?.theme.layoutDirection == .rightToLeft)
}

@MainActor
@Test("Views with copies of one configuration share a look, and a change of one leaves the others")
func configurationIsAValue() {
    let traits = UITraitCollection(preferredContentSizeCategory: .large)
    var first = MarkdownView.Configuration()
    first.blockSpacing = 12
    var second = first
    let look = first.appearance(compatibleWith: traits).style
    #expect(second.isSame(as: first))
    #expect(second.appearance(compatibleWith: traits).style === look)

    second.blockSpacing = 30
    #expect(!second.isSame(as: first))
    #expect(second.appearance(compatibleWith: traits).style.style.blockSpacing == 30)
    #expect(first.appearance(compatibleWith: traits).style === look)
}

@MainActor
@Test("A document moves to the view that gets it last, and back once that view is gone")
func documentMovesBetweenViews() async throws {
    let window = try makeWindow(category: .large)
    let document = MarkdownDocument(sampleText)
    let first = MarkdownView()
    first.document = document
    await show(first, in: window)
    let height = first.bounds.height
    let layout = try #require(document.storage?.layout)
    #expect(first.surface.layout === layout)

    let second = MarkdownView()
    second.document = document
    #expect(second.sizeThatFits(first.bounds.size).height == height)
    #expect(first.surface.layout === layout, "A view outside a window took the document.")

    window.addSubview(second)
    second.frame.size = CGSize(width: 200, height: 400)
    second.layoutIfNeeded()
    await layout.waitForLayout()
    #expect(second.surface.layout === layout && first.surface.layout == nil)
    #expect(document.width == 200)
    #expect(first.document === document)
    #expect(first.sizeThatFits(first.bounds.size).height == height)
    first.setNeedsLayout()
    first.layoutIfNeeded()
    #expect(second.surface.layout === layout, "A layout pass took the document back.")

    second.removeFromSuperview()
    for _ in 0..<2 {
        await show(first, in: window)
    }
    #expect(first.surface.layout === layout && second.surface.layout == nil)
    #expect(document.width == first.bounds.width && first.bounds.height == height)

    await show(second, in: window)
    #expect(second.surface.layout === layout)
    first.document = document
    #expect(first.surface.layout === layout && second.surface.layout == nil)

    first.document = nil
    #expect(second.surface.layout === layout && first.surface.layout == nil)
    #expect(first.sizeThatFits(second.bounds.size).height == 0)
}

@MainActor
@Test("Views with other looks that share a document measure it and show it each in their own")
func viewsShareADocumentInTheirOwnLooks() async throws {
    let window = try makeWindow(category: .large)
    let document = MarkdownDocument("One paragraph\n\n```\ncode\n```")
    let first = MarkdownView()
    first.configuration.addCodeBlockRenderer(TallCode())
    first.document = document
    for _ in 0..<3 {
        await show(first, in: window)
    }
    let height = first.bounds.height
    #expect(height > 300)

    let second = MarkdownView()
    second.configuration.font = .systemFont(ofSize: 40)
    second.document = document
    #expect(try await measuresExactly(second, atWidth: first.bounds.width))
    #expect(second.sizeThatFits(first.bounds.size).height != height)
    #expect(first.surface.layout === document.storage?.layout)
    await show(second, in: window)

    second.configuration.font = first.configuration.font
    await show(second, in: window)
    second.removeFromSuperview()
    for _ in 0..<3 {
        await show(first, in: window)
    }
    #expect(first.bounds.height == height, "The first view did not get its renderer back.")
}

@MainActor
@Test("A document that was prepared has its exact height, and showing it lays nothing out again")
func preparedDocumentHasItsHeight() async throws {
    let window = try makeWindow(category: .extraLarge)
    let view = MarkdownView()
    view.configuration.blockSpacing = 14
    let document = MarkdownDocument(sampleText)
    #expect(document.height == 0)
    await document.prepareForDisplay(
        width: LayoutSample.width,
        configuration: view.configuration,
        compatibleWith: window.traitCollection
    )
    let layout = try #require(document.storage?.layout)
    let height = document.height
    let updateCount = layout.updateCount
    #expect(height > 0 && !document.isHeightEstimated)
    #expect(document.text == sampleText)

    view.document = document
    window.addSubview(view)
    let size = view.sizeThatFits(CGSize(width: LayoutSample.width, height: CGFloat.infinity))
    view.frame.size = size
    view.layoutIfNeeded()
    #expect(size.height >= height && size.height < height + 1)
    #expect(!document.isHeightEstimated && document.height == height)
    #expect(layout.updateCount == updateCount)

    await document.prepareForDisplay(
        width: 100,
        configuration: MarkdownView.Configuration(),
        compatibleWith: window.traitCollection
    )
    #expect(document.height == height, "A document on the screen changed for another view.")
}

@MainActor
@Test(
    "A document that discarded its content shows the same pixels in its first frame",
    arguments: [false, true]
)
func discardedDocumentComesBack(isPrepared: Bool) async throws {
    let window = try makeWindow(category: .large)
    let wide = String(repeating: "wide ", count: 60)
    let document = MarkdownDocument(sampleText + "\n\n```\n" + "short\n" + wide + "\n```")
    let first = MarkdownView()
    first.configuration.codeHighlighter = PrefixHighlighter()
    first.document = document
    await show(first, in: window)
    let drawn = layerPixels(of: first.surface)
    let height = document.height
    let layout = try #require(document.storage?.layout)
    let count = layout.allFragments().count

    document.discardContentIfPossible()
    #expect(layout.allFragments().count == count, "A document on the screen lost its lines.")

    first.removeFromSuperview()
    document.discardContentIfPossible()
    #expect(layout.allFragments().isEmpty)
    #expect(document.height == height && !document.isHeightEstimated)
    if isPrepared {
        await document.prepareForDisplay(
            width: first.bounds.width,
            configuration: first.configuration,
            compatibleWith: window.traitCollection
        )
        #expect(layout.allFragments().count == count)
    }

    let second = MarkdownView()
    second.configuration = first.configuration
    second.document = document
    window.addSubview(second)
    second.frame = first.frame
    second.layoutIfNeeded()
    CATransaction.flush()
    #expect(differentPixels(drawn, layerPixels(of: second.surface)) == 0)
    #expect(document.height == height && !document.isHeightEstimated)
}

@MainActor
@Test(
    "A card stays where the reader scrolled it while its widest line is not back yet",
    arguments: [false, true]
)
func scrolledCardKeepsItsPlaceWithoutItsLines(grows: Bool) async throws {
    let window = try makeWindow(category: .large)
    let wide = String(repeating: "wide ", count: 200)
    let text = "```\n" + String(repeating: "short\n", count: 200) + wide + "\n"
    let document = MarkdownDocument(text, isComplete: false)
    let list = UIScrollView(frame: window.bounds)
    window.addSubview(list)
    let view = MarkdownView()
    view.document = document
    list.addSubview(view)
    await show(view, in: window)
    let layout = try #require(document.storage?.layout)
    let count = layout.allFragments().count
    let card = { try #require(cards(of: view.surface).first as? CardView) }
    let offset: CGFloat = 400
    try card().scrollView.contentOffset.x = offset
    let width = try card().scrollView.contentSize.width

    view.removeFromSuperview()
    document.discardContentIfPossible()
    if grows {
        document.append("another line\n")
        await layout.waitForLayout()
    }
    list.addSubview(view)
    view.layoutIfNeeded()
    #expect(layout.allFragments().count < count, "The first frame brought all lines back.")
    #expect(try card().contentOffset == offset)

    await layout.waitForLayout()
    view.layoutIfNeeded()
    #expect(try card().contentOffset == offset)
    #expect(try card().scrollView.contentSize.width == width)
}

@MainActor
@Test("A view on the screen measures its text at another width and stays as it is")
func viewMeasuresAtAnotherWidth() async throws {
    let window = try makeWindow(category: .large)
    let view = MarkdownView()
    view.document = MarkdownDocument(sampleText)
    await show(view, in: window)
    let layout = try #require(view.document?.storage?.layout)
    let updateCount = layout.updateCount

    #expect(try await measuresExactly(view, atWidth: 180))
    let narrow = CGSize(width: 180, height: 0)
    #expect(view.sizeThatFits(narrow).height > view.bounds.height)
    #expect(layout.width == LayoutSample.width && layout.updateCount == updateCount)

    view.document?.text = "Another text that wraps onto several lines at the narrow width"
    #expect(try await measuresExactly(view, atWidth: 180))
    for piece in ["\n\nA paragraph that gr", "ows in pieces and wraps", "\n\n- [ ] Milk\n"] {
        view.document?.append(piece)
        await layout.waitForLayout()
        #expect(try await measuresExactly(view, atWidth: 180))
    }
    view.document?.finish()
    await layout.waitForLayout()
    #expect(try await measuresExactly(view, atWidth: 180))
}

@MainActor
@Test("Auto Layout gets the exact height at another width once the layout for it is ready")
func viewInvalidatesItsSizeForAnotherWidth() async throws {
    let window = try makeWindow(category: .large)
    let view = MarkdownView()
    view.translatesAutoresizingMaskIntoConstraints = false
    view.preferredMaxLayoutWidth = 180
    window.addSubview(view)
    NSLayoutConstraint.activate([
        view.topAnchor.constraint(equalTo: window.topAnchor),
        view.leadingAnchor.constraint(equalTo: window.leadingAnchor),
        view.widthAnchor.constraint(equalToConstant: LayoutSample.width),
    ])
    let text = Array(repeating: sampleText, count: 40).joined(separator: "\n\n")
    view.document = MarkdownDocument(text)
    let fresh = MarkdownDocument(text)
    window.layoutIfNeeded()
    await fresh.prepareForDisplay(
        width: 180,
        configuration: view.configuration,
        compatibleWith: view.traitCollection
    )
    for _ in 0..<400 where abs(view.bounds.height - fresh.height) >= 1 {
        try await Task.sleep(for: .milliseconds(5))
        window.layoutIfNeeded()
    }
    #expect(abs(view.bounds.height - fresh.height) < 1)
}

/// Counts the times that SwiftUI measures a view, and keeps the last heights at 180 and 200 points.
///
/// They stay estimates if a renderer draws the code, because no view measures the code for a width that
/// the view does not have.
@MainActor
private final class Measurements {
    var count = 0
    var heights: [CGFloat] = []
}

/// Shows a view at 300 points and measures it at two other widths each time.
private struct TwoWidths: UIViewRepresentable {
    let document: MarkdownDocument
    let configuration: MarkdownView.Configuration
    let measurements: Measurements

    func makeUIView(context: Context) -> MarkdownView {
        let view = MarkdownView()
        view.configuration = configuration
        view.document = document
        return view
    }

    func updateUIView(_ view: MarkdownView, context: Context) {}

    func sizeThatFits(
        _ proposal: ProposedViewSize,
        uiView: MarkdownView,
        context: Context
    ) -> CGSize? {
        measurements.count += 1
        measurements.heights = [180, 200].map {
            uiView.sizeThatFits(CGSize(width: $0, height: 0)).height
        }
        return uiView.sizeThatFits(CGSize(width: 300, height: 0))
    }
}

@MainActor
@Test(
    "A SwiftUI view that measures a long text at two other widths comes to rest",
    arguments: [false, true]
)
func viewComesToRestAtTwoOtherWidths(hasRenderer: Bool) async throws {
    let window = try makeWindow(category: .large)
    var configuration = MarkdownView.Configuration()
    if hasRenderer {
        configuration.addCodeBlockRenderer(TallCode())
    }
    let text = Array(repeating: sampleText, count: 60).joined(separator: "\n\n")
    var expected: [CGFloat] = []
    for width in [180.0, 200] {
        let prepared = MarkdownDocument(text)
        await prepared.prepareForDisplay(
            width: width,
            configuration: configuration,
            compatibleWith: window.traitCollection
        )
        expected.append(prepared.height)
    }

    let measurements = Measurements()
    let host = UIHostingController(
        rootView: ScrollView {
            TwoWidths(
                document: MarkdownDocument(text),
                configuration: configuration,
                measurements: measurements
            )
        }
    )
    host.view.frame = window.bounds
    window.addSubview(host.view)
    var quietTurns = 0
    var isExact = false
    for _ in 0..<600 where quietTurns < 20 || !(isExact || hasRenderer) {
        let count = measurements.count
        window.layoutIfNeeded()
        CATransaction.flush()
        try await Task.sleep(for: .milliseconds(5))
        quietTurns = measurements.count == count ? quietTurns + 1 : 0
        isExact = measurements.heights.elementsEqual(expected) { abs($0 - $1) < 1 }
    }
    #expect(quietTurns >= 20, "SwiftUI measured the view \(measurements.count) times.")
    #expect(isExact || hasRenderer)
}

@MainActor
@Test("A document of a view that UIKit has not laid out yet can be prepared")
func documentOfAWaitingViewCanBePrepared() async throws {
    let window = try makeWindow(category: .large)
    let view = MarkdownView()
    view.document = MarkdownDocument(sampleText)
    window.addSubview(view)
    let document = try #require(view.document)
    await document.prepareForDisplay(
        width: LayoutSample.width,
        configuration: view.configuration,
        compatibleWith: window.traitCollection
    )
    #expect(document.height > 0 && !document.isHeightEstimated)
}

/// Draws code as an empty view of one height.
private struct TallCode: MarkdownCodeBlockUIViewRepresentable {
    final class TallView: UIView {
        override func sizeThatFits(_ size: CGSize) -> CGSize {
            CGSize(width: size.width, height: 300)
        }
    }

    func makeUIView(language: String?) -> TallView {
        TallView()
    }

    func append(_ code: String, to view: TallView) {}
}

@MainActor
@Test(
    "The height of a prepared document stays an estimate until a view measures the app's own views"
)
func preparedDocumentWaitsForTheViewsOfRenderers() async throws {
    let window = try makeWindow(category: .large)
    let view = MarkdownView()
    view.configuration.addCodeBlockRenderer(TallCode())
    let document = MarkdownDocument("Code\n\n```\nlet answer = 42\n```")
    await document.prepareForDisplay(
        width: LayoutSample.width,
        configuration: view.configuration,
        compatibleWith: window.traitCollection
    )
    #expect(document.isHeightEstimated && document.height < 300)

    view.document = document
    for _ in 0..<3 {
        await show(view, in: window)
    }
    #expect(!document.isHeightEstimated && document.height > 300)
}

@MainActor
@Test("Auto Layout gets the height for the width that the app says the view will have")
func viewMeasuresAtThePreferredWidth() {
    let view = MarkdownView()
    #expect(view.intrinsicContentSize == CGSize(width: UIView.noIntrinsicMetric, height: 0))
    view.document = MarkdownDocument("A step that wraps onto several lines when the view is narrow")
    view.preferredMaxLayoutWidth = 90
    let narrow = view.sizeThatFits(CGSize(width: 90, height: 0)).height
    #expect(view.intrinsicContentSize.height == narrow)
    let wide = view.systemLayoutSizeFitting(
        CGSize(width: 900, height: 0),
        withHorizontalFittingPriority: .required,
        verticalFittingPriority: .fittingSizeLevel
    )
    #expect(wide.width == 900 && wide.height > 0 && wide.height < narrow)
}

@MainActor
@Test("The actions of the app get the view, and a task can change the document")
func actionsGetTheView() async throws {
    let window = try makeWindow(category: .large)
    let view = MarkdownView()
    view.document = MarkdownDocument("- [ ] Milk")
    var opened: [URL] = []
    view.linkHandler = { [weak view] sender, url in
        #expect(sender === view)
        opened.append(url)
    }
    view.taskHandler = { sender, task in
        if let document = sender.document {
            task.toggle(in: &document.text)
        }
    }
    await show(view, in: window)

    view.surface.onOpenLink?("https://example.com/a")
    #expect(opened.map(\.absoluteString) == ["https://example.com/a"])
    let task = try #require(view.surface.taskResponder?.task(markedAt: 2, isChecked: false))
    #expect(view.surface.taskResponder?.perform(task) == true)
    #expect(view.document?.text == "- [x] Milk")

    view.document = MarkdownDocument("- [x] Bread")
    await show(view, in: window)
    #expect(view.surface.taskResponder?.task(markedAt: 2, isChecked: true) != nil)
    view.taskHandler = nil
    #expect(view.surface.taskResponder == nil)
}

/// A cell that asks its Markdown view for the height, as the guide shows it.
private final class MeasuringCell: UICollectionViewCell {
    let markdownView = MarkdownView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        markdownView.frame = contentView.bounds.insetBy(dx: 16, dy: 8)
        markdownView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        contentView.addSubview(markdownView)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("The cell is created in code only.")
    }

    override func preferredLayoutAttributesFitting(
        _ layoutAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutAttributes {
        let size = CGSize(width: layoutAttributes.size.width - 32, height: .infinity)
        layoutAttributes.size.height = markdownView.sizeThatFits(size).height + 16
        return layoutAttributes
    }
}

/// A cell that pins its Markdown view with constraints, as the guide shows it.
private final class ConstrainedCell: UICollectionViewCell {
    let markdownView = MarkdownView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        markdownView.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(markdownView)
        NSLayoutConstraint.activate([
            markdownView.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 16),
            markdownView.trailingAnchor.constraint(
                equalTo: contentView.trailingAnchor,
                constant: -16
            ),
            markdownView.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 8),
            markdownView.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -8),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("The cell is created in code only.")
    }

    override func preferredLayoutAttributesFitting(
        _ layoutAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutAttributes {
        markdownView.preferredMaxLayoutWidth = layoutAttributes.size.width - 32
        return super.preferredLayoutAttributesFitting(layoutAttributes)
    }
}

/// Expects the rows of a list whose cells size themselves to have the heights of their documents after
/// the first layout pass, and the documents to keep the layouts that they were prepared with.
@MainActor
private func expectFirstRowsToFit<Cell: UICollectionViewCell>(
    _ cell: Cell.Type,
    view: @escaping (Cell) -> MarkdownView
) async throws {
    let window = try makeWindow(category: .accessibilityLarge)
    let configuration = MarkdownView.Configuration()
    let documents = ["Milk", "A step that wraps onto several lines at this text size", sampleText]
        .map {
            MarkdownDocument($0)
        }
    for document in documents {
        await document.prepareForDisplay(
            width: window.bounds.width - 32,
            configuration: configuration,
            compatibleWith: window.traitCollection
        )
    }
    let updateCounts = documents.map { $0.storage?.layout.updateCount }

    let list = UICollectionView(
        frame: window.bounds,
        collectionViewLayout: UICollectionViewCompositionalLayout { _, _ in
            let size = NSCollectionLayoutSize(
                widthDimension: .fractionalWidth(1),
                heightDimension: .estimated(44)
            )
            let item = NSCollectionLayoutItem(layoutSize: size)
            return NSCollectionLayoutSection(
                group: .vertical(layoutSize: size, subitems: [item])
            )
        }
    )
    let registration = UICollectionView.CellRegistration<Cell, Int> { cell, _, row in
        view(cell).configuration = configuration
        view(cell).document = documents[row]
    }
    let source = UICollectionViewDiffableDataSource<Int, Int>(collectionView: list) {
        $0.dequeueConfiguredReusableCell(using: registration, for: $1, item: $2)
    }
    var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
    snapshot.appendSections([0])
    snapshot.appendItems(Array(documents.indices))
    window.addSubview(list)
    await source.apply(snapshot, animatingDifferences: false)
    list.layoutIfNeeded()

    for (row, document) in documents.enumerated() {
        let height = try #require(list.layoutAttributesForItem(at: [0, row])).size.height
        #expect(abs(height - document.height - 16) < 1, "Row \(row) has the height \(height).")
        #expect(document.storage?.layout.updateCount == updateCounts[row])
        let cell = try #require(list.cellForItem(at: [0, row]) as? Cell)
        #expect(view(cell).frame == cell.contentView.bounds.insetBy(dx: 16, dy: 8))
    }
}

@MainActor
@Test("The cells of the guide have the heights of their documents after the first layout pass")
func cellsOfTheGuideFitAtOnce() async throws {
    try await expectFirstRowsToFit(MeasuringCell.self, view: \.markdownView)
    try await expectFirstRowsToFit(ConstrainedCell.self, view: \.markdownView)
}
