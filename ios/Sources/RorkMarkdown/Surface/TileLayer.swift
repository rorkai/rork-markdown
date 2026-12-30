import UIKit

/// A layer that draws one run of lines or one wide formula of a laid-out fragment.
///
/// The layer draws on the main thread. On an iPhone 17 Pro with iOS 27.0.1 (2026-12-15), drawing
/// asynchronously made the main thread wait for Core Animation's drawing thread at the end of each
/// commit that showed new tiles, and it used more memory.
final class TileLayer: CALayer {
    /// What the tile draws of its layout.
    enum Content {
        /// The lines at some indices, without the wide formulas among them.
        case lines(Range<Int>)

        /// The formula of a card.
        case formula(FormulaCard)
    }

    /// The layout that the tile draws, or `nil` for a tile that shows nothing.
    private(set) var layout: (any LayoutFragment)?
    private var content = Content.lines(0..<0)
    private var origin: CGPoint = .zero
    private var traits = UITraitCollection()

    /// Whether the tile waits in an ``IdleQueue`` to draw.
    ///
    /// A waiting tile has no contents yet.
    var waitsToDraw = false

    /// The colors of the layout as the tile drew them.
    ///
    /// A dynamic color can give another color later although the traits stay the same.
    private var drawnColors: [UIColor] = []

    /// The parts of the fragment that fade in, in the fragment's coordinates.
    private var fadingAreas: [FadeArea] = []

    override init() {
        super.init()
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
    ///   - layout: The fragment's layout.
    ///   - content: The part of the layout to draw.
    ///   - origin: The point of the fragment's coordinates at the tile's top-left corner.
    ///   - traits: The traits that colors resolve with.
    ///   - scale: The display scale.
    func configure(
        layout: any LayoutFragment,
        content: Content,
        origin: CGPoint,
        traits: UITraitCollection,
        scale: CGFloat
    ) {
        self.layout = layout
        self.content = content
        self.origin = origin
        self.traits = traits
        contentsScale = scale
    }

    /// Takes a later layout of the tile's fragment if the tile's lines draw the same in it.
    ///
    /// Text that streams in lays out its whole paragraph again, but most of the lines stay as they
    /// are. Their tiles keep their pictures, because drawing them again takes most of the time that
    /// such a change needs on the main thread.
    ///
    /// - Parameters:
    ///   - layout: The later layout.
    ///   - content: The part of the later layout that the tile would draw.
    ///   - size: The size that the tile would have.
    ///   - origin: The point of the fragment's coordinates that would lie at the tile's top-left
    ///     corner.
    ///   - traits: The traits that dynamic colors resolve with now.
    /// - Returns: Whether the tile took the layout. Otherwise it stays as it was, and its picture
    ///   does not show the later layout.
    func takeLayout(
        _ layout: any LayoutFragment,
        content: Content,
        size: CGSize,
        origin: CGPoint,
        traits: UITraitCollection
    ) -> Bool {
        guard case .lines(let lines) = content, case .lines(lines) = self.content,
            self.origin == origin, bounds.size == size, let shown = self.layout,
            contents == nil || resolvedColors(of: shown, with: traits) == drawnColors,
            layout.draws(lines: lines, like: shown, scale: contentsScale)
        else {
            return false
        }
        self.layout = layout
        self.traits = traits
        drawnColors = resolvedColors(of: layout, with: traits)
        return true
    }

    private func resolvedColors(
        of layout: any LayoutFragment,
        with traits: UITraitCollection
    ) -> [UIColor] {
        layout.comparedColors.map { $0.resolvedColor(with: traits) }
    }

    /// Moves the tile, and draws it again if the point of the fragment at its top-left corner
    /// changed.
    ///
    /// That point moves when the display scale changes, because the tile's edges stay on device
    /// pixels. A tile that waits to draw keeps waiting.
    ///
    /// - Parameters:
    ///   - frame: The frame in the coordinates of the tile's superlayer.
    ///   - origin: The point of the fragment's coordinates at the tile's top-left corner.
    func setFrame(_ frame: CGRect, origin: CGPoint) {
        let changesFragment = self.origin != origin
        let changesMask = changesFragment || self.frame.size != frame.size
        if self.frame != frame {
            self.frame = frame
        }
        self.origin = origin
        if changesMask, !fadingAreas.isEmpty {
            fadeIn(fadingAreas)
        }
        guard changesFragment else {
            return
        }
        if !waitsToDraw {
            setNeedsDisplay()
        }
    }

    /// Fades some areas of the fragment in, while the rest of the tile shows.
    ///
    /// - Parameter areas: The areas in the fragment's coordinates, or none to show all of the tile.
    func fadeIn(_ areas: [FadeArea]) {
        guard !areas.isEmpty else {
            removeFade()
            return
        }
        fadingAreas = areas
        fadeIn(
            areas.map {
                FadeArea(frame: $0.frame.offsetBy(dx: -origin.x, dy: -origin.y), start: $0.start)
            },
            scale: contentsScale
        )
    }

    /// Removes the mask of the fade once all areas have faded in.
    func removeEndedFade(at now: CFTimeInterval) {
        guard let last = fadingAreas.map(\.start).max(), last + FadeSchedule.duration <= now else {
            return
        }
        removeFade()
    }

    /// Shows all of the tile at once.
    func removeFade() {
        guard !fadingAreas.isEmpty else {
            return
        }
        fadingAreas = []
        fadeIn([], scale: contentsScale)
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

    /// Draws the tile in the next commit, also if it waits in an ``IdleQueue``.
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
        removeFade()
        layout = nil
        drawnColors = []
        contents = nil
        waitsToDraw = false
    }

    override func draw(in context: CGContext) {
        guard let layout else {
            return
        }
        drawnColors = resolvedColors(of: layout, with: traits)
        context.translateBy(x: -origin.x, y: -origin.y)
        switch content {
        case .lines(let lines): layout.draw(lines: lines, in: context, for: traits)
        case .formula(let card): layout.draw(card, in: context, for: traits)
        }
    }
}

extension TileLayer: IdleWork {
    var isWaiting: Bool {
        waitsToDraw
    }

