package import SwiftUI
package import UIKit

/// A view that draws a ``ReplyLayout`` in tiles near the visible area.
///
/// The view draws only the units that are on screen or within half a screen of it, in tiles of
/// at most ``ReplyLayout/maximumTileHeight``. It finds the visible area through the nearest
/// enclosing scroll view, so it can sit inside a scroll view or a collection view cell many
/// screens tall. Its intrinsic height is the reply's height.
///
/// A tile on screen draws in the frame that first shows it. The tiles in the half screen around
/// it wait in a ``SpareTimeQueue``, nearest first, for main run loop turns with time to spare.
/// A waiting tile that comes on screen draws at once. A cell that scrolls in then draws only its
/// visible tiles in the frame that adds it. The views that renderers of the app draw for closed
/// code blocks in that half screen wait in the same queue to be made and measured. A live view,
/// which shows a block's code as it streams, is made, fed and measured in the layout pass. If a
/// view that the reply shows needs a new height, for example after a change of width, the layout
/// pass measures it too.
///
/// The views of closed blocks on screen whose height the reply already knows come first,
/// because those blocks show no built-in text. A layout pass makes them while the main run loop
/// turn has run for less than about 5 ms. If any are left, each shows the card box of a built-in
/// code block, at the height that the reply gives the view, until a later turn makes its view.
///
/// Block backgrounds are layers below the tiles, one for each block near the visible area. Colors
/// resolve when a tile draws, so a change of appearance or contrast draws the tiles again and
/// recolors the backgrounds without a new layout. A tap on a link calls ``onOpenLink``, and
/// VoiceOver reads each unit as one element, with headings marked as headers and links that can
/// be activated.
///
/// Each code block near the visible area sits on a ``CodeBlockView`` card. The card shows the
/// block's language and a copy button, and its tiles scroll sideways when its lines are wider
/// than the card. The view keeps the horizontal offset of each block, so the selection moves with
/// the code. VoiceOver reads each unit of the block in a frame as wide as the card.
///
/// If ``allowsTextSelection`` is on, the reader selects text with a long press or a double tap
/// and copies it from the edit menu, as in a text view that cannot be edited.
///
/// If ``drawsTextWithMetal`` is on, strips 128 points tall that ``StripRenderer`` draws off the
/// main thread show the units that they can draw near the visible area, and tiles draw only the
/// other units. A strip draws again when one of its units changes or moves, and when the
/// appearance changes. Until every strip of the visible area is ready, tiles draw all units, and
/// the view replaces them with strips in one layout pass.
@MainActor
package final class MarkdownSurfaceView: UIView {
    /// The reply that the view draws.
    package var reply: ReplyLayout? {
        didSet {
            guard reply !== oldValue else {
                return
            }
            oldValue?.removeChangeObserver(self)
            reply?.addChangeObserver(self) { [weak self] shift in
                self?.replyDidChange(anchorShift: shift)
            }
            removeAllLayers()
            forgetCodeBlocks()
            pendingScroll = .none
            clearSelection()
            replyDidChange(anchorShift: 0)
        }
    }

    /// Called with a link's destination when the reader taps the link or activates it with
    /// VoiceOver.
    ///
    /// The destination has its backslash escapes and character references resolved, and the
    /// destination of an email autolink starts with `mailto:`.
    package var onOpenLink: ((String) -> Void)?

    /// Called after the reply changes, with the distance in points that the content at the top of
    /// the visible area moved down.
    ///
    /// A scroll view that adds the distance to its content offset keeps that content in place.
    package var onAnchorShift: ((CGFloat) -> Void)?

    /// Whether the view sets the reply's width to its own width when it lays out.
    ///
    /// A view that owns its reply keeps the reply at its width. A view of a host's document
    /// leaves the width to the host, so two views of one document at different widths never
    /// resize it in turn.
    package var setsReplyWidth = true

    /// Whether the view scrolls the enclosing scroll view after a change to the reply, so that
    /// the reader keeps seeing the same text.
    ///
    /// If the scroll view showed the end of its content before the change, it scrolls to the new
    /// end, unless the reader touches the scroll view first or holds a selection in one of its
    /// Markdown views. Otherwise it scrolls by the distance that the change moved the text at the
    /// top of the visible area. It scrolls in the layout pass that gives
    /// the view the reply's new height, so the text stays where it is in every frame. Turn this on
    /// when the host sizes the view to its intrinsic height, as SwiftUI does.
    package var keepsVisibleContentInPlace = false

    /// Whether the view draws the text of paragraphs, headings, lists and quotes with Metal.
    ///
    /// The view draws a unit with Metal only if ``BlockLayout/isDrawableFromRuns`` is true for
    /// its layout and it belongs to no code block. Until ``StripRenderer`` is ready, every unit
    /// draws in tiles. A new view takes the value of ``drawsTextWithMetalByDefault``.
    package var drawsTextWithMetal = MarkdownSurfaceView.drawsTextWithMetalByDefault {
        didSet {
            guard drawsTextWithMetal != oldValue else {
                return
            }
            removeStrips()
            setNeedsLayout()
        }
    }

    /// The value of ``drawsTextWithMetal`` for views created later.
    package static var drawsTextWithMetalByDefault = false

    /// The layers that show the strips near the visible area, by the strips' indices.
    private var stripLayers: [Int: StripLayer] = [:]

    /// The reply, width and appearance that ``stripLayers`` draw.
    private var stripGeometry: StripKey?

    /// The signature that the last layout pass wanted for each strip in its range.
    ///
    /// A strip that finishes after a later pass wanted other units for its index is not shown.
    private var wantedStripSignatures: [Int: StripSignature] = [:]

    /// The IDs of the units that tiles drew beside strips in the last layout pass.
    ///
    /// The set is empty after a pass in which tiles drew all of the text.
    private var tileDrawnUnitIDs: Set<ReplyUnitID> = []

    /// Whether strips draw the units that ``isDrawnByStrips(_:)`` accepts, instead of tiles.
    ///
    /// While it is off, the layers of ready strips stay hidden. The view turns it on in the first
    /// layout pass that finds a strip in the visible area and every strip there ready. It turns
    /// it off whenever it removes its strips, and when a strip still shows text where tiles now
    /// draw.
    private var drawsWithStrips = false

    /// The heights of the view's bounds when no scroll view encloses it, or `nil` inside a scroll
    /// view.
    ///
    /// No strip shows past these heights. Inside a scroll view, the scroll view clips the strips.
    private var stripClipHeights: Range<CGFloat>?

    /// The frames of the layers that show strips, by the strips' indices.
    ///
    /// Strips that are ready while the view still draws tiles are left out.
    package var stripFrames: [Int: CGRect] {
        stripLayers.filter { !$0.value.isHidden }.mapValues(\.frame)
    }

    /// When a layout pass last found the visible area's top in a new place, that place, and the
    /// speed that the pass measured.
    private var lastScroll: (time: CFTimeInterval, top: CGFloat, velocity: CGFloat)?

    /// The clock in seconds that the view measures the scroll's speed with.
    ///
    /// The default reads `CACurrentMediaTime()`. Tests replace it to scroll at a known speed.
    package var currentTime: () -> CFTimeInterval = CACurrentMediaTime

    /// Whether the reader can select the text and copy it.
    ///
    /// The view then becomes the first responder when the reader starts a selection, and it ends
    /// the selection when it stops being the first responder. In a view that joins a window, the
    /// gestures that select text work from the next frame.
    package var allowsTextSelection = false {
        didSet {
            guard allowsTextSelection != oldValue else {
                return
            }
            updateTextInteraction()
        }
    }

    /// The selected text, from its start to its end.
    var selection: (start: ReplyTextPosition, end: ReplyTextPosition)? {
        didSet {
            holdSelectedUnitTexts()
            if selection != nil {
                Self.selectingView = self
            } else if Self.selectingView === self {
                Self.selectingView = nil
            }
        }
    }

    /// The texts of the units that hold the two ends of the selection, from the layout that the
    /// selection last matched.
    private var selectedUnitTexts: (start: ReplyUnitText, end: ReplyUnitText)?

    /// Remembers the current texts of the units that hold the two ends of the selection.
    func holdSelectedUnitTexts() {
        guard let selection, let start = reply?.unitText(at: selection.start),
            let end = reply?.unitText(at: selection.end)
        else {
            selectedUnitTexts = nil
            return
        }
        selectedUnitTexts = (start, end)
    }

    /// Returns whether the text before both ends of the selection is the text that the selection
    /// last matched.
    func selectionKeepsItsText() -> Bool {
        guard let selection, let reply, let texts = selectedUnitTexts else {
            return false
        }
        return reply.hasSameText(before: selection.start, as: texts.start)
            && reply.hasSameText(before: selection.end, as: texts.end)
    }

    /// The part of the view that the selection rectangles UIKit got last cover, or `.null` before
    /// UIKit gets any.
    ///
    /// UIKit gets the rectangles near the visible part only, so a long selection costs as much as
    /// that part each time the text grows. A scroll that shows more than this part has UIKit get
    /// the rectangles again.
    var selectionArea = CGRect.null

    /// Returns the part of the view whose selection rectangles UIKit shows, which is the visible
    /// part with half its height above and below it.
    func selectionAreaNearScreen() -> CGRect {
        let visible = visibleRect()
        return visible.insetBy(dx: 0, dy: -visible.height / 2)
    }

    /// The view whose text the reader has selected, if any.
    ///
    /// Only the first responder holds a selection, so there is at most one.
    private static weak var selectingView: MarkdownSurfaceView?

    /// The object that UIKit tells when the selection changes.
    package weak var inputDelegate: (any UITextInputDelegate)?

    /// Finds words, sentences and paragraphs in the text for the selection gestures.
    package private(set) lazy var tokenizer: any UITextInputTokenizer =
        UITextInputStringTokenizer(textInput: self)

    private var textInteraction: UITextInteraction?
    private var waitsToAddTextInteraction = false

    private var pendingScroll = PendingScroll.none

    /// How the view scrolls the enclosing scroll view once it has the reply's new height.
    private enum PendingScroll {
        case none

        /// Adds `distance`, the distance that this view's changes moved the visible text, to the
        /// target of `scroll` and scrolls there.
        ///
        /// While the reader drags the scroll view, the view scrolls by `distance` from where the
        /// reader took it instead.
        case by(SharedScroll, distance: CGFloat)

        /// Scrolls to the end if the content offset is still the one it was when the view chose
        /// to.
        case toEnd(from: CGFloat)
    }

    private let linkTap = UITapGestureRecognizer()
    private var tiles: [TileKey: TileLayer] = [:]
    private var reusableTiles: [TileLayer] = []

    /// Holds the block backgrounds below every tile.
    private let backgroundContainer = CALayer()

    /// Holds the cards of code blocks, below the views that show the selection.
    private let codeContainer = PassthroughView()

    /// The cards of the code blocks near the visible area, by the ids of their blocks.
    private var codeViews: [UInt64: CodeBlockView] = [:]

    /// Hidden cards that the next code blocks near the visible area show, so that a cell that a
    /// collection view reuses does not build its cards again.
    private var reusableCodeViews: [CodeBlockView] = []

    /// The largest number of hidden cards that the view keeps.
    private static let reusableCodeViewLimit = 4

    /// Whether the view builds cards at the next frame for the first screen that a job lays out.
    private var preparesCodeViews = false

    /// How far in points the reader scrolled each code block sideways, as the horizontal content
    /// offset of its card's scroll view, by the ids of the blocks.
    ///
    /// A block keeps its offset while its card leaves the visible area and comes back.
    private(set) var codeOffsets: [UInt64: CGFloat] = [:]

    /// The waits that end the check marks of copy buttons, by the ids of their blocks.
    private var copyConfirmations: [UInt64: Task<Void, Never>] = [:]

    /// The reply's ``ReplyLayout/resets`` when the view last dropped the state of its code blocks.
    private var codeBlockResets: UInt64 = 0

    /// The views of the code blocks near the visible area that renderers of the app draw, by the
    /// ids of their blocks.
    private var customHosts: [UInt64: CustomBlockHost] = [:]

    /// The environment that the SwiftUI views of renderers read.
    ///
    /// If it is `nil`, the views read only what their hosting controllers get from traits.
    private var rendererEnvironment: EnvironmentValues?

    /// The queue that draws the tiles near the visible area and makes and measures the views of
    /// renderers there, in the main thread's spare time.
    package var spareTimeQueue = SpareTimeQueue.main

    /// Whether the view of a closed block near the visible area waits to be made or measured.
    ///
    /// Until it is measured, the reply shows the built-in block, or the view keeps its height.
    private var hasWaitingBlocks = false

    /// How long in seconds measuring live views may take in one layout pass once one of them is
    /// measured.
    ///
    /// The views that wait keep their height until a later pass.
    private static let measurementBudget = 0.004

    /// How long a main run loop turn may have run for a layout pass to make another view of a
    /// closed block on screen that shows no built-in text.
    ///
    /// The time keeps the turn within a frame at 120 Hz. A view that does not fit shows a
    /// placeholder until a later turn.
    private static let viewsOnScreenLimit = 0.005

    /// The boxes that stand in for views of blocks on screen that show no built-in text, until the
    /// views are made, by the ids of their blocks.
    private var placeholders: [UInt64: BackgroundLayer] = [:]

    /// The clock that times how long a copy button shows its check mark.
    package var copyConfirmationClock: any Clock<Duration> = ContinuousClock()

    /// The background layers by the ids of their blocks.
    private var backgrounds: [UInt64: BackgroundLayer] = [:]
    private weak var scrollView: UIScrollView?
    private var cachedElements: [Any]?

    /// Observes the enclosing scroll view's content offset, moves the reply's anchor and asks for
    /// a layout pass, which updates the tiles and the strips.
    ///
    /// The view does not draw when the offset changes. A collection view that sizes a cell above
    /// the visible area changes its content offset first and then moves the cells below in the
    /// same transaction, and the view learns of no move of its cell. The layout pass runs after
    /// both, so the view works from the visible area that the frame shows. On an iPhone, updating
    /// at the offset change moved the Metal text layer that strips replaced for one frame to where
    /// a long reply's visible area would have been without the cell's move (2026-12-17). The anchor moves at once, because a
    /// layout job that completes before the layout pass reports its change from the anchor.
    ///
    /// UIKit changes a scroll view's content offset only on the main thread, so the observer runs
    /// on the main actor.
    private var offsetObservation: NSKeyValueObservation?

    private struct TileKey: Hashable {
        var serial: UInt64
        var run: Int

        /// The index of the tile's column, which is 0 unless the unit is a code block's and
        /// wider than its card.
        var column: Int
    }

    /// Creates an empty view.
    package override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        layer.insertSublayer(backgroundContainer, at: 0)
        addSubview(codeContainer)
        linkTap.addTarget(self, action: #selector(openTappedLink))
        addGestureRecognizer(linkTap)
        registerForTraitChanges(
            [
                UITraitUserInterfaceStyle.self,
                UITraitAccessibilityContrast.self,
                UITraitDisplayScale.self,
                UITraitDisplayGamut.self,
                UITraitUserInterfaceLevel.self,
                UITraitHorizontalSizeClass.self,
                UITraitVerticalSizeClass.self,
                UITraitUserInterfaceIdiom.self,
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
    ///
    /// The text interaction follows at the next frame if ``allowsTextSelection`` is on.
    package override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            removeStrips()
        }
        observeScrollView()
        setNeedsLayout()
        addTextInteractionAtNextFrame()
    }

    /// Lays the reply out at the view's width and draws the visible tiles.
    package override func layoutSubviews() {
        super.layoutSubviews()
        if setsReplyWidth, let reply, bounds.width > 0, reply.width != bounds.width {
            reply.setWidth(bounds.width)
        }
        performPendingScroll()
        updateTiles()
        if let reply, window != nil, reply.waitsForFirstScreen {
            prepareCodeViews(for: reply)
        }
        if window != nil {
            reply?.didDraw()
        }
    }

    /// Scrolls the enclosing scroll view as ``keepsVisibleContentInPlace`` describes, once the
    /// view has the reply's height.
    ///
    /// Until the host gives the view its new height, the content below the view has not moved, so
    /// scrolling earlier would move the visible text for a frame.
    private func performPendingScroll() {
        let scale = max(1, traitCollection.displayScale)
        guard abs(bounds.height - intrinsicContentSize.height) <= 1.01 / scale else {
            return
        }
        let request = pendingScroll
        pendingScroll = .none
        switch request {
        case .none:
            return
        case .by(let scroll, let distance):
            if let scrollView {
                if scrollView.isTracking {
                    scroll.target = scrollView.contentOffset.y
                }
                scroll.target += distance
                scrollView.contentOffset.y = scroll.target
            }
        case .toEnd(let offset):
            if let scrollView, !scrollView.isTracking,
                Self.selectingView?.scrollView !== scrollView,
                abs(scrollView.contentOffset.y - offset) < 1
            {
                let insets = scrollView.adjustedContentInset
                scrollView.contentOffset.y = max(
                    -insets.top,
                    scrollView.contentSize.height + insets.bottom - scrollView.bounds.height
                )
            }
        }
    }

    /// Whether the enclosing scroll view shows the end of its content.
    private var showsEndOfScrollView: Bool {
        guard let scrollView else {
            return false
        }
        let end = scrollView.contentSize.height + scrollView.adjustedContentInset.bottom
        return scrollView.contentOffset.y + scrollView.bounds.height >= end - 1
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
        if let reply, reply.resets != codeBlockResets {
            forgetCodeBlocks()
        }
        invalidateIntrinsicContentSize()
        cachedElements = nil
        setNeedsLayout()
        selectionDidMove()
        if keepsVisibleContentInPlace, let scrollView {
            let offset = scrollView.contentOffset.y
            switch pendingScroll {
            case .toEnd(let from) where abs(offset - from) < 1:
                break
            case _ where showsEndOfScrollView:
                pendingScroll = .toEnd(from: offset)
            case .by(let scroll, let distance):
                pendingScroll = .by(scroll, distance: distance + anchorShift)
            case .none, .toEnd:
                if anchorShift != 0 {
                    pendingScroll = .by(SharedScroll.current(in: scrollView), distance: anchorShift)
                } else {
                    pendingScroll = .none
                }
            }
        }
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
        if enclosing !== scrollView {
            pendingScroll = .none
        }
        scrollView = enclosing
        offsetObservation = enclosing?.observe(\.contentOffset, options: []) {
            [weak self] _, _ in
            MainActor.assumeIsolated {
                self?.updateAnchor()
                self?.setNeedsLayout()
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

    /// Returns the heights of the reply that the view shows when the enclosing scroll view shows
    /// the end of its content, or `nil` when it then shows none of the reply.
    private func scrollEndArea(of reply: ReplyLayout) -> Range<CGFloat>? {
        guard let scrollView else {
            return nil
        }
        let viewport = scrollView.bounds
        let end = scrollView.contentSize.height + scrollView.adjustedContentInset.bottom
        let shown = scrollView.convert(
            CGRect(
                x: viewport.minX,
                y: end - viewport.height,
                width: viewport.width,
                height: viewport.height
            ),
            to: self
        )
        guard shown.minY < reply.height, shown.maxY > 0 else {
            return nil
        }
        return max(0, shown.minY)..<shown.maxY
    }

    /// Sets the reply's anchor, visible height and scroll end area from the visible area.
    private func updateAnchor() {
        guard let reply, window != nil else {
            return
        }
        let visible = visibleRect()
        reply.anchor = visible.minY
        reply.anchorOwner = self
        reply.visibleHeight = visible.height
        reply.scrollEndArea = scrollEndArea(of: reply)
    }

    private func updateTiles() {
        guard let reply, window != nil else {
            removeAllLayers()
            return
        }
        let shown = visibleRect()
        let shownHeights = max(0, shown.minY)..<max(0, shown.maxY)
        if reply.needsLayout(in: shownHeights) {
            reply.anchor = shown.minY
            reply.anchorOwner = self
            reply.ensureLayout(in: shownHeights)
        }
        updateAnchor()
        let visible = visibleRect()
        if selection != nil, !selectionArea.contains(visible) {
            updateSelectionDisplay()
        }
        guard !reply.waitsForFirstScreen else {
            removeAllLayers()
            return
        }
        var area = nearArea(of: visible, in: reply)
        guard !area.isNull, !area.isEmpty else {
            removeAllLayers()
            return
        }
        let scale = max(1, traitCollection.displayScale)
        if updateCustomBlocks(in: area, visible: visible, of: reply, scale: scale) {
            area = nearArea(of: visible, in: reply)
            guard !area.isNull, !area.isEmpty else {
                removeAllLayers()
                return
            }
        }
        updateCodeBlocks(in: area, of: reply, scale: scale)
        let stripsDraw = updateStrips(visible: visible, area: area, of: reply, scale: scale)
        var tileUnits: Set<ReplyUnitID> = []
        var needed: Set<TileKey> = []
        var tilesOffScreen: [(tile: TileLayer, distance: CGFloat)] = []
        for unit in reply.units(in: area) {
            if stripsDraw, isDrawnByStrips(unit) {
                continue
            }
            if stripsDraw {
                tileUnits.insert(unit.id)
            }
            let unitTop = Self.round(unit.top, scale: scale)
            let host = tileHost(for: unit)
            let drawing = Self.integral(unit.layout.drawingBounds, scale: scale)
            for (index, run) in unit.lineRuns.enumerated() {
                let top = Self.round(unitTop + unit.layout.top(ofLines: run), scale: scale)
                let bottom = Self.round(unitTop + unit.layout.bottom(ofLines: run), scale: scale)
                guard bottom > area.minY, top < area.maxY, bottom > top else {
                    continue
                }
                let rowDistance = max(0, visible.minY - bottom, top - visible.maxY)
                for (column, span) in host.columns(of: drawing) {
                    let key = TileKey(serial: unit.serial, run: index, column: column)
                    needed.insert(key)
                    let frame = CGRect(
                        x: span.lowerBound - host.origin.x,
                        y: top - host.origin.y,
                        width: span.upperBound - span.lowerBound,
                        height: bottom - top
                    )
                    let origin = CGPoint(x: span.lowerBound, y: top - unitTop)
                    let distance = max(rowDistance, host.distance(to: span))
                    if let tile = tiles[key] {
                        if tile.superlayer !== host.layer {
                            insert(tile, into: host.layer)
                        }
                        tile.setFrame(frame, origin: origin)
                        if distance == 0, tile.waitsToDraw {
                            tile.drawInNextCommit()
                        }
                        continue
                    }
                    let tile = reusableTiles.popLast() ?? TileLayer()
                    tile.configure(
                        layout: unit.layout,
                        lines: run,
                        origin: origin,
                        traits: traitCollection,
                        scale: scale
                    )
                    tile.frame = frame
                    if distance == 0 {
                        tile.drawInNextCommit()
                    } else {
                        tilesOffScreen.append((tile, distance))
                    }
                    insert(tile, into: host.layer)
                    tiles[key] = tile
                }
            }
        }
        tileDrawnUnitIDs = tileUnits
        for (tile, _) in tilesOffScreen.sorted(by: { $0.distance < $1.distance }) {
            tile.waitsToDraw = true
            spareTimeQueue.add(tile)
        }
        for (key, tile) in tiles where !needed.contains(key) {
            tiles[key] = nil
            recycle(tile)
        }
        updateBackgrounds(in: area, of: reply, scale: scale)
    }

    /// Shows the strips of the reply around the visible area, and returns whether they draw the
    /// units that ``isDrawnByStrips(_:)`` accepts.
    ///
    /// The view asks the cache for every strip within ``StripCache/lead(atVelocity:)`` of the
    /// visible area in the direction of the scroll and within ``StripCache/trailingDistance`` on
    /// the other side, those of the visible area first. Until each strip of the visible area is
    /// ready, the view keeps the ready strips in hidden layers and its tiles draw every unit. In
    /// the first layout pass that finds a strip in the visible area and each of them ready, it
    /// shows those layers, and the tiles of units that strips draw go in the same pass.
    ///
    /// From then on, a strip whose units changed shows its earlier pixels until the new ones are
    /// ready, and a strip without earlier pixels leaves its area blank. If those earlier pixels
    /// have text where tiles now draw in `area`, the view hides its strips and draws tiles until
    /// each visible strip is ready again. A strip without units to draw gets no layer, and layers
    /// of strips outside that range go. Until the strip renderer is ready, if
    /// ``StripRenderer/draws(width:scale:)`` returns false for the view, or if a strip in range
    /// fails to draw, the view keeps its tiles.
    ///
    /// Outside a scroll view, nothing clips the strips that reach past the view. There the view
    /// asks only for the strips of its bounds and shows only their part within its bounds.
    ///
    /// - Parameters:
    ///   - visible: The visible part of the view.
    ///   - area: The part of the view in which tiles draw.
    ///   - reply: The reply that the view shows.
    ///   - scale: The number of pixels in a point.
    /// - Returns: Whether strips draw the units that ``isDrawnByStrips(_:)`` accepts.
    private func updateStrips(
        visible: CGRect,
        area: CGRect,
        of reply: ReplyLayout,
        scale: CGFloat
    ) -> Bool {
        guard drawsTextWithMetal, StripRenderer.draws(width: bounds.width, scale: scale),
            reply.height > 0
        else {
            removeStrips()
            return false
        }
        guard StripCache.shared.isRendererReady else {
            StripCache.shared.loadRenderer { [weak self] in
                self?.setNeedsLayout()
            }
            removeStrips()
            return false
        }
        if let screen = window?.windowScene?.screen {
            StripCache.shared.fitBudget(toScreen: screen.bounds.size, scale: scale)
        }
        let geometry = Self.stripKey(of: reply, width: bounds.width, traits: traitCollection)
        if geometry != stripGeometry {
            removeStrips()
            stripGeometry = geometry
        }
        let indices: Range<Int>
        if scrollView == nil {
            let clip = Self.round(bounds.minY, scale: scale)..<Self.round(bounds.maxY, scale: scale)
            stripClipHeights = clip
            indices = Self.stripIndices(from: clip.lowerBound, to: clip.upperBound, of: reply)
        } else {
            stripClipHeights = nil
            let velocity = scrollVelocity(of: visible)
            let lead = StripCache.lead(atVelocity: velocity)
            let trailing = StripCache.trailingDistance
            indices = Self.stripIndices(
                from: visible.minY - (velocity < 0 ? lead : trailing),
                to: visible.maxY + (velocity > 0 ? lead : trailing),
                of: reply
            )
        }
        let visibleIndices = Self.stripIndices(from: visible.minY, to: visible.maxY, of: reply)
        var plans: [(index: Int, plan: StripPlan)] = []
        for index in Self.visibleFirst(indices, visible: visibleIndices) {
            guard
                let plan = Self.stripPlan(
                    of: reply,
                    index: index,
                    width: bounds.width,
                    scale: scale
                ),
                !plan.units.isEmpty
            else {
                if wantedStripSignatures.removeValue(forKey: index) != nil {
                    stopWaiting(forStripAt: index)
                }
                stripLayers.removeValue(forKey: index)?.remove()
                continue
            }
            var key = geometry
            key.index = index
            if StripCache.shared.hasFailed(key, of: reply, signature: plan.signature) {
                removeStrips()
                return false
            }
            plans.append((index, plan))
        }
        if drawsWithStrips,
            stripsShowEarlierText(of: plans, underTilesIn: area, of: reply, scale: scale)
                || stripsTakeUnitsFromTiles(
                    of: plans,
                    visible: visibleIndices,
                    geometry: geometry,
                    reply: reply
                )
        {
            for strip in stripLayers.values {
                strip.isHidden = true
            }
            drawsWithStrips = false
        }
        var hasVisibleStrip = false
        var isVisibleAreaReady = true
        for (index, plan) in plans {
            wantedStripSignatures[index] = plan.signature
            let isVisible = visibleIndices.contains(index)
            hasVisibleStrip = hasVisibleStrip || isVisible
            var key = geometry
            key.index = index
            if stripLayers[index]?.signature == plan.signature {
                continue
            }
            if let image = StripCache.shared.image(for: key, of: reply, signature: plan.signature) {
                showStrip(image, signature: plan.signature, unitIDs: plan.unitIDs, at: index)
                continue
            }
            if isVisible {
                if !drawsWithStrips {
                    isVisibleAreaReady = false
                    StripCache.shared.noteVisibleWait()
                } else if stripLayers[index] == nil {
                    StripCache.shared.noteVisibleMiss()
                }
            }
            let width = bounds.width
            let traits = traitCollection
            let requested = plan.signature
            let unitIDs = plan.unitIDs
            StripCache.shared.request(
                key,
                of: reply,
                signature: plan.signature,
                content: {
                    Self.stripContent(of: plan, width: width, scale: scale, traits: traits)
                },
                owner: ObjectIdentifier(self)
            ) { [weak self, weak reply] image, signature in
                guard let self, let reply, self.reply === reply, self.stripGeometry == geometry,
                    let wanted = self.wantedStripSignatures[index]
                else {
                    return
                }
                guard let image, wanted == signature, requested == signature else {
                    self.setNeedsLayout()
                    return
                }
                self.showStrip(image, signature: signature, unitIDs: unitIDs, at: index)
                if !self.drawsWithStrips {
                    self.setNeedsLayout()
                }
            }
        }
        for (index, strip) in stripLayers where !indices.contains(index) {
            strip.remove()
            stripLayers[index] = nil
        }
        for strip in stripLayers.values {
            strip.clipHeights = stripClipHeights
        }
        for index in wantedStripSignatures.keys where !indices.contains(index) {
            stopWaiting(forStripAt: index)
        }
        wantedStripSignatures = wantedStripSignatures.filter { indices.contains($0.key) }
        guard !drawsWithStrips else {
            return true
        }
        guard hasVisibleStrip, isVisibleAreaReady,
            !stripsShowEarlierText(of: plans, underTilesIn: area, of: reply, scale: scale)
        else {
            return false
        }
        for strip in stripLayers.values {
            strip.isHidden = false
        }
        drawsWithStrips = true
        StripCache.shared.noteStripsReplacedTiles()
        return true
    }

    /// Returns whether a visible strip that is not ready yet draws a unit that tiles drew in the
    /// last layout pass.
    ///
    /// Such a unit leaves its tiles in this pass, so it would go blank until its strip is ready.
    ///
    /// - Parameters:
    ///   - plans: What each strip in range draws as of the reply's current layout, by index.
    ///   - visible: The indices of the strips in the visible area.
    ///   - geometry: The key of the view's strips, with any index.
    ///   - reply: The reply that the view shows.
    /// - Returns: Whether neither a layer nor the cache has the strip of a visible plan that draws
    ///   a unit from ``tileDrawnUnitIDs``.
    private func stripsTakeUnitsFromTiles(
        of plans: [(index: Int, plan: StripPlan)],
        visible: Range<Int>,
        geometry: StripKey,
        reply: ReplyLayout
    ) -> Bool {
        guard !tileDrawnUnitIDs.isEmpty else {
            return false
        }
        for (index, plan) in plans
        where visible.contains(index) && stripLayers[index]?.signature != plan.signature
            && plan.units.contains(where: { tileDrawnUnitIDs.contains($0.unit.id) })
        {
            var key = geometry
            key.index = index
            if !StripCache.shared.contains(key, of: reply, signature: plan.signature) {
                return true
            }
        }
        return false
    }

    /// Returns whether a strip layer shows earlier pixels of a unit that tiles now draw, or text
    /// where tiles now draw.
    ///
    /// - Parameters:
    ///   - plans: What each strip in range draws as of the reply's current layout, by index.
    ///   - area: The part of the view in which tiles draw.
    ///   - reply: The reply that the view shows.
    ///   - scale: The number of pixels in a point.
    /// - Returns: Whether a unit that tiles draw in `area` has the ID of a unit in a layer's
    ///   earlier pixels, or covers heights that such a unit covers.
    private func stripsShowEarlierText(
        of plans: [(index: Int, plan: StripPlan)],
        underTilesIn area: CGRect,
        of reply: ReplyLayout,
        scale: CGFloat
    ) -> Bool {
        var tileUnitIDs: Set<ReplyUnitID>?
        for (index, plan) in plans {
            guard let layer = stripLayers[index], let shown = layer.signature,
                shown != plan.signature
            else {
                continue
            }
            let strip = CGRect(x: 0, y: plan.top, width: bounds.width, height: shown.height)
                .intersection(area)
            guard !strip.isNull, !strip.isEmpty else {
                continue
            }
            let tileIDs =
                tileUnitIDs
                ?? Set(reply.units(in: area).filter { !isDrawnByStrips($0) }.map(\.id))
            tileUnitIDs = tileIDs
            if !layer.unitIDs.isDisjoint(with: tileIDs) {
                return true
            }
            for unit in reply.units(in: strip) where !isDrawnByStrips(unit) {
                let lines = unit.layout.lines.indices
                guard !lines.isEmpty else {
                    continue
                }
                let top = Self.round(unit.top, scale: scale)
                let heights =
                    top + unit.layout.top(ofLines: lines)..<top
                    + unit.layout.bottom(ofLines: lines)
                if shown.units.contains(where: { $0.heights.overlaps(heights) }) {
                    return true
                }
            }
        }
        return false
    }

    /// Tells the cache that the view no longer waits for a strip of its current geometry.
    private func stopWaiting(forStripAt index: Int) {
        guard var key = stripGeometry else {
            return
        }
        key.index = index
        StripCache.shared.removeWaiter(ObjectIdentifier(self), for: key)
    }

    /// Returns the indices of a range of strips with those of the visible area first, then the
    /// others from the nearest to the visible area.
    private static func visibleFirst(_ indices: Range<Int>, visible: Range<Int>) -> [Int] {
        func distance(_ index: Int) -> Int {
            index < visible.lowerBound ? visible.lowerBound - index : index - visible.upperBound + 1
        }
        let others = indices.filter { !visible.contains($0) }.sorted { distance($0) < distance($1) }
        return Array(visible.clamped(to: indices)) + others
    }

    /// Returns the speed at which the visible area moves through the view, in points per second.
    ///
    /// The speed comes from the last two layout passes that found the top in different places.
    /// A pass that finds the top where the last one left it keeps that speed, because UIKit can
    /// lay a view out more than once between two moves. The speed is 0 once the top has stayed in
    /// place for a tenth of a second.
    private func scrollVelocity(of visible: CGRect) -> CGFloat {
        let now = currentTime()
        guard let last = lastScroll, now - last.time <= 0.1 else {
            lastScroll = (now, visible.minY, 0)
            return 0
        }
        guard visible.minY != last.top, now > last.time else {
            return last.velocity
        }
        let velocity = (visible.minY - last.top) / CGFloat(now - last.time)
        lastScroll = (now, visible.minY, velocity)
        return velocity
    }

    /// Shows a strip at an index, in a hidden layer until the view draws with strips.
    private func showStrip(
        _ image: StripImage,
        signature: StripSignature,
        unitIDs: Set<ReplyUnitID>,
        at index: Int
    ) {
        let strip = stripLayers[index] ?? StripLayer()
        strip.isHidden = !drawsWithStrips
        strip.clipHeights = stripClipHeights
        if strip.superlayer !== layer {
            layer.insertSublayer(strip, above: backgroundContainer)
        }
        strip.show(
            image,
            signature: signature,
            unitIDs: unitIDs,
            top: CGFloat(index) * StripCache.stripHeight
        )
        stripLayers[index] = strip
    }

    /// Removes every strip layer.
    private func removeStrips() {
        for index in wantedStripSignatures.keys {
            stopWaiting(forStripAt: index)
        }
        for strip in stripLayers.values {
            strip.remove()
        }
        stripLayers.removeAll()
        wantedStripSignatures.removeAll()
        stripGeometry = nil
        drawsWithStrips = false
        lastScroll = nil
    }

    /// Asks for the strips of a reply in a range before a view shows the reply.
    ///
    /// Call it for the rows that a scroll is about to bring on screen, from the row positions of
    /// your layout. The strips are then usually ready when the rows appear, instead of drawing
    /// after them. The call does nothing until a view has started the strip renderer.
    ///
    /// - Parameters:
    ///   - reply: The reply that a view will show.
    ///   - range: The heights of the reply to draw, in points from its top.
    ///   - width: The width of the view that will show the reply, in points.
    ///   - traits: The traits of that view, which give the display scale and resolve colors.
    package static func prepareStrips(
        of reply: ReplyLayout,
        in range: ClosedRange<CGFloat>,
        width: CGFloat,
        traits: UITraitCollection
    ) {
        let scale = max(1, traits.displayScale)
        guard drawsTextWithMetalByDefault, StripCache.shared.isRendererReady,
            StripRenderer.draws(width: width, scale: scale), reply.height > 0,
            !reply.waitsForFirstScreen
        else {
            return
        }
        let geometry = stripKey(of: reply, width: width, traits: traits)
        for index in stripIndices(from: range.lowerBound, to: range.upperBound, of: reply) {
            var key = geometry
            key.index = index
            guard let plan = stripPlan(of: reply, index: index, width: width, scale: scale),
                !plan.units.isEmpty,
                !StripCache.shared.contains(key, of: reply, signature: plan.signature)
            else {
                continue
            }
            let startsRender = StripCache.shared.request(
                key,
                of: reply,
                signature: plan.signature,
                content: { stripContent(of: plan, width: width, scale: scale, traits: traits) }
            )
            if startsRender {
                StripCache.shared.notePrepared()
            }
        }
    }

    private static func stripKey(
        of reply: ReplyLayout,
        width: CGFloat,
        traits: UITraitCollection
    ) -> StripKey {
        StripKey(
            reply: ObjectIdentifier(reply),
            resets: reply.resets,
            styleChanges: reply.styleChanges,
            width: width,
            scale: max(1, traits.displayScale),
            style: traits.userInterfaceStyle,
            contrast: traits.accessibilityContrast,
            level: traits.userInterfaceLevel,
            gamut: traits.displayGamut,
            horizontalSizeClass: traits.horizontalSizeClass,
            verticalSizeClass: traits.verticalSizeClass,
            idiom: traits.userInterfaceIdiom,
            index: 0
        )
    }

    /// Returns the indices of the strips that reach into a range of a reply's heights.
    private static func stripIndices(from top: CGFloat, to bottom: CGFloat, of reply: ReplyLayout)
        -> Range<Int>
    {
        guard !top.isNaN, !bottom.isNaN else {
            return 0..<0
        }
        let size = StripCache.stripHeight
        let first = max(0, (top / size).rounded(.down))
        let last = min((reply.height / size).rounded(.up), (bottom / size).rounded(.up))
        return first < last ? Int(first)..<Int(last) : 0..<0
    }

    /// How far a line's box may lie outside a strip for the strip to draw the line, in points,
    /// because a line's ink can reach past its box.
    private static let stripReach: CGFloat = 48

    /// The lines that a strip draws and what they look like, as of the reply's current layout.
    private struct StripPlan {
        var top: CGFloat
        var signature: StripSignature
        var units: [(unit: PlacedUnit, lines: Range<Int>, top: CGFloat)]

        /// The IDs of the units that the strip draws.
        var unitIDs: Set<ReplyUnitID> {
            Set(units.map(\.unit.id))
        }
    }

    /// Returns the lines that a strip of a reply draws, or `nil` past the reply's end.
    private static func stripPlan(
        of reply: ReplyLayout,
        index: Int,
        width: CGFloat,
        scale: CGFloat
    ) -> StripPlan? {
        let top = CGFloat(index) * StripCache.stripHeight
        let bottom = min((reply.height * scale).rounded(.up) / scale, top + StripCache.stripHeight)
        guard bottom > top else {
            return nil
        }
        let reach = stripReach
        let area = CGRect(x: 0, y: top - reach, width: width, height: bottom - top + 2 * reach)
        var units: [(unit: PlacedUnit, lines: Range<Int>, top: CGFloat)] = []
        for unit in reply.units(in: area) where isDrawnByStrips(unit, width: width) {
            let unitTop = round(unit.top, scale: scale)
            var lines: Range<Int>?
            for line in unit.layout.lines.indices {
                let lineTop = unitTop + unit.layout.top(ofLines: line..<line + 1)
                let lineBottom = unitTop + unit.layout.bottom(ofLines: line..<line + 1)
                guard lineBottom > area.minY, lineTop < area.maxY else {
                    continue
                }
                lines = (lines?.lowerBound ?? line)..<line + 1
            }
            if let lines {
                units.append((unit, lines, unitTop))
            }
        }
        return StripPlan(
            top: top,
            signature: StripSignature(
                units: units.map {
                    StripUnit(
                        serial: $0.unit.serial,
                        top: $0.top,
                        heights: $0.top + $0.unit.layout.top(ofLines: $0.lines)..<$0.top
                            + $0.unit.layout.bottom(ofLines: $0.lines)
                    )
                },
                height: bottom - top
            ),
            units: units
        )
    }

    /// Returns what a strip draws, in the strip's coordinates.
    private static func stripContent(
        of plan: StripPlan,
        width: CGFloat,
        scale: CGFloat,
        traits: UITraitCollection
    ) -> StripContent {
        var runs: [GlyphRun] = []
        var rectangles: [TextRectangle] = []
        for (unit, lines, unitTop) in plan.units {
            let dy = unitTop - plan.top
            for var run in unit.layout.glyphRuns(lines: lines) {
                run.positions = run.positions.map { CGPoint(x: $0.x, y: $0.y + dy) }
                runs.append(run)
            }
            for var rectangle in unit.layout.rectangles(lines: lines) {
                rectangle.frame = rectangle.frame.offsetBy(dx: 0, dy: dy)
                rectangles.append(rectangle)
            }
        }
        return StripContent(
            runs: runs,
            rectangles: rectangles,
            width: width,
            height: plan.signature.height,
            scale: scale,
            traits: traits
        )
    }

    /// Returns whether strips draw a unit.
    ///
    /// Strips draw a unit outside code blocks if the unit's drawing stays within
    /// ``StripRenderer/horizontalMargin`` of the view's sides and its layout's runs hold all
    /// that it draws.
    private static func isDrawnByStrips(_ unit: PlacedUnit, width: CGFloat) -> Bool {
        let drawing = unit.layout.drawingBounds
        let margin = StripRenderer.horizontalMargin
        return unit.codeBlock == nil && drawing.minX >= -margin
            && drawing.maxX <= width + margin && unit.layout.isDrawableFromRuns
    }

    private func isDrawnByStrips(_ unit: PlacedUnit) -> Bool {
        Self.isDrawnByStrips(unit, width: bounds.width)
    }

    /// Returns the part of the reply within half a screen of the visible area.
    private func nearArea(of visible: CGRect, in reply: ReplyLayout) -> CGRect {
        visible.insetBy(dx: 0, dy: -visible.height / 2).intersection(
            CGRect(x: bounds.minX, y: 0, width: bounds.width, height: reply.height)
        )
    }

    /// Shows, feeds and measures the views of the code blocks near the visible area that
    /// renderers of the app draw.
    ///
    /// The pass first makes every live view and gives it the code that arrived. It measures the
    /// live views and the shown views of closed blocks that need a height, nearest first. After
    /// the first one, it measures more while ``measurementBudget`` lasts, and asks for another
    /// pass for the rest. Making other views comes after, so it never uses up that budget.
    ///
    /// The pass then makes and measures the views of other closed blocks on screen in the order
    /// that ``order(of:visible:)`` gives, as ``mayPrepare(_:)`` allows. The views of the other
    /// closed blocks wait for the ``spareTimeQueue``, which does one step of this work at a time.
    /// A closed block on screen that shows no built-in text and still has no view gets a
    /// placeholder. The pass records the heights that it measures together, so the blocks below
    /// them move once.
    ///
    /// - Returns: Whether the pass measured a view, which can move the blocks below it.
    private func updateCustomBlocks(
        in area: CGRect,
        visible: CGRect,
        of reply: ReplyLayout,
        scale: CGFloat
    ) -> Bool {
        let blocks = reply.customBlocks(in: area)
        guard !blocks.isEmpty || !customHosts.isEmpty || !placeholders.isEmpty else {
            return false
        }
        let measuringStart = spareTimeQueue.timeInTurn
        var heights: [UInt64: CGFloat] = [:]
        var waits = false
        var measuresLater = false
        var needed: Set<UInt64> = []
        let ordered = blocks.sorted {
            Self.order(of: $0, visible: visible) < Self.order(of: $1, visible: visible)
        }
        for block in ordered {
            needed.insert(block.id)
            if let host = customHosts[block.id], host.serial != block.serial {
                removeHost(of: block.id)
            }
        }
        let shownInPass = ordered.filter { $0.isLive || showsView(of: $0) }
        let waitingForViews = ordered.filter { !$0.isLive && !showsView(of: $0) }
        for block in shownInPass {
            let blockHost = preparedHost(for: block, in: reply)
            guard block.needsHeight else {
                continue
            }
            guard
                heights.isEmpty
                    || spareTimeQueue.timeInTurn - measuringStart < Self.measurementBudget
            else {
                measuresLater = true
                continue
            }
            heights[block.id] = block.heightAhead ?? blockHost.height(at: reply.width)
        }
        for block in waitingForViews {
            guard needsWork(block) else {
                continue
            }
            guard Self.isOnScreen(block.frame, in: visible), mayPrepare(block) else {
                waits = true
                continue
            }
            let blockHost = host(for: block)
            var height = block.frame.height
            if block.needsHeight {
                height = block.heightAhead ?? blockHost.height(at: reply.width)
                heights[block.id] = height
            }
            blockHost.layoutIfNeeded(
                at: CGSize(width: block.frame.width, height: Self.round(height, scale: scale))
            )
        }
        for id in customHosts.keys where !needed.contains(id) {
            removeHost(of: id)
        }
        if measuresLater {
            setNeedsLayout()
        }
        if waits {
            hasWaitingBlocks = true
            spareTimeQueue.add(self)
        }
        reply.setHeights(heights)
        let measured = !heights.isEmpty
        var shownPlaceholders: Set<UInt64> = []
        UIView.performWithoutAnimation {
            for block in measured ? reply.customBlocks(in: area) : blocks {
                let top = Self.round(block.frame.minY, scale: scale)
                let frame = CGRect(
                    x: block.frame.minX,
                    y: top,
                    width: block.frame.width,
                    height: Self.round(block.frame.maxY, scale: scale) - top
                )
                guard let host = customHosts[block.id] else {
                    if block.isShown, Self.isOnScreen(block.frame, in: visible),
                        let card = reply.style.codeBlockBackground
                    {
                        shownPlaceholders.insert(block.id)
                        showPlaceholder(card, of: block.id, in: frame)
                    }
                    continue
                }
                host.view.isHidden = !block.isShown
                guard block.isShown else {
                    continue
                }
                if host.view.frame != frame {
                    host.view.frame = frame
                }
            }
        }
        for (id, box) in placeholders where !shownPlaceholders.contains(id) {
            placeholders[id] = nil
            box.removeFromSuperlayer()
        }
        return measured
    }

    /// Shows the card box of a built-in code block in place of a view that is not made yet.
    private func showPlaceholder(_ card: BlockBackground, of id: UInt64, in frame: CGRect) {
        let box: BackgroundLayer
        if let existing = placeholders[id] {
            box = existing
        } else {
            box = BackgroundLayer()
            backgroundContainer.addSublayer(box)
            placeholders[id] = box
        }
        if box.background != card {
            box.configure(card, traits: traitCollection)
        }
        if box.frame != frame {
            box.frame = frame
        }
    }

    /// Returns whether a layout pass can make and measure the view of a closed block on screen.
    ///
    /// The first block on screen in each main run loop turn gets its view, across all the surfaces
    /// that share the queue, so the blocks on screen get their views even while every turn runs
    /// long. After that, a block that shows no built-in text gets its view while the turn has run
    /// for less than ``viewsOnScreenLimit``. A block that still shows the built-in block gets its
    /// view only while the turn has time to spare.
    private func mayPrepare(_ block: PlacedCustomBlock) -> Bool {
        let limit = block.isShown ? Self.viewsOnScreenLimit : SpareTimeQueue.turnLimit
        guard spareTimeQueue.timeInTurn < limit || !spareTimeQueue.hasStepOnScreenInTurn else {
            return false
        }
        spareTimeQueue.recordStepOnScreen()
        return true
    }

    /// Returns whether the reply shows a block's view and the surface has the view.
    private func showsView(of block: PlacedCustomBlock) -> Bool {
        block.isShown && customHosts[block.id]?.serial == block.serial
    }

    /// Returns the first closed block in the order of ``order(of:visible:)`` whose view waits to be
    /// made or measured before it shows, and whether the block is on screen.
    private func nearestWaitingBlock() -> (block: PlacedCustomBlock, isOnScreen: Bool)? {
        guard let reply, window != nil else {
            return nil
        }
        let visible = visibleRect()
        let area = nearArea(of: visible, in: reply)
        guard !area.isNull, !area.isEmpty else {
            return nil
        }
        let first = reply.customBlocks(in: area).filter {
            !$0.isLive && !showsView(of: $0) && needsWork($0)
        }.min {
            Self.order(of: $0, visible: visible) < Self.order(of: $1, visible: visible)
        }
        return first.map { ($0, Self.isOnScreen($0.frame, in: visible)) }
    }

    /// Returns the order in which blocks near the visible area get their views, lowest first.
    ///
    /// Blocks on screen that show no built-in text come first, because only a placeholder stands
    /// in for them. The other blocks follow, nearest first.
    private static func order(of block: PlacedCustomBlock, visible: CGRect) -> (Int, CGFloat) {
        let isFirst = block.isShown && isOnScreen(block.frame, in: visible)
        return (isFirst ? 0 : 1, distance(of: block.frame, from: visible))
    }

    /// Returns whether the reader sees any part of a frame, which a frame that only touches the
    /// visible area does not.
    private static func isOnScreen(_ frame: CGRect, in visible: CGRect) -> Bool {
        frame.maxY > visible.minY && frame.minY < visible.maxY
    }

    /// Returns how far in points a frame lies above or below the visible area, or 0 if it
    /// overlaps it.
    private static func distance(of frame: CGRect, from visible: CGRect) -> CGFloat {
        max(0, visible.minY - frame.maxY, frame.minY - visible.maxY)
    }

    /// Returns whether a block's view needs to be made, receive code or be measured.
    private func needsWork(_ block: PlacedCustomBlock) -> Bool {
        guard let host = customHosts[block.id], host.serial == block.serial else {
            return true
        }
        return needsCode(host, block) || block.needsHeight
    }

    /// Returns whether a block's UIKit view has not received the block's latest code.
    private func needsCode(_ host: CustomBlockHost, _ block: PlacedCustomBlock) -> Bool {
        guard case .uiKit = block.content else {
            return false
        }
        return host.receivedRevision != block.revision
    }

    /// Returns the host of a block's view after giving a UIKit view the block's latest code.
    private func preparedHost(for block: PlacedCustomBlock, in reply: ReplyLayout)
        -> CustomBlockHost
    {
        var blockHost = host(for: block)
        guard needsCode(blockHost, block) else {
            return blockHost
        }
        if !blockHost.appendCode(ofBlock: block.id, in: reply) {
            removeHost(of: block.id)
            blockHost = host(for: block)
            _ = blockHost.appendCode(ofBlock: block.id, in: reply)
        }
        blockHost.receivedRevision = block.revision
        return blockHost
    }

    /// Gives the SwiftUI views of renderers the environment of the view that shows the reply.
    ///
    /// New views and the views that exist already get it.
    ///
    /// - Parameter environment: The environment that the views read.
    package func setRendererEnvironment(_ environment: EnvironmentValues) {
        rendererEnvironment = environment
        for host in customHosts.values {
            host.setEnvironment(environment)
        }
    }

    /// Returns whether a selection can start at a point.
    ///
    /// A selection cannot start on a view that a renderer of the app draws, because that view
    /// has no text. A selection that started in the text can still grow over such a view.
    package func interactionShouldBegin(
        _ interaction: UITextInteraction,
        at point: CGPoint
    ) -> Bool {
        !customHosts.values.contains { host in
            !host.view.isHidden && host.view.convert(host.view.bounds, to: self).contains(point)
        }
    }

    /// Returns the host of a block's view, which shows the block's current content.
    private func host(for block: PlacedCustomBlock) -> CustomBlockHost {
        if let host = customHosts[block.id], host.serial == block.serial {
            return host
        }
        removeHost(of: block.id)
        let host = CustomBlockHost(
            content: block.content,
            serial: block.serial,
            environment: rendererEnvironment
        )
        host.view.isHidden = true
        codeContainer.addSubview(host.view)
        customHosts[block.id] = host
        cachedElements = nil
        return host
    }

    private func removeHost(of id: UInt64) {
        guard let host = customHosts.removeValue(forKey: id) else {
            return
        }
        host.view.removeFromSuperview()
        cachedElements = nil
    }

    /// Where the tiles of a unit go, and which parts of the unit's width they draw.
    private struct TileHost {
        /// The layer that the tiles are sublayers of.
        var layer: CALayer

        /// The point in the view's coordinates at the origin of ``layer``.
        var origin: CGPoint

        /// The horizontal range in the unit's coordinates that the reader sees, or `nil` when the
        /// unit does not scroll sideways and draws its whole width.
        var visible: Range<CGFloat>?

        /// Returns the columns of a unit to draw, each with its index and its horizontal range in
        /// the unit's coordinates.
        ///
        /// A unit that does not scroll draws one column as wide as the unit. A unit of a code
        /// block draws the columns of ``MarkdownSurfaceView/codeColumnWidth`` that lie within half
        /// the card's width of the visible part.
        func columns(of drawing: CGRect) -> [(index: Int, span: Range<CGFloat>)] {
            guard let visible, drawing.width > 0 else {
                return [(0, drawing.minX..<drawing.maxX)]
            }
            return MarkdownSurfaceView.codeColumns(of: drawing, near: visible)
        }

        /// Returns how far in points a column lies to the side of the visible part.
        func distance(to span: Range<CGFloat>) -> CGFloat {
            guard let visible else {
                return 0
            }
            return max(
                0,
                visible.lowerBound - span.upperBound,
                span.lowerBound - visible.upperBound
            )
        }
    }

    /// The width in points of the columns that the tiles of a code block draw.
    ///
    /// A long line then needs tiles only for the part near the visible area, however wide it is.
    nonisolated static let codeColumnWidth: CGFloat = 512

    /// Returns the columns of a code block's unit that lie within half the card's width of the
    /// part that the reader sees.
    ///
    /// A unit narrower than the block has no columns once the reader scrolls past its end.
    ///
    /// - Parameters:
    ///   - drawing: The area that the unit draws, in the unit's coordinates.
    ///   - visible: The horizontal range that the reader sees, in the unit's coordinates.
    /// - Returns: Each column's index and horizontal range, from left to right.
    package nonisolated static func codeColumns(
        of drawing: CGRect,
        near visible: Range<CGFloat>
    ) -> [(index: Int, span: Range<CGFloat>)] {
        let width = codeColumnWidth
        let margin = (visible.upperBound - visible.lowerBound) / 2
        let count = Int((drawing.width / width).rounded(.up))
        let first = Int(((visible.lowerBound - margin - drawing.minX) / width).rounded(.down))
        let last = Int(((visible.upperBound + margin - drawing.minX) / width).rounded(.down))
        let lowest = max(0, first)
        let highest = min(count - 1, last)
        guard lowest <= highest else {
            return []
        }
        return (lowest...highest).map { index in
            let lower = drawing.minX + CGFloat(index) * width
            return (index, lower..<min(drawing.maxX, lower + width))
        }
    }

    /// Returns the host of a unit's tiles.
    ///
    /// A unit of a code block draws in its card's content, and any other unit draws in the view's
    /// own layer.
    private func tileHost(for unit: PlacedUnit) -> TileHost {
        guard let id = unit.codeBlock, let card = codeViews[id] else {
            return TileHost(layer: layer, origin: .zero)
        }
        let scroll = card.scrollView
        return TileHost(
            layer: card.contentView.layer,
            origin: CGPoint(x: 0, y: card.frame.minY + scroll.frame.minY),
            visible: scroll.bounds.minX..<scroll.bounds.maxX
        )
    }

    private func insert(_ tile: TileLayer, into host: CALayer) {
        if host === layer {
            layer.insertSublayer(tile, above: backgroundContainer)
        } else {
            host.addSublayer(tile)
        }
    }

    private func updateCodeBlocks(in area: CGRect, of reply: ReplyLayout, scale: CGFloat) {
        var needed: Set<UInt64> = []
        UIView.performWithoutAnimation {
            for placed in reply.codeBlocks(in: area) {
                needed.insert(placed.id)
                let top = Self.round(placed.frame.minY, scale: scale)
                let frame = CGRect(
                    x: placed.frame.minX,
                    y: top,
                    width: placed.frame.width,
                    height: Self.round(placed.frame.maxY, scale: scale) - top
                )
                let card = codeViews[placed.id] ?? makeCodeView(for: placed.id)
                card.showsCopied = copyConfirmations[placed.id] != nil
                codeOffsets[placed.id] = card.configure(
                    placed,
                    frame: frame,
                    style: reply.style,
                    contentOffset: codeOffsets[placed.id] ?? 0,
                    traits: traitCollection
                )
            }
        }
        for (id, card) in codeViews where !needed.contains(id) {
            codeViews[id] = nil
            remove(card)
        }
    }

    private func remove(_ card: CodeBlockView) {
        removeGestureRecognizer(card.scrollView.panGestureRecognizer)
        guard reusableCodeViews.count < Self.reusableCodeViewLimit else {
            card.removeFromSuperview()
            return
        }
        card.prepareForReuse()
        reusableCodeViews.append(card)
    }

    /// Builds hidden cards, one at each frame from the next, for the code blocks within a screen
    /// of the visible area and of the scroll view's end, while a job lays out the first screen of
    /// a reply.
    ///
    /// Building a card and loading the copy symbol for the first time take a few milliseconds,
    /// which the frame that shows the first screen has no room for. Each frame that starts while
    /// the job still runs builds one card, which keeps it short, and the cards wait among the
    /// reusable ones. The areas reach a screen beyond what the view shows, because the blocks
    /// still have estimated places. A job that ends before a frame starts leaves the cards that
    /// are still missing to the frame that installs its results.
    private func prepareCodeViews(for reply: ReplyLayout) {
        if let header = reply.style.codeHeader {
            CodeBlockView.loadSymbols(pointSize: header.symbolSize)
        }
        guard !preparesCodeViews else {
            return
        }
        preparesCodeViews = true
        buildCodeViewAtNextFrame(for: reply)
    }

    private func buildCodeViewAtNextFrame(for reply: ReplyLayout) {
        reply.nextFrame { [weak self, weak reply] in
            guard let self else {
                return
            }
            guard let reply, reply === self.reply, window != nil, reply.waitsForFirstScreen,
                !reply.firstScreenIsReady, buildReusableCodeView(for: reply)
            else {
                preparesCodeViews = false
                return
            }
            buildCodeViewAtNextFrame(for: reply)
        }
    }

    /// Builds one hidden card for the code blocks that ``prepareCodeViews(for:)`` describes,
    /// unless the reusable cards cover them.
    ///
    /// - Returns: Whether those code blocks need another card.
    private func buildReusableCodeView(for reply: ReplyLayout) -> Bool {
        let limit = Self.reusableCodeViewLimit
        guard reusableCodeViews.count < limit else {
            return false
        }
        var shown = [visibleRect()]
        if let end = reply.scrollEndArea {
            shown.append(
                CGRect(
                    x: bounds.minX,
                    y: end.lowerBound,
                    width: bounds.width,
                    height: end.upperBound - end.lowerBound
                )
            )
        }
        let reach = CGRect(x: bounds.minX, y: 0, width: bounds.width, height: reply.height)
        let areas = shown.map { $0.insetBy(dx: 0, dy: -$0.height).intersection(reach) }
        var ids: Set<UInt64> = []
        let blocks = areas.flatMap { reply.codeBlocks(in: $0, limit: limit) }.filter {
            ids.insert($0.id).inserted
        }
        let wanted = min(blocks.count, limit)
        guard reusableCodeViews.count < wanted else {
            return false
        }
        let block = blocks[reusableCodeViews.count]
        UIView.performWithoutAnimation {
            let card = CodeBlockView()
            codeContainer.addSubview(card)
            card.configure(
                block,
                frame: block.frame,
                style: reply.style,
                contentOffset: 0,
                traits: traitCollection
            )
            card.layoutIfNeeded()
            card.prepareForReuse()
            reusableCodeViews.append(card)
        }
        return reusableCodeViews.count < wanted
    }

    private func makeCodeView(for id: UInt64) -> CodeBlockView {
        let card: CodeBlockView
        if let reusable = reusableCodeViews.popLast() {
            card = reusable
            card.isHidden = false
            card.updateColors(traits: traitCollection)
        } else {
            card = CodeBlockView()
            codeContainer.addSubview(card)
        }
        card.onScroll = { [weak self] offset in
            self?.codeBlockDidScroll(id, to: offset)
        }
        card.onCopy = { [weak self] in
            self?.copyCode(of: id)
        }
        addGestureRecognizer(card.scrollView.panGestureRecognizer)
        codeViews[id] = card
        return card
    }

    /// Draws the columns that a sideways scroll brings near the visible area and moves the
    /// selection with the code.
    private func codeBlockDidScroll(_ id: UInt64, to offset: CGFloat) {
        codeOffsets[id] = offset
        updateTiles()
        if selection != nil {
            updateSelectionDisplay()
        }
    }

    /// Copies the code of a block to the general pasteboard and shows a check mark on its copy
    /// button for ``CodeBlockView/copyConfirmation``.
    ///
    /// An empty block leaves the pasteboard as it is.
    func copyCode(of id: UInt64) {
        guard let code = reply?.code(ofBlock: id), !code.isEmpty else {
            return
        }
        UIPasteboard.general.string = code
        codeViews[id]?.playCopyFeedback()
        codeViews[id]?.showsCopied = true
        copyConfirmations[id]?.cancel()
        let clock = copyConfirmationClock
        copyConfirmations[id] = Task { [weak self] in
            do {
                try await clock.sleep(for: CodeBlockView.copyConfirmation)
            } catch {
                return
            }
            self?.copyConfirmations[id] = nil
            self?.codeViews[id]?.showsCopied = false
        }
    }

    /// Drops the scroll offsets and check marks of code blocks, so that a block that reuses an id
    /// starts unscrolled and without a check mark.
    private func forgetCodeBlocks() {
        codeBlockResets = reply?.resets ?? 0
        codeOffsets = [:]
        for confirmation in copyConfirmations.values {
            confirmation.cancel()
        }
        copyConfirmations = [:]
        for card in codeViews.values {
            card.scrollToStart()
            card.showsCopied = false
        }
    }

    /// Returns whether a code block's copy button shows its check mark.
    func showsCopied(_ id: UInt64) -> Bool {
        copyConfirmations[id] != nil
    }

    private func updateBackgrounds(in area: CGRect, of reply: ReplyLayout, scale: CGFloat) {
        var needed: Set<UInt64> = []
        for placed in reply.backgrounds(in: area) {
            needed.insert(placed.id)
            let top = Self.round(placed.frame.minY, scale: scale)
            let frame = CGRect(
                x: placed.frame.minX,
                y: top,
                width: placed.frame.width,
                height: Self.round(placed.frame.maxY, scale: scale) - top
            )
            let box: BackgroundLayer
            if let existing = backgrounds[placed.id] {
                box = existing
            } else {
                box = BackgroundLayer()
                backgroundContainer.addSublayer(box)
                backgrounds[placed.id] = box
            }
            if box.background != placed.background {
                box.configure(placed.background, traits: traitCollection)
            }
            if box.frame != frame {
                box.frame = frame
            }
        }
        for (id, box) in backgrounds where !needed.contains(id) {
            backgrounds[id] = nil
            box.removeFromSuperlayer()
        }
    }

    /// Whether the view can become the first responder, which it can while the reader can select
    /// its text.
    package override var canBecomeFirstResponder: Bool {
        allowsTextSelection
    }

    /// Stops being the first responder and ends the selection.
    package override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned {
            clearSelection()
        }
        return resigned
    }

    private func updateTextInteraction() {
        if allowsTextSelection {
            if window != nil, !waitsToAddTextInteraction {
                addTextInteraction()
            }
        } else {
            if let textInteraction {
                removeInteraction(textInteraction)
            }
            textInteraction = nil
            clearSelection()
            if isFirstResponder {
                _ = resignFirstResponder()
            }
        }
    }

    /// Adds the text interaction at the next frame, after the view joins a window.
    ///
    /// Creating the interaction and its gesture recognizers took about a millisecond on an
    /// iPhone 17 Pro with iOS 27.0.1 (2026-12-15), and the frame that adds a new view has the
    /// most work. The reader cannot select text before the view is on screen. A view that is
    /// already on screen adds the interaction at once when selection turns on.
    private func addTextInteractionAtNextFrame() {
        guard allowsTextSelection, textInteraction == nil, !waitsToAddTextInteraction,
            window != nil
        else {
            return
        }
        waitsToAddTextInteraction = true
        let nextFrame = reply?.nextFrame ?? { NextFrame.main.schedule($0) }
        nextFrame { [weak self] in
            guard let self else {
                return
            }
            waitsToAddTextInteraction = false
            if allowsTextSelection, window != nil {
                addTextInteraction()
            }
        }
    }

    private func addTextInteraction() {
        guard textInteraction == nil else {
            return
        }
        let interaction = UITextInteraction(for: .nonEditable)
        interaction.textInput = self
        interaction.delegate = self
        addInteraction(interaction)
        textInteraction = interaction
    }

    private func redrawTiles() {
        let scale = max(1, traitCollection.displayScale)
        for tile in tiles.values {
            tile.update(traits: traitCollection, scale: scale)
        }
        for box in backgrounds.values {
            box.update(traits: traitCollection)
        }
        for box in placeholders.values {
            box.update(traits: traitCollection)
        }
        for card in codeViews.values {
            card.updateColors(traits: traitCollection)
        }
        if !stripLayers.isEmpty {
            setNeedsLayout()
        }
    }

    private func removeAllLayers() {
        removeStrips()
        for tile in tiles.values {
            recycle(tile)
        }
        tiles.removeAll()
        for box in backgrounds.values {
            box.removeFromSuperlayer()
        }
        backgrounds.removeAll()
        for box in placeholders.values {
            box.removeFromSuperlayer()
        }
        placeholders.removeAll()
        for card in codeViews.values {
            remove(card)
        }
        codeViews.removeAll()
        for id in customHosts.keys {
            removeHost(of: id)
        }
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

    /// Returns the smallest rectangle with edges on device pixels that contains a rectangle.
    ///
    /// Core Animation stretches the backing store of a layer whose width ends between pixels to
    /// fit the layer. That blurs its text more the farther right it lies, where right-to-left
    /// text sits.
    private static func integral(_ rect: CGRect, scale: CGFloat) -> CGRect {
        let pixels = CGRect(
            x: rect.minX * scale,
            y: rect.minY * scale,
            width: rect.width * scale,
            height: rect.height * scale
        )
        .integral
        return CGRect(
            x: pixels.minX / scale,
            y: pixels.minY / scale,
            width: pixels.width / scale,
            height: pixels.height / scale
        )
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
        let whole = CGRect(x: 0, y: 0, width: bounds.width, height: reply.height)
        let cards = Dictionary(
            reply.codeBlocks(in: whole).map { ($0.id, $0) },
            uniquingKeysWith: { first, _ in first }
        )
        let customBlocks = reply.customBlocks(in: whole).filter(\.isShown)
        var nextCustomBlock = 0
        func appendCustomBlocks(above top: CGFloat) {
            while nextCustomBlock < customBlocks.count,
                customBlocks[nextCustomBlock].frame.minY < top
            {
                elements.append(customElement(for: customBlocks[nextCustomBlock], of: reply))
                nextCustomBlock += 1
            }
        }
        var lastCodeBlock: UInt64?
        for unit in reply.allUnits() {
            appendCustomBlocks(above: unit.top)
            if let id = unit.codeBlock, id != lastCodeBlock, let card = cards[id] {
                elements.append(contentsOf: makeHeaderElements(of: card, style: reply.style))
            }
            lastCodeBlock = unit.codeBlock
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
        appendCustomBlocks(above: .infinity)
        return elements
    }

    /// Returns what VoiceOver reads for a block that a renderer's view shows.
    ///
    /// It is the view itself near the visible area, and an element that reads the block's code
    /// elsewhere, so that VoiceOver can move to the block before the view exists.
    private func customElement(for block: PlacedCustomBlock, of reply: ReplyLayout) -> Any {
        if let host = customHosts[block.id] {
            return host.view
        }
        let element = UIAccessibilityElement(accessibilityContainer: self)
        element.accessibilityLabel = reply.code(ofBlock: block.id)
        element.accessibilityTraits = .staticText
        element.accessibilityFrameInContainerSpace = block.frame
        return element
    }

    /// Returns the VoiceOver elements of the row at the top of a code block, which are the
    /// language's name and the copy button.
    private func makeHeaderElements(of card: PlacedCodeBlock, style: LayoutStyle) -> [Any] {
        guard let frames = CodeBlockView.headerFrames(width: card.frame.width, style: style)
        else {
            return []
        }
        let origin = card.frame.origin
        var elements: [Any] = []
        if let language = card.language {
            let name = UIAccessibilityElement(accessibilityContainer: self)
            name.accessibilityLabel = language
            name.accessibilityTraits = .staticText
            name.accessibilityFrameInContainerSpace = frames.label.offsetBy(
                dx: origin.x,
                dy: origin.y
            )
            elements.append(name)
        }
        let id = card.id
        let button = CopyCodeElement(accessibilityContainer: self)
        button.accessibilityTraits = .button
        button.accessibilityHint = "Copies the complete source to the clipboard"
        button.accessibilityFrameInContainerSpace = frames.button.offsetBy(
            dx: origin.x,
            dy: origin.y
        )
        button.showsCopied = { [weak self] in
            self?.showsCopied(id) ?? false
        }
        button.copy = { [weak self] in
            self?.copyCode(of: id)
        }
        elements.append(button)
        return elements
    }
}

/// A VoiceOver element for the copy button of a code block.
///
/// Activating the element copies the block's code.
private final class CopyCodeElement: UIAccessibilityElement {
    var showsCopied: () -> Bool = { false }
    var copy: (() -> Void)?

    override var accessibilityLabel: String? {
        get {
            showsCopied() ? "Code copied" : "Copy code"
        }
        set {}
    }

    override func accessibilityActivate() -> Bool {
        copy?()
        return copy != nil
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
/// The layer draws on the main thread. On an iPhone 17 Pro with iOS 27.0.1 (2026-12-15), drawing
/// asynchronously made the main thread wait for Core Animation's drawing thread at the end of each
/// commit that showed new tiles, and it used more memory.
final class TileLayer: CALayer {
    private var layout: BlockLayout?
    private var lines: Range<Int> = 0..<0
    private var origin: CGPoint = .zero
    private var traits = UITraitCollection()

    /// Whether the tile waits in a ``SpareTimeQueue`` to draw.
    ///
    /// A waiting tile has no contents yet.
    var waitsToDraw = false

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
    ///   - layout: The unit's layout.
    ///   - lines: The indices of the lines to draw.
    ///   - origin: The point of the unit's coordinates at the tile's top-left corner.
    ///   - traits: The traits that colors resolve with.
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

    /// Moves the tile, and draws it again if the point of the unit at its top-left corner changed.
    ///
    /// That point moves when the display scale changes, because the tile's edges stay on device
    /// pixels. A tile that waits to draw keeps waiting.
    ///
    /// - Parameters:
    ///   - frame: The frame in the coordinates of the tile's superlayer.
    ///   - origin: The point of the unit's coordinates at the tile's top-left corner.
    func setFrame(_ frame: CGRect, origin: CGPoint) {
        if self.frame != frame {
            self.frame = frame
        }
        guard self.origin != origin else {
            return
        }
        self.origin = origin
        if !waitsToDraw {
            setNeedsDisplay()
        }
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

    /// Draws the tile in the next commit, also if it waits in a ``SpareTimeQueue``.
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

extension TileLayer: SpareTimeWork {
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
        borderWidth = background.borderWidth
        update(traits: traits)
    }

    /// Resolves the colors again with new traits.
    func update(traits: UITraitCollection) {
        backgroundColor = background?.color.resolvedColor(with: traits).cgColor
        borderColor = background?.borderColor.resolvedColor(with: traits).cgColor
    }

    /// Returns no action for any change, so a box follows its block without animating.
    override func action(forKey event: String) -> (any CAAction)? {
        nil
    }
}

/// The content offset that the Markdown views in one scroll view scroll to after their changes.
///
/// A scroll view moves its offset itself when its content gets shorter, before the views scroll.
/// So the views do not scroll by their distances from the offset they find. Each view adds its
/// distance to a target that the views share and scrolls to the target. The changes of several
/// views then count once each, and a view whose new height the host never applies adds nothing.
@MainActor
private final class SharedScroll {
    /// The offset that the last view scrolled to, or the offset when the first view changed.
    var target: CGFloat

    private static let scrolls = NSMapTable<UIScrollView, SharedScroll>.weakToWeakObjects()

    private init(target: CGFloat) {
        self.target = target
    }

    /// Returns the target of the views that wait to scroll `scrollView`.
    ///
    /// If no view waits, or the reader or the app moved the scroll view away from the target since,
    /// this returns a new target at the current offset.
    static func current(in scrollView: UIScrollView) -> SharedScroll {
        let offset = scrollView.contentOffset.y
        if let scroll = scrolls.object(forKey: scrollView), abs(scroll.target - offset) < 0.5 {
            return scroll
        }
        let scroll = SharedScroll(target: offset)
        scrolls.setObject(scroll, forKey: scrollView)
        return scroll
    }
}

extension MarkdownSurfaceView: SpareTimeWork {
    var isWaiting: Bool {
        hasWaitingBlocks && window != nil && reply != nil
    }

    /// Whether the nearest waiting block is on screen and no view on screen has taken a step in
    /// this turn.
    var isUrgent: Bool {
        guard isWaiting, !spareTimeQueue.hasStepOnScreenInTurn else {
            return false
        }
        return nearestWaitingBlock()?.isOnScreen == true
    }

    /// Takes the next step for the view of the first waiting closed block in the order of
    /// ``order(of:visible:)``.
    ///
    /// A view takes one step in each turn. The queue makes the view, then measures it. If the
    /// reply does not show the view yet, the queue next lays it out hidden at that height. The
    /// last step gives the reply the height. A turn then pays for at most one of these costs of a
    /// new view, unless a layout pass in it also brings a view on screen up to date.
    func doNextPiece() {
        guard let reply, let (block, isOnScreen) = nearestWaitingBlock() else {
            hasWaitingBlocks = false
            return
        }
        if isOnScreen, !showsView(of: block) {
            spareTimeQueue.recordStepOnScreen()
        }
        guard let host = customHosts[block.id], host.serial == block.serial else {
            _ = self.host(for: block)
            if block.isShown {
                setNeedsLayout()
            }
            return
        }
        guard let height = block.heightAhead else {
            reply.setHeightAhead(host.height(at: reply.width), ofCustomBlock: block.id)
            return
        }
        let scale = max(1, traitCollection.displayScale)
        let size = CGSize(width: block.frame.width, height: Self.round(height, scale: scale))
        if !block.isShown, host.laidOutSize != size {
            host.layoutIfNeeded(at: size)
            return
        }
        reply.setHeights([block.id: height])
    }
}
