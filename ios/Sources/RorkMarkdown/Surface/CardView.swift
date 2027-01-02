import CRorkMarkdown
package import UIKit

/// The card of a code block, of a table, or of a formula that is wider than its line, whose content
/// scrolls sideways when it is wider than the card.
///
/// The card of a code block has a row above the code that names its language and copies it. A line
/// lies between the row and the code.
///
/// The ``MarkdownSurfaceView`` adds the tiles of the card's lines to ``contentView``, so the content
/// scrolls without drawing again. The views of the images in a table lie above its tiles and scroll
/// with them. The card clips the content to its rounded corners and draws its border above the
/// content.
///
/// Touches anywhere on the card except the copy button and the views of images go to the surface
/// below, because the surface's text interaction selects only text under touches that land on the
/// surface itself.
/// The surface holds the scroll view's pan gesture recognizer, which begins only on the card,
/// and ``touchRecognizer``, which tells the card when a touch lands on the content and when the
/// last touch lifts.
@MainActor
package final class CardView: UIView, UIScrollViewDelegate {
    /// Scrolls the content sideways.
    package let scrollView = CardScrollView()

    /// Holds the tiles of the card's lines, as wide as ``PlacedCard/content``.
    package let contentView = UIView()

    /// The distance in points from the left edge of the document to where ``contentView`` starts
    /// before a scroll, which is negative for a right-to-left table wider than the document.
    private(set) var contentLeft: CGFloat = 0

    /// The point of the surface where ``contentView`` has its origin before a scroll.
    var contentOrigin: CGPoint {
        CGPoint(x: contentLeft, y: frame.minY + scrollView.frame.minY)
    }

    /// The horizontal range that the reader sees of the content, in the surface's coordinates before
    /// a scroll.
    var visibleContent: Range<CGFloat> {
        scrollView.bounds.minX + contentLeft..<scrollView.bounds.maxX + contentLeft
    }

    /// Holds the views of the images on the card, or `nil` before the card has any.
    private var images: PassthroughView?

    /// How far in points the content is scrolled to the right of where it starts, or to the left
    /// when the distance is negative.
    package var contentOffset: CGFloat {
        scrollView.contentOffset.x - unscrolledOffset
    }

    /// The horizontal content offset at which the scroll view shows the start of the content.
    private var unscrolledOffset: CGFloat {
        frame.minX - contentLeft
    }

    /// Called with the new ``contentOffset`` after the reader scrolls the content.
    var onScroll: ((CGFloat) -> Void)?

    /// Called when the reader taps the copy button.
    var onCopy: (() -> Void)?

    /// Called when a touch lands on the content or the last touch lifts, and when a scroll of the
    /// content starts or ends.
    var onScrollStateChange: (() -> Void)?

    /// Tells the card when a touch lands on the content and when the last touch lifts, from the
    /// view that holds the scroll view's pan gesture recognizer.
    package let touchRecognizer = TouchDownRecognizer()

    /// Whether a touch landed on the content and has not lifted yet.
    private(set) var isTouched = false

    /// The time at which the card started to fade in with its content, or `nil` when it appeared at
    /// once.
    var fadeStart: CFTimeInterval? {
        didSet {
            layer.fadeIn(from: fadeStart)
        }
    }

    /// How long the copy button shows a check mark after a copy.
    static let copyConfirmation = Duration.seconds(2.5)

    /// The highlight of the selected text on the card, or `nil` before the card has any.
    private(set) var highlight: SelectionHighlight?

    private let languageLabel = UILabel()
    private let copyButton = UIButton(type: .system)
    private let headerBorder = UIView()
    private var card: BlockBackground?
    private var edgeBorder: EdgeBorderLayer?
    private var symbolSize: CGFloat = 0
    private var isConfiguring = false

    /// The ``contentOffset`` that ``scrollByPage(_:)`` scrolls to, or `nil` after the scroll ended.
    ///
    /// A touch stops the scroll without a word from UIKit, so the offset can outlive it.
    private(set) var pageTarget: CGFloat?

    /// The part of the card whose touches the copy button takes.
    private var copyTouchArea = CGRect.zero

    /// What the row with the language was last placed for, so that a card that only grows while
    /// its block streams leaves the row alone.
    private var headerLayout: HeaderLayout?

    /// Whether the copy button shows a check mark in place of its copy symbol.
    var showsCopied = false {
        didSet {
            guard showsCopied != oldValue else {
                return
            }
            updateCopyButton()
        }
    }

    package override init(frame: CGRect) {
        super.init(frame: frame)
        layer.cornerCurve = .continuous
        layer.masksToBounds = true
        scrollView.delegate = self
        scrollView.showsVerticalScrollIndicator = false
        scrollView.alwaysBounceVertical = false
        scrollView.alwaysBounceHorizontal = false
        scrollView.isDirectionalLockEnabled = true
        scrollView.scrollsToTop = false
        scrollView.contentInsetAdjustmentBehavior = .never
        scrollView.semanticContentAttribute = .forceLeftToRight
        scrollView.horizontalScrollIndicatorInsets = UIEdgeInsets(
            top: 0,
            left: 12,
            bottom: 4,
            right: 12
        )
        scrollView.addSubview(contentView)
        addSubview(scrollView)
        touchRecognizer.onTouchDown = { [weak self] touches in
            guard let self, !isHidden,
                touches.contains(where: { scrollView.bounds.contains($0.location(in: scrollView)) })
            else {
                return
            }
            touchDown()
        }
        touchRecognizer.onTouchUp = { [weak self] in
            self?.touchUp()
        }
        languageLabel.lineBreakMode = .byTruncatingTail
        addSubview(languageLabel)
        headerBorder.isUserInteractionEnabled = false
        addSubview(headerBorder)
        copyButton.addAction(
            UIAction { [weak self] _ in
                self?.onCopy?()
            },
            for: .primaryActionTriggered
        )
        addSubview(copyButton)
    }

    @available(*, unavailable)
    package required init?(coder: NSCoder) {
        fatalError("CardView is created in code only.")
    }

    /// Returns where the language's name and the copy button sit in a card, in the card's
    /// coordinates.
    ///
    /// The symbol of the button ends where the lines of the code do. The touches that the button
    /// takes land beside it too, up to the edge of the card, but not below the row, where they
    /// select code.
    ///
    /// - Parameters:
    ///   - width: The width of the card in points.
    ///   - style: The style of the document.
    /// - Returns: The frames of the name and of the button and the area of its touches, or `nil` if
    ///   code blocks have no row with the language.
    package static func headerFrames(
        width: CGFloat,
        style: LayoutStyle
    ) -> (label: CGRect, button: CGRect, touchArea: CGRect)? {
        guard let header = style.codeHeader else {
            return nil
        }
        let measures = header.measures
        var place = RmdCodeHeaderPlace()
        _ = rmd_code_header_place(
            measures,
            width,
            RmdPadding(style.codeBlockPadding),
            header.isRightToLeft,
            smallestTouchWidth,
            &place
        )
        func frame(_ extent: RmdExtent) -> CGRect {
            CGRect(
                x: extent.left,
                y: 0,
                width: extent.right - extent.left,
                height: measures.height
            )
        }
        return (
            label: frame(place.name),
            button: frame(place.button),
            touchArea: frame(place.touch_area)
        )
    }

    /// The least width in points of the area whose touches the copy button takes.
    private static let smallestTouchWidth: CGFloat = 44

    /// Places the card and its content.
    ///
    /// When the columns of a table change their widths, the offset changes so that the text stays
    /// where the reader sees it, as ``TableColumns/adjustedOffset(_:from:)`` describes. A scroll goes
    /// on from there.
    ///
    /// - Parameters:
    ///   - block: The card's place and content, whose style the card takes.
    ///   - frame: The card's frame in the surface's coordinates, on whole pixels.
    ///   - contentOffset: The ``contentOffset`` to show, which the view keeps inside the content.
    ///     While the reader touches, drags or flicks the content, the view keeps the offset that
    ///     the scroll gives it, past an end of the content too. The content of a card that
    ///     ``PlacedCard/lacksLines`` reaches at least as far as the offset.
    ///   - earlierColumns: The columns that a table had at that offset, or `nil` if it has the same
    ///     ones still.
    ///   - traits: The traits that the card's colors resolve with.
    /// - Returns: The ``contentOffset`` that the view shows.
    @discardableResult
    func configure(
        _ block: PlacedCard,
        frame: CGRect,
        contentOffset: CGFloat,
        earlierColumns: ShownColumns? = nil,
        traits: UITraitCollection
    ) -> CGFloat {
        isConfiguring = true
        defer { isConfiguring = false }
        func adjusted(_ offset: CGFloat) -> CGFloat {
            guard let earlierColumns, let columns = block.tableColumns else {
                return offset
            }
            return columns.adjustedOffset(offset, from: earlierColumns)
        }
        let earlierOffset = adjusted(self.contentOffset)
        let contentOffset = adjusted(contentOffset)
        let destination =
            scrollView.isScrollAnimating ? pageTarget.map { $0 + unscrolledOffset } : nil
        pageTarget = pageTarget.map(adjusted)
        let position = scrollView.contentOffset.x
        let end = max(0, scrollView.contentSize.width - scrollView.bounds.width)
        if self.frame != frame {
            self.frame = frame
        }
        contentLeft = block.content.lowerBound
        if card != block.background {
            card = block.background
            layer.cornerRadius = card?.cornerRadius ?? 0
            edgeBorder?.removeFromSuperlayer()
            edgeBorder = EdgeBorderLayer(of: card)
            if let edgeBorder {
                layer.addSublayer(edgeBorder)
            }
            layer.borderWidth = edgeBorder == nil ? card?.borderWidth ?? 0 : 0
            updateColors(traits: traits)
        }
        edgeBorder?.frame = layer.bounds
        let headerHeight = configureHeader(block, width: frame.width, scale: traits.displayScale)
        let scrollFrame = CGRect(
            x: 0,
            y: headerHeight,
            width: frame.width,
            height: max(0, frame.height - headerHeight)
        )
        if scrollView.frame != scrollFrame {
            scrollView.frame = scrollFrame
        }
        let scrolledWidth =
            block.lacksLines ? contentOffset + unscrolledOffset + frame.width : frame.width
        let contentSize = CGSize(
            width: max(
                frame.width,
                block.content.upperBound - block.content.lowerBound,
                scrolledWidth
            ),
            height: scrollFrame.height
        )
        if scrollView.contentSize != contentSize {
            scrollView.contentSize = contentSize
            contentView.frame = CGRect(origin: .zero, size: contentSize)
        }
        let isScrolling = isTouched || scrollView.isTracking || scrollView.isDecelerating
        let largest = max(0, contentSize.width - scrollFrame.width)
        let offset =
            if isScrolling, largest > 0 {
                min(
                    max(earlierOffset + unscrolledOffset, min(0, position)),
                    largest + max(0, position - end)
                )
            } else {
                min(max(0, contentOffset + unscrolledOffset), largest)
            }
        let isMoved = abs(scrollView.contentOffset.x - offset) > 0.01
        if isMoved {
            scrollView.contentOffset = CGPoint(x: offset, y: 0)
        }
        if let destination, let pageTarget {
            let latest = min(max(0, pageTarget + unscrolledOffset), largest)
            self.pageTarget = latest - unscrolledOffset
            if isMoved || abs(latest - destination) > 0.01 {
                scrollView.setContentOffset(CGPoint(x: latest, y: 0), animated: true)
            }
        }
        return self.contentOffset
    }

    /// Hides the card, stops its scrolling and removes its scroll view's pan gesture recognizer
    /// and ``touchRecognizer`` from the surface that held them, so that any surface can show
    /// another block on it later.
    func prepareForReuse() {
        isHidden = true
        showHighlight([], hiddenBy: [], color: nil)
        onScroll = nil
        onScrollStateChange = nil
        onCopy = nil
        showsCopied = false
        isTouched = false
        fadeStart = nil
        scrollToStart()
        let pan = scrollView.panGestureRecognizer
        if let holder = pan.view, holder !== scrollView {
            holder.removeGestureRecognizer(pan)
        }
        touchRecognizer.view?.removeGestureRecognizer(touchRecognizer)
    }

    /// Highlights text on the card, below its lines, so that the highlight scrolls with them.
    ///
    /// - Parameters:
    ///   - rects: The rectangles before the card scrolls, in the surface's coordinates.
    ///   - covers: The opaque backgrounds of the text, in the same coordinates.
    ///   - color: The color of the highlight.
    func showHighlight(_ rects: [CGRect], hiddenBy covers: [CGRect], color: CGColor?) {
        guard highlight != nil || !rects.isEmpty else {
            return
        }
        let highlight = highlight ?? SelectionHighlight()
        if self.highlight == nil {
            contentView.layer.insertSublayer(highlight.layer, at: 0)
            contentView.layer.addSublayer(highlight.upperLayer)
            self.highlight = highlight
        }
        let origin = contentOrigin
        let inContent = { (rect: CGRect) in rect.offsetBy(dx: -origin.x, dy: -origin.y) }
        highlight.show(rects.map(inContent), hiddenBy: covers.map(inContent), color: color)
    }

    /// Returns the view that holds the views of the images on the card.
    ///
    /// It lies above the tiles that come later, such as that of a header row with its background, and
    /// below the highlight of the images that are selected.
    func imageContainer() -> UIView {
        if let images {
            return images
        }
        let container = PassthroughView()
        container.layer.zPosition = 0.5
        contentView.addSubview(container)
        images = container
        return container
    }

    /// Stops the scrolling and shows the start of the content, without telling the surface.
    func scrollToStart() {
        isConfiguring = true
        pageTarget = nil
        scrollView.setContentOffset(CGPoint(x: unscrolledOffset, y: 0), animated: false)
        isConfiguring = false
    }

    /// Scrolls the content sideways to its next or previous page for a swipe with three fingers,
    /// and tells VoiceOver which page shows once the scroll ends.
    ///
    /// - Parameter direction: Where the fingers move, which is where the content moves.
    /// - Returns: Whether the content scrolls, as ``pageOffset(_:)`` decides.
    func scrollByPage(_ direction: UIAccessibilityScrollDirection) -> Bool {
        guard let offset = pageOffset(direction) else {
            return false
        }
        pageTarget = offset - unscrolledOffset
        let isAnimated = !UIAccessibility.isReduceMotionEnabled
        scrollView.setContentOffset(CGPoint(x: offset, y: 0), animated: isAnimated)
        if !isAnimated {
            scrollViewDidEndScrollingAnimation(scrollView)
        }
        return true
    }

    /// Returns the horizontal content offset of the scroll view that a swipe with three fingers
    /// goes to, or `nil` for a swipe up or down and at the end of the content.
    ///
    /// The swipe goes to the start of the nearest page, so two swipes never stop on the same one.
    func pageOffset(_ direction: UIAccessibilityScrollDirection) -> CGFloat? {
        let offset = scrollView.contentOffset.x
        switch direction {
        case .left: return pageOffsets.filter { $0 > offset + 1 }.min()
        case .right: return pageOffsets.filter { $0 < offset - 1 }.max()
        default: return nil
        }
    }

    /// The horizontal content offsets of the scroll view at which the pages of the content start,
    /// in reading order.
    ///
    /// Each page is as wide as the card, as in a scroll view that VoiceOver scrolls itself
    /// (iOS 27.2, 2026-12-22). The last page ends with the content, so it can repeat a part of the
    /// page before it. In a right-to-left table the first page is on the right.
    private var pageOffsets: [CGFloat] {
        let page = scrollView.bounds.width
        let largest = scrollView.contentSize.width - page
        guard page > 0, largest > 1 else {
            return [0]
        }
        let distances = stride(from: 0, to: largest - 1, by: page) + [largest]
        return unscrolledOffset > largest / 2 ? distances.map { largest - $0 } : distances
    }

    /// Which page of the content shows, in the words that VoiceOver has for the pages of a page
    /// control in the reader's language, or `nil` while no assistive technology runs.
    private var pageStatus: String? {
        let offset = scrollView.contentOffset.x
        let pages = pageOffsets
        let control = UIPageControl()
        control.numberOfPages = pages.count
        control.currentPage =
            pages.indices.min { abs(pages[$0] - offset) < abs(pages[$1] - offset) } ?? 0
        return control.accessibilityValue
    }

    /// Resolves the card's colors again with new traits.
    func updateColors(traits: UITraitCollection) {
        layer.backgroundColor = card?.color.resolvedColor(with: traits).cgColor
        layer.borderColor = card?.borderColor.resolvedColor(with: traits).cgColor
        edgeBorder?.fillColor = layer.borderColor
    }

    /// Tells the card that a touch landed on its content, as ``touchRecognizer`` does.
    ///
    /// A run that scrolls the content without touches, such as a test or a benchmark, calls it
    /// before it drags.
    package func touchDown() {
        isTouched = true
        onScrollStateChange?()
    }

    /// Tells the card that the last touch on its content lifted, as ``touchRecognizer`` does.
    package func touchUp() {
        guard isTouched else {
            return
        }
        isTouched = false
        onScrollStateChange?()
    }

    /// Plays the haptic that confirms a copy.
    func playCopyFeedback() {
        UINotificationFeedbackGenerator(view: copyButton).notificationOccurred(.success)
    }

    /// Returns the copy button for a touch on it or beside it, or the view of an image that takes the
    /// touch.
    ///
    /// The answer is `nil` for a touch elsewhere, so that it reaches the surface.
    package override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let isOnButton = !copyButton.isHidden && copyTouchArea.contains(point)
        guard isOnButton || images != nil, let view = super.hitTest(point, with: event) else {
            return nil
        }
        if isOnButton {
            return copyButton
        }
        return images.flatMap { view.isDescendant(of: $0) ? view : nil }
    }

    /// Tells the surface where the reader scrolled the content, but not when the view itself moves
    /// the content while it places the card.
    package func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard !isConfiguring else {
            return
        }
        onScroll?(contentOffset)
    }

    package func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        onScrollStateChange?()
    }

    package func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate: Bool) {
        if !willDecelerate {
            onScrollStateChange?()
        }
    }

    package func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) {
        onScrollStateChange?()
    }

    /// Tells the surface and VoiceOver that an animated scroll ended.
    ///
    /// UIKit also reports the end of a scroll that the view starts again while it places the card,
    /// and that scroll goes on.
    package func scrollViewDidEndScrollingAnimation(_ scrollView: UIScrollView) {
        guard !isConfiguring else {
            return
        }
        onScrollStateChange?()
        if pageTarget != nil {
            pageTarget = nil
            UIAccessibility.post(notification: .pageScrolled, argument: pageStatus)
        }
    }

    private func configureHeader(
        _ block: PlacedCard,
        width: CGFloat,
        scale: CGFloat
    ) -> CGFloat {
        let layout = HeaderLayout(
            language: block.language,
            hasCode: block.hasCode,
            width: width,
            scale: scale,
            header: block.header,
            padding: block.style.codeBlockPadding,
            cardBorderWidth: block.background?.borderWidth ?? 0
        )
        guard layout != headerLayout else {
            return block.header?.height ?? 0
        }
        headerLayout = layout
        guard let header = block.header,
            let frames = Self.headerFrames(width: width, style: block.style)
        else {
            languageLabel.isHidden = true
            copyButton.isHidden = true
            headerBorder.isHidden = true
            return 0
        }
        languageLabel.isHidden = false
        copyButton.isHidden = false
        languageLabel.text = block.languageName
        languageLabel.font = header.font
        languageLabel.textColor = header.color
        languageLabel.textAlignment = header.isRightToLeft ? .right : .left
        languageLabel.frame = frames.label
        copyButton.tintColor = header.color
        copyButton.contentHorizontalAlignment = header.isRightToLeft ? .left : .right
        copyButton.frame = frames.button
        copyTouchArea = frames.touchArea
        headerBorder.isHidden = header.border == nil || !block.hasCode
        if let border = header.border {
            let height = border.width ?? 1 / max(1, scale)
            headerBorder.backgroundColor = border.color
            headerBorder.frame = CGRect(
                x: layout.cardBorderWidth,
                y: header.height - height,
                width: max(0, width - 2 * layout.cardBorderWidth),
                height: height
            )
        }
        if symbolSize != header.symbolSize {
            symbolSize = header.symbolSize
            updateCopyButton()
        }
        return header.height
    }

    private func updateCopyButton() {
        let symbols = Self.symbols(pointSize: symbolSize)
        copyButton.setImage(showsCopied ? symbols.copied : symbols.copy, for: .normal)
    }

    /// The copy button's symbols at each point size that a card used or that loaded ahead.
    private static var loadedSymbols: [CGFloat: CopySymbols] = [:]

    /// The point sizes whose symbols load off the main actor.
    private static var loadingSymbols: Set<CGFloat> = []

    /// Returns whether the copy button's symbols at a point size are loaded or loading.
    static func hasSymbols(pointSize: CGFloat) -> Bool {
        loadedSymbols[pointSize] != nil || loadingSymbols.contains(pointSize)
    }

    /// Loads the copy button's symbols at a point size off the main actor, unless they are
    /// loaded or loading already.
    ///
    /// The first symbol that a process looks up loads the catalog of symbols, which took 2.9 and
    /// 11.1 ms in two runs on the iOS 27.2 simulator on 2026-12-21. A card that needs the symbols
    /// before they arrive looks them up itself.
    ///
    /// - Parameter pointSize: The point size of the symbols, as the style's code header gives it.
    static func loadSymbols(pointSize: CGFloat) {
        guard loadedSymbols[pointSize] == nil, loadingSymbols.insert(pointSize).inserted else {
            return
        }
        Task {
            let symbols = await makeSymbols(pointSize: pointSize)
            loadingSymbols.remove(pointSize)
            if loadedSymbols[pointSize] == nil {
                loadedSymbols[pointSize] = symbols
            }
        }
    }

    private static func symbols(pointSize: CGFloat) -> CopySymbols {
        if let symbols = loadedSymbols[pointSize] {
            return symbols
        }
        let symbols = CopySymbols(pointSize: pointSize)
        loadedSymbols[pointSize] = symbols
        return symbols
    }

    @concurrent
    private nonisolated static func makeSymbols(pointSize: CGFloat) async -> CopySymbols {
        CopySymbols(pointSize: pointSize)
    }
}

