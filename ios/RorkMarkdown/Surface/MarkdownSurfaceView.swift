package import SwiftUI
package import UIKit
import UIKit.UIGestureRecognizerSubclass

/// A view that draws a ``ReplyLayout`` in tiles near the visible area.
///
/// The view draws only the units that are on screen or within half a screen of it, in tiles of at
/// most ``ReplyLayout/maximumTileHeight``. A run of lines that is taller, as a line whose ink
/// reaches far past its box can be, draws in rows of tiles, and only the rows near the visible area
/// get one. It finds the visible area through the nearest enclosing scroll view, so it can sit
/// inside a scroll view or a collection view cell many screens tall. Its intrinsic height is the
/// reply's height.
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
/// Each code block, each table and each formula wider than its line near the visible area sits on
/// a ``CardView`` card. The card of a code block shows the block's language and a copy button. The
/// tiles of a card scroll sideways when its content is wider than the card. The view keeps the
/// horizontal offset of each card, so the selection moves with the content. VoiceOver reads each
/// unit of a code block or a table in a frame as wide as the reply.
///
/// If ``allowsTextSelection`` is on, the reader selects text with a long press or a double tap
/// and copies it from the edit menu, as in a text view that cannot be edited.
///
/// If ``drawsTextWithMetal`` is on, strips 128 points tall that ``StripRenderer`` draws off the
/// main thread show the units that they can draw near the visible area, and tiles draw only the
/// other units and the formulas that scroll sideways on a clear background. The strips stack from
/// ``ReplyLayout/stripOrigin``, which moves with the text at the anchor, so a change above the
/// visible area only moves the strips below it. A strip draws again when one of its units changes
/// or moves within it, and when the appearance changes. Until every strip of the visible area is
/// ready, tiles draw all units, and the view replaces them with strips in one layout pass.
///
/// After the reply or the appearance changes, a view that shows strips keeps showing the layout
/// before the change, at that layout's height and in its colors, until the strips of the new
/// layout near the visible area are ready. A view whose tiles draw the text until its strips are
/// ready, as after a new width, keeps showing those tiles the same way. It then shows the new
/// layout in one layout pass, with its height, strips, tiles, cards, backgrounds and
/// selection. The wait ends early after ``stripWaitLimit``, and when a scroll shows a part of the
/// view that its layers did not draw. Tiles then draw the visible units whose strips are not
/// ready.
@MainActor
package final class MarkdownSurfaceView: UIView {
    /// The reply that the view draws.
    package var reply: ReplyLayout? {
        didSet {
            guard reply !== oldValue else {
                return
            }
            if keepsVisibleContentInPlace, let scrollView {
                readerPlace?.takeUnobservedScroll(in: scrollView)
            }
            let change = oldValue.map(placeChange(replacing:)) ?? (shift: 0, removesPlace: false)
            oldValue?.removeChangeObserver(self)
            oldValue?.releaseHeight(for: self)
            reply?.addChangeObserver(self) { [weak self] shift in
                self?.replyDidChange(anchorShift: shift)
            }
            cancelStripWait()
            removeAllLayers()
            forgetCards()
            spokenUnits = [:]
            if let reply {
                loadCopySymbols(for: reply)
            }
            if change.removesPlace {
                pendingShift = nil
            }
            shownResets = reply?.resets ?? 0
            clearSelection()
            replyDidChange(
                anchorShift: change.shift,
                startsOver: change.removesPlace,
                replacesReply: true
            )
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
    /// the reader keeps their place or keeps following the end.
    ///
    /// The section Keeping the reader's place in `docs/TextEngine.md` gives the rule. The view
    /// scrolls in the layout pass that gives it the reply's new height, so the text stays where
    /// it is in every frame. Turn this on when the host sizes the view to its intrinsic height,
    /// as SwiftUI does.
    package var keepsVisibleContentInPlace = false

    /// Whether the view draws the text of paragraphs, headings, lists and quotes and the cards of
    /// code blocks with Metal.
    ///
    /// The view draws a unit with Metal only if ``UnitLayout/isDrawableFromRuns`` is true for
    /// its layout. A card draws with Metal only if every unit of its content within the reach of a
    /// shown strip does, and tiles draw it while its content scrolls sideways. Until
    /// ``StripRenderer`` is ready, every unit draws in tiles. A new view takes the value of
    /// ``drawsTextWithMetalByDefault``.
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

    /// Hidden layers with the ready strips of the reply's latest layout while the view waits for
    /// that layout's strips, by the strips' indices.
    ///
    /// Once the view shows the latest layout, each of them takes the place of the layer at its
    /// index if it holds the strip that the index needs there.
    private var pendingStripLayers: [Int: StripLayer] = [:]

    /// The reply, width and appearance that ``stripLayers`` draw.
    private var stripGeometry: StripKey?

    /// The signature that the last layout pass wanted for each strip in its range.
    ///
    /// A strip that finishes after a later pass wanted other units for its index is not shown.
    private var wantedStripSignatures: [Int: StripSignature] = [:]

    /// Whether strips draw the units that ``isDrawnByStrips(_:)`` accepts, instead of tiles.
    ///
    /// While it is off, the layers of ready strips stay hidden. The view turns it on in the first
    /// layout pass that finds a strip in the visible area and every strip there ready. It turns
    /// it off whenever it removes its strips, and when a layout pass finds a visible strip that
    /// is not ready.
    private var drawsWithStrips = false

    /// Whether the view shows a change of its reply only together with the strips of the change.
    ///
    /// That holds while strips draw the text, and also while tiles draw it until the strips of
    /// the view's width and appearance are ready, as after a new scale. A change in that time
    /// then waits for its own strips, and the tiles do not draw it first. It holds only if the
    /// last layout pass found text or a card near the visible area that strips draw, so a
    /// view that shows only blocks that strips do not draw, such as cards that keep their
    /// tiles, shows each change at once.
    private var showsChangesWithStrips: Bool {
        stripGeometry != nil && !wantedStripSignatures.isEmpty
    }

    /// The heights around the visible area in which every strip was ready and every unit laid out
    /// in the last layout pass that drew with strips.
    ///
    /// The range is empty if no strip of the reply was visible in that pass, so that a scroll
    /// that then shows any of the reply's text ends a wait for strips.
    private var stripsReadyHeights: Range<CGFloat> = 0..<0

    /// Whether the view lays out the reply or updates its layers, so that a change of the reply
    /// shows or waits for its strips once that work decides.
    private var isUpdatingLayers = false

    /// Whether the reply or the view's colors changed since the view last chose to show the
    /// latest layout or to wait for its strips.
    private var hasUndecidedChange = false

    /// The layout that the layers show and the traits that resolved their colors, or `nil` before
    /// a layout pass shows the reply.
    private var presentation: Presentation?

    /// When the view started to show an earlier layout while the strips of the reply's latest one
    /// draw, or `nil` once the view has chosen to show the latest layout.
    private var stripWaitStart: CFTimeInterval?

    /// When the view first asked for the strips of the reply's latest layout during a wait for
    /// strips, or `nil` before then.
    ///
    /// The view counts ``stripWaitLimit`` from this time. After a new width, the view asks for
    /// those strips only once a layout job has laid out the visible area at that width.
    private var stripWaitLimitStart: CFTimeInterval?

    /// Whether the view reported the height or the scroll of the reply's latest layout outside a
    /// layout pass, so that the next pass shows that layout.
    ///
    /// That happens when a wait for strips ends, and when a change that needs no wait gives the
    /// reply a height that the shown layout does not have, or a distance that ``onAnchorShift``
    /// receives, because the host takes that height or scrolls by that distance at once. Until
    /// that pass, a change of the reply or of the colors starts no wait. The height and the
    /// scroll that the view reported then stay, and the reader sees an earlier layout no longer
    /// than ``stripWaitLimit`` after the view first asked for the strips of the latest layout.
    private var showsLatestLayoutInNextPass = false

    /// Ends a wait for strips at ``stripWaitLimit`` unless the strips end it first.
    private var stripWaitTimer: Timer?

    /// The distance that the changes during a wait for strips moved the content at the anchor,
    /// which ``onAnchorShift`` receives when the wait ends.
    private var anchorShiftDuringWait: CGFloat = 0

    /// Whether the reply changed since the view last reported its height, moved its selection and
    /// reported the distance that the content at the anchor moved.
    private var hasChangeToShow = false

    /// The longest time in seconds that the view shows an earlier layout while the strips of the
    /// reply's latest layout draw, from when the view first asks for those strips.
    ///
    /// The view then shows the latest layout, and tiles draw where its strips are not ready. The
    /// default is ``defaultStripWaitLimit``. A test sets it to `.infinity` to end each wait only
    /// when its strips are ready, or moves ``currentTime`` past it.
    package var stripWaitLimit = MarkdownSurfaceView.defaultStripWaitLimit

    /// The value of ``stripWaitLimit`` for a new view.
    package static let defaultStripWaitLimit: CFTimeInterval = 0.05

    /// The layout that the layers of a view show.
    private struct Presentation {
        /// The reply's ``ReplyLayout/revision`` when the layers showed it.
        var revision: UInt64

        /// The reply's height then, in points.
        var height: CGFloat

        /// The traits that resolved the colors of the tiles, backgrounds and cards.
        var traits: UITraitCollection

        /// The view's width in points.
        var width: CGFloat

        /// The number of pixels in a point.
        var scale: CGFloat

        /// The part of the view in which the layers drew the reply.
        ///
        /// A scroll that shows more than this part ends a wait for strips.
        var area: CGRect

        /// The strips that the layers showed, by their indices, or none if tiles drew the text.
        var strips: [Int: ShownStrip]
    }

    /// What a layer of a strip showed and where.
    private struct ShownStrip: Equatable {
        /// The geometry and the colors that the strip drew with.
        var key: StripKey?

        /// What the strip drew.
        var signature: StripSignature?

        /// The layer's frame in the view's coordinates.
        var frame: CGRect
    }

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

    /// What the layout passes measured of the scroll, or `nil` before the first pass.
    ///
    /// `time` is when a pass last found the visible area's top or the reply's
    /// ``ReplyLayout/stripOrigin`` in a new place, and `top` and `origin` are where that pass
    /// found them. `moved` is when a pass last found the top in a new place while the origin
    /// stayed. `velocity` is the speed that the passes measured.
    private var lastScroll:
        (
            time: CFTimeInterval, moved: CFTimeInterval, top: CGFloat, origin: CGFloat,
            velocity: CGFloat
        )?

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
                let takesHold = Self.selectingView !== self
                Self.selectingView = self
                if takesHold, let scrollView {
                    readerPlace?.readerTookHold(in: scrollView)
                }
            } else if Self.selectingView === self {
                Self.selectingView = nil
            }
        }
    }

    /// Whether a gesture of the text interaction is in progress.
    ///
    /// The view then shows each new layout at once instead of waiting for its strips, so that
    /// the gesture finds the text that the reader sees.
    var isTrackingTextInteraction = false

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

    /// Finds words, sentences and paragraphs in the text for the selection gestures, which take a
    /// formula as one word.
    package private(set) lazy var tokenizer: any UITextInputTokenizer =
        FormulaTokenizer(surface: self)

    private var textInteraction: UITextInteraction?
    private var waitsToAddTextInteraction = false

    /// The distance that the changes that the view does not show yet moved the text at the
    /// anchor, or `nil` if no change waits.
    fileprivate var pendingShift: CGFloat?

    /// The height of the layout that the view shows, or of the reply before it shows one.
    fileprivate var shownHeight: CGFloat {
        presentation?.height ?? reply?.height ?? bounds.height
    }

    /// Where the view lies in its row, or `nil` if the row has not had the view's height yet.
    fileprivate var positionInRow: PositionInRow?

    /// The view's height in its latest layout pass in the enclosing scroll view, or `nil` before
    /// the first one.
    fileprivate var heightInLatestPass: CGFloat?

    /// The reader's place in the enclosing scroll view, which every Markdown view in it shares.
    private var readerPlace: ReaderPlace?

    /// The reply's ``ReplyLayout/resets`` when the view last saw a change of it.
    private var shownResets: UInt64 = 0

    private let linkTap = UITapGestureRecognizer()
    private var tiles: [TileKey: TileLayer] = [:]
    private var reusableTiles: [TileLayer] = []

    /// Holds the block backgrounds below every tile.
    private let backgroundContainer = CALayer()

    /// Holds the cards, below the views that show the selection.
    private let cardContainer = PassthroughView()

    /// The cards near the visible area, by their ids.
    ///
    /// ``CardPool`` gives the rule that decides who owns a card that the view no longer shows.
    private var cardViews: [CardID: CardView] = [:]

    /// The hidden card that the view keeps for its next block, as ``CardPool`` describes.
    private var spareCard: CardView?

    /// Whether the view builds cards at the next frame for the first screen that a job lays out.
    private var preparesCards = false

    /// How far in points the reader scrolled each card sideways, as its
    /// ``CardView/contentOffset``, by the ids of the cards.
    ///
    /// A card keeps its offset while it leaves the visible area and comes back. The offsets of
    /// blocks and parts of formulas that no longer have a card stay until the view shows another
    /// reply or the reply resets.
    private(set) var cardOffsets: [CardID: CGFloat] = [:]

    /// The cards that tiles draw while strips draw the rest, because strips cannot draw the card
    /// or a unit of its content within the reach of a strip that the view shows.
    private var cardsKeepingTiles: Set<CardID> = []

    /// The sideways scrolls of the cards that strips draw at rest, by the ids of the cards.
    private var cardScrolls: [CardID: CardScroll] = [:]

    /// A sideways scroll of a card's content, from the touch until strips show the content where
    /// the scroll stopped.
    ///
    /// Tiles of the visible part of the card draw while the reader touches it. They cover the
    /// strips in the transaction in which the content first moves, and go once the scroll has ended
    /// and the visible strips draw the content at its last offset.
    private struct CardScroll {
        /// The offset at which strips draw the content, which stays the same until the scroll ends.
        var stripOffset: CGFloat

        /// Whether the content moved, so that the card's tiles show and cover the strips.
        var hasMoved = false
    }

    /// The waits that end the check marks of copy buttons, by the ids of their blocks.
    private var copyConfirmations: [UInt64: Task<Void, Never>] = [:]

    /// The reply's ``ReplyLayout/resets`` when the view last dropped the state of its cards.
    private var cardResets: UInt64 = 0

    /// The views of the code blocks near the visible area that renderers of the app draw, by the
    /// ids of their blocks.
    private var customHosts: [UInt64: CustomBlockHost] = [:]

    /// The environment that the SwiftUI views of renderers read.
    ///
    /// If it is `nil`, the views read only what their hosting controllers get from traits.
    private var rendererEnvironment: EnvironmentValues?

    /// Whether ``rendererEnvironment`` changed since the views of renderers that exist got it.
    private var hasEnvironmentToShow = false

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

    /// What VoiceOver reads for the units with formulas, by the ``PlacedUnit/serial`` of the units.
    private var spokenUnits: [UInt64: SpokenUnit] = [:]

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

    /// Observes the enclosing scroll view's content size, so that the reader's place ignores the
    /// moves of the offset that UIKit makes while the content size changes.
    ///
    /// UIKit moves the offset inside the content size setter, between the notifications before
    /// and after the change (2026-12-20). UIKit changes a scroll view's content size only on the
    /// main thread, so the observer runs on the main actor.
    private var contentSizeObservation: NSKeyValueObservation?

    private struct TileKey: Hashable {
        var serial: UInt64

        /// The index in ``PlacedUnit/lineRuns`` of the lines that the tile draws, or `nil` for a
        /// tile of a wide formula.
        var run: Int?

        /// The formula that the tile draws, or `nil` for a tile of a run of lines.
        var formulaPiece: FormulaPieceID?

        /// The index of the tile's row in the area that the run or the formula draws, which is 0
        /// unless the area is taller than ``ReplyLayout/maximumTileHeight``, as a line whose ink
        /// reaches far past its box can be.
        var row: Int

        /// The index of the tile's column, which is 0 unless what the tile draws is wider than its
        /// card.
        var column: Int
    }

    /// A part of a unit that draws in tiles of its own.
    private struct TilePart {
        var content: TileLayer.Content

        /// The index in ``PlacedUnit/lineRuns`` of the lines, or `nil` for a wide formula.
        var run: Int?

        /// The card that the part scrolls on, or `nil` for a part without one.
        var card: CardID?

        /// The area that the part draws, in the unit's coordinates.
        var drawing: CGRect

        /// Returns the part of a unit's wide formula.
        static func formula(_ card: FormulaCard, of unit: PlacedUnit) -> Self {
            Self(
                content: .formula(card),
                card: CardID(block: unit.id.block, formulaPiece: card.id),
                drawing: CGRect(
                    x: card.content.lowerBound,
                    y: card.frame.minY,
                    width: card.content.upperBound - card.content.lowerBound,
                    height: card.frame.height
                )
            )
        }

        /// Returns the parts of a unit's lines without its wide formulas.
        static func lines(of unit: PlacedUnit) -> [Self] {
            let drawing = unit.layout.drawingBounds
            return unit.lineRuns.enumerated().map { index, run in
                let top = unit.layout.top(ofLines: run)
                return Self(
                    content: .lines(run),
                    run: index,
                    card: unit.card,
                    drawing: CGRect(
                        x: drawing.minX,
                        y: top,
                        width: drawing.width,
                        height: unit.layout.bottom(ofLines: run) - top
                    )
                )
            }
        }
    }

    /// Creates an empty view.
    package override init(frame: CGRect) {
        super.init(frame: frame)
        isOpaque = false
        layer.insertSublayer(backgroundContainer, at: 0)
        addSubview(cardContainer)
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
            view.traitsDidChange()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MarkdownSurfaceView is created in code only.")
    }

    /// The height of the layout that the view shows, rounded up to whole pixels.
    ///
    /// It is the reply's height, unless the view still shows an earlier layout while the strips
    /// of the latest one draw.
    package override var intrinsicContentSize: CGSize {
        let scale = max(1, traitCollection.displayScale)
        let shown = stripWaitStart != nil ? presentation?.height : reply?.height
        let height = ((shown ?? 0) * scale).rounded(.up) / scale
        return CGSize(width: UIView.noIntrinsicMetric, height: height)
    }

    /// Removes the cards that the view does not show from its container before the view leaves
    /// its window, as ``CardPool`` describes.
    package override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        if window != nil, newWindow !== window {
            removeHiddenCards()
        }
    }

    /// Finds the enclosing scroll view and asks for a layout pass, which draws the visible tiles.
    ///
    /// The text interaction follows at the next frame if ``allowsTextSelection`` is on.
    package override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            endStripWait(.other)
            removeStrips()
            removeHiddenCards()
        }
        observeScrollView()
        setNeedsLayout()
        addTextInteractionAtNextFrame()
    }

    /// Lays the reply out at the view's width and draws the visible tiles.
    ///
    /// The card of a table keeps an earlier width until its rows are laid out again. The view cuts
    /// it off at its bounds.
    ///
    /// While the view waits for the strips of the reply's latest layout, it keeps every layer
    /// where it is and only draws the tiles that a scroll brings on screen. If those layers show
    /// the layout of a wider view, the view cuts them off at its bounds. A pass that ends the
    /// wait also makes the scroll that ``performPendingScroll(showsChanges:)`` makes before a
    /// pass without one.
    package override func layoutSubviews() {
        super.layoutSubviews()
        isUpdatingLayers = true
        defer { isUpdatingLayers = false }
        if setsReplyWidth, let reply, bounds.width > 0, reply.width != bounds.width {
            reply.setWidth(bounds.width)
        }
        if let presentation, presentation.width != bounds.width {
            hasUndecidedChange = true
        }
        let waitedForStrips = stripWaitStart != nil
        performPendingScroll(showsChanges: !waitedForStrips)
        layOutVisibleArea()
        updateStripWait()
        if stripWaitStart != nil {
            drawTilesComingOnScreen()
        } else {
            showsLatestLayoutInNextPass = false
            reply?.releaseHeight(for: self)
            if waitedForStrips {
                performPendingScroll(showsChanges: true)
            }
            showLatestLayout()
            updateTiles()
            showLatestLayout()
        }
        let showsWiderCard = cardViews.values.contains { $0.frame.maxX > reply?.width ?? 0 }
        clipsToBounds = showsWiderCard || presentation.map { $0.width > bounds.width } ?? false
        if let reply, window != nil, reply.waitsForFirstScreen {
            prepareCards(for: reply)
        }
        if window != nil {
            reply?.didDraw()
        }
    }

    /// Scrolls the enclosing scroll view as ``keepsVisibleContentInPlace`` describes.
    ///
    /// Once the view has the reply's height, the reader's place moves with the text that the
    /// changes moved. Until the host gives the view its new height, the content below the view
    /// has not moved, so moving the place earlier would move the visible text for a frame.
    ///
    /// - Parameter showsChanges: Whether the view shows its latest layout in this pass.
    private func performPendingScroll(showsChanges: Bool) {
        guard keepsVisibleContentInPlace, let scrollView, let readerPlace else {
            return
        }
        let scale = max(1, traitCollection.displayScale)
        if showsChanges, let shift = pendingShift,
            abs(bounds.height - intrinsicContentSize.height) <= 1.01 / scale
        {
            pendingShift = nil
            readerPlace.viewShowsChanges(self, in: scrollView, shift: shift)
        }
        readerPlace.scroll(scrollView, whileLayingOut: self)
    }

    /// Returns whether the reader holds the scroll view, by dragging it, by a deceleration that
    /// has not ended or by a selection in one of its Markdown views.
    fileprivate static func isHeld(_ scrollView: UIScrollView) -> Bool {
        scrollView.isTracking || scrollView.isDecelerating
            || Self.selectingView?.scrollView === scrollView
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
        return link(at: gestureRecognizer.location(in: self)) != nil
    }

    @objc private func openTappedLink(_ recognizer: UITapGestureRecognizer) {
        if let link = link(at: recognizer.location(in: self)) {
            onOpenLink?(link.destination)
        }
    }

    /// Returns the link that the reader sees at a point of the view.
    ///
    /// While the layers show an earlier layout than the reply's latest one, a link of the latest
    /// layout counts only if a shown strip draws the link's unit where the latest layout places
    /// it, and at the offset that the link's card has. If tiles draw the text, no link counts
    /// then. That holds from the change until the layout pass that shows the latest layout, also
    /// after the wait for its strips ended, so that a tap never opens a link that has not appeared
    /// yet.
    ///
    /// - Parameter point: The point in the view's coordinates.
    /// - Returns: The link whose text the reader sees at the point, or `nil` if there is none.
    package func link(at point: CGPoint) -> LinkArea? {
        guard let reply else {
            return nil
        }
        guard stripGeometry != nil, let presentation, presentation.revision != reply.revision
        else {
            return reply.link(at: point, scrolledBy: cardOffsets)
        }
        let pixel = 1 / max(1, traitCollection.displayScale)
        return reply.link(at: point, scrolledBy: cardOffsets) { unit in
            self.stripLayers.values.contains { strip in
                guard !strip.isHidden, strip.frame.contains(point),
                    let signature = strip.signature
                else {
                    return false
                }
                var units = signature.units
                if let id = unit.card {
                    let offset = self.cardOffsets[id] ?? 0
                    let card = signature.cards.first { $0.id == id }
                    guard let card, !self.cardsCoveredByTiles.contains(id),
                        abs(card.contentOffset - offset) <= pixel
                    else {
                        return false
                    }
                    units = card.units
                }
                return units.contains { shown in
                    shown.serial == unit.serial && abs(strip.top + shown.top - unit.top) <= pixel
                }
            }
        }
    }

    /// Asks for a layout pass, which draws the tiles once the view has its new size and place.
    ///
    /// A collection view sets a cell's reply before it gives the cell its frame, so drawing here
    /// would lay out the first screen of the wrong area.
    ///
    /// If the strips of the new layout near the visible area are not ready, the view keeps
    /// showing the layout it shows, as ``updateStripWait()`` describes. The height it reports,
    /// the cards, the selection that UIKit draws and the scroll that keeps the visible text
    /// in place then wait with it. The selection itself moves with its text at once, so that a
    /// copy during the wait copies the text that the selection covers.
    ///
    /// - Parameters:
    ///   - anchorShift: The distance that the change moved the text at the anchor.
    ///   - startsOver: Whether the view shows another reply in place of the one that held the
    ///     reader's place. A reset that removes the text at the place starts over too.
    ///   - replacesReply: Whether the view shows another reply. A reset replaces the reply too.
    private func replyDidChange(
        anchorShift: CGFloat,
        startsOver: Bool = false,
        replacesReply: Bool = false
    ) {
        cachedElements = nil
        setNeedsLayout()
        selectionDidMove()
        let resets = reply?.resets ?? shownResets
        let holdsReaderPlace = !keepsVisibleContentInPlace || reply.flatMap(readerPlace(in:)) != nil
        let startsOver =
            startsOver
            || (resets != shownResets && reply?.anchorOwner === self
                && reply?.lastResetRemovedTextAtAnchor == true
                && holdsReaderPlace)
        let replacesReply = replacesReply || resets != shownResets
        if resets != shownResets {
            spokenUnits = [:]
        }
        shownResets = resets
        if keepsVisibleContentInPlace, let scrollView, let readerPlace {
            readerPlace.changeDidArrive(
                for: self,
                in: scrollView,
                startsOver: startsOver,
                replacesReply: replacesReply,
                isHeld: Self.isHeld(scrollView)
            )
            pendingShift = (pendingShift ?? 0) + anchorShift
        }
        anchorShiftDuringWait += anchorShift
        hasChangeToShow = true
        hasUndecidedChange = true
        guard !isUpdatingLayers else {
            return
        }
        updateStripWait()
        if stripWaitStart == nil {
            showLatestLayout()
        }
    }

    /// Keeps the colors of the shown layout while the view waits for the strips of the new
    /// traits, and otherwise draws again in the next layout pass.
    private func traitsDidChange() {
        hasUndecidedChange = true
        updateStripWait()
        setNeedsLayout()
    }

    /// Lays out the visible part of the reply where it has only estimated heights.
    ///
    /// The view lays out the part that will be visible once it shows the latest layout and makes
    /// the scroll that it waits for, and the anchor moves to the top of that part. If
    /// ``showsChangesWithStrips`` is on and the view has not chosen yet to show the latest
    /// layout, the reply reports the height of the shown layout meanwhile, so that a host resizes
    /// only once the view has chosen to show the new layout or to wait for its strips. A view
    /// whose text never draws in strips never waits, so its reply reports each new height at
    /// once.
    private func layOutVisibleArea() {
        guard let reply, window != nil else {
            return
        }
        let shown = latestVisibleRect(of: reply)
        let heights = max(0, shown.minY)..<max(0, shown.maxY)
        guard reply.needsLayout(in: heights) else {
            return
        }
        if showsChangesWithStrips, !showsLatestLayoutInNextPass, let presentation,
            showsDrawnArea(of: presentation)
        {
            reply.holdHeight(presentation.height, for: self)
        }
        reply.anchor = anchorPosition(of: reply)
        reply.anchorOwner = self
        reply.ensureLayout(
            in: heights,
            followsAnchor: onAnchorShift != nil || (keepsVisibleContentInPlace && scrollView != nil)
        )
    }

    /// Why a view stops waiting for the strips of the reply's latest layout.
    private enum StripWaitEnd {
        /// The strips near the visible area are ready, or the view has no reason to wait.
        case ready

        /// The wait lasted ``stripWaitLimit`` after the view first asked for the strips of the
        /// latest layout.
        case limit

        /// A scroll showed a part of the view that its layers did not draw.
        case scroll

        /// The view left its window, or the reader copied, began to select text or scrolled a
        /// card sideways.
        case other
    }

    /// Starts, keeps or ends the wait for the strips of the reply's latest layout.
    ///
    /// A view that draws with strips waits after its reply changes, its colors change or its
    /// width changes, until the strips of the new layout near the visible area are ready. So does
    /// a view whose tiles draw the text until its strips are ready. It shows the layout before
    /// the change meanwhile, at that layout's height, with its selection and its colors. If the
    /// view got narrower, it cuts that layout off at its bounds. It stops waiting
    /// ``stripWaitLimit`` after it first asks for the strips of the new layout, and when a scroll
    /// shows a part of the view that its layers did not draw. A view whose text never draws in
    /// strips, or whose scale changed since it drew, never waits.
    private func updateStripWait() {
        guard stripWaitStart != nil || hasUndecidedChange else {
            return
        }
        hasUndecidedChange = false
        guard !showsLatestLayoutInNextPass else {
            return
        }
        let now = currentTime()
        if let end = reasonToShowLatestLayout() {
            endStripWait(end)
            return
        }
        if stripWaitStart == nil {
            beginStripWait(at: now)
        }
        if stripWaitLimitStart == nil, let reply, hasLayoutForLatestStrips(of: reply) {
            startStripWaitLimit(at: now)
        }
        holdColors()
    }

    /// Returns why the view shows the reply's latest layout now, or `nil` while it waits for its
    /// strips.
    ///
    /// The method asks the cache for the strips that are not ready.
    private func reasonToShowLatestLayout() -> StripWaitEnd? {
        guard let reply, let presentation, window != nil, showsChangesWithStrips,
            !isTrackingTextInteraction, !reply.waitsForFirstScreen,
            presentation.scale == max(1, traitCollection.displayScale),
            StripRenderer.draws(width: bounds.width, scale: presentation.scale),
            presentation.revision != reply.revision || presentation.width != bounds.width
                || !Self.drawsAlike(presentation.traits, traitCollection)
        else {
            return .ready
        }
        if let start = stripWaitLimitStart, currentTime() - start >= stripWaitLimit {
            return .limit
        }
        guard showsDrawnArea(of: presentation) else {
            return .scroll
        }
        let visible = latestVisibleRect(of: reply)
        guard !showsLiveSwiftUIView(latestArea: visible, shownArea: visibleRect(), of: reply) else {
            return .ready
        }
        guard hasLayoutForLatestStrips(of: reply) else {
            return nil
        }
        return requestLatestStrips() ? .ready : nil
    }

    /// Returns whether the reply has the layout whose strips the view waits for in the part of
    /// the view that will be visible once the view shows the latest layout.
    ///
    /// That part needs no estimated height, and its units need the width of
    /// ``layoutWidth(of:)``. Until a layout job lays them out at a new width, the units there
    /// keep the earlier width, and no strip of them would show the new layout. A change to their
    /// text after the job started does not count, so a block that streams during the job does
    /// not hold the wait back.
    private func hasLayoutForLatestStrips(of reply: ReplyLayout) -> Bool {
        let visible = latestVisibleRect(of: reply)
        let heights = max(0, visible.minY)..<max(0, visible.maxY)
        return !reply.needsLayout(in: heights)
            && reply.showsUnits(laidOutAt: layoutWidth(of: reply), in: heights)
    }

    /// Returns the width that the reply lays out the text of the view at.
    ///
    /// A view that sets the reply's width lays it out at its own width, which the reply takes in
    /// the next layout pass. Otherwise the host sets the reply's width.
    private func layoutWidth(of reply: ReplyLayout) -> CGFloat {
        setsReplyWidth && bounds.width > 0 ? bounds.width : reply.width
    }

    /// Returns whether the view shows the SwiftUI view of a streaming block near the visible
    /// area, and the block's code changed since the view measured it.
    ///
    /// Such a view shows the block's new lines in the frame in which the reply takes them, so
    /// the view cannot keep an earlier layout around it.
    ///
    /// - Parameters:
    ///   - latestArea: The area in which the latest layout places the blocks that count.
    ///   - shownArea: The area in which the view shows the views of the blocks that count, at
    ///     the places of the shown layout.
    ///   - reply: The reply that the view shows.
    /// - Returns: Whether such a block lies in `latestArea` or its view in `shownArea`.
    private func showsLiveSwiftUIView(
        latestArea: CGRect,
        shownArea: CGRect,
        of reply: ReplyLayout
    ) -> Bool {
        guard !customHosts.isEmpty else {
            return false
        }
        var blocks = reply.customBlocks(in: latestArea)
        let found = Set(blocks.map(\.id))
        for (id, host) in customHosts
        where !found.contains(id) && !host.view.isHidden
            && host.view.convert(host.view.bounds, to: self).intersects(shownArea)
        {
            if let block = reply.customBlock(withID: id) {
                blocks.append(block)
            }
        }
        return blocks.contains { block in
            guard block.isLive, block.needsHeight, case .swiftUI = block.content else {
                return false
            }
            return customHosts[block.id]?.serial == block.serial
        }
    }

    /// Returns the part of an area around the visible area that holds no off-screen block
    /// without a view or a placeholder.
    ///
    /// If a scroll shows such a block while the view waits for strips, the wait ends, so that
    /// the next layout pass makes the block's placeholder or view as it does without a wait.
    private func excludingBlocksWithoutViews(
        from area: CGRect,
        visible: CGRect,
        of reply: ReplyLayout
    ) -> CGRect {
        var top = area.minY
        var bottom = area.maxY
        for block in reply.customBlocks(in: area)
        where block.isShown && customHosts[block.id] == nil && placeholders[block.id] == nil {
            if block.frame.maxY <= visible.minY {
                top = max(top, block.frame.maxY)
            } else if block.frame.minY >= visible.maxY {
                bottom = min(bottom, block.frame.minY)
            }
        }
        return CGRect(x: area.minX, y: top, width: area.width, height: max(0, bottom - top))
    }

    /// Returns whether the visible part of the view lies where its layers drew a layout.
    private func showsDrawnArea(of presentation: Presentation) -> Bool {
        let visible = visibleRect()
        let top = max(0, visible.minY)
        let bottom = min(presentation.height, visible.maxY)
        guard top < bottom else {
            return true
        }
        return presentation.area.minY <= top && bottom <= presentation.area.maxY
    }

    /// Asks the cache for the strips of the reply's latest layout near the part of the view that
    /// will be visible once the view shows that layout.
    ///
    /// The strips reach ``StripCache/trailingDistance`` past that part on either side. A strip
    /// counts as ready if a layer shows it or holds it hidden, and also if it failed to draw,
    /// because tiles then draw its units. While tiles draw the text, a strip of blocks that still
    /// show an earlier layout counts as ready too, and the method does not ask for it. So does a
    /// strip of units of another width than ``layoutWidth(of:)``. Each strip goes into a hidden
    /// layer as soon as it is ready, so that showing the latest layout only reveals those layers.
    ///
    /// - Returns: Whether every one of those strips is ready.
    private func requestLatestStrips() -> Bool {
        guard let reply else {
            return true
        }
        let width = bounds.width
        let traits = traitCollection
        let scale = max(1, traits.displayScale)
        let geometry = Self.stripKey(of: reply, width: width, traits: traits)
        let layoutWidth = layoutWidth(of: reply)
        let area = latestVisibleRect(of: reply)
            .insetBy(dx: 0, dy: -StripCache.trailingDistance)
        let indices = Self.stripIndices(from: area.minY, to: area.maxY, of: reply)
        for (index, strip) in pendingStripLayers where !indices.contains(index) {
            strip.remove()
            pendingStripLayers[index] = nil
        }
        var isReady = true
        let cards = cardDrawing
        for index in indices {
            guard
                let plan = Self.stripPlan(
                    of: reply,
                    index: index,
                    width: width,
                    scale: scale,
                    traits: traitCollection,
                    cards: cards
                ),
                !plan.isEmpty
            else {
                continue
            }
            var key = geometry
            key.index = index
            if let strip = stripLayers[index], strip.key == key, strip.signature == plan.signature {
                continue
            }
            if let strip = pendingStripLayers[index], strip.key == key,
                strip.signature == plan.signature
            {
                continue
            }
            if let image = StripCache.shared.image(for: key, of: reply, signature: plan.signature) {
                holdPendingStrip(image, key: key, plan: plan, at: index)
                continue
            }
            if StripCache.shared.hasFailed(key, of: reply, signature: plan.signature) {
                continue
            }
            guard Self.drawsUnits(plan, laidOutAt: layoutWidth, of: reply),
                drawsWithStrips || Self.drawsCurrentLayouts(plan, of: reply)
            else {
                continue
            }
            isReady = false
            StripCache.shared.request(
                key,
                of: reply,
                signature: plan.signature,
                content: {
                    Self.stripContent(of: plan, width: width, scale: scale, traits: traits)
                },
                owner: ObjectIdentifier(self)
            ) { [weak self, weak reply] image, signature in
                guard let self, stripWaitStart != nil else {
                    return
                }
                if let image, let reply, self.reply === reply, signature == plan.signature,
                    Self.stripKey(of: reply, width: bounds.width, traits: traitCollection)
                        == geometry
                {
                    holdPendingStrip(image, key: key, plan: plan, at: index)
                }
                updateStripWait()
            }
        }
        return isReady
    }

    /// Shows a strip of the reply's latest layout in a hidden layer until the view shows that
    /// layout.
    private func holdPendingStrip(
        _ image: StripImage,
        key: StripKey,
        plan: StripPlan,
        at index: Int
    ) {
        let strip = pendingStripLayers[index] ?? StripLayer()
        strip.isHidden = true
        strip.clipHeights = stripClipHeights
        if strip.superlayer !== layer {
            layer.insertSublayer(strip, above: backgroundContainer)
        }
        strip.show(
            image,
            key: key,
            signature: plan.signature,
            top: plan.top
        )
        pendingStripLayers[index] = strip
    }

    /// Returns the part of the view that will be visible once the view shows the reply's latest
    /// layout.
    ///
    /// The part moves where ``performPendingScroll(showsChanges:)`` will scroll if
    /// ``keepsVisibleContentInPlace`` is on, and it follows the text if ``onAnchorShift`` scrolls
    /// by the distance that the text moved. Until the host gives the view its new height, the
    /// content still grows by the difference between the reply's latest height and the shown one.
    private func latestVisibleRect(of reply: ReplyLayout) -> CGRect {
        var visible = visibleRect()
        if keepsVisibleContentInPlace, let scrollView, let readerPlace {
            let shownHeight = pendingShift == nil ? reply.height : presentation?.height
            let target = readerPlace.target(
                in: scrollView,
                growth: reply.height - (shownHeight ?? reply.height),
                isHeld: Self.isHeld(scrollView)
            )
            visible.origin.y += target - scrollView.contentOffset.y
        } else if onAnchorShift != nil {
            visible.origin.y += anchorShiftDuringWait
        }
        return visible
    }

    /// Returns the point of the reply's latest layout that changes keep in place.
    ///
    /// In the view that holds the reader's place, that is the place, which lies below the top of
    /// ``latestVisibleRect(of:)`` while the end of shorter content keeps the offset above it.
    /// Changes then move the place with the text there. In every other view, it is the top of
    /// ``latestVisibleRect(of:)``.
    private func anchorPosition(of reply: ReplyLayout) -> CGFloat {
        if keepsVisibleContentInPlace, let scrollView, let readerPlace,
            let place = readerPlace.place(
                in: self,
                height: intrinsicContentSize.height,
                isHeld: Self.isHeld(scrollView)
            )
        {
            return place
        }
        return latestVisibleRect(of: reply).minY
    }

    /// Returns the reader's place in the latest layout of `reply`, if the view holds the place.
    ///
    /// Before a change takes the place, the view whose visible area starts in its text holds it.
    /// While the reader follows the end, no view holds it.
    private func readerPlace(in reply: ReplyLayout) -> CGFloat? {
        guard keepsVisibleContentInPlace, let scrollView, let readerPlace else {
            return nil
        }
        let isHeld = Self.isHeld(scrollView)
        if let place = readerPlace.place(in: self, height: reply.height, isHeld: isHeld) {
            return place
        }
        return readerPlace.isTaken(isHeld: isHeld) ? nil : latestVisibleRect(of: reply).minY
    }

    /// Returns how showing ``reply`` in place of `oldReply` moves the reader's place, if the view
    /// holds the place.
    ///
    /// If the place lies below `oldReply`, the anchor of ``reply`` lies the same distance below
    /// it from then on, so that its later changes of height move the place too.
    ///
    /// - Parameter oldReply: The reply that the view showed.
    /// - Returns: The distance that the text below the view moves if the place lies below
    ///   `oldReply`, and whether the place lay in the text of `oldReply`.
    private func placeChange(
        replacing oldReply: ReplyLayout
    ) -> (shift: CGFloat, removesPlace: Bool) {
        guard let place = readerPlace(in: oldReply) else {
            return (0, false)
        }
        guard place >= 0 else {
            return (0, false)
        }
        guard place >= oldReply.height else {
            return (0, true)
        }
        guard let reply else {
            return (-oldReply.height, false)
        }
        reply.anchor = reply.height + place - oldReply.height
        reply.anchorOwner = self
        return (reply.height - oldReply.height, false)
    }

    /// Moves the anchor to the reader's place after the reader takes hold of the scroll view.
    fileprivate func readerTookHold() {
        updateAnchor()
        setNeedsLayout()
    }

    /// Starts to show the layout that the layers show at its height while the strips of the
    /// latest one draw.
    ///
    /// - Parameter start: The time at which the view started to decide whether to wait, before
    ///   it asked for the strips of the latest layout.
    private func beginStripWait(at start: CFTimeInterval) {
        guard let reply, let presentation else {
            return
        }
        stripWaitStart = start
        reply.holdHeight(presentation.height, for: self)
    }

    /// Starts to count ``stripWaitLimit``, after which the wait for strips ends unless the strips
    /// end it first.
    ///
    /// - Parameter start: The time from which the limit counts, taken before the view asked for
    ///   the strips of the latest layout.
    private func startStripWaitLimit(at start: CFTimeInterval) {
        stripWaitLimitStart = start
        guard stripWaitLimit.isFinite else {
            return
        }
        let remaining = max(0, stripWaitLimit - (currentTime() - start))
        let timer = Timer(timeInterval: remaining, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.endStripWait(.limit)
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        stripWaitTimer = timer
    }

    /// Shows the reply's latest layout in the next layout pass, at the reply's height.
    private func endStripWait(_ end: StripWaitEnd) {
        guard let start = stripWaitStart else {
            return
        }
        stripWaitStart = nil
        stripWaitLimitStart = nil
        stripWaitTimer?.invalidate()
        stripWaitTimer = nil
        StripCache.shared.noteStripWait(
            seconds: currentTime() - start,
            endedByLimit: end == .limit,
            endedByScroll: end == .scroll
        )
        if !isUpdatingLayers {
            showsLatestLayoutInNextPass = true
        }
        releaseColors()
        reply?.releaseHeight(for: self)
        guard !isUpdatingLayers else {
            return
        }
        showLatestLayout()
        setNeedsLayout()
    }

    /// Stops waiting for strips without reporting what the changes during the wait moved, because
    /// the view no longer shows that reply.
    private func cancelStripWait() {
        stripWaitTimer?.invalidate()
        stripWaitTimer = nil
        stripWaitLimitStart = nil
        if stripWaitStart != nil {
            stripWaitStart = nil
            releaseColors()
            reply?.releaseHeight(for: self)
        }
        anchorShiftDuringWait = 0
        hasChangeToShow = false
        hasUndecidedChange = false
        showsLatestLayoutInNextPass = false
    }

    /// Resolves the colors of the cards and of the views of renderers with the traits of
    /// the shown layout while the view waits for the strips of new traits.
    private func holdColors() {
        guard let traits = presentation?.traits,
            !Self.drawsAlike(traits, traitCollection)
        else {
            return
        }
        cardContainer.traitOverrides.userInterfaceStyle = traits.userInterfaceStyle
        cardContainer.traitOverrides.accessibilityContrast = traits.accessibilityContrast
        cardContainer.traitOverrides.userInterfaceLevel = traits.userInterfaceLevel
        cardContainer.traitOverrides.displayGamut = traits.displayGamut
        cardContainer.traitOverrides.horizontalSizeClass = traits.horizontalSizeClass
        cardContainer.traitOverrides.verticalSizeClass = traits.verticalSizeClass
    }

    /// Lets the cards and the views of renderers resolve their colors with the view's
    /// traits again.
    private func releaseColors() {
        cardContainer.traitOverrides.remove(UITraitUserInterfaceStyle.self)
        cardContainer.traitOverrides.remove(UITraitAccessibilityContrast.self)
        cardContainer.traitOverrides.remove(UITraitUserInterfaceLevel.self)
        cardContainer.traitOverrides.remove(UITraitDisplayGamut.self)
        cardContainer.traitOverrides.remove(UITraitHorizontalSizeClass.self)
        cardContainer.traitOverrides.remove(UITraitVerticalSizeClass.self)
    }

    /// Returns whether two trait collections resolve the colors and the scale of the text alike.
    private static func drawsAlike(_ first: UITraitCollection, _ second: UITraitCollection)
        -> Bool
    {
        first.userInterfaceStyle == second.userInterfaceStyle
            && first.accessibilityContrast == second.accessibilityContrast
            && first.userInterfaceLevel == second.userInterfaceLevel
            && first.displayGamut == second.displayGamut
            && first.displayScale == second.displayScale
            && first.horizontalSizeClass == second.horizontalSizeClass
            && first.verticalSizeClass == second.verticalSizeClass
            && first.userInterfaceIdiom == second.userInterfaceIdiom
    }

    /// Draws the tiles that wait for spare time once a scroll brings them on screen, while the
    /// view waits for strips.
    private func drawTilesComingOnScreen() {
        let visible = visibleRect()
        for tile in tiles.values where tile.waitsToDraw {
            if layer.convert(tile.frame, from: tile.superlayer).intersects(visible) {
                tile.drawInNextCommit()
            }
        }
    }

    /// Returns the number of visible strips that show other text than the reply's layout in the
    /// view's colors, or no text where the layout has some.
    ///
    /// While the view waits for the strips of a new layout, the strips show the layout before
    /// it. The method then counts each visible strip whose text, colors or frame differ from what
    /// the layout pass that showed that layout left, and returns 1 if a scroll shows a part of
    /// the view that its layers did not draw. Otherwise it also counts each visible strip past
    /// the end of the reply. A view that draws its text in tiles returns 0.
    package func countStaleVisibleStrips() -> Int {
        guard let reply, window != nil, drawsWithStrips, let presentation else {
            return 0
        }
        if stripWaitStart != nil {
            guard showsDrawnArea(of: presentation) else {
                return 1
            }
            let visible = visibleRect()
            let changed = presentation.strips.count { index, shown in
                guard shown.frame.intersects(visible) else {
                    return false
                }
                guard let strip = stripLayers[index], !strip.isHidden else {
                    return true
                }
                return ShownStrip(key: strip.key, signature: strip.signature, frame: strip.frame)
                    != shown
            }
            let added = stripLayers.count { index, strip in
                !strip.isHidden && strip.frame.intersects(visible)
                    && presentation.strips[index] == nil
            }
            return changed + added
        }
        guard presentation.revision == reply.revision else {
            return 1
        }
        let scale = max(1, traitCollection.displayScale)
        let geometry = Self.stripKey(of: reply, width: bounds.width, traits: traitCollection)
        let visible = visibleRect()
        let indices = Self.stripIndices(from: visible.minY, to: visible.maxY, of: reply)
        var count = stripLayers.count { index, strip in
            !strip.isHidden && strip.frame.intersects(visible) && !indices.contains(index)
        }
        let cards = cardDrawing
        let coveredCards = cardsCoveredByTiles
        for index in indices {
            let strip = stripLayers[index].flatMap { $0.isHidden ? nil : $0 }
            guard
                let plan = Self.stripPlan(
                    of: reply,
                    index: index,
                    width: bounds.width,
                    scale: scale,
                    traits: traitCollection,
                    cards: cards
                ),
                !plan.isEmpty
            else {
                if strip != nil {
                    count += 1
                }
                continue
            }
            var key = geometry
            key.index = index
            guard let strip, strip.key == key, strip.top == plan.top,
                strip.signature == plan.signature
                    || strip.signature?.matches(
                        plan.signature,
                        apartFromCodeOffsetsOf: coveredCards
                    ) == true
            else {
                count += 1
                continue
            }
        }
        return count
    }

    /// How a view showed the content of a card in the last commit of Core Animation.
    package struct CardState: Equatable, Sendable {
        /// Whether the content showed at another offset than its scroll view's.
        package var isBehind: Bool

        /// Whether some of the content within the visible area did not show.
        package var isUncovered: Bool

        /// Whether some of the content showed twice, in strips and in tiles.
        package var isDoubled: Bool

        /// Whether tiles drew the content, rather than strips.
        package var isDrawnByTiles: Bool
    }

    /// The cards near the visible area.
    package var cards: [CardView] {
        Array(cardViews.values)
    }

    /// Returns how the view showed a card's content in the last commit of Core Animation, or `nil`
    /// for a card that it does not show.
    ///
    /// Strips show the content behind when they draw it at another offset than the card's scroll
    /// view, and leave it uncovered where no visible strip draws the card. Tiles move with
    /// the scroll view, so they are never behind. They leave the content uncovered where no drawn
    /// tile lies, and show it twice over strips that also draw the card if its background is
    /// translucent. While the view still shows an earlier layout, the method does not look for
    /// uncovered content in tiles.
    package func cardState(of card: CardView) -> CardState? {
        guard let id = cardViews.first(where: { $0.value === card })?.key else {
            return nil
        }
        let seen = card.frame.intersection(visibleRect())
        let pixel = 1 / max(1, traitCollection.displayScale)
        let shown = shownCardOffsets(of: id, in: seen.insetBy(dx: 0, dy: pixel))
        let shownHeight = stripLayers.values.lazy.filter { !$0.isHidden }
            .map { $0.frame.intersection(seen).height }.reduce(0, +)
        guard drawsWithStrips, !card.drawsCard else {
            let isOpaque = card.layer.backgroundColor.map { $0.alpha >= 1 } ?? false
            return CardState(
                isBehind: false,
                isUncovered: presentation?.revision == reply?.revision
                    && !tilesCoverContent(of: id, on: card, in: seen),
                isDoubled: drawsWithStrips && !isOpaque && shown.contains { $0 != nil },
                isDrawnByTiles: true
            )
        }
        let offset = card.contentOffset
        return CardState(
            isBehind: shown.contains { $0 != nil && $0 != offset },
            isUncovered: shown.contains(nil) || shownHeight < seen.height - pixel,
            isDoubled: !card.contentView.isHidden
                && tiles.values.contains { $0.superlayer === card.contentView.layer },
            isDrawnByTiles: false
        )
    }

    /// Returns whether drawn tiles cover the content that a card shows in a part of the view.
    private func tilesCoverContent(
        of id: CardID,
        on card: CardView,
        in rect: CGRect
    ) -> Bool {
        guard let reply, !rect.isNull, !rect.isEmpty else {
            return true
        }
        let scroll = card.scrollView
        let top = card.frame.minY + scroll.frame.minY
        let seen = CGRect(
            x: scroll.bounds.minX,
            y: rect.minY - top,
            width: scroll.bounds.width,
            height: rect.height
        )
        let drawn = tiles.values.filter {
            $0.superlayer === card.contentView.layer && $0.contents != nil && !$0.waitsToDraw
        }
        let scale = max(1, traitCollection.displayScale)
        return reply.units(drawingIn: rect).allSatisfy { unit in
            let unitTop = Self.pixelAligned(unit.top, in: reply, scale: scale)
            let formulas = unit.layout.formulaCards.map { TilePart.formula($0, of: unit) }
            return (TilePart.lines(of: unit) + formulas).filter { $0.card == id }.allSatisfy {
                let partTop = Self.round(unitTop + $0.drawing.minY, scale: scale)
                let partBottom = Self.round(unitTop + $0.drawing.maxY, scale: scale)
                let shown = CGRect(
                    x: $0.drawing.minX - card.contentLeft,
                    y: partTop - top,
                    width: $0.drawing.width,
                    height: partBottom - partTop
                )
                .intersection(seen)
                guard !shown.isNull, !shown.isEmpty else {
                    return true
                }
                let covered = drawn.reduce(0) { area, tile in
                    let part = tile.frame.intersection(shown)
                    return part.isNull ? area : area + part.width * part.height
                }
                return covered >= shown.width * shown.height - 1
            }
        }
    }

    /// Reports what a change of the layout moved once the view shows the change.
    ///
    /// That covers the height, the selection that UIKit draws and the distance that the content
    /// at the anchor moved.
    private func showLatestLayout() {
        guard hasChangeToShow else {
            return
        }
        hasChangeToShow = false
        let shift = anchorShiftDuringWait
        anchorShiftDuringWait = 0
        let scrolls = shift != 0 && onAnchorShift != nil
        if !isUpdatingLayers, scrolls || reply?.height != presentation?.height {
            showsLatestLayoutInNextPass = true
        }
        invalidateIntrinsicContentSize()
        if selection != nil {
            updateSelectionDisplay()
        }
        if scrolls, let onAnchorShift {
            onAnchorShift(shift)
        }
    }

    package override var frame: CGRect {
        didSet {
            if frame.minY != oldValue.minY {
                hostDidMoveView()
            }
        }
    }

    package override var center: CGPoint {
        didSet {
            if center.y != oldValue.y {
                hostDidMoveView()
            }
        }
    }

    private func hostDidMoveView() {
        if let readerPlace, readerPlace.holds(self) {
            readerPlace.holderDidMove()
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
            pendingShift = nil
            positionInRow = nil
            heightInLatestPass = nil
        }
        readerPlace?.remove(self)
        scrollView = enclosing
        readerPlace = enclosing.map(ReaderPlace.shared(by:))
        if let enclosing {
            readerPlace?.add(self, in: enclosing, observesTouches: keepsVisibleContentInPlace)
        }
        contentSizeObservation = enclosing?.observe(\.contentSize, options: [.prior]) {
            [weak self] scrollView, change in
            let isPrior = change.isPrior
            MainActor.assumeIsolated {
                self?.readerPlace?.contentSizeWillChange(in: scrollView, isPrior: isPrior)
            }
        }
        offsetObservation = enclosing?.observe(\.contentOffset, options: [.old, .new]) {
            [weak self] scrollView, change in
            let moves = change.oldValue?.y != change.newValue?.y
            let old = change.oldValue?.y
            MainActor.assumeIsolated {
                guard let self else {
                    return
                }
                if moves {
                    self.readerPlace?.offsetDidMove(
                        in: scrollView,
                        from: old ?? scrollView.contentOffset.y
                    )
                }
                if !self.keepsVisibleContentInPlace || self.readerPlace?.isResizing != true {
                    self.updateAnchor()
                }
                if self.stripWaitStart != nil {
                    self.updateStripWait()
                }
                self.setNeedsLayout()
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
    ///
    /// The anchor goes to the top of the part that will be visible once the view shows the latest
    /// layout and makes the scroll that it waits for. A change before the host resizes the view
    /// then keeps the text there in place. While the view waits for strips, it sets only the
    /// anchor, because the reply's other heights belong to that layout.
    private func updateAnchor() {
        guard let reply, window != nil else {
            return
        }
        reply.anchor = anchorPosition(of: reply)
        reply.anchorOwner = self
        guard stripWaitStart == nil else {
            return
        }
        let visible = visibleRect()
        reply.visibleHeight = visible.height
        reply.scrollEndArea = scrollEndArea(of: reply)
    }

    /// Shows the reply's latest layout near the visible area.
    ///
    /// The pass first gives the views of renderers the environment that
    /// ``setRendererEnvironment(_:)`` set last, so that it measures them in that environment.
    /// After a reset, the cards drop their scroll offsets and check marks in this pass,
    /// when they start to show the new blocks. Their copy buttons copy again only from then on.
    private func updateTiles() {
        showRendererEnvironment()
        if let reply, reply.resets != cardResets {
            forgetCards()
        }
        guard let reply, window != nil else {
            removeAllLayers()
            return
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
        if let presentation, !Self.drawsAlike(presentation.traits, traitCollection) {
            redrawTiles()
        }
        if updateCustomBlocks(in: area, visible: visible, of: reply, scale: scale) {
            area = nearArea(of: visible, in: reply)
            guard !area.isNull, !area.isEmpty else {
                removeAllLayers()
                return
            }
        }
        placeCards(in: area, of: reply, scale: scale)
        updateCardScrolls()
        let stripsDraw = updateStrips(visible: visible, of: reply, scale: scale)
        removeEndedCardScrolls(visible: visible, stripsDraw: stripsDraw)
        let viewScrolls = isScrollingView
        var needed: Set<TileKey> = []
        var tilesOffScreen: [(tile: TileLayer, distance: CGFloat)] = []
        var showsTile = false
        for unit in reply.units(drawingIn: area) {
            let scrolled = unit.card.flatMap { cardScrolls[$0] }
            let isInStrips = (stripsDraw || scrolled != nil) && isDrawnByStrips(unit)
            let cardScroll = isInStrips ? scrolled : nil
            var parts = unit.layout.formulaCards.map { TilePart.formula($0, of: unit) }
            if !stripsDraw || !isInStrips || cardScroll != nil {
                parts += TilePart.lines(of: unit)
            }
            let waitsForMove = stripsDraw && cardScroll?.hasMoved == false
            let area = cardScroll == nil || viewScrolls ? area : visible
            let unitTop = Self.pixelAligned(unit.top, in: reply, scale: scale)
            for part in parts {
                let host = tileHost(for: part)
                let drawing = Self.integral(part.drawing, scale: scale)
                let partTop = Self.round(unitTop + part.drawing.minY, scale: scale)
                let partBottom = Self.round(unitTop + part.drawing.maxY, scale: scale)
                guard partBottom > area.minY, partTop < area.maxY, partBottom > partTop else {
                    continue
                }
                let rowHeight = ReplyLayout.maximumTileHeight
                let firstRow = Int(max(0, ((area.minY - partTop) / rowHeight).rounded(.down)))
                let rowEnd = Int(((min(partBottom, area.maxY) - partTop) / rowHeight).rounded(.up))
                for row in firstRow..<max(firstRow, rowEnd) {
                    let top = partTop + CGFloat(row) * rowHeight
                    let bottom = min(partBottom, top + rowHeight)
                    guard bottom > area.minY, top < area.maxY else {
                        continue
                    }
                    let rowDistance = max(0, visible.minY - bottom, top - visible.maxY)
                    for (column, span) in host.columns(of: drawing) {
                        let key = TileKey(
                            serial: unit.serial,
                            run: part.run,
                            formulaPiece: part.card?.formulaPiece,
                            row: row,
                            column: column
                        )
                        needed.insert(key)
                        let frame = CGRect(
                            x: span.lowerBound - host.origin.x,
                            y: top - host.origin.y,
                            width: span.upperBound - span.lowerBound,
                            height: bottom - top
                        )
                        let origin = CGPoint(x: span.lowerBound, y: top - unitTop)
                        let distance = max(rowDistance, host.distance(to: span))
                        showsTile = showsTile || distance == 0
                        if let tile = tiles[key] {
                            if tile.superlayer !== host.layer {
                                insert(tile, into: host.layer)
                            }
                            tile.setFrame(frame, origin: origin)
                            if distance == 0, !waitsForMove, tile.waitsToDraw {
                                tile.drawInNextCommit()
                            }
                            continue
                        }
                        let tile = reusableTiles.popLast() ?? TileLayer()
                        tile.configure(
                            layout: unit.layout,
                            content: part.content,
                            origin: origin,
                            traits: traitCollection,
                            scale: scale
                        )
                        tile.frame = frame
                        if distance == 0, !waitsForMove {
                            tile.drawInNextCommit()
                        } else {
                            tilesOffScreen.append((tile, distance))
                        }
                        insert(tile, into: host.layer)
                        tiles[key] = tile
                    }
                }
            }
        }
        for (tile, _) in tilesOffScreen.sorted(by: { $0.distance < $1.distance }) {
            tile.waitsToDraw = true
            spareTimeQueue.add(tile)
        }
        for (key, tile) in tiles where !needed.contains(key) {
            tiles[key] = nil
            recycle(tile)
        }
        updateBackgrounds(in: area, of: reply, scale: scale)
        updateCardDrawing(stripsDraw: stripsDraw)
        var drawn = area
        if stripsDraw {
            drawn = CGRect(
                x: area.minX,
                y: stripsReadyHeights.lowerBound,
                width: area.width,
                height: stripsReadyHeights.upperBound - stripsReadyHeights.lowerBound
            )
            .intersection(area)
            if let clip = stripClipHeights {
                drawn = drawn.intersection(
                    CGRect(
                        x: area.minX,
                        y: clip.lowerBound,
                        width: area.width,
                        height: clip.upperBound - clip.lowerBound
                    )
                )
            }
        } else if !showsTile || reply.needsLayout(in: max(0, visible.minY)..<max(0, visible.maxY)) {
            drawn = CGRect(x: area.minX, y: visible.minY, width: area.width, height: 0)
        } else {
            let top =
                reply.needsLayout(in: area.minY..<max(area.minY, visible.minY))
                ? visible.minY : area.minY
            let bottom =
                reply.needsLayout(in: min(area.maxY, visible.maxY)..<area.maxY)
                ? visible.maxY : area.maxY
            drawn = CGRect(x: area.minX, y: top, width: area.width, height: max(0, bottom - top))
                .intersection(area)
        }
        if !viewScrolls, !cardsCoveredByTiles.isEmpty {
            drawn = drawn.intersection(visible)
        }
        drawn = excludingBlocksWithoutViews(from: drawn, visible: visible, of: reply)
        var shownStrips: [Int: ShownStrip] = [:]
        if stripsDraw {
            for (index, strip) in stripLayers where !strip.isHidden {
                shownStrips[index] = ShownStrip(
                    key: strip.key,
                    signature: strip.signature,
                    frame: strip.frame
                )
            }
        }
        hasUndecidedChange = false
        presentation = Presentation(
            revision: reply.revision,
            height: reply.height,
            traits: traitCollection,
            width: bounds.width,
            scale: scale,
            area: drawn,
            strips: shownStrips
        )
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
    /// A strip whose units only moved with the content at the reply's anchor keeps its index and
    /// its pixels, and its layer moves. After a new width or appearance, each layer keeps its
    /// strip until a strip of the new width or appearance replaces it. If a visible strip is not
    /// ready, tiles draw every unit again until each visible strip is ready. Meanwhile the view
    /// asks for no strip of blocks that still show an earlier layout, because a layout job
    /// replaces those soon. It never asks for a strip of units of an earlier width. A layer
    /// outside the visible area whose strip is not ready goes, so that no layer shows text of an
    /// earlier layout. A strip without units to draw gets no layer, and layers of strips outside
    /// that range go. Until the strip renderer is ready, if ``StripRenderer/draws(width:scale:)``
    /// returns false for the view, or if a strip in range fails to draw, the view keeps its
    /// tiles.
    ///
    /// Outside a scroll view, nothing clips the strips that reach past the view. There the view
    /// asks only for the strips of its bounds and shows only their part within its bounds.
    ///
    /// - Parameters:
    ///   - visible: The visible part of the view.
    ///   - reply: The reply that the view shows.
    ///   - scale: The number of pixels in a point.
    /// - Returns: Whether strips draw the units that ``isDrawnByStrips(_:)`` accepts.
    private func updateStrips(visible: CGRect, of reply: ReplyLayout, scale: CGFloat) -> Bool {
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
            if let shown = stripGeometry, shown.scale == scale {
                for index in wantedStripSignatures.keys {
                    stopWaiting(forStripAt: index)
                }
                wantedStripSignatures.removeAll()
            } else {
                removeStrips()
            }
            stripGeometry = geometry
        }
        let indices: Range<Int>
        if scrollView == nil {
            let clip = Self.round(bounds.minY, scale: scale)..<Self.round(bounds.maxY, scale: scale)
            stripClipHeights = clip
            indices = Self.stripIndices(from: clip.lowerBound, to: clip.upperBound, of: reply)
        } else {
            stripClipHeights = nil
            let velocity = scrollVelocity(atTop: visible.minY, origin: reply.stripOrigin)
            let lead = StripCache.lead(atVelocity: velocity)
            let trailing = StripCache.trailingDistance
            indices = Self.stripIndices(
                from: visible.minY - (velocity < 0 ? lead : trailing),
                to: visible.maxY + (velocity > 0 ? lead : trailing),
                of: reply
            )
        }
        let visibleIndices = Self.stripIndices(from: visible.minY, to: visible.maxY, of: reply)
        let reach = CGRect(
            x: 0,
            y: reply.stripOrigin + CGFloat(indices.lowerBound) * StripCache.stripHeight
                - Self.stripReach,
            width: bounds.width,
            height: CGFloat(indices.count) * StripCache.stripHeight + 2 * Self.stripReach
        )
        cardsKeepingTiles = Self.cardsKeepingTiles(
            in: reach,
            of: reply,
            scale: scale,
            traits: traitCollection
        )
        var plans: [(index: Int, plan: StripPlan)] = []
        let cards = cardDrawing
        for index in Self.visibleFirst(indices, visible: visibleIndices) {
            guard
                let plan = Self.stripPlan(
                    of: reply,
                    index: index,
                    width: bounds.width,
                    scale: scale,
                    traits: traitCollection,
                    cards: cards
                ),
                !plan.isEmpty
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
        var hasVisibleStrip = false
        var notReady: Set<Int> = []
        let coveredCards = cardsCoveredByTiles
        for (index, plan) in plans {
            wantedStripSignatures[index] = plan.signature
            let isVisible = visibleIndices.contains(index)
            hasVisibleStrip = hasVisibleStrip || isVisible
            var key = geometry
            key.index = index
            if let strip = stripLayers[index], strip.key == key, strip.signature == plan.signature {
                strip.move(toTop: plan.top)
                continue
            }
            if drawsWithStrips, isVisible, let strip = stripLayers[index], !strip.isHidden,
                strip.key == key,
                strip.signature?.matches(plan.signature, apartFromCodeOffsetsOf: coveredCards)
                    == true
            {
                strip.move(toTop: plan.top)
                if let image = StripCache.shared.image(
                    for: key,
                    of: reply,
                    signature: plan.signature
                ) {
                    showStrip(image, key: key, plan: plan, at: index)
                } else {
                    requestStrip(key, of: reply, plan: plan, at: index, scale: scale)
                }
                continue
            }
            if let pending = pendingStripLayers.removeValue(forKey: index) {
                if pending.key == key, pending.signature == plan.signature {
                    stripLayers[index]?.remove()
                    pending.isHidden = !drawsWithStrips
                    pending.clipHeights = stripClipHeights
                    pending.move(toTop: plan.top)
                    stripLayers[index] = pending
                    continue
                }
                pending.remove()
            }
            if let image = StripCache.shared.image(for: key, of: reply, signature: plan.signature) {
                showStrip(image, key: key, plan: plan, at: index)
                continue
            }
            notReady.insert(index)
            if !isVisible {
                stripLayers.removeValue(forKey: index)?.remove()
            }
            guard Self.drawsUnits(plan, laidOutAt: layoutWidth(of: reply), of: reply),
                drawsWithStrips || Self.drawsCurrentLayouts(plan, of: reply)
            else {
                continue
            }
            requestStrip(key, of: reply, plan: plan, at: index, scale: scale)
        }
        removePendingStrips()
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
        let visibleWaits = visibleIndices.count { notReady.contains($0) }
        let isVisibleAreaReady = visibleWaits == 0
        if visibleIndices.isEmpty {
            stripsReadyHeights = 0..<0
        } else {
            let isDrawn = { (index: Int) in
                !notReady.contains(index)
                    && !reply.needsLayout(
                        in: Self.stripTop(
                            at: index,
                            of: reply,
                            scale: scale
                        )..<Self.stripTop(at: index + 1, of: reply, scale: scale)
                    )
            }
            var first = visibleIndices.lowerBound
            var top = Self.stripTop(at: first, of: reply, scale: scale)
            if reply.needsLayout(in: top..<max(top, visible.minY)) {
                top = visible.minY
            } else {
                while first > indices.lowerBound, isDrawn(first - 1) {
                    first -= 1
                }
                top = Self.stripTop(at: first, of: reply, scale: scale)
            }
            var last = visibleIndices.upperBound
            var bottom = Self.stripTop(at: last, of: reply, scale: scale)
            if reply.needsLayout(in: min(bottom, visible.maxY)..<bottom) {
                bottom = visible.maxY
            } else {
                while last < indices.upperBound, isDrawn(last) {
                    last += 1
                }
                bottom = Self.stripTop(at: last, of: reply, scale: scale)
            }
            stripsReadyHeights = top..<max(top, bottom)
        }
        if drawsWithStrips {
            guard isVisibleAreaReady else {
                for strip in stripLayers.values {
                    strip.isHidden = true
                }
                drawsWithStrips = false
                StripCache.shared.noteTileFallback()
                StripCache.shared.noteVisibleWaits(visibleWaits)
                return false
            }
            return true
        }
        StripCache.shared.noteVisibleWaits(visibleWaits)
        guard hasVisibleStrip, isVisibleAreaReady else {
            return false
        }
        for strip in stripLayers.values {
            strip.isHidden = false
        }
        drawsWithStrips = true
        StripCache.shared.noteStripsReplacedTiles()
        return true
    }

    /// Asks the cache for a strip and shows it once it is ready, unless a later layout pass
    /// wanted other units for its index or the view waits for the strips of a newer layout.
    ///
    /// - Parameters:
    ///   - key: The strip.
    ///   - reply: The reply that the view shows.
    ///   - plan: What the strip draws.
    ///   - index: The strip's index from ``ReplyLayout/stripOrigin``.
    ///   - scale: The number of pixels in a point.
    private func requestStrip(
        _ key: StripKey,
        of reply: ReplyLayout,
        plan: StripPlan,
        at index: Int,
        scale: CGFloat
    ) {
        let width = bounds.width
        let traits = traitCollection
        let geometry = stripGeometry
        StripCache.shared.request(
            key,
            of: reply,
            signature: plan.signature,
            content: {
                Self.stripContent(of: plan, width: width, scale: scale, traits: traits)
            },
            owner: ObjectIdentifier(self)
        ) { [weak self, weak reply] image, signature in
            guard let self, let reply, self.reply === reply, stripGeometry == geometry,
                let wanted = wantedStripSignatures[index]
            else {
                return
            }
            guard stripWaitStart == nil else {
                updateStripWait()
                return
            }
            guard let image, wanted == signature, plan.signature == signature,
                presentation?.revision == reply.revision
            else {
                setNeedsLayout()
                return
            }
            var shown = plan
            shown.top = Self.stripTop(at: index, of: reply, scale: scale)
            showStrip(image, key: key, plan: shown, at: index)
            if !drawsWithStrips || !cardScrolls.isEmpty {
                setNeedsLayout()
            }
        }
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
    ///
    /// No measurement spans a layout change that moved the strip origin. Such a change moves the
    /// text, and the host may scroll with it or keep its offset, so the distance that the top
    /// moved meanwhile says nothing about the scroll. The pass after the change keeps the last
    /// speed, and the next measurement starts from it. The change does not delay the tenth of a
    /// second after which a top that stays in place gives a speed of 0.
    ///
    /// - Parameters:
    ///   - top: The top of the visible area, in points from the view's top.
    ///   - origin: The reply's ``ReplyLayout/stripOrigin``.
    /// - Returns: The speed, which is positive while the visible area moves toward the end of the
    ///   reply.
    private func scrollVelocity(atTop top: CGFloat, origin: CGFloat) -> CGFloat {
        let now = currentTime()
        guard let last = lastScroll, now - last.moved <= 0.1 else {
            lastScroll = (now, now, top, origin, 0)
            return 0
        }
        guard origin == last.origin else {
            lastScroll = (now, last.moved, top, origin, last.velocity)
            return last.velocity
        }
        guard top != last.top, now > last.time else {
            return last.velocity
        }
        let velocity = (top - last.top) / CGFloat(now - last.time)
        lastScroll = (now, now, top, origin, velocity)
        return velocity
    }

    /// Shows a strip at an index, in a hidden layer until the view draws with strips.
    private func showStrip(_ image: StripImage, key: StripKey, plan: StripPlan, at index: Int) {
        let strip = stripLayers[index] ?? StripLayer()
        strip.isHidden = !drawsWithStrips
        strip.clipHeights = stripClipHeights
        if strip.superlayer !== layer {
            layer.insertSublayer(strip, above: backgroundContainer)
        }
        strip.show(
            image,
            key: key,
            signature: plan.signature,
            top: plan.top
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
        removePendingStrips()
        cardsKeepingTiles.removeAll()
        cardScrolls.removeAll()
        wantedStripSignatures.removeAll()
        stripGeometry = nil
        drawsWithStrips = false
        lastScroll = nil
    }

    /// Removes the hidden layers that hold strips of the reply's latest layout.
    private func removePendingStrips() {
        for strip in pendingStripLayers.values {
            strip.remove()
        }
        pendingStripLayers.removeAll()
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
            guard
                let plan = stripPlan(
                    of: reply,
                    index: index,
                    width: width,
                    scale: scale,
                    traits: traits
                ),
                !plan.isEmpty,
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
    ///
    /// The strips stack up and down from ``ReplyLayout/stripOrigin``, and the first one reaches
    /// the reply's top.
    private static func stripIndices(from top: CGFloat, to bottom: CGFloat, of reply: ReplyLayout)
        -> Range<Int>
    {
        guard !top.isNaN, !bottom.isNaN else {
            return 0..<0
        }
        let size = StripCache.stripHeight
        let origin = reply.stripOrigin
        let first = max((-origin / size).rounded(.down), ((top - origin) / size).rounded(.down))
        let last = min(
            ((reply.height - origin) / size).rounded(.up),
            ((bottom - origin) / size).rounded(.up)
        )
        return first < last ? Int(first)..<Int(last) : 0..<0
    }

    /// Returns the distance from a reply's top to the top of one of its strips, on a whole
    /// pixel.
    private static func stripTop(at index: Int, of reply: ReplyLayout, scale: CGFloat) -> CGFloat {
        let origin = (reply.stripOrigin * scale + 0.5).rounded(.down)
        return (origin + CGFloat(index) * StripCache.stripHeight * scale) / scale
    }

    /// Returns the whole pixel on which strips, tiles, backgrounds and cards place a height of a
    /// reply.
    ///
    /// The method rounds ``ReplyLayout/stripOrigin`` and the height's distance from it, each half
    /// up, and adds them. Every layer then places a unit on the same pixel. When the origin moves
    /// with the text, every height moves by the same number of pixels as the strips.
    ///
    /// - Parameters:
    ///   - height: The distance in points from the reply's top.
    ///   - reply: The reply whose strip origin the pixels follow.
    ///   - scale: The number of pixels in a point.
    /// - Returns: The distance in points from the reply's top to that pixel.
    private static func pixelAligned(_ height: CGFloat, in reply: ReplyLayout, scale: CGFloat)
        -> CGFloat
    {
        let origin = (reply.stripOrigin * scale + 0.5).rounded(.down)
        return (origin + ((height - reply.stripOrigin) * scale + 0.5).rounded(.down)) / scale
    }

    /// Returns the distance from the top of one of a reply's strips to the pixel on which
    /// ``pixelAligned(_:in:scale:)`` places a height of the reply.
    ///
    /// The distance depends only on the height's distance from ``ReplyLayout/stripOrigin``, so a
    /// unit that moves with the origin keeps it exactly.
    private static func distance(
        to height: CGFloat,
        fromStripAt index: Int,
        of reply: ReplyLayout,
        scale: CGFloat
    ) -> CGFloat {
        let pixels = ((height - reply.stripOrigin) * scale + 0.5).rounded(.down)
        return (pixels - CGFloat(index) * StripCache.stripHeight * scale) / scale
    }

    /// How far a line's box may lie outside a strip for the strip to draw the line, in points,
    /// because a line's ink can reach past its box.
    private static let stripReach: CGFloat = 48

    /// Returns whether no layout job replaces a unit that a strip draws, on a card or not.
    ///
    /// The method looks only at those units, so a block that the strip does not draw can still
    /// wait for its layout, and so can the units of a block after the ones that the strip draws.
    private static func drawsCurrentLayouts(_ plan: StripPlan, of reply: ReplyLayout) -> Bool {
        plan.units.allSatisfy { reply.hasCurrentLayout($0.unit) }
            && plan.cards.allSatisfy { card in
                card.units.allSatisfy { reply.hasCurrentLayout($0.unit) }
            }
    }

    /// Returns whether every unit that a strip draws, on a card or not, was laid out at a width.
    ///
    /// The view asks for no strip of units of another width, because a layout job replaces
    /// them before the view could show the strip.
    private static func drawsUnits(
        _ plan: StripPlan,
        laidOutAt width: CGFloat,
        of reply: ReplyLayout
    ) -> Bool {
        plan.units.allSatisfy { reply.isLaidOut($0.unit, atWidth: width) }
            && plan.cards.allSatisfy { card in
                card.units.allSatisfy { reply.isLaidOut($0.unit, atWidth: width) }
            }
    }

    /// The lines that a strip draws and what they look like, as of the reply's current layout.
    private struct StripPlan {
        /// The distance from the reply's top to the strip's top, on a whole pixel.
        var top: CGFloat

        /// What the strip draws, from the strip's top.
        var signature: StripSignature

        /// Each unit outside cards that the strip draws, with the lines that it draws and
        /// the distance from the strip's top to the unit's top.
        var units: [(unit: PlacedUnit, lines: Range<Int>, offset: CGFloat)]

        /// Each card that the strip draws over its units.
        var cards: [PlannedCard]

        /// Whether the strip draws nothing.
        var isEmpty: Bool {
            units.isEmpty && cards.isEmpty
        }
    }

    /// A card that a strip draws, in the strip's coordinates.
    private struct PlannedCard {
        /// The block.
        var block: PlacedCard

        /// The card's frame, on whole pixels.
        var frame: CGRect

        /// The part of the card that the content draws in, below the row with the language of a
        /// code block.
        var contentArea: CGRect

        /// The offset at which the strip draws the content.
        var contentOffset: CGFloat

        /// Each unit of the content that the strip draws, with the lines that it draws and the
        /// distance from the strip's top to the unit's top.
        var units: [(unit: PlacedUnit, lines: Range<Int>, offset: CGFloat)]
    }

    /// What strips draw of the cards, beyond what the reply's layout gives.
    private struct CardDrawing {
        /// The offsets at which strips draw the content of each card, by the ids of the cards, or
        /// none for an unscrolled card.
        var cardOffsets: [CardID: CGFloat] = [:]

        /// The cards that strips leave out whole, because tiles draw them.
        var cardsKeepingTiles: Set<CardID> = []
    }

    /// What the view's strips draw of its cards now.
    ///
    /// A card's content draws at its scroll view's offset, or at the ``CardScroll/stripOffset`` of
    /// a scroll.
    private var cardDrawing: CardDrawing {
        CardDrawing(
            cardOffsets: cardOffsets.merging(cardScrolls.mapValues(\.stripOffset)) { $1 },
            cardsKeepingTiles: cardsKeepingTiles
        )
    }

    /// Returns the lines that a strip of a reply draws, or `nil` past the reply's end.
    ///
    /// The signature measures each unit from ``ReplyLayout/stripOrigin`` before it rounds to
    /// whole pixels. A unit that moves with the origin then keeps its signature.
    ///
    /// The strip draws each card that it reaches, with the card's content at the
    /// offset that `cards` gives. It leaves out the cards that keep their tiles, a card that
    /// ``isCardDrawnByStrips(_:scale:traits:)`` rejects, and a card with a unit of content in its
    /// reach that strips do not draw, as ``isCardUnitDrawnByStrips(_:scale:)`` decides.
    private static func stripPlan(
        of reply: ReplyLayout,
        index: Int,
        width: CGFloat,
        scale: CGFloat,
        traits: UITraitCollection,
        cards drawing: CardDrawing = CardDrawing()
    ) -> StripPlan? {
        let size = StripCache.stripHeight
        let start = reply.stripOrigin + CGFloat(index) * size
        let height = min(size, ((reply.height - start) * scale).rounded(.up) / scale)
        guard height > 0, start + height > 0 else {
            return nil
        }
        let reach = stripReach
        let area = CGRect(x: 0, y: start - reach, width: width, height: height + 2 * reach)
        var units: [(unit: PlacedUnit, lines: Range<Int>, offset: CGFloat)] = []
        var cardUnits: [CardID: [(unit: PlacedUnit, lines: Range<Int>, offset: CGFloat)]] = [:]
        var cardsLeftOut = drawing.cardsKeepingTiles
        for unit in reply.units(drawingIn: area) {
            if let id = unit.card {
                guard !cardsLeftOut.contains(id) else {
                    continue
                }
                guard isCardUnitDrawnByStrips(unit, scale: scale) else {
                    cardsLeftOut.insert(id)
                    continue
                }
            } else if !isDrawnByStrips(unit, width: width, scale: scale) {
                continue
            }
            let lines = unit.layout.lineIndices(
                drawingIn: area.minY..<area.maxY,
                placedAt: unit.top
            )
            guard !lines.isEmpty else {
                continue
            }
            let offset = distance(to: unit.top, fromStripAt: index, of: reply, scale: scale)
            if let id = unit.card {
                cardUnits[id, default: []].append((unit, lines, offset))
            } else {
                units.append((unit, lines, offset))
            }
        }
        var cards: [PlannedCard] = []
        let own = CGRect(x: 0, y: start, width: width, height: height)
        for block in reply.cards(in: own)
        where !cardsLeftOut.contains(block.id)
            && isCardDrawnByStrips(block, scale: scale, traits: traits)
        {
            let top = distance(to: block.frame.minY, fromStripAt: index, of: reply, scale: scale)
            let bottom = distance(
                to: block.frame.maxY,
                fromStripAt: index,
                of: reply,
                scale: scale
            )
            let frame = CGRect(
                x: block.frame.minX,
                y: top,
                width: block.frame.width,
                height: bottom - top
            )
            let header = min(frame.height, round(block.header?.height ?? 0, scale: scale))
            cards.append(
                PlannedCard(
                    block: block,
                    frame: frame,
                    contentArea: CGRect(
                        x: frame.minX,
                        y: frame.minY + header,
                        width: frame.width,
                        height: frame.height - header
                    ),
                    contentOffset: drawing.cardOffsets[block.id] ?? 0,
                    units: cardUnits[block.id] ?? []
                )
            )
        }
        func stripUnits(
            _ units: [(unit: PlacedUnit, lines: Range<Int>, offset: CGFloat)]
        ) -> [StripUnit] {
            units.map {
                StripUnit(
                    serial: $0.unit.serial,
                    top: $0.offset,
                    heights: $0.offset + $0.unit.layout.top(ofLines: $0.lines)..<$0.offset
                        + $0.unit.layout.bottom(ofLines: $0.lines)
                )
            }
        }
        return StripPlan(
            top: stripTop(at: index, of: reply, scale: scale),
            signature: StripSignature(
                units: stripUnits(units),
                height: height,
                cards: cards.map { card in
                    let background = card.block.background
                    return StripCard(
                        id: card.block.id,
                        frame: card.frame,
                        cornerRadius: background?.cornerRadius ?? 0,
                        borderWidth: background?.borderWidth ?? 0,
                        background: background?.color ?? .clear,
                        border: background?.borderColor ?? .clear,
                        contentOffset: card.contentOffset,
                        units: stripUnits(card.units)
                    )
                }
            ),
            units: units,
            cards: cards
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
        for (unit, lines, offset) in plan.units {
            for run in unit.layout.glyphRuns(lines: lines) {
                runs.append(run.offsetBy(dx: 0, dy: offset))
            }
            for var rectangle in unit.layout.rectangles(lines: lines, scale: scale) {
                rectangle.frame = rectangle.frame.offsetBy(dx: 0, dy: offset)
                rectangles.append(rectangle)
            }
        }
        let cards = plan.cards.map { card in
            let background = card.block.background
            let content = cardContent(
                of: card.units,
                movedBy: -card.contentOffset,
                in: card.frame.minX..<card.frame.maxX,
                scale: scale
            )
            return StripContent.Card(
                frame: card.frame,
                contentArea: card.contentArea,
                mask: cardMask(of: card.block, frame: card.frame, scale: scale),
                background: background?.color ?? .clear,
                border: background?.borderColor ?? .clear,
                runs: content.runs,
                rectangles: content.rectangles
            )
        }
        return StripContent(
            runs: runs,
            rectangles: rectangles,
            cards: cards,
            width: width,
            height: plan.signature.height,
            scale: scale,
            traits: traits
        )
    }

    /// Returns the glyph runs and rectangles of a card's units moved sideways, without the
    /// glyphs and rectangles that lie farther than ``StripRenderer/horizontalMargin`` from some
    /// columns.
    ///
    /// - Parameters:
    ///   - units: Each unit with the lines to draw and the distance from the drawn area's top to
    ///     the unit's top.
    ///   - dx: How far the content moves to the right from where it lies before a scroll.
    ///   - columns: The horizontal range that shows the content, from the drawn area's left edge.
    ///   - scale: The number of pixels in a point.
    /// - Returns: The runs and rectangles of the content, moved into the drawn area.
    private static func cardContent(
        of units: [(unit: PlacedUnit, lines: Range<Int>, offset: CGFloat)],
        movedBy dx: CGFloat,
        in columns: Range<CGFloat>,
        scale: CGFloat
    ) -> (runs: [GlyphRun], rectangles: [TextRectangle]) {
        let margin = StripRenderer.horizontalMargin
        let reach = columns.lowerBound - margin..<columns.upperBound + margin
        let unmoved = reach.lowerBound - dx..<reach.upperBound - dx
        var runs: [GlyphRun] = []
        var rectangles: [TextRectangle] = []
        for (unit, lines, offset) in units {
            for run in unit.layout.glyphRuns(lines: lines) {
                if let run = run.trimmingGlyphs(outside: unmoved)?.offsetBy(dx: dx, dy: offset) {
                    runs.append(run)
                }
            }
            for var rectangle in unit.layout.rectangles(lines: lines, scale: scale) {
                rectangle.frame = rectangle.frame.offsetBy(dx: dx, dy: offset)
                if rectangle.frame.maxX > reach.lowerBound, rectangle.frame.minX < reach.upperBound
                {
                    rectangles.append(rectangle)
                }
            }
        }
        return (runs, rectangles)
    }

    /// Returns whether strips draw a card.
    ///
    /// The card's mask must hold at most ``CardMask/maximumPixels`` and fit a texture. If the
    /// content is wider than the card, the card's background must be opaque in `traits`, because
    /// the strips would show through it while tiles draw the card during a sideways scroll.
    private static func isCardDrawnByStrips(
        _ block: PlacedCard,
        scale: CGFloat,
        traits: UITraitCollection
    ) -> Bool {
        let background = block.background
        if block.content.upperBound - block.content.lowerBound > block.frame.width,
            (background?.color.resolvedColor(with: traits).cgColor.alpha ?? 0) < 1
        {
            return false
        }
        let size = CardMask.imageSize(
            cornerRadius: background?.cornerRadius ?? 0,
            borderWidth: background?.borderWidth ?? 0,
            scale: scale,
            pixelWidth: Int((block.frame.width * scale).rounded()),
            pixelHeight: Int((block.frame.height * scale).rounded())
        )
        let longest = CGFloat(max(size.width, size.height))
        return size.width * size.height <= CardMask.maximumPixels
            && longest <= StripRenderer.maximumPixelWidth
    }

    /// Returns the coverage of a card's background, content and border at a frame.
    private static func cardMask(
        of block: PlacedCard,
        frame: CGRect,
        scale: CGFloat
    ) -> CardMask {
        let background = block.background
        return CardMask.mask(
            cornerRadius: background?.cornerRadius ?? 0,
            borderWidth: background?.borderWidth ?? 0,
            scale: scale,
            pixelWidth: Int((frame.width * scale).rounded()),
            pixelHeight: Int((frame.height * scale).rounded())
        )
    }

    /// Returns whether strips draw a unit.
    ///
    /// Strips draw a unit outside cards if its layout's runs hold all that it draws, what
    /// it draws stays within ``StripRenderer/horizontalMargin`` of the view's sides, and the glyph
    /// atlas holds the bitmaps of its glyphs at the view's scale. The unit's drawing bounds settle
    /// the margin when they stay within it, and otherwise its ink does. Tiles draw a unit whose
    /// glyph is too large for the atlas, so the strips of the other units stay. A layout that has
    /// not measured its ink counts as fitting the atlas, because measuring it here would lay its
    /// lines out again on the main thread. If one of its glyphs does not fit, the strip that
    /// draws it fails and the view draws in tiles.
    private static func isDrawnByStrips(
        _ unit: PlacedUnit,
        width: CGFloat,
        scale: CGFloat
    ) -> Bool {
        guard unit.card == nil, unit.layout.isDrawableFromRuns else {
            return false
        }
        let margin = StripRenderer.horizontalMargin
        let drawing = unit.layout.drawingBounds
        if drawing.minX < -margin || drawing.maxX > width + margin,
            let ink = unit.layout.horizontalInkExtent,
            ink.lowerBound < -margin || ink.upperBound > width + margin
        {
            return false
        }
        return unit.layout.largestGlyphInk?.fitsAtlas(atScale: scale) ?? true
    }

    /// Returns whether strips draw a unit of a card's content.
    ///
    /// They draw it if its layout's runs hold all that it draws and the glyph atlas holds the
    /// bitmaps of its glyphs at the view's scale, as for any other unit. The card clips the
    /// content, so its ink may reach past the view's sides.
    private static func isCardUnitDrawnByStrips(_ unit: PlacedUnit, scale: CGFloat) -> Bool {
        unit.layout.isDrawableFromRuns
            && (unit.layout.largestGlyphInk?.fitsAtlas(atScale: scale) ?? true)
    }

    private func isDrawnByStrips(_ unit: PlacedUnit) -> Bool {
        let scale = max(1, traitCollection.displayScale)
        if let id = unit.card {
            return !cardsKeepingTiles.contains(id)
                && Self.isCardUnitDrawnByStrips(unit, scale: scale)
        }
        return Self.isDrawnByStrips(unit, width: bounds.width, scale: scale)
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
                let top = Self.pixelAligned(block.frame.minY, in: reply, scale: scale)
                let frame = CGRect(
                    x: block.frame.minX,
                    y: top,
                    width: block.frame.width,
                    height: Self.pixelAligned(block.frame.maxY, in: reply, scale: scale) - top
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
    /// New views get it at once. The views that exist get it in the next layout pass that shows
    /// the reply's latest layout, before that pass measures them. Until then, spare time neither
    /// makes nor measures a view, and while the view waits for the strips of a change, the views
    /// keep the environment they have, such as its color scheme.
    ///
    /// - Parameter environment: The environment that the views read.
    package func setRendererEnvironment(_ environment: EnvironmentValues) {
        rendererEnvironment = environment
        hasEnvironmentToShow = true
        setNeedsLayout()
    }

    /// Gives the SwiftUI views of renderers that exist the environment that
    /// ``setRendererEnvironment(_:)`` set last.
    private func showRendererEnvironment() {
        guard hasEnvironmentToShow, let rendererEnvironment else {
            return
        }
        hasEnvironmentToShow = false
        for host in customHosts.values {
            host.setEnvironment(rendererEnvironment)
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
        cardContainer.addSubview(host.view)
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

    /// Where the tiles of a part of a unit go, and which columns of the part they draw.
    private struct TileHost {
        /// The layer that the tiles are sublayers of.
        var layer: CALayer

        /// The point in the view's coordinates at the origin of ``layer``.
        var origin: CGPoint

        /// The horizontal range in the unit's coordinates that the reader sees, or `nil` when the
        /// part does not scroll sideways and draws its whole width.
        var visible: Range<CGFloat>?

        /// Returns the columns to draw, each with its index and its horizontal range in the unit's
        /// coordinates.
        ///
        /// A part that does not scroll draws one column as wide as the part. A part on a card draws
        /// the columns of ``MarkdownSurfaceView/cardColumnWidth`` that lie within half the card's
        /// width of what the reader sees.
        func columns(of drawing: CGRect) -> [(index: Int, span: Range<CGFloat>)] {
            guard let visible, drawing.width > 0 else {
                return [(0, drawing.minX..<drawing.maxX)]
            }
            return MarkdownSurfaceView.cardColumns(of: drawing, near: visible)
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

    /// The width in points of the columns that the tiles of a card draw.
    ///
    /// A long line or a wide table then needs tiles only for the part near the visible area,
    /// however wide it is.
    nonisolated static let cardColumnWidth: CGFloat = 512

    /// Returns the columns of a card's unit that lie within half the card's width of the
    /// part that the reader sees.
    ///
    /// A unit narrower than the content has no columns once the reader scrolls past its end.
    ///
    /// - Parameters:
    ///   - drawing: The area that the unit draws, in the unit's coordinates.
    ///   - visible: The horizontal range that the reader sees, in the unit's coordinates.
    /// - Returns: Each column's index and horizontal range, from left to right.
    package nonisolated static func cardColumns(
        of drawing: CGRect,
        near visible: Range<CGFloat>
    ) -> [(index: Int, span: Range<CGFloat>)] {
        let width = cardColumnWidth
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

    /// Returns the host of the tiles of a part of a unit.
    ///
    /// A part on a card draws in the card's content, and any other part draws in the view's own
    /// layer.
    private func tileHost(for part: TilePart) -> TileHost {
        guard let id = part.card, let card = cardViews[id] else {
            return TileHost(layer: layer, origin: .zero)
        }
        let scroll = card.scrollView
        return TileHost(
            layer: card.contentView.layer,
            origin: CGPoint(x: card.contentLeft, y: card.frame.minY + scroll.frame.minY),
            visible: scroll.bounds.minX + card.contentLeft..<scroll.bounds.maxX + card.contentLeft
        )
    }

    private func insert(_ tile: TileLayer, into host: CALayer) {
        if host === layer {
            layer.insertSublayer(tile, above: backgroundContainer)
        } else {
            host.addSublayer(tile)
        }
    }

    private func placeCards(in area: CGRect, of reply: ReplyLayout, scale: CGFloat) {
        var needed: Set<CardID> = []
        var showedCard = false
        UIView.performWithoutAnimation {
            for placed in reply.cards(in: area) {
                needed.insert(placed.id)
                let top = Self.pixelAligned(placed.frame.minY, in: reply, scale: scale)
                let frame = CGRect(
                    x: placed.frame.minX,
                    y: top,
                    width: placed.frame.width,
                    height: Self.pixelAligned(placed.frame.maxY, in: reply, scale: scale) - top
                )
                showedCard = showedCard || cardViews[placed.id] == nil
                let card = cardViews[placed.id] ?? makeCard(for: placed.id)
                card.showsCopied = copyConfirmations[placed.id.block] != nil
                cardOffsets[placed.id] = card.configure(
                    placed,
                    frame: frame,
                    contentOffset: cardOffsets[placed.id] ?? 0,
                    traits: traitCollection
                )
            }
        }
        for (id, card) in cardViews where !needed.contains(id) {
            cardViews[id] = nil
            remove(card)
        }
        if !needed.isEmpty, let window {
            CardPool.pool(for: window).buildSpareCards(
                in: self,
                queue: spareTimeQueue,
                showedCard: showedCard
            )
        }
    }

    /// Hides a card that the view no longer shows and gives it to its next owner, as
    /// ``CardPool`` describes.
    private func remove(_ card: CardView) {
        card.prepareForReuse()
        if let window, CardPool.pool(for: window).add(card) {
            return
        }
        if spareCard == nil {
            spareCard = card
        } else {
            card.removeFromSuperview()
        }
    }

    /// Removes every card that the view does not show from its container and releases its spare.
    ///
    /// The pool that holds one of those cards keeps it without a superview.
    private func removeHiddenCards() {
        spareCard = nil
        let shown = Set(cardViews.values.map(ObjectIdentifier.init))
        for case let card as CardView in cardContainer.subviews
        where !shown.contains(ObjectIdentifier(card)) {
            card.removeFromSuperview()
        }
    }

    /// Adds a hidden spare card that its window's ``CardPool`` builds to the view's
    /// container.
    func addSpareCard(_ card: CardView) {
        card.isHidden = true
        UIView.performWithoutAnimation {
            cardContainer.addSubview(card)
        }
    }

    /// Configures a spare card for the first card within a screen of the visible area, so
    /// that UIKit lays out its row with the language and its copy button now, and hides it.
    ///
    /// Without such a block, the card stays unconfigured. A card in another view's container
    /// moves into this view's container first.
    func prepareSpareCard(_ card: CardView) {
        var block: PlacedCard?
        if let reply {
            let visible = visibleRect()
            let reach = CGRect(x: bounds.minX, y: 0, width: bounds.width, height: reply.height)
            let area = visible.insetBy(dx: 0, dy: -visible.height).intersection(reach)
            block = reply.cards(in: area, limit: 1).first
        }
        prepareHiddenCard(card, for: block)
    }

    private func makeHiddenCard(for block: PlacedCard) -> CardView {
        let card = CardView()
        addSpareCard(card)
        prepareHiddenCard(card, for: block)
        return card
    }

    private func prepareHiddenCard(_ card: CardView, for block: PlacedCard?) {
        UIView.performWithoutAnimation {
            if card.superview !== cardContainer {
                cardContainer.addSubview(card)
            }
            if let block {
                card.configure(
                    block,
                    frame: block.frame,
                    contentOffset: 0,
                    traits: traitCollection
                )
            }
            card.layoutIfNeeded()
            card.prepareForReuse()
        }
    }

    /// Starts loading the copy button's symbols off the main actor if the reply's code blocks
    /// have a row with the language, so that the first card that the view configures finds them.
    private func loadCopySymbols(for reply: ReplyLayout) {
        if let header = reply.style.codeHeader {
            CardView.loadSymbols(pointSize: header.symbolSize)
        }
    }

    /// Builds hidden cards, one at each frame from the next, for the cards within a screen
    /// of the visible area and of the scroll view's end, while a job lays out the first screen of
    /// a reply.
    ///
    /// Building a card and loading the copy symbol for the first time take a few milliseconds,
    /// which the frame that shows the first screen has no room for. Each frame that starts while
    /// the job still runs builds one card, which keeps it short, and the cards wait in the
    /// window's ``CardPool``. The areas reach a screen beyond what the view shows, because the
    /// blocks still have estimated places. A job that ends before a frame starts leaves the cards
    /// that are still missing to the frame that installs its results.
    private func prepareCards(for reply: ReplyLayout) {
        loadCopySymbols(for: reply)
        guard !preparesCards else {
            return
        }
        preparesCards = true
        buildCardAtNextFrame(for: reply)
    }

    private func buildCardAtNextFrame(for reply: ReplyLayout) {
        reply.nextFrame { [weak self, weak reply] in
            guard let self else {
                return
            }
            guard let reply, reply === self.reply, window != nil, reply.waitsForFirstScreen,
                !reply.firstScreenIsReady, buildReusableCard(for: reply)
            else {
                preparesCards = false
                return
            }
            buildCardAtNextFrame(for: reply)
        }
    }

    /// Builds one hidden card for the blocks that ``prepareCards(for:)`` describes,
    /// unless the cards in the window's pool cover them.
    ///
    /// - Returns: Whether those blocks need another card.
    private func buildReusableCard(for reply: ReplyLayout) -> Bool {
        let limit = CardPool.limit
        guard let window else {
            return false
        }
        let pool = CardPool.pool(for: window)
        guard pool.cards.count < limit else {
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
        var ids: Set<CardID> = []
        let blocks = areas.flatMap { reply.cards(in: $0, limit: limit) }.filter {
            ids.insert($0.id).inserted
        }
        let wanted = min(blocks.count, limit)
        guard pool.cards.count < wanted else {
            return false
        }
        let card = makeHiddenCard(for: blocks[pool.cards.count])
        if !pool.add(card) {
            card.removeFromSuperview()
        }
        return pool.cards.count < wanted
    }

    /// Returns a card for a block, as ``CardPool`` describes.
    private func makeCard(for id: CardID) -> CardView {
        let card: CardView
        let spare = spareCard
        spareCard = nil
        if let reused = spare
            ?? window.flatMap({ CardPool.pool(for: $0).takeCard(for: cardContainer) })
        {
            card = reused
            if card.superview !== cardContainer {
                cardContainer.addSubview(card)
            }
            card.isHidden = false
            card.updateColors(traits: traitCollection)
        } else {
            card = CardView()
            cardContainer.addSubview(card)
        }
        card.onScroll = { [weak self] offset in
            self?.cardDidScroll(id, to: offset)
        }
        card.onScrollStateChange = { [weak self] in
            self?.setNeedsLayout()
        }
        card.onCopy = { [weak self] in
            self?.copyCode(of: id.block)
        }
        addGestureRecognizer(card.scrollView.panGestureRecognizer)
        addGestureRecognizer(card.touchRecognizer)
        cardViews[id] = card
        return card
    }

    /// Shows the tiles of a card whose content scrolled sideways, draws the columns that the scroll
    /// brings near the visible area, and moves the selection with the content.
    private func cardDidScroll(_ id: CardID, to offset: CGFloat) {
        cardScrolls[id, default: CardScroll(stripOffset: cardOffsets[id] ?? 0)].hasMoved = true
        cardOffsets[id] = offset
        endStripWait(.other)
        isUpdatingLayers = true
        updateTiles()
        isUpdatingLayers = false
        showLatestLayout()
        if selection != nil {
            updateSelectionDisplay()
        }
    }

    /// The cards whose tiles cover the strips, because their content moved since the touch.
    private var cardsCoveredByTiles: Set<CardID> {
        Set(cardScrolls.lazy.filter(\.value.hasMoved).map(\.key))
    }

    /// Whether the reader scrolls the enclosing scroll view.
    private var isScrollingView: Bool {
        scrollView.map { $0.isDragging || $0.isDecelerating } ?? false
    }

    /// Returns whether the reader touches a card's content to scroll it, or the content still
    /// moves.
    ///
    /// A touch counts only until the enclosing scroll view scrolls, because the reader then
    /// scrolls the view and not the content.
    private func isScrolling(_ card: CardView) -> Bool {
        let scroll = card.scrollView
        return scroll.isDragging || scroll.isDecelerating || scroll.isScrollAnimating
            || card.isTouched && !isScrollingView
    }

    /// Starts a ``CardScroll`` for each card whose reader touches content wider than the card, lets
    /// strips draw the content where an ended scroll stopped, and forgets touches that moved
    /// nothing and scrolls of content that fits its card by now.
    private func updateCardScrolls() {
        cardScrolls = cardScrolls.filter { cardViews[$0.key] != nil }
        for (id, card) in cardViews {
            let offset = cardOffsets[id] ?? 0
            if isScrolling(card) {
                let scroll = card.scrollView
                if scroll.contentSize.width <= scroll.bounds.width {
                    cardScrolls[id] = nil
                } else if cardScrolls[id] == nil {
                    cardScrolls[id] = CardScroll(stripOffset: offset)
                }
            } else if cardScrolls[id]?.hasMoved == true {
                cardScrolls[id]?.stripOffset = offset
            } else {
                cardScrolls[id] = nil
            }
        }
    }

    /// Forgets each scroll that ended once every visible strip draws the card's content where the
    /// scroll stopped, or once tiles draw every card.
    private func removeEndedCardScrolls(visible: CGRect, stripsDraw: Bool) {
        cardScrolls = cardScrolls.filter { id, cardScroll in
            guard let card = cardViews[id], !isScrolling(card) else {
                return true
            }
            let shown = shownCardOffsets(of: id, in: card.frame.intersection(visible))
            return stripsDraw && shown.contains { $0 != nil && $0 != cardScroll.stripOffset }
        }
    }

    /// Returns the cards in an area of the reply that strips do not draw, as
    /// ``isCardDrawnByStrips(_:scale:traits:)`` decides, and those with a unit of content in the
    /// area that strips do not draw, as ``isCardUnitDrawnByStrips(_:scale:)`` decides.
    private static func cardsKeepingTiles(
        in area: CGRect,
        of reply: ReplyLayout,
        scale: CGFloat,
        traits: UITraitCollection
    ) -> Set<CardID> {
        var ids = Set(
            reply.cards(in: area).lazy.filter {
                !isCardDrawnByStrips($0, scale: scale, traits: traits)
            }
            .map(\.id)
        )
        for unit in reply.units(drawingIn: area) {
            if let id = unit.card, !ids.contains(id), !isCardUnitDrawnByStrips(unit, scale: scale) {
                ids.insert(id)
            }
        }
        return ids
    }

    /// Lets each card draw its background and border unless strips draw it, and hides the tiles
    /// that wait for the card's content to move.
    private func updateCardDrawing(stripsDraw: Bool) {
        for (id, card) in cardViews {
            let isInStrips = stripsDraw && !cardsKeepingTiles.contains(id)
            let hasMoved = cardScrolls[id]?.hasMoved
            card.drawsCard = !isInStrips || hasMoved == true
            card.contentView.isHidden = isInStrips && hasMoved == false
        }
    }

    /// Returns the offsets at which the visible strips draw a card's content in a part of the view,
    /// with `nil` for each strip that does not draw the card.
    private func shownCardOffsets(of id: CardID, in rect: CGRect) -> [CGFloat?] {
        guard !rect.isNull, !rect.isEmpty else {
            return []
        }
        return stripLayers.values.filter { !$0.isHidden && $0.frame.intersects(rect) }.map {
            $0.signature?.cards.first { $0.id == id }?.contentOffset
        }
    }

    /// Copies the code of a block to the general pasteboard and shows a check mark on its copy
    /// button for ``CardView/copyConfirmation``.
    ///
    /// An empty block leaves the pasteboard as it is. So does every block while the view still
    /// shows the cards from before the reply reset, because the id may then name another
    /// block. Otherwise the view first shows the reply's latest layout, as
    /// ``showLatestLayoutNow()`` does, so that it copies the code that the reader then sees.
    func copyCode(of id: UInt64) {
        guard let reply, reply.resets == cardResets else {
            return
        }
        showLatestLayoutNow()
        guard let code = reply.code(ofBlock: id), !code.isEmpty else {
            return
        }
        UIPasteboard.general.string = code
        let card = CardID(block: id)
        cardViews[card]?.playCopyFeedback()
        cardViews[card]?.showsCopied = true
        copyConfirmations[id]?.cancel()
        let clock = copyConfirmationClock
        copyConfirmations[id] = Task { [weak self] in
            do {
                try await clock.sleep(for: CardView.copyConfirmation)
            } catch {
                return
            }
            self?.copyConfirmations[id] = nil
            self?.cardViews[card]?.showsCopied = false
        }
    }

    /// Stops waiting for strips and shows the reply's latest layout in a layout pass now.
    ///
    /// A copy and a selection gesture call it first, so that the text they find is the text on
    /// screen from this frame on. Tiles draw the text whose strips are not ready.
    func showLatestLayoutNow() {
        endStripWait(.other)
        layoutIfNeeded()
    }

    /// Drops the scroll offsets and check marks of cards, so that a block that reuses an id
    /// starts unscrolled and without a check mark.
    private func forgetCards() {
        cardResets = reply?.resets ?? 0
        cardOffsets = [:]
        for confirmation in copyConfirmations.values {
            confirmation.cancel()
        }
        copyConfirmations = [:]
        cardScrolls = [:]
        for card in cardViews.values {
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
            let top = Self.pixelAligned(placed.frame.minY, in: reply, scale: scale)
            let frame = CGRect(
                x: placed.frame.minX,
                y: top,
                width: placed.frame.width,
                height: Self.pixelAligned(placed.frame.maxY, in: reply, scale: scale) - top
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
            isTrackingTextInteraction = false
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
        for card in cardViews.values {
            card.updateColors(traits: traitCollection)
        }
    }

    private func removeAllLayers() {
        presentation = nil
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
        for card in cardViews.values {
            remove(card)
        }
        cardViews.removeAll()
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

    /// Always `false`, so that VoiceOver finds the elements inside the view.
    ///
    /// UIKit otherwise takes a view that adopts `UITextInput` as one element once an assistive
    /// technology runs (iOS 27.2, 2026-12-22). VoiceOver then reads the whole reply at once and
    /// reaches none of its headings, links or buttons.
    package override var isAccessibilityElement: Bool {
        get { false }
        set {}
    }

    /// The units as VoiceOver elements, each followed by the elements of its links.
    ///
    /// A unit with formulas has an element for each formula and for each run of text between two of
    /// them.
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
            reply.cards(in: whole).map { ($0.id, $0) },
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
        var lastCard: CardID?
        let units = reply.allUnits()
        var words: SpokenUnit.Words?
        var spokenUnits: [UInt64: SpokenUnit] = [:]
        for (index, unit) in units.enumerated() {
            appendCustomBlocks(above: unit.top)
            if let id = unit.card, id != lastCard, let card = cards[id] {
                elements.append(contentsOf: makeHeaderElements(of: card))
            }
            lastCard = unit.card
            guard unit.layout.formulas.isEmpty else {
                let spoken = self.spokenUnits[unit.serial] ?? SpokenUnit(unit)
                spokenUnits[unit.serial] = spoken
                if let text = spoken.ownWords {
                    words = SpokenUnit.Words(serial: unit.serial, text: text)
                }
                let nearest =
                    words ?? units[index...].lazy.compactMap(Self.words(of:)).first
                    ?? SpokenUnit.Words(serial: unit.serial, text: "")
                words = nearest
                spoken.words = nearest
                elements += spoken.elements(
                    of: unit,
                    in: self,
                    frame: accessibilityFrame(of: unit)
                ) { [weak self] destination in
                    self?.onOpenLink?(destination)
                }
                continue
            }
            let text = unit.layout.text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else {
                continue
            }
            words = Self.words(of: unit) ?? words
            let element = UIAccessibilityElement(accessibilityContainer: self)
            element.accessibilityLabel = text
            element.accessibilityTraits = unit.isHeading ? .header : .staticText
            element.accessibilityFrameInContainerSpace = accessibilityFrame(of: unit)
            elements.append(element)
            for link in unit.layout.links where !link.frames.isEmpty {
                let element = LinkElement(accessibilityContainer: self)
                element.accessibilityLabel = link.text
                element.accessibilityTraits = .link
                element.setAreas(areas(of: link.frames, in: unit))
                element.destination = link.destination
                element.open = { [weak self] destination in
                    self?.onOpenLink?(destination)
                }
                elements.append(element)
            }
        }
        self.spokenUnits = spokenUnits
        appendCustomBlocks(above: .infinity)
        return elements
    }

    /// Returns the words of a unit beside its formulas, or `nil` for code and for a unit without
    /// words.
    private static func words(of unit: PlacedUnit) -> SpokenUnit.Words? {
        guard unit.card == nil || unit.layout is TableRowLayout else {
            return nil
        }
        let text = unit.layout.textBesideFormulas
        return SpokenUnit.hasWords(text) ? SpokenUnit.Words(serial: unit.serial, text: text) : nil
    }

    private func accessibilityFrame(of unit: PlacedUnit) -> CGRect {
        let extent = unit.verticalExtent
        return CGRect(
            x: 0,
            y: extent.lowerBound,
            width: bounds.width,
            height: extent.upperBound - extent.lowerBound
        )
    }

    /// Returns rectangles of a unit in the view's coordinates, each with the card that it lies on.
    func areas(of rects: [CGRect], in unit: PlacedUnit) -> [CardContentElement.Area] {
        rects.map { rect in
            let formulaCard = unit.layout.formulaCard(at: rect.midY)
            return CardContentElement.Area(
                rect: rect.offsetBy(dx: 0, dy: unit.top),
                card: reply?.card(of: unit, formulaCard: formulaCard)
            )
        }
    }

    /// Returns where an area shows in the view.
    ///
    /// - Parameter area: The area, as it lies while no card is scrolled.
    /// - Returns: The part of the area that its card shows. An area that the card hides beside
    ///   itself comes back whole, so that every link in a table has a place that VoiceOver can move
    ///   to.
    func shownFrame(of area: CardContentElement.Area) -> CGRect {
        guard let card = area.card, let reply else {
            return area.rect
        }
        let visible = reply.visibleRect(area.rect, on: card, scrolledBy: cardOffsets)
        return visible.width > 0
            ? visible : area.rect.offsetBy(dx: -reply.offset(of: card.id, in: cardOffsets), dy: 0)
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
    /// language's name and the copy button, or none for a table.
    private func makeHeaderElements(of card: PlacedCard) -> [Any] {
        guard card.header != nil,
            let frames = CardView.headerFrames(width: card.frame.width, style: card.style)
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
        let id = card.id.block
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

/// A VoiceOver element for a part of the text, which can lie on cards that scroll sideways.
class CardContentElement: UIAccessibilityElement {
    /// A rectangle that the part covers.
    struct Area {
        /// The rectangle in the container's coordinates while no card is scrolled.
        var rect: CGRect

        /// The card that the rectangle lies on, or `nil` for a rectangle outside cards.
        var card: CardInterior?
    }

    /// The rectangles that the part covers.
    private(set) var areas: [Area] = []

    /// Sets the rectangles that the part covers, and the frame in the container's space that holds
    /// them while no card is scrolled.
    func setAreas(_ areas: [Area]) {
        self.areas = areas
        let frame = areas.reduce(CGRect.null) { $0.union($1.rect) }
        accessibilityFrameInContainerSpace = frame.isNull ? .zero : frame
    }

    /// Where the part shows on the screen.
    override var accessibilityFrame: CGRect {
        get {
            guard areas.contains(where: { $0.card != nil }),
                let surface = accessibilityContainer as? MarkdownSurfaceView
            else {
                return super.accessibilityFrame
            }
            var frame = CGRect.null
            for (index, area) in areas.enumerated()
            where areas.firstIndex(where: { $0.card == area.card }) == index {
                let rect = areas.lazy.filter { $0.card == area.card }
                    .reduce(CGRect.null) { $0.union($1.rect) }
                frame = frame.union(surface.shownFrame(of: Area(rect: rect, card: area.card)))
            }
            return UIAccessibility.convertToScreenCoordinates(frame, in: surface)
        }
        set {
            super.accessibilityFrame = newValue
        }
    }
}

/// A VoiceOver element for a link that opens the link when activated.
private final class LinkElement: CardContentElement {
    var destination = ""
    var open: ((String) -> Void)?

    override func accessibilityActivate() -> Bool {
        open?(destination)
        return open != nil
    }
}

/// A layer that draws one run of lines or one wide formula of a laid-out unit.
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

    private var layout: (any UnitLayout)?
    private var content = Content.lines(0..<0)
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
    ///   - content: The part of the layout to draw.
    ///   - origin: The point of the unit's coordinates at the tile's top-left corner.
    ///   - traits: The traits that colors resolve with.
    ///   - scale: The display scale.
    func configure(
        layout: any UnitLayout,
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
        switch content {
        case .lines(let lines): layout.draw(lines: lines, in: context, for: traits)
        case .formula(let card): layout.draw(card, in: context, for: traits)
        }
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

/// Where a Markdown view lies in its row of a collection view, from when the row last changed
/// height.
private struct PositionInRow {
    /// The distance from the top of the row to the top of the view.
    var top: CGFloat

    /// The height that the view had.
    var viewHeight: CGFloat

    /// The row.
    var row: CollectionRow

    /// Whether the reader has seen the view in the row, because the view had its position there
    /// when the current turn of the main run loop started.
    var isSeen = false

    /// Whether the cell had no index path when the current turn of the main run loop was first
    /// noticed.
    var isRowMissing = false
}

/// A row of a collection view, from the collection view's layout.
private struct CollectionRow {
    var frame: CGRect
    var indexPath: IndexPath

    /// The number of rows in the section.
    var count: Int

    /// Returns whether a cell that showed `other` earlier still shows the same row.
    ///
    /// The index path of a row changes only if the collection view adds or removes rows.
    func continues(_ other: CollectionRow) -> Bool {
        indexPath == other.indexPath || count != other.count
    }
}

/// The reader's place in one scroll view, which every Markdown view in it shares.
///
/// The section Keeping the reader's place in `docs/TextEngine.md` gives the rule that the views
/// follow with it.
@MainActor
private final class ReaderPlace {
    /// The text at the top of the visible area, or the end of the content.
    private struct Place {
        /// The Markdown view whose shown layout holds the place.
        ///
        /// In a collection view, the reader has seen this view in its row. A row that is loading
        /// can change its height several times before it first shows, and only the host knows
        /// which content it keeps in place meanwhile.
        weak var holder: MarkdownSurfaceView?

        /// The distance from the top of ``holder`` to the place, in the layout that the holder
        /// shows, or from the bottom of the holder's row if ``isBelowHolder`` is `true`.
        ///
        /// It is negative above the holder, if the reader has seen no Markdown view at the place
        /// or above it.
        var point: CGFloat = 0

        /// Whether the place lies below the text of ``holder``.
        ///
        /// The place then moves with the bottom of the holder's row, because a row can get
        /// taller below its text.
        var isBelowHolder = false

        /// Whether the reader follows the end of the content.
        var followsEnd = false

        /// Whether the place lies outside the text of the holder, so that another view can show
        /// the text there.
        var isOutsideHolder: Bool { isBelowHolder || point < 0 }

        /// Moves the place with the text of the holder.
        mutating func textDidMove(by shift: CGFloat) {
            if !isBelowHolder {
                point += shift
            }
        }
    }

    /// The heights in the content that a host can keep in place on screen.
    private struct Heights {
        /// The place.
        var place: CGFloat?

        /// The bottom of the holder's row.
        var rowBottom: CGFloat?

        /// The end of the content, or `nil` if the reader does not follow it and the place lies
        /// below the holder's row.
        ///
        /// The content between that row and the place can then change its height too, and a move
        /// of the offset as far as the end does not tell which of them the host keeps in place.
        var content: CGFloat?
    }

    /// Where a place lay at one moment.
    private struct Snapshot {
        var place: Place

        /// The content offset without ``uncountedDistance``.
        var offset: CGFloat

        var heights: Heights
    }

    private var place = Place()

    /// Whether the next change of a reply takes the place from the scroll view.
    ///
    /// A new place takes it so, and so does the change after a reply starts over or the holder
    /// leaves, because no scroll by the reader or the app has set the place for the text the
    /// scroll view shows then.
    private var takesNextChange = true

    /// Where the place lay when the turn of the main run loop started, and each time that it took
    /// the offset or scrolled since then, oldest first.
    private var snapshots: [Snapshot] = []

    /// The turn of ``snapshots``, as ``SpareTimeQueue/currentTurn`` counts turns.
    private var turn: UInt64?

    /// How far the views scrolled the scroll view, and how far UIKit moved the offset while the
    /// content size changed.
    ///
    /// The other moves of the offset come from the reader, the app or the host.
    private var uncountedDistance: CGFloat = 0

    /// The translation of the scroll view's pan when the offset last moved.
    private var panTranslation: CGFloat = 0

    /// The content offset when the place last saw the scroll view.
    ///
    /// A scroll that sets the bounds instead of the content offset reaches no observer, so a
    /// change that finds another offset takes the place from the scroll view.
    private var observedOffset: CGFloat?

    /// Whether the content size of the scroll view is changing.
    private(set) var isResizing = false

    /// Whether the scroll view animated a scroll when its content size started to change.
    private var animatedBeforeResize = false

    /// Whether a Markdown view scrolls the scroll view.
    private var isScrolling = false

    /// Whether the content changed since the place last scrolled to it.
    private var needsScroll = false

    /// The turn in which the views last scrolled for a change of the content.
    private var scrollTurn: UInt64?

    /// Whether another view may show the text at the top of the visible area since the place last
    /// looked.
    ///
    /// Every view asks in each layout pass, and looking goes through all of them.
    private var mayHaveNewTopView = true

    /// The Markdown views in the scroll view.
    private let views = NSHashTable<MarkdownSurfaceView>.weakObjects()

    private static let places = NSMapTable<UIScrollView, ReaderPlace>.weakToWeakObjects()

    /// Returns the place that the Markdown views in `scrollView` share.
    ///
    /// The views hold the place, so it lasts while one of them shows in the scroll view.
    static func shared(by scrollView: UIScrollView) -> ReaderPlace {
        if let place = places.object(forKey: scrollView) {
            return place
        }
        let place = ReaderPlace()
        places.setObject(place, forKey: scrollView)
        return place
    }

    /// Adds a Markdown view in `scrollView`, which then moves its anchor when the reader takes
    /// hold of the scroll view.
    ///
    /// - Parameters:
    ///   - view: The Markdown view.
    ///   - scrollView: The scroll view that encloses `view`.
    ///   - observesTouches: Whether the place learns from then on when a touch lands in
    ///     `scrollView`, which a view that keeps the visible content in place needs.
    func add(_ view: MarkdownSurfaceView, in scrollView: UIScrollView, observesTouches: Bool) {
        views.add(view)
        mayHaveNewTopView = true
        guard observesTouches else {
            return
        }
        let recognizers = scrollView.gestureRecognizers ?? []
        let recognizer =
            recognizers.lazy.compactMap({ $0 as? TouchDownRecognizer }).first
            ?? TouchDownRecognizer()
        recognizer.onTouchDown = { [weak self, weak scrollView] _ in
            if let scrollView {
                self?.readerTookHold(in: scrollView)
            }
        }
        if recognizer.view !== scrollView {
            scrollView.addGestureRecognizer(recognizer)
        }
    }

    /// Removes a Markdown view that leaves the scroll view.
    ///
    /// If the view held the place, the next change takes the place from the scroll view.
    func remove(_ view: MarkdownSurfaceView) {
        views.remove(view)
        if place.holder === view {
            place.holder = nil
            takesNextChange = takesNextChange || !place.followsEnd
        }
    }

    /// Returns whether `view` holds the reader's place.
    func holds(_ view: MarkdownSurfaceView) -> Bool {
        place.holder === view
    }

    /// Returns whether a Markdown view holds the reader's place or the reader follows the end.
    func isTaken(isHeld: Bool) -> Bool {
        place.holder != nil || (place.followsEnd && !isHeld)
    }

    /// Returns the reader's place in a layout of `view`, if the view holds the place and the
    /// reader does not follow the end.
    ///
    /// - Parameters:
    ///   - view: The Markdown view.
    ///   - height: The height of the layout, below which a place below the text lies.
    ///   - isHeld: Whether the reader holds the scroll view, which ends following the end.
    /// - Returns: The distance from the top of the layout to the place, or `nil` without one.
    func place(in view: MarkdownSurfaceView, height: CGFloat, isHeld: Bool) -> CGFloat? {
        guard holds(view), !place.followsEnd || isHeld else {
            return nil
        }
        guard place.isBelowHolder else {
            return place.point + (view.pendingShift ?? 0)
        }
        return height + max(0, place.point)
    }

    /// Takes the place from the scroll view when the reader takes hold of it by a touch or by
    /// starting a selection, and moves the anchor of every Markdown view to that place.
    func readerTookHold(in scrollView: UIScrollView) {
        startTurn(in: scrollView)
        take(from: scrollView)
        snapshots = snapshots.suffix(1)
        panTranslation = 0
        observedOffset = scrollView.contentOffset.y
        for view in views.allObjects {
            view.readerTookHold()
        }
    }

    /// Takes the place from the scroll view after the reader or the app scrolled it.
    ///
    /// A move that UIKit makes while the content size changes and a scroll by a Markdown view do
    /// not count. Nor does a move by a host that keeps its content in place while a row changes
    /// height. A layout can make that move before it has the new frames, so the place that the
    /// move sets lasts only until ``returnToPlaceOnScreen(in:)`` finds that the content moved as
    /// far. A place that the reader's finger sets lasts in any case.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - old: The content offset before the move.
    func offsetDidMove(in scrollView: UIScrollView, from old: CGFloat) {
        startTurn(in: scrollView)
        let new = scrollView.contentOffset.y
        guard new != observedOffset else {
            return
        }
        guard !isScrolling else {
            observedOffset = new
            return
        }
        guard !isResizing else {
            observedOffset = new
            uncountedDistance += new - old
            contentDidChange()
            return
        }
        guard !isHolderBetweenRows(in: scrollView) else {
            contentDidChange()
            return
        }
        observedOffset = new
        if !takesNextChange, place.holder.flatMap({ row(of: $0, in: scrollView) }) == nil {
            bindHolder(in: scrollView, at: old)
            recordPlace(in: scrollView, at: old)
        }
        if isPan(new - old, in: scrollView) {
            take(from: scrollView, movedFrom: old)
            snapshots = snapshots.suffix(1)
        } else if returnToPlaceOnScreen(in: scrollView) {
            contentDidChange()
        } else {
            take(from: scrollView, movedFrom: old)
        }
    }

    /// Returns whether the reader's finger moved the offset by `distance`.
    ///
    /// The offset moves exactly as far as the finger, except past the edges of the content.
    private func isPan(_ distance: CGFloat, in scrollView: UIScrollView) -> Bool {
        let translation = scrollView.panGestureRecognizer.translation(in: nil).y
        defer { panTranslation = translation }
        return translation != panTranslation
            && abs(distance + translation - panTranslation) <= 1.01 * Self.pixel(of: scrollView)
    }

    /// Notes that the content size of the scroll view starts or stops changing.
    ///
    /// If the offset lies past the end of the new content, a collection view animates it back.
    /// The animation adds every later move of the offset to its own path, so the views stop it
    /// and scroll there themselves, unless there is no place for them to scroll to.
    func contentSizeWillChange(in scrollView: UIScrollView, isPrior: Bool) {
        startTurn(in: scrollView)
        if isPrior {
            takeUnobservedScroll(in: scrollView)
            animatedBeforeResize = scrollView.isScrollAnimating
        } else {
            if !animatedBeforeResize, scrollView.isScrollAnimating,
                !MarkdownSurfaceView.isHeld(scrollView),
                place.followsEnd || heights(of: place, in: scrollView).place != nil,
                views.allObjects.contains(where: \.keepsVisibleContentInPlace)
            {
                scrollView.stopScrollingAndZooming()
            }
            contentDidChange()
        }
        isResizing = isPrior
    }

    /// Updates the place for a change of a reply, before the host gives the views their new
    /// heights.
    ///
    /// - Parameters:
    ///   - view: The Markdown view that shows the reply.
    ///   - scrollView: The scroll view.
    ///   - startsOver: Whether the reply that holds the place starts over, which leaves the
    ///     reader no place in it. The place then becomes the top of the visible area at that
    ///     moment and the reader does not follow the end, and the next change takes the place
    ///     from the scroll view again.
    ///   - replacesReply: Whether `view` shows another reply. If its cell has no index path, the
    ///     collection view has taken the cell for another row, which the reader has not seen.
    ///   - isHeld: Whether the reader holds the scroll view, which ends following the end.
    func changeDidArrive(
        for view: MarkdownSurfaceView,
        in scrollView: UIScrollView,
        startsOver: Bool,
        replacesReply: Bool,
        isHeld: Bool
    ) {
        startTurn(in: scrollView)
        var startsOver = startsOver
        if replacesReply, let cell = Self.cell(of: view, in: scrollView), cell.row == nil {
            startsOver = false
            view.positionInRow = nil
            mayHaveNewTopView = true
        }
        notePosition(of: view, in: scrollView)
        if startsOver || takesNextChange {
            take(from: scrollView, startsOver: startsOver)
            observedOffset = scrollView.contentOffset.y
            takesNextChange = startsOver
            snapshots = snapshots.suffix(1)
        } else {
            takeUnobservedScroll(in: scrollView)
            handOver(in: scrollView)
        }
        if startsOver || isHeld {
            stopFollowingEnd()
        }
        contentDidChange()
    }

    /// Moves the place with the text of `view` once the view shows the changes that moved it by
    /// `shift`.
    func viewShowsChanges(
        _ view: MarkdownSurfaceView,
        in scrollView: UIScrollView,
        shift: CGFloat
    ) {
        startTurn(in: scrollView)
        for index in snapshots.indices where snapshots[index].place.holder === view {
            snapshots[index].place.textDidMove(by: shift)
        }
        guard holds(view) else {
            return
        }
        place.textDidMove(by: shift)
        contentDidChange()
    }

    /// Returns the content offset that the next scroll goes to once the views show their latest
    /// layouts.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - growth: The points by which the content will have grown by then.
    ///   - isHeld: Whether the reader holds the scroll view, which ends following the end.
    /// - Returns: The end of the content if the reader follows the end. Otherwise the offset that
    ///   puts the place at the top of the visible area, which stops at the top and at the end of
    ///   the content. During a drag or a deceleration it does not stop there, because a view asks
    ///   before the host gives the content its new height.
    func target(in scrollView: UIScrollView, growth: CGFloat, isHeld: Bool) -> CGFloat {
        target(in: scrollView, growth: growth, isHeld: isHeld, showsChanges: true)
    }

    /// Returns the content offset that puts the place where it was.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - growth: The points by which the content will have grown by then.
    ///   - isHeld: Whether the reader holds the scroll view, which ends following the end.
    ///   - showsChanges: Whether the holder shows the changes that it has not shown yet, which
    ///     move the place with its text.
    /// - Returns: The end of the content if the reader follows the end. Otherwise the offset that
    ///   puts the place at the top of the visible area, which stops at the top and at the end of
    ///   the content. If a drag or a deceleration already took the offset past one of them, the
    ///   scroll takes it no farther, and UIKit bounces it back.
    private func target(
        in scrollView: UIScrollView,
        growth: CGFloat,
        isHeld: Bool,
        showsChanges: Bool
    ) -> CGFloat {
        let end = Self.end(of: scrollView, growth: growth)
        if place.followsEnd, !isHeld {
            return end
        }
        guard let height = heights(of: place, in: scrollView).place else {
            return scrollView.contentOffset.y
        }
        let offset = height + (showsChanges ? place.holder?.pendingShift ?? 0 : 0)
        let top = -scrollView.adjustedContentInset.top
        guard scrollView.isTracking || scrollView.isDecelerating else {
            return max(top, min(offset, end))
        }
        guard !showsChanges else {
            return offset
        }
        let current = scrollView.contentOffset.y
        return max(min(top, current), min(offset, max(end, current)))
    }

    /// Scrolls the scroll view so that the reader's place is where it was, from where the views
    /// are now.
    ///
    /// A view whose height changed since its latest pass moved the text below it, also if the
    /// host changed the content size before that pass.
    ///
    /// The scroll puts the place at the top of the visible area, or at the end of the content if
    /// the reader follows the end. A change of the offset during the scroll comes from the app,
    /// such as a delegate that moves it elsewhere, so the place takes that offset.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - view: The Markdown view that lays out in this pass.
    func scroll(_ scrollView: UIScrollView, whileLayingOut view: MarkdownSurfaceView) {
        startTurn(in: scrollView)
        notePosition(of: view, in: scrollView)
        if let height = view.heightInLatestPass, height != view.bounds.height {
            needsScroll = true
        }
        view.heightInLatestPass = view.bounds.height
        guard !isScrolling, !isHolderBetweenRows(in: scrollView) else {
            return
        }
        takeUnobservedScroll(in: scrollView)
        guard needsScroll else {
            handOver(in: scrollView)
            return
        }
        needsScroll = false
        scrollTurn = SpareTimeQueue.main.currentTurn
        if returnToPlaceOnScreen(in: scrollView), !holds(view) {
            place.holder?.setNeedsLayout()
        }
        let isHeld = MarkdownSurfaceView.isHeld(scrollView)
        let target = target(in: scrollView, growth: 0, isHeld: isHeld, showsChanges: false)
        if isHeld, Self.end(of: scrollView, growth: 0) - target > 1 {
            stopFollowingEnd()
        }
        let offset = scrollView.contentOffset.y
        if offset != target {
            isScrolling = true
            scrollView.contentOffset.y = target
            isScrolling = false
            let current = scrollView.contentOffset.y
            observedOffset = current
            guard abs(current - target) <= Self.pixel(of: scrollView) else {
                uncountedDistance += target - offset
                take(from: scrollView, movedFrom: target)
                return
            }
            uncountedDistance += current - offset
        }
        if place.followsEnd, !isHeld {
            bindHolder(in: scrollView, at: scrollView.contentOffset.y)
        } else {
            handOver(in: scrollView)
        }
        recordPlace(in: scrollView)
    }

    /// Ends following the end of the content, also in the places that the views can return to.
    private func stopFollowingEnd() {
        place.followsEnd = false
        for index in snapshots.indices {
            snapshots[index].place.followsEnd = false
        }
    }

    /// Gives the place to the view at the top of the visible area, if that is not the holder and
    /// the place does not lie in the text of the holder.
    ///
    /// The reader sees that view only after the turn that loads its row, and the collection view
    /// can take the holder's cell for another row. If the end of the content keeps the offset
    /// away from the place, the holder keeps it.
    private func handOver(in scrollView: UIScrollView) {
        guard !takesNextChange, !place.followsEnd || MarkdownSurfaceView.isHeld(scrollView),
            !isHolderBetweenRows(in: scrollView)
        else {
            return
        }
        let offset = scrollView.contentOffset.y
        let height = heights(of: place, in: scrollView).place
        if let height, !place.isOutsideHolder || abs(height - offset) > Self.pixel(of: scrollView) {
            return
        }
        guard mayHaveNewTopView else {
            return
        }
        mayHaveNewTopView = false
        if height != nil, topView(at: offset, in: scrollView).map({ holds($0.view) }) ?? true {
            return
        }
        bindHolder(in: scrollView, at: offset)
        recordPlace(in: scrollView)
    }

    /// Notes that the host moved the holder.
    ///
    /// A host can lay out a view that changed its height before it moves the views below. The
    /// views scrolled too early then, so they scroll again. If they did not scroll in this turn,
    /// the host moves the holder for another reason, such as an animation, and the offset stays.
    func holderDidMove() {
        if scrollTurn == SpareTimeQueue.main.currentTurn {
            contentDidChange()
        }
    }

    /// Notes that the views or their rows may have moved, so that the next layout pass scrolls
    /// to the place again.
    private func contentDidChange() {
        needsScroll = true
        mayHaveNewTopView = true
        (place.holder ?? views.anyObject)?.setNeedsLayout()
    }

    /// Takes the place from the scroll view.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - old: The content offset before the scroll that sets the place, or `nil` if there was
    ///     no scroll.
    ///   - startsOver: Whether the reply that held the place starts over. The place then keeps
    ///     its distance from the top of the view also if the new reply ends above it.
    private func take(
        from scrollView: UIScrollView,
        movedFrom old: CGFloat? = nil,
        startsOver: Bool = false
    ) {
        let offset = scrollView.contentOffset.y
        let end = Self.end(of: scrollView, growth: 0)
        let isAtEnd = abs(offset - end) <= 1
        if let old {
            place.followsEnd =
                isAtEnd || (place.followsEnd && abs(end - offset) <= abs(end - old))
        } else {
            place.followsEnd = isAtEnd
        }
        bindHolder(in: scrollView, at: offset, startsOver: startsOver)
        takesNextChange = false
        recordPlace(in: scrollView)
    }

    /// Makes the view at `offset` the holder.
    ///
    /// If there is none, the place has no holder, and the offset stays where the host puts it.
    private func bindHolder(
        in scrollView: UIScrollView,
        at offset: CGFloat,
        startsOver: Bool = false
    ) {
        let top = topView(at: offset, in: scrollView)
        place.holder = top?.view
        guard let (view, row) = top else {
            return
        }
        place.isBelowHolder =
            offset >= (startsOver ? row.bottom : row.top + view.shownHeight)
        place.point = offset - (place.isBelowHolder ? row.bottom : row.top)
    }

    /// Returns the Markdown view that shows the text at `offset`, or else the nearest one above it.
    ///
    /// If a collection view has not loaded the row at `offset`, or any Markdown view above it,
    /// this returns the first view below. The host may correct the offset for the height of a row
    /// below the reader too, and that view shows how far. In any other scroll view, a view below
    /// `offset` would move the reader when a header above it grows, so this returns `nil`.
    private func topView(
        at offset: CGFloat,
        in scrollView: UIScrollView
    ) -> (view: MarkdownSurfaceView, row: Row)? {
        let views = views.allObjects.lazy.filter { $0.window != nil }.compactMap { view in
            self.row(of: view, in: scrollView).map { (view: view, row: $0) }
        }
        let top = views.filter { $0.row.top <= offset }.max { $0.row.top < $1.row.top }
        if let top, offset < top.row.bottom || !isLoadingRow(at: offset, in: scrollView) {
            return top
        }
        guard scrollView is UICollectionView else {
            return nil
        }
        let visible = offset..<(offset + scrollView.bounds.height)
        return views.filter { visible.contains($0.row.top) }.min { $0.row.top < $1.row.top }
    }

    /// Returns whether the holder's cell lost its index path in this turn.
    ///
    /// While a collection view updates its rows, the cells that it keeps have no index path for
    /// a moment, as the cells that it takes for other rows do. A cell that it keeps gets its row
    /// back in the same turn, so the place waits and nothing scrolls until ``startTurn(in:)``
    /// finds the row missing twice.
    private func isHolderBetweenRows(in scrollView: UIScrollView) -> Bool {
        guard !place.followsEnd || MarkdownSurfaceView.isHeld(scrollView),
            let holder = place.holder, holder.positionInRow?.isSeen == true,
            let cell = Self.cell(of: holder, in: scrollView)
        else {
            return false
        }
        return cell.row == nil
    }

    /// Returns whether a collection view has not loaded the row at `offset`, or shows a Markdown
    /// view there that the reader has not seen yet.
    private func isLoadingRow(at offset: CGFloat, in scrollView: UIScrollView) -> Bool {
        guard let collectionView = scrollView as? UICollectionView,
            let indexPath = collectionView.indexPathForItem(
                at: CGPoint(x: collectionView.bounds.midX, y: offset)
            )
        else {
            return false
        }
        guard let cell = collectionView.cellForItem(at: indexPath) else {
            return true
        }
        return views.allObjects.contains { view in
            view.isDescendant(of: cell) && row(of: view, in: scrollView) == nil
        }
    }

    /// Adds the place to ``snapshots``, at a content offset or at the current one.
    private func recordPlace(in scrollView: UIScrollView, at offset: CGFloat? = nil) {
        snapshots.append(
            Snapshot(
                place: place,
                offset: (offset ?? scrollView.contentOffset.y) - uncountedDistance,
                heights: heights(of: place, in: scrollView)
            )
        )
    }

    /// Notes what the reader sees if a new turn of the main run loop started.
    ///
    /// Core Animation commits once in a turn. The place at the start of a turn and the views that
    /// have a row then are therefore what the reader saw last.
    private func startTurn(in scrollView: UIScrollView) {
        let current = SpareTimeQueue.main.currentTurn
        guard turn != current else {
            return
        }
        turn = current
        mayHaveNewTopView = true
        snapshots = snapshots.suffix(1)
        for view in views.allObjects {
            guard var position = view.positionInRow else {
                continue
            }
            let cell = Self.cell(of: view, in: scrollView)
            let isRowMissing = cell != nil && cell?.row == nil
            guard cell?.row?.continues(position.row) ?? (isRowMissing && !position.isRowMissing)
            else {
                view.positionInRow = nil
                continue
            }
            position.isSeen = true
            position.isRowMissing = isRowMissing
            view.positionInRow = position
        }
    }

    /// Returns to the latest place in ``snapshots`` that the host kept in place on screen.
    ///
    /// Since that place was set, the offset moved exactly as far as the place, the bottom of its
    /// row or the end of the content. So the move came from a host that corrects the offset for
    /// a change in height, and not from the reader or the app. The places after it only took the
    /// offset of that move, so they are dropped.
    ///
    /// - Returns: Whether there is such a place.
    private func returnToPlaceOnScreen(in scrollView: UIScrollView) -> Bool {
        let tolerance = 1.01 * Self.pixel(of: scrollView)
        let offset = scrollView.contentOffset.y - uncountedDistance
        let index = snapshots.lastIndex { snapshot in
            let distance = offset - snapshot.offset
            let old = snapshot.heights
            let new = heights(of: snapshot.place, in: scrollView)
            guard abs(distance) > tolerance, new.place != nil || snapshot.place.followsEnd else {
                return false
            }
            let changes = [
                (old.place, new.place), (old.rowBottom, new.rowBottom), (old.content, new.content),
            ]
            return changes.contains { old, new in
                guard let old, let new else {
                    return false
                }
                return abs(new - old - distance) <= tolerance
            }
        }
        guard let index else {
            return false
        }
        place = snapshots[index].place
        snapshots.removeSubrange((index + 1)...)
        return true
    }

    /// Returns where a place, the bottom of its holder's row and the end of the content lie now.
    private func heights(of place: Place, in scrollView: UIScrollView) -> Heights {
        let content = Self.contentHeight(of: scrollView)
        guard let holder = place.holder, let row = row(of: holder, in: scrollView) else {
            return Heights(content: place.followsEnd ? content : nil)
        }
        let height = (place.isBelowHolder ? row.bottom : row.top) + place.point
        return Heights(
            place: height,
            rowBottom: row.bottom,
            content: place.followsEnd || height <= row.bottom ? content : nil
        )
    }

    /// Notes where `view` lies in its row.
    ///
    /// A hosting cell lays the view out at a new height before or after the row gets it, and it
    /// centers the view until then. So a new height of the view counts only once the row changes
    /// height, the cell has that height and the view fits in the cell. If the holder moved in its
    /// row, a view that laid out before it scrolled to where the place was, so the views scroll
    /// again.
    private func notePosition(of view: MarkdownSurfaceView, in scrollView: UIScrollView) {
        guard let (cell, row) = Self.cell(of: view, in: scrollView), let row else {
            return
        }
        let noted = view.positionInRow.flatMap { row.continues($0.row) ? $0 : nil }
        let frame = view.convert(view.bounds, to: cell)
        let pixel = Self.pixel(of: scrollView)
        guard cell.bounds.height == row.frame.height, frame.minY >= -pixel,
            frame.maxY <= row.frame.height + pixel,
            noted?.row.frame.height != row.frame.height || noted?.viewHeight == frame.height
        else {
            return
        }
        if holds(view), let noted, noted.top != frame.minY {
            needsScroll = true
        }
        view.positionInRow = PositionInRow(
            top: frame.minY,
            viewHeight: frame.height,
            row: row,
            isSeen: noted?.isSeen ?? false
        )
    }

    /// Takes the place from the scroll view if its offset moved without a notification, as it
    /// does when the app sets the bounds of the scroll view.
    ///
    /// Before the place has seen the scroll view, it only notes the offset, because the first
    /// change of a reply sets the place.
    func takeUnobservedScroll(in scrollView: UIScrollView) {
        startTurn(in: scrollView)
        guard !isHolderBetweenRows(in: scrollView) else {
            return
        }
        if let observedOffset, scrollView.contentOffset.y != observedOffset {
            if returnToPlaceOnScreen(in: scrollView) {
                contentDidChange()
            } else {
                take(from: scrollView, movedFrom: observedOffset)
            }
        }
        observedOffset = scrollView.contentOffset.y
    }

    /// Where a Markdown view and its row lie in the content of the scroll view.
    private struct Row {
        /// The top of the Markdown view.
        var top: CGFloat

        /// The bottom of the row, which is below the view's bottom if the row has space there.
        var bottom: CGFloat
    }

    /// Returns where `view` and its row lie in the content of `scrollView`, or `nil` if the view
    /// has left the scroll view or the reader has not seen it in its row yet.
    ///
    /// In a collection view, the row is the view's cell, and its frame comes from the layout. A
    /// collection view moves the content offset for a cell's new height before it gives the
    /// cells their new frames, and the layout already has them then.
    private func row(of view: MarkdownSurfaceView, in scrollView: UIScrollView) -> Row? {
        guard view.isDescendant(of: scrollView) else {
            return nil
        }
        guard let cell = Self.cell(of: view, in: scrollView) else {
            let frame = view.convert(view.bounds, to: scrollView)
            return Row(top: frame.minY, bottom: frame.maxY)
        }
        guard let row = cell.row, let position = view.positionInRow, position.isSeen,
            row.continues(position.row)
        else {
            return nil
        }
        return Row(top: row.frame.minY + position.top, bottom: row.frame.maxY)
    }

    /// Returns the collection view cell that shows `view`, or `nil` if `view` is in no cell of
    /// `scrollView`.
    ///
    /// The row is `nil` while the cell has no index path.
    private static func cell(
        of view: MarkdownSurfaceView,
        in scrollView: UIScrollView
    ) -> (view: UICollectionViewCell, row: CollectionRow?)? {
        guard let collectionView = scrollView as? UICollectionView else {
            return nil
        }
        var ancestor = view.superview
        while let candidate = ancestor, !(candidate is UICollectionViewCell) {
            ancestor = candidate.superview
        }
        guard let cell = ancestor as? UICollectionViewCell, cell.superview === collectionView else {
            return nil
        }
        guard let indexPath = collectionView.indexPath(for: cell),
            let attributes = collectionView.layoutAttributesForItem(at: indexPath)
        else {
            return (cell, nil)
        }
        let count = collectionView.numberOfItems(inSection: indexPath.section)
        return (cell, CollectionRow(frame: attributes.frame, indexPath: indexPath, count: count))
    }

    /// Returns the largest content offset at which the scroll view rests once its content has
    /// grown by `growth` points.
    private static func end(of scrollView: UIScrollView, growth: CGFloat) -> CGFloat {
        let insets = scrollView.adjustedContentInset
        let height = contentHeight(of: scrollView) + growth
        return max(-insets.top, height + insets.bottom - scrollView.bounds.height)
    }

    /// Returns the height of the content.
    ///
    /// A collection view gives the content height of its layout, which it has before the
    /// scroll view's content size changes.
    private static func contentHeight(of scrollView: UIScrollView) -> CGFloat {
        (scrollView as? UICollectionView)?.collectionViewLayout.collectionViewContentSize.height
            ?? scrollView.contentSize.height
    }

    /// Returns the size of a pixel in points.
    private static func pixel(of scrollView: UIScrollView) -> CGFloat {
        1 / max(1, scrollView.traitCollection.displayScale)
    }
}

/// A recognizer that tells when a touch lands in its view, and fails once it needs to tell no
/// more, so that every other recognizer handles the touches as it would without it.
///
/// A Markdown view that keeps the visible content in place adds one to its scroll view, which
/// tells the reader's place. A card adds one to the view that holds its scroll view's pan
/// gesture recognizer, which also tells when the last touch lifts.
@MainActor
package final class TouchDownRecognizer: UIGestureRecognizer {
    /// Called with the touches that land while the recognizer watches.
    var onTouchDown: ((Set<UITouch>) -> Void)?

    /// Called when the last touch lifts or is canceled, or `nil` to fail as soon as a touch
    /// lands.
    var onTouchUp: (() -> Void)?

    private var touchCount = 0

    init() {
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false
        delaysTouchesEnded = false
    }

    package override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        onTouchDown?(touches)
        guard onTouchUp != nil else {
            state = .failed
            return
        }
        touchCount += touches.count
    }

    package override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        lift(touches)
    }

    package override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        lift(touches)
    }

    package override func reset() {
        touchCount = 0
    }

    private func lift(_ touches: Set<UITouch>) {
        touchCount = max(0, touchCount - touches.count)
        guard touchCount == 0 else {
            return
        }
        onTouchUp?()
        state = .failed
    }

    package override func canPrevent(_ preventedGestureRecognizer: UIGestureRecognizer) -> Bool {
        false
    }

    package override func canBePrevented(
        by preventingGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        false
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
    ///
    /// The view takes no step while it waits for strips, so that no view of the layout it shows
    /// is replaced. It takes none while the views wait for the environment that
    /// ``setRendererEnvironment(_:)`` set last either, so that no view is measured in the
    /// environment it is about to lose.
    func doNextPiece() {
        guard stripWaitStart == nil, !hasEnvironmentToShow else {
            return
        }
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
