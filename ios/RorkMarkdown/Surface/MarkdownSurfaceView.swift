package import UIKit

/// A view that draws a ``ReplyLayout`` in tiles near the visible area.
///
/// The view draws only the units that are on screen or within half a screen of it, in tiles of
/// at most ``ReplyLayout/maximumTileHeight``. It finds the visible area through the nearest
/// enclosing scroll view, so it can sit inside a scroll view or a collection view cell many
/// screens tall. Its intrinsic height is the reply's height.
///
/// A tile on screen draws in the frame that first shows it. The tiles in the half screen around
/// it wait in a ``TileDrawingQueue``, nearest first, for main run loop turns with time to spare.
/// A waiting tile that comes on screen draws at once. A cell that scrolls in then draws only its
/// visible tiles in the frame that adds it.
///
/// Colours resolve when a tile draws, so a change of appearance or contrast draws the tiles again
/// without a new layout. A tap on a link calls ``onOpenLink``, and VoiceOver reads each unit as
/// one element, with headings marked as headers and links that can be activated.
@MainActor
package final class MarkdownSurfaceView: UIView {
    /// The reply that the view draws.
    package var reply: ReplyLayout? {
        didSet {
            guard reply !== oldValue else {
                return
            }
            if let reply {
                reply.onChange = { [weak self, weak reply] shift in
                    guard let self, let reply, self.reply === reply else {
                        return
                    }
                    replyDidChange(anchorShift: shift)
                }
            }
            removeAllTiles()
            replyDidChange(anchorShift: 0)
        }
    }

    /// Called with a link's destination, as the source wrote it, when the reader taps the link or
    /// activates it with VoiceOver.
    package var onOpenLink: ((String) -> Void)?

    /// Called after the reply changes, with the distance in points that the content at the top of
    /// the visible area moved down.
    ///
    /// A scroll view that adds the distance to its content offset keeps that content in place.
    package var onAnchorShift: ((CGFloat) -> Void)?

    private let linkTap = UITapGestureRecognizer()
    private var tiles: [TileKey: TileLayer] = [:]
    private var reusableTiles: [TileLayer] = []
    private weak var scrollView: UIScrollView?
    private var cachedElements: [Any]?

    /// Observes the enclosing scroll view's content offset.
    ///
    /// UIKit changes a scroll view's content offset only on the main thread, so the observer runs
    /// on the main actor.
    private var offsetObservation: NSKeyValueObservation?

    private struct TileKey: Hashable {
        var serial: UInt64
        var run: Int
    }

    /// Creates an empty view.
    package override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        linkTap.addTarget(self, action: #selector(openTappedLink))
        addGestureRecognizer(linkTap)
        registerForTraitChanges(
            [
                UITraitUserInterfaceStyle.self,
                UITraitAccessibilityContrast.self,
                UITraitDisplayScale.self,
                UITraitDisplayGamut.self,
            ]
        ) { (view: Self, _: UITraitCollection) in
            view.redrawTiles()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MarkdownSurfaceView is created in code only.")
    }

    /// The reply's height, rounded up to whole pixels.
    package override var intrinsicContentSize: CGSize {
        let scale = max(1, traitCollection.displayScale)
        let height = ((reply?.height ?? 0) * scale).rounded(.up) / scale
        return CGSize(width: UIView.noIntrinsicMetric, height: height)
    }

    /// Finds the enclosing scroll view and asks for a layout pass, which draws the visible tiles.
    package override func didMoveToWindow() {
        super.didMoveToWindow()
        observeScrollView()
        setNeedsLayout()
    }

    /// Lays the reply out at the view's width and draws the visible tiles.
    package override func layoutSubviews() {
        super.layoutSubviews()
        if let reply, bounds.width > 0, reply.width != bounds.width {
            reply.setWidth(bounds.width)
        }
        updateTiles()
    }

    /// Returns whether a tap starts on a link, so taps elsewhere reach the views below.
    ///
    /// UIKit also asks the view about the recognizers of its ancestors, such as the pan of an
    /// enclosing scroll view, and those begin as they would without the view.
    package override func gestureRecognizerShouldBegin(
        _ gestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        guard gestureRecognizer === linkTap else {
            return super.gestureRecognizerShouldBegin(gestureRecognizer)
        }
        return reply?.link(at: gestureRecognizer.location(in: self)) != nil
    }

    @objc private func openTappedLink(_ recognizer: UITapGestureRecognizer) {
        if let link = reply?.link(at: recognizer.location(in: self)) {
            onOpenLink?(link.destination)
        }
    }

    /// Asks for a layout pass, which draws the tiles once the view has its new size and place.
    ///
    /// A collection view sets a cell's reply before it gives the cell its frame, so drawing here
    /// would lay out the first screen of the wrong area.
    private func replyDidChange(anchorShift: CGFloat) {
        invalidateIntrinsicContentSize()
        cachedElements = nil
        setNeedsLayout()
        if anchorShift != 0 {
            onAnchorShift?(anchorShift)
        }
    }

    private func observeScrollView() {
        var ancestor = superview
        while let view = ancestor, !(view is UIScrollView) {
            ancestor = view.superview
        }
        let enclosing = ancestor as? UIScrollView
        guard enclosing !== scrollView || offsetObservation == nil else {
            return
        }
        scrollView = enclosing
        offsetObservation = enclosing?.observe(\.contentOffset, options: []) {
            [weak self] _, _ in
            MainActor.assumeIsolated {
                self?.updateTiles()
            }
        }
    }

    /// Returns the visible part of the view, or the whole view when no scroll view encloses it.
    private func visibleRect() -> CGRect {
        guard let scrollView else {
            return bounds
        }
        return scrollView.convert(scrollView.bounds, to: self)
    }

    private func updateTiles() {
        guard let reply, window != nil else {
            removeAllTiles()
            return
        }
        if reply.needsFirstLayout {
            let visible = visibleRect()
            reply.anchor = visible.minY
            reply.layOutFirstScreen(in: max(0, visible.minY)..<max(0, visible.maxY))
        }
        let visible = visibleRect()
        reply.anchor = visible.minY
        let area = visible.insetBy(dx: 0, dy: -visible.height / 2).intersection(
            CGRect(x: bounds.minX, y: 0, width: bounds.width, height: reply.height)
        )
        guard !area.isNull, !area.isEmpty else {
            removeAllTiles()
            return
        }
        let scale = max(1, traitCollection.displayScale)
        var needed: Set<TileKey> = []
        var tilesOffScreen: [(tile: TileLayer, distance: CGFloat)] = []
        for unit in reply.units(in: area) {
            let unitTop = Self.round(unit.top, scale: scale)
            let drawing = unit.layout.drawingBounds
            for (index, run) in unit.lineRuns.enumerated() {
                let top = Self.round(unitTop + unit.layout.top(ofLines: run), scale: scale)
                let bottom = Self.round(unitTop + unit.layout.bottom(ofLines: run), scale: scale)
                guard bottom > area.minY, top < area.maxY, bottom > top else {
                    continue
                }
                let key = TileKey(serial: unit.serial, run: index)
                needed.insert(key)
                let frame = CGRect(
                    x: drawing.minX,
                    y: top,
                    width: drawing.width,
                    height: bottom - top
                )
                let distance = max(0, visible.minY - bottom, top - visible.maxY)
                if let tile = tiles[key] {
                    if tile.frame != frame {
                        tile.frame = frame
                    }
                    if distance == 0, tile.waitsToDraw {
                        tile.drawInNextCommit()
                    }
                    continue
                }
                let tile = reusableTiles.popLast() ?? TileLayer()
                tile.configure(
                    layout: unit.layout,
                    lines: run,
                    origin: CGPoint(x: drawing.minX, y: top - unitTop),
                    traits: traitCollection,
                    scale: scale
                )
                tile.frame = frame
                if distance == 0 {
                    tile.drawInNextCommit()
                } else {
                    tilesOffScreen.append((tile, distance))
                }
                layer.addSublayer(tile)
                tiles[key] = tile
            }
        }
        for (tile, _) in tilesOffScreen.sorted(by: { $0.distance < $1.distance }) {
            TileDrawingQueue.main.add(tile)
        }
        for (key, tile) in tiles where !needed.contains(key) {
            tiles[key] = nil
            recycle(tile)
        }
    }

    private func redrawTiles() {
        let scale = max(1, traitCollection.displayScale)
        for tile in tiles.values {
            tile.update(traits: traitCollection, scale: scale)
        }
    }

    private func removeAllTiles() {
        for tile in tiles.values {
            recycle(tile)
        }
        tiles.removeAll()
    }

    private func recycle(_ tile: TileLayer) {
        tile.removeFromSuperlayer()
        tile.clear()
        if reusableTiles.count < 8 {
            reusableTiles.append(tile)
        }
    }

    private static func round(_ value: CGFloat, scale: CGFloat) -> CGFloat {
        (value * scale).rounded() / scale
    }

    /// The units as VoiceOver elements, each followed by the elements of its links.
    package override var accessibilityElements: [Any]? {
        get {
            if let cachedElements {
                return cachedElements
            }
            let elements = makeAccessibilityElements()
            cachedElements = elements
            return elements
        }
        set {
            cachedElements = newValue
        }
    }

    private func makeAccessibilityElements() -> [Any] {
        guard let reply else {
            return []
        }
        var elements: [Any] = []
        for unit in reply.allUnits() {
            let text = unit.layout.text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else {
                continue
            }
            let element = UIAccessibilityElement(accessibilityContainer: self)
            element.accessibilityLabel = text
            element.accessibilityTraits = unit.isHeading ? .header : .staticText
            element.accessibilityFrameInContainerSpace = CGRect(
                x: 0,
                y: unit.top,
                width: bounds.width,
                height: unit.layout.height
            )
            elements.append(element)
            for link in unit.layout.links {
                let frame = link.frames.reduce(CGRect.null) { $0.union($1) }
                guard !frame.isNull else {
                    continue
                }
                let element = LinkElement(accessibilityContainer: self)
                element.accessibilityLabel = link.text
                element.accessibilityTraits = .link
                element.accessibilityFrameInContainerSpace = frame.offsetBy(dx: 0, dy: unit.top)
                element.destination = link.destination
                element.open = { [weak self] destination in
                    self?.onOpenLink?(destination)
                }
                elements.append(element)
            }
        }
        return elements
    }
}

/// A VoiceOver element for a link that opens the link when activated.
private final class LinkElement: UIAccessibilityElement {
    var destination = ""
    var open: ((String) -> Void)?

    override func accessibilityActivate() -> Bool {
        open?(destination)
        return open != nil
    }
}

/// A layer that draws one run of lines of a laid-out unit.
///
/// The layer records its drawing on the main thread and Core Animation draws it on another
/// thread, because ``drawsAsynchronously`` is on.
final class TileLayer: CALayer {
    private var layout: BlockLayout?
    private var lines: Range<Int> = 0..<0
    private var origin: CGPoint = .zero
    private var traits = UITraitCollection()

    /// Whether the tile waits in a ``TileDrawingQueue`` to draw.
    ///
    /// A waiting tile has no contents yet.
    var waitsToDraw = false

    override init() {
        super.init()
        drawsAsynchronously = true
        isOpaque = false
        needsDisplayOnBoundsChange = false
    }

    override init(layer: Any) {
        super.init(layer: layer)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("TileLayer is created in code only.")
    }

    /// Sets what the tile draws.
    ///
    /// - Parameters:
    ///   - layout: The unit's layout.
    ///   - lines: The indices of the lines to draw.
    ///   - origin: The point of the unit's coordinates at the tile's top-left corner.
    ///   - traits: The traits that colours resolve with.
    ///   - scale: The display scale.
    func configure(
        layout: BlockLayout,
        lines: Range<Int>,
        origin: CGPoint,
        traits: UITraitCollection,
        scale: CGFloat
    ) {
        self.layout = layout
        self.lines = lines
        self.origin = origin
        self.traits = traits
        contentsScale = scale
    }

    /// Draws the tile again with new traits.
    ///
    /// A tile that waits to draw keeps waiting and draws with the new traits later.
    func update(traits: UITraitCollection, scale: CGFloat) {
        self.traits = traits
        contentsScale = scale
        if !waitsToDraw {
            setNeedsDisplay()
        }
    }

    /// Draws the tile in the next commit, also if it waits in a ``TileDrawingQueue``.
    func drawInNextCommit() {
        waitsToDraw = false
        setNeedsDisplay()
    }

    /// Returns no action for any change, so a tile never animates.
    ///
    /// A layer that is not a view's animates a change of its contents by default. A reused tile
    /// would then fade from the text that it drew before to its new text.
    override func action(forKey event: String) -> (any CAAction)? {
        nil
    }

    /// Lets go of the layout and the drawn contents.
    func clear() {
        layout = nil
        contents = nil
        waitsToDraw = false
    }

    override func draw(in context: CGContext) {
        guard let layout else {
            return
        }
        context.translateBy(x: -origin.x, y: -origin.y)
        layout.draw(lines: lines, in: context, for: traits)
    }
}