/// The symbols of the copy button at one point size.
private struct CopySymbols: Sendable {
    let copy: UIImage?
    let copied: UIImage?

    nonisolated init(pointSize: CGFloat) {
        let configuration = UIImage.SymbolConfiguration(pointSize: pointSize, weight: .medium)
        copy = UIImage(systemName: "square.on.square", withConfiguration: configuration)
        copied = UIImage(systemName: "checkmark", withConfiguration: configuration)
    }
}

/// A scroll view whose pan gesture recognizer can sit on another view and begins only for
/// touches inside the scroll view.
package final class CardScrollView: UIScrollView {
    package override func gestureRecognizerShouldBegin(
        _ gestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        if gestureRecognizer === panGestureRecognizer,
            !bounds.contains(gestureRecognizer.location(in: self))
        {
            return false
        }
        return super.gestureRecognizerShouldBegin(gestureRecognizer)
    }
}

/// The inputs that place the row with the language in a card.
private struct HeaderLayout: Equatable {
    var language: String?
    var hasCode: Bool
    var width: CGFloat
    var scale: CGFloat
    var header: CodeHeaderStyle?
    var padding: BlockPadding
    var cardBorderWidth: CGFloat

    static func == (lhs: Self, rhs: Self) -> Bool {
        guard lhs.width == rhs.width, lhs.scale == rhs.scale, lhs.hasCode == rhs.hasCode,
            lhs.header == rhs.header, lhs.padding == rhs.padding,
            lhs.cardBorderWidth == rhs.cardBorderWidth
        else {
            return false
        }
        switch (lhs.language, rhs.language) {
        case (nil, nil):
            return true
        case let (left?, right?):
            return left.unicodeScalars.elementsEqual(right.unicodeScalars)
        default:
            return false
        }
    }
}
