package import UIKit

/// The card of a code block at the root of a reply, with the row that names its language and
/// copies its code, above code that scrolls sideways.
///
/// While the ``MarkdownSurfaceView`` draws its text in tiles, it adds the tiles of the block's
/// lines to ``contentView`` in the horizontal coordinates of the block's layouts, so the code
/// scrolls without drawing again. The card then clips the code to its rounded corners and draws
/// its border above the code. While the surface's strips draw the card, the card draws neither
/// its background nor its border, and a ``CodeTextLayer`` shows its code while it scrolls.
///
/// Touches anywhere on the card except the copy button go to the surface below, because the
/// surface's text interaction selects only text under touches that land on the surface itself.
/// The surface holds the scroll view's pan gesture recognizer, which begins only on the card,
/// and ``touchRecognizer``, which tells the card when a touch lands on the code and when the last
/// touch lifts.
@MainActor
package final class CodeBlockView: UIView, UIScrollViewDelegate {
    /// Scrolls the code sideways.
    package let scrollView = CardScrollView()

    /// Holds the tiles of the block's lines, as wide as the widest line and its padding.
    package let contentView = UIView()

    /// Called with the scroll view's horizontal content offset after the reader scrolls the code.
    var onScroll: ((CGFloat) -> Void)?

    /// Called when the reader taps the copy button.
    var onCopy: (() -> Void)?

    /// What the reader does with the code's scroll view.
    enum ScrollEvent {
        /// A touch landed on the code.
        case touchDown

        /// The last touch lifted or was canceled.
        case touchUp

        /// A drag of the code began.
        case dragBegan

        /// The code stopped moving after a drag.
        case scrollEnded
    }

    /// Called when the reader touches, drags or stops scrolling the code.
    var onScrollEvent: ((ScrollEvent) -> Void)?

    /// Tells the card when a touch lands on the code and when the last touch lifts, from the
    /// view that holds the scroll view's pan gesture recognizer.
    package let touchRecognizer = TouchDownRecognizer()

    /// Whether a touch landed on the code and has not lifted yet.
    private(set) var isTouched = false

    /// Whether the card draws its background and border, which it leaves to the surface's strips
    /// while they draw the card.
    var drawsCard = true {
        didSet {
            guard drawsCard != oldValue else {
                return
            }
            layer.borderWidth = drawsCard ? card?.borderWidth ?? 0 : 0
            updateColors(traits: traitCollection)
        }
    }

    /// The layer that shows the card's code while it scrolls sideways, below the card's views, or
    /// `nil` while the strips or the tiles show the code.
    package var codeTextLayer: CodeTextLayer? {
        didSet {
            guard codeTextLayer !== oldValue else {
                return
            }
            oldValue?.removeFromSuperlayer()
            if let codeTextLayer {
                layer.insertSublayer(codeTextLayer, at: 0)
            }
        }
    }

    /// How long the copy button shows a check mark after a copy.
    static let copyConfirmation = Duration.seconds(2.5)

    private let languageLabel = UILabel()
    private let copyButton = UIButton(type: .system)
    private var card: BlockBackground?
    private var symbolSize: CGFloat = 0
    private var isConfiguring = false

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
        copyButton.accessibilityHint = "Copies the complete source to the clipboard"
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
        fatalError("CodeBlockView is created in code only.")
    }

    /// Returns where the language's name and the copy button sit in a card, in the card's
    /// coordinates.
    ///
    /// - Parameters:
    ///   - width: The width of the card in points.
    ///   - style: The style of the reply.
    /// - Returns: The frames, or `nil` if code blocks have no row with the language.
    package static func headerFrames(
        width: CGFloat,
        style: LayoutStyle
    ) -> (label: CGRect, button: CGRect)? {
        guard let header = style.codeHeader else {
            return nil
        }
        let padding = style.codeBlockPadding
        let side = header.buttonSide
        let buttonY = header.topSpacing + (header.rowHeight - side) / 2
        let labelWidth = max(0, width - padding.left - padding.right - side - 8)
        let labelY = header.topSpacing
        if header.isRightToLeft {
            return (
                CGRect(
                    x: width - padding.right - labelWidth,
                    y: labelY,
                    width: labelWidth,
                    height: header.rowHeight
                ),
                CGRect(x: padding.left, y: buttonY, width: side, height: side)
            )
        }
        return (
            CGRect(x: padding.left, y: labelY, width: labelWidth, height: header.rowHeight),
            CGRect(x: width - padding.right - side, y: buttonY, width: side, height: side)
        )
    }

    /// Places the card and its code.
    ///
    /// - Parameters:
    ///   - block: The code block, whose style the card takes.
    ///   - frame: The card's frame in the surface's coordinates, on whole pixels.
    ///   - contentOffset: The horizontal content offset to show, which the view keeps inside the
    ///     code's width. While the reader touches, drags or flicks the code, the view keeps the
    ///     offset that the scroll gives it, past an end of the code too.
    ///   - traits: The traits that the card's colors resolve with.
    /// - Returns: The horizontal content offset that the view shows.
    @discardableResult
    func configure(
        _ block: PlacedCodeBlock,
        frame: CGRect,
        contentOffset: CGFloat,
        traits: UITraitCollection
    ) -> CGFloat {
        let style = block.style
        isConfiguring = true
        defer { isConfiguring = false }
        if self.frame != frame {
            self.frame = frame
        }
        if card != style.codeBlockBackground {
            card = style.codeBlockBackground
            layer.cornerRadius = card?.cornerRadius ?? 0
            layer.borderWidth = drawsCard ? card?.borderWidth ?? 0 : 0
            updateColors(traits: traits)
        }
        let headerHeight = configureHeader(block, width: frame.width, style: style)
        let scrollFrame = CGRect(
            x: 0,
            y: headerHeight,
            width: frame.width,
            height: max(0, frame.height - headerHeight)
        )
        if scrollView.frame != scrollFrame {
            scrollView.frame = scrollFrame
        }
        let contentSize = CGSize(
            width: max(frame.width, block.contentWidth),
            height: scrollFrame.height
        )
        if scrollView.contentSize != contentSize {
            scrollView.contentSize = contentSize
            contentView.frame = CGRect(origin: .zero, size: contentSize)
        }
        let largest = max(0, contentSize.width - scrollFrame.width)
        let offset = min(max(0, contentOffset), largest)
        if !isTouched, !scrollView.isTracking, !scrollView.isDecelerating,
            abs(scrollView.contentOffset.x - offset) > 0.01
        {
            scrollView.contentOffset = CGPoint(x: offset, y: 0)
        }
        return scrollView.contentOffset.x
    }

    /// Hides the card, stops its scrolling, removes its code's layer and removes its scroll
    /// view's pan gesture recognizer and ``touchRecognizer`` from the surface that held them, so
    /// that any surface can show another code block on it later.
    func prepareForReuse() {
        isHidden = true
        onScroll = nil
        onScrollEvent = nil
        onCopy = nil
        showsCopied = false
        isTouched = false
        drawsCard = true
        codeTextLayer = nil
        scrollToStart()
        let pan = scrollView.panGestureRecognizer
        if let holder = pan.view, holder !== scrollView {
            holder.removeGestureRecognizer(pan)
        }
        touchRecognizer.view?.removeGestureRecognizer(touchRecognizer)
    }

    /// Stops the code's scrolling and shows the start of its lines, without telling the surface.
    func scrollToStart() {
        isConfiguring = true
        scrollView.setContentOffset(.zero, animated: false)
        isConfiguring = false
    }

    /// Resolves the card's colors again with new traits.
    func updateColors(traits: UITraitCollection) {
        layer.backgroundColor = drawsCard ? card?.color.resolvedColor(with: traits).cgColor : nil
        layer.borderColor = card?.borderColor.resolvedColor(with: traits).cgColor
    }

    /// Tells the card that a touch landed on its code, as ``touchRecognizer`` does.
    ///
    /// A run that scrolls the code without touches, such as a test or a benchmark, calls it
    /// before it drags.
    package func touchDown() {
        isTouched = true
        onScrollEvent?(.touchDown)
    }

    /// Tells the card that the last touch on its code lifted, as ``touchRecognizer`` does.
    package func touchUp() {
        guard isTouched else {
            return
        }
        isTouched = false
        onScrollEvent?(.touchUp)
    }

    /// Plays the haptic that confirms a copy.
    func playCopyFeedback() {
        UINotificationFeedbackGenerator(view: copyButton).notificationOccurred(.success)
    }

    /// Returns the copy button for a touch on it, and `nil` for a touch elsewhere, so that the
    /// touch reaches the surface.
    package override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let view = super.hitTest(point, with: event)
        guard let view, view === copyButton || view.isDescendant(of: copyButton) else {
            return nil
        }
        return view
    }

    /// Tells the surface where the reader scrolled the code, but not when the view itself moves
    /// the code while it places the card.
    package func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard !isConfiguring else {
            return
        }
        onScroll?(scrollView.contentOffset.x)
    }

    package func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        onScrollEvent?(.dragBegan)
    }

    package func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate: Bool) {
        if !willDecelerate {
            onScrollEvent?(.scrollEnded)
        }
    }

    package func scrollViewDidEndDecelerating(_ scrollView: UIScrollView) {
        onScrollEvent?(.scrollEnded)
    }

    private func configureHeader(
        _ block: PlacedCodeBlock,
        width: CGFloat,
        style: LayoutStyle
    ) -> CGFloat {
        let layout = HeaderLayout(
            language: block.language,
            width: width,
            header: style.codeHeader,
            padding: style.codeBlockPadding
        )
        guard layout != headerLayout else {
            return style.codeHeader?.height ?? 0
        }
        headerLayout = layout
        guard let header = style.codeHeader,
            let frames = Self.headerFrames(width: width, style: style)
        else {
            languageLabel.isHidden = true
            copyButton.isHidden = true
            return 0
        }
        languageLabel.isHidden = false
        copyButton.isHidden = false
        languageLabel.text = block.language
        languageLabel.font = header.font
        languageLabel.textColor = header.color
        languageLabel.textAlignment = header.isRightToLeft ? .right : .left
        languageLabel.frame = frames.label
        copyButton.tintColor = header.color
        copyButton.frame = frames.button
        if symbolSize != header.symbolSize {
            symbolSize = header.symbolSize
            updateCopyButton()
        }
        return header.height
    }

    private func updateCopyButton() {
        let symbols = Self.symbols(pointSize: symbolSize)
        copyButton.setImage(showsCopied ? symbols.copied : symbols.copy, for: .normal)
        copyButton.accessibilityLabel = showsCopied ? "Code copied" : "Copy code"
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
    var width: CGFloat
    var header: CodeHeaderStyle?
    var padding: BlockPadding

    static func == (lhs: Self, rhs: Self) -> Bool {
        guard lhs.width == rhs.width, lhs.header == rhs.header, lhs.padding == rhs.padding else {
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