    /// Draws the tile.
    func doNextPiece() {
        waitsToDraw = false
        setNeedsDisplay()
        displayIfNeeded()
    }
}

/// A view of no size that holds other views and lets touches outside them reach the views below.
///
/// The view keeps its zero frame when its superview resizes, so a collection view that animates a
/// cell's new height has no frame of this view to animate.
final class PassthroughView: UIView {
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        guard !isHidden, isUserInteractionEnabled, alpha > 0.01 else {
            return nil
        }
        for subview in subviews.reversed() {
            if let view = subview.hitTest(convert(point, to: subview), with: event) {
                return view
            }
        }
        return nil
    }
}

/// A layer that fills the box of a block's background.
final class BackgroundLayer: CALayer {
    /// The color and corners that the layer fills its box with.
    private(set) var background: BlockBackground?

    private var edgeBorder: EdgeBorderLayer?

    override init() {
        super.init()
        cornerCurve = .continuous
    }

    override init(layer: Any) {
        super.init(layer: layer)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("BackgroundLayer is created in code only.")
    }

    /// Fills the layer with a background.
    ///
    /// - Parameters:
    ///   - background: The color and corners of the box.
    ///   - traits: The traits that the color resolves with.
    func configure(_ background: BlockBackground, traits: UITraitCollection) {
        self.background = background
        cornerRadius = background.cornerRadius
        edgeBorder?.removeFromSuperlayer()
        edgeBorder = EdgeBorderLayer(of: background)
        if let edgeBorder {
            addSublayer(edgeBorder)
        }
        borderWidth = edgeBorder == nil ? background.borderWidth : 0
        masksToBounds = edgeBorder != nil && background.cornerRadius > 0
        setNeedsLayout()
        update(traits: traits)
    }

    /// Fills the box with the lines of a border on some of its edges.
    override func layoutSublayers() {
        super.layoutSublayers()
        edgeBorder?.frame = bounds
    }

    /// Resolves the colors again with new traits.
    func update(traits: UITraitCollection) {
        backgroundColor = background?.color.resolvedColor(with: traits).cgColor
        borderColor = background?.borderColor.resolvedColor(with: traits).cgColor
        edgeBorder?.fillColor = borderColor
    }

    /// Returns no action for any change, so a box follows its block without animating.
    override func action(forKey event: String) -> (any CAAction)? {
        nil
    }
}
