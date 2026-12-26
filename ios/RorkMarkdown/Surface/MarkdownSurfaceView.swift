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
/// recolors the backgrounds without a new layout. A tap on a link calls ``onOpenLink``, and a long
/// press or a right click opens its ``LinkMenu``. VoiceOver reads each unit as one element, with
/// headings marked as headers and links that can be activated.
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
            oldValue?.selectedUnits = nil
            reply?.addChangeObserver(self) { [weak self] shift in
                self?.replyDidChange(anchorShift: shift)
            }
            cancelStripWait()
            removeAllLayers()
            forgetCards()
            forgetElements()
            if let reply {
                loadCopySymbols(for: reply)
            }
            if change.removesPlace {
                pendingShift = nil
            }
            readerPlace?.stopMovingWithText(of: self)
            positionAtAnchor = nil
            shownResets = reply?.resets ?? 0
            shownUpdateCount = reply?.updateCount ?? 0
            clearSelection()
            replyDidChange(anchorShift: change.shift, startsOver: change.removesPlace)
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
    /// as SwiftUI does, unless the host sets the content offset itself.
    package var keepsVisibleContentInPlace = false {
        didSet {
            guard keepsVisibleContentInPlace != oldValue else {
                return
            }
            pendingShift = nil
            updateReaderPlace()
            updateAnchor()
        }
    }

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

    /// The plans of the strips near the visible area, by the strips' indices.
    ///
    /// The view made each plan from ``stripPlanInputs``. It is `nil` for a strip past the reply's
    /// end.
    private var stripPlans: [Int: StripPlan?] = [:]

    /// What the plans in ``stripPlans`` were made from, or `nil` before the first one.
    private var stripPlanInputs: StripPlanInputs?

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
    private(set) var stripWaitStart: CFTimeInterval?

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

    /// The cell that measures its content again at the next frame, or `nil` if none does.
    private weak var cellToMeasure: UIView?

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

    /// The clock in seconds that the view measures the scroll's speed and starts fades with.
    ///
    /// The default reads `CACurrentMediaTime()`. Tests replace it to scroll at a known speed.
    package var currentTime: () -> CFTimeInterval = CACurrentMediaTime

    /// Returns whether the scene that shows a view is in the background.
    ///
    /// The default reads the activation state of the window's scene. Tests replace it, because
    /// they cannot move their scene to the background.
    package var isInBackground: (MarkdownSurfaceView) -> Bool = {
        $0.window?.windowScene?.activationState == .background
    }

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

    /// Whether the menu of a link to a web page shows a preview, which loads the page.
    package var showsLinkPreviews = false

    /// Whether content fades in that the reply gains after the view first shows it.
    package var fadesNewContent = false {
        didSet {
            if fadesNewContent != oldValue {
                removeFades()
                setNeedsLayout()
            }
        }
    }

    /// When the content that the reply gained fades in, or `nil` before the view shows the reply.
    private var fades: FadeSchedule?

    /// The changes and the resets of the reply that ``fades`` counts in.
    private var fadesVersion: (revision: UInt64, resets: UInt64) = (0, 0)

    /// The texts of the units that fade in.
    private var sourcedTexts: [ReplyUnitID: LocatedText] = [:]

    private var fadeEndTimer: Timer?

    /// The selected text, from its start to its end.
    var selection: (start: ReplyTextPosition, end: ReplyTextPosition)? {
        didSet {
            holdSelectedUnitTexts()
            reply?.selectedUnits = selection.map { ($0.start.unit, $0.end.unit) }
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

    /// Whether the view updates the handles of the selection at the next frame.
    var waitsToUpdateHandles = false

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

    /// Returns the part of the view whose selection rectangles UIKit shows, which is the part that
    /// the reader sees with half its height above and below it.
    func selectionAreaNearScreen() -> CGRect {
        let visible = shownRect()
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

    /// The distance that the changes since the view last scrolled moved the text at the anchor,
    /// or `nil` if no change waits for a scroll.
    private var pendingShift: CGFloat?

    /// Where the view was before a reply in its cell got a height that the cell has not taken yet,
    /// or `nil` before a reply has changed in a cell.
    private var placeBeforeGrowth: PlaceBeforeGrowth?

    /// Where a view was before a reply in its cell grew, and how far it has scrolled for that.
    private struct PlaceBeforeGrowth {
        let cellHeight: CGFloat
        let height: CGFloat
        let top: CGFloat
        var scrolledDistance: CGFloat = 0
    }

    /// Where the view was when it last set the anchor of its reply, or `nil` if it has not set it or
    /// is in no cell of a collection view.
    private var positionAtAnchor: PositionInCell?

    /// The reader's place in the enclosing scroll view, or `nil` while
    /// ``keepsVisibleContentInPlace`` is off.
    ///
    /// The views in one scroll view that have it on share the place. It ends with the last of
    /// them, so a view that turns it on again never scrolls to where the reader was before.
    private var readerPlace: ReaderPlace?

    /// The reply's ``ReplyLayout/resets`` when the view last saw a change of it.
    private var shownResets: UInt64 = 0

    /// The reply's ``ReplyLayout/updateCount`` when the view last saw a change of it.
    private var shownUpdateCount: UInt64 = 0

    private let linkTap = UITapGestureRecognizer()

    /// The menu of links, or `nil` until a touch or a click lands on a link.
    private var linkMenu: LinkMenu?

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

    /// The views of the images near the visible area that a renderer of the app draws, by the
    /// ``PlacedImage/id`` of the images.
    private var imageHosts: [UInt32: ImageHost] = [:]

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

    /// Whether the view of an image near the visible area waits to be made.
    private var hasWaitingImages = false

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
    private var backgrounds: [PlacedBackground.ID: BackgroundLayer] = [:]
    private weak var scrollView: UIScrollView?
    private var cachedElements: [Any]?

    /// What VoiceOver reads for the units outside tables.
    private var spokenUnits: [ReplyUnitID: SpokenUnit] = [:]

    /// The first words of a reply with tasks, or `nil` for a reply without tasks.
    private var taskWords: SpokenUnit.Words? {
        didSet {
            if taskWords?.serials != oldValue?.serials {
                taskLanguage = nil
            }
        }
    }

    /// The language of ``taskWords`` once VoiceOver has read a task.
    private var taskLanguage: FormulaAccessibility.Language?

    /// The VoiceOver elements of the row at the top of each code block, by the cards of the blocks.
    private var codeHeaders: [CardID: (language: CardContentElement, button: CopyCodeElement)] =
        [:]

    /// The VoiceOver containers of the tables, by the cards of the tables.
    private var tableElements: [CardID: TableElement] = [:] {
        didSet {
            for (id, table) in oldValue where tableElements[id] !== table {
                table.retire()
            }
        }
    }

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

    /// The visible part of the view in its latest layout pass, or `nil` before the first pass since
    /// the view changed windows.
    private var latestPassArea: CGRect?

    /// The visible part of the view from before an animation that resizes the scroll view, or `nil`
    /// once a layout pass has run after the animation.
    private var areaBeforeResize: CGRect?

    /// The text of a unit with its places in the source.
    private struct LocatedText {
        /// The layout that the text belongs to.
        var layout: any UnitLayout

        var text: SourcedText

        /// The part of the source that the unit covers.
        var source: Range<Int>
    }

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
    ///
    /// The view controller of the page also lets go of the hosting controllers of the renderers'
    /// views. It would otherwise keep them after a list drops the row with this view.
    package override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        if window != nil, newWindow !== window {
            removeHiddenCards()
            setParentOfHostingControllers(nil)
        }
    }

    /// Finds the enclosing scroll view and asks for a layout pass, which draws the visible tiles.
    ///
    /// The hosting controllers of the renderers' views become children of the page's controller
    /// again.
    /// The text interaction follows at the next frame if ``allowsTextSelection`` is on.
    package override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            endStripWait(.other)
            removeStrips()
            removeHiddenCards()
        } else {
            setParentOfHostingControllers(pageController)
        }
        observeScrollView()
        removeFades()
        latestPassArea = nil
        areaBeforeResize = nil
        if window == nil || scrollView == nil {
            ViewMoveObserver.main.remove(self)
        } else {
            ViewMoveObserver.main.add(self)
        }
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
    /// wait also makes the scroll that ``performPendingScroll()`` makes before a pass without
    /// one.
    package override func layoutSubviews() {
        super.layoutSubviews()
        isUpdatingLayers = true
        defer { isUpdatingLayers = false }
        let heightBeforePass = intrinsicContentSize.height
        if let scrollView {
            readerPlace?.takeNewWidth(of: scrollView)
            readerPlace?.moveWithText(of: self, in: scrollView)
        }
        if setsReplyWidth, let reply, bounds.width > 0, reply.width != bounds.width {
            let anchor = reply.anchor
            reply.setWidth(bounds.width)
            if movesOffset, reply.estimatesNewWidths {
                moveText(by: reply.anchor - anchor)
            }
        }
        if let presentation, presentation.width != bounds.width {
            hasUndecidedChange = true
        }
        let waitedForStrips = stripWaitStart != nil
        if !waitedForStrips {
            performPendingScroll()
        }
        updateAreaBeforeResize()
        latestPassArea = visibleRect()
        layOutVisibleArea()
        updateStripWait()
        if stripWaitStart != nil {
            drawTilesComingOnScreen()
        } else {
            showsLatestLayoutInNextPass = false
            reply?.releaseHeight(for: self)
            if waitedForStrips {
                performPendingScroll()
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
            setParentOfHostingControllers(pageController)
            reply?.didDraw()
            if setsReplyWidth {
                reply?.estimatesNewWidths = scrollView is UICollectionView
            }
            layer.setNeedsDisplay()
        }
        if intrinsicContentSize.height != heightBeforePass {
            measureCellAtNextFrame()
        }
    }

    /// Makes the enclosing cell measure its content again at the next frame.
    ///
    /// After a jump, a collection view can lay a cell out several times in one layout pass, and
    /// it then misses the last heights that the content reports in that pass (iOS 26.5 and 27.2
    /// simulators, 2026-12-24). The cell keeps an earlier height until something else makes it
    /// measure its content. A list whose `selfSizingInvalidation` is off ignores the call.
    private func measureCellAtNextFrame() {
        guard window != nil, let reply, let cell = enclosingCell else {
            return
        }
        let isScheduled = cellToMeasure != nil
        cellToMeasure = cell
        guard !isScheduled else {
            return
        }
        reply.nextFrame { [weak self] in
            guard let self, let cell = cellToMeasure else {
                return
            }
            cellToMeasure = nil
            if window != nil, enclosingCell === cell {
                cell.invalidateIntrinsicContentSize()
            }
        }
    }

    /// Keeps the text on screen where it is while an animation gives the view a new width.
    ///
    /// The text is at its new place in the reply at once, but the animation scrolls there from the
    /// old place. The view therefore starts the animation as far away from its place as the text
    /// moved. Without an animation, the call only moves the areas that the reader still sees.
    ///
    /// - Parameter distance: The distance that the new width moved the text at the reader's place.
    private func moveText(by distance: CGFloat) {
        guard distance != 0 else {
            return
        }
        latestPassArea?.origin.y += distance
        areaBeforeResize?.origin.y += distance
        let center = center
        UIView.performWithoutAnimation {
            self.center.y -= distance
        }
        self.center = center
    }

    /// Lays the view out again if a view around it moved it after its latest layout pass.
    ///
    /// Core Animation displays the layers of a commit after it has laid out every view, so the
    /// commit already shows the text at the place where the view ended up. Each layout pass marks
    /// the layer for display. The layer itself draws nothing.
    package override func display(_ layer: CALayer) {
        if needsLayoutAfterMove() {
            setNeedsLayout()
            layoutIfNeeded()
        }
    }

    /// Returns whether the view needs a layout pass because it moved after its latest one.
    ///
    /// UIKit lays the view out when its own size changes, but not when a view around it moves. A
    /// cell that takes a new height in steps can move the view by more than a screen, for example.
    /// A view that is more than half a screen away from the visible area before and after a move
    /// needs no pass, and the move then only updates the reply's anchor.
    ///
    /// While an animation shows the move, the reader still sees the part that was visible before,
    /// and a pass can drop text there that is not visible at the new place. The view then needs the
    /// pass only once the animation ends.
    func needsLayoutAfterMove() -> Bool {
        if areaBeforeResize != nil, !isScrollViewResizedByAnimation, !isMovedByAnimation {
            return true
        }
        let visible = visibleRect()
        guard let latestPassArea, visible != latestPassArea else {
            return false
        }
        let isNear = [latestPassArea, visible].contains {
            let shown = includingAreaBeforeResize($0)
            return shown.insetBy(dx: 0, dy: -shown.height / 2).intersects(bounds)
        }
        guard isNear else {
            self.latestPassArea = visible
            if reply?.anchorOwner === self {
                updateAnchor()
            }
            return false
        }
        let shown = latestPassArea.intersection(bounds)
        return shown.isEmpty || visible.contains(shown) || !isMovedByAnimation
    }

    /// Whether an animation changes the size of the enclosing scroll view.
    private var isScrollViewResizedByAnimation: Bool {
        guard let layer = scrollView?.layer else {
            return false
        }
        return Self.isAnimated(layer) { $0 == "bounds" || $0.hasPrefix("bounds.size") }
    }

    /// Whether an animation moves the view inside the enclosing scroll view.
    ///
    /// An animation of the scroll view itself, such as that of a page that slides in, moves the
    /// view and the visible area together.
    private var isMovedByAnimation: Bool {
        var current: CALayer? = layer
        while let layer = current, layer !== scrollView?.layer {
            let isMoved = Self.isAnimated(layer) { keyPath in
                ["position", "bounds", "transform", "sublayerTransform"].contains {
                    keyPath.hasPrefix($0)
                }
            }
            if isMoved {
                return true
            }
            current = layer.superlayer
        }
        return false
    }

    /// Returns whether a layer has an animation of a property whose key path meets a condition.
    private static func isAnimated(
        _ layer: CALayer,
        where isIncluded: (String) -> Bool
    ) -> Bool {
        func includes(_ animation: CAAnimation) -> Bool {
            if let group = animation as? CAAnimationGroup {
                return group.animations?.contains(where: includes) ?? false
            }
            return (animation as? CAPropertyAnimation)?.keyPath.map(isIncluded) ?? false
        }
        return (layer.animationKeys() ?? []).compactMap(layer.animation(forKey:))
            .contains(where: includes)
    }

    /// Scrolls the enclosing scroll view as ``keepsVisibleContentInPlace`` describes, once the
    /// view has the reply's height.
    ///
    /// Until the host gives the view its new height, the content below the view has not moved, so
    /// scrolling earlier would move the visible text for a frame. A collection view that scrolled
    /// for the new height itself also has to take the height into its content first, because the
    /// end of the content is not known before.
    ///
    /// A cell can take the height later than its view, and the content later than the cell. If the
    /// reader follows the end, the views then scroll again once the content has grown. They must not
    /// scroll again before, because a table view that inserts rows ignores the scroll and still asks
    /// for another layout pass.
    private func performPendingScroll() {
        let scale = max(1, traitCollection.displayScale)
        guard abs(bounds.height - intrinsicContentSize.height) <= 1.01 / scale,
            readerPlace?.awaitsContentSize != true,
            let shift = pendingShift
        else {
            return
        }
        pendingShift = nil
        if let scrollView, let readerPlace {
            let distance = isInCellWithoutRow ? 0 : shift
            readerPlace.scroll(
                scrollView,
                by: distance,
                hasSelection: hasSelection(in: scrollView)
            )
            placeBeforeGrowth?.scrolledDistance += distance
            if readerPlace.followsEnd, growthBeforeCell != 0, !isInCellWithoutRow {
                readerPlace.scrollsAfterContentGrows = true
            }
        }
    }

    /// Whether the view is in a cell that a collection view hides and keeps for another row, or that
    /// it prepares for a row and has not placed yet.
    ///
    /// Such a cell stays where its last row was. It can get the text of another row there, which
    /// moves no text that the reader sees.
    fileprivate var isInCellWithoutRow: Bool {
        guard let list = scrollView as? UICollectionView, let cell = enclosingCell else {
            return false
        }
        guard !cell.isHidden, let cell = cell as? UICollectionViewCell else {
            return cell.isHidden
        }
        return list.indexPath(for: cell) == nil
    }

    /// The points that the view has grown and the enclosing cell has not, or 0 if no cell holds the
    /// view.
    ///
    /// The view gets its new height before the cell does. Once the cell takes another height, the
    /// growth is over, so a later change of other content in the cell does not count.
    fileprivate var growthBeforeCell: CGFloat {
        guard let placeBeforeGrowth,
            enclosingCell?.bounds.height == placeBeforeGrowth.cellHeight
        else {
            return 0
        }
        return bounds.height - placeBeforeGrowth.height
    }

    /// The distance that the view has scrolled for changes whose growth its cell has not taken yet.
    fileprivate var distanceScrolledBeforeCell: CGFloat {
        growthBeforeCell == 0 ? 0 : placeBeforeGrowth?.scrolledDistance ?? 0
    }

    /// Notes where the view is before a reply in its cell grows.
    fileprivate func notePlaceBeforeGrowth(in cell: UIView) {
        placeBeforeGrowth = PlaceBeforeGrowth(
            cellHeight: cell.bounds.height,
            height: bounds.height,
            top: convert(CGPoint.zero, to: cell).y
        )
    }

    /// Forgets the place before a growth once the cell has taken another height, so that it does not
    /// count again if other content later gives the cell the height from before.
    private func endGrowthOfCell() {
        if let placeBeforeGrowth, enclosingCell?.bounds.height != placeBeforeGrowth.cellHeight {
            self.placeBeforeGrowth = nil
        }
    }

    /// The distance that the view will move down in its cell when the cell takes its height.
    ///
    /// A cell with a hosting configuration centers content that is taller than the cell, so the
    /// content first sticks out at both ends. The view then goes back to where it was before a reply
    /// in the cell grew, or below that if a Markdown view above it grew. In a cell that keeps the
    /// content at the top, the view is already there.
    fileprivate var moveWithCellHeight: CGFloat {
        guard let cell = enclosingCell, let readerPlace else {
            return 0
        }
        return readerPlace.growth(above: self, in: cell) - moveInCell
    }

    /// The distance that the view has moved down in its cell for a height that the cell has not taken
    /// yet.
    ///
    /// The height can be that of a reply in the cell or of other content, such as a row of buttons.
    private var moveInCell: CGFloat {
        guard let cell = enclosingCell else {
            return 0
        }
        let top = convert(CGPoint.zero, to: cell).y
        if let placeBeforeGrowth, cell.bounds.height == placeBeforeGrowth.cellHeight,
            readerPlace?.hasGrowth(in: cell) == true
        {
            return top - placeBeforeGrowth.top
        }
        guard let positionAtAnchor, positionAtAnchor.cell === cell,
            positionAtAnchor.cellHeight == cell.bounds.height
        else {
            return 0
        }
        return top - positionAtAnchor.top
    }

    /// The cell of a collection view or a table view that holds the view, or a header or footer of a
    /// collection view that does.
    fileprivate var enclosingCell: UIView? {
        var ancestor = superview
        while let view = ancestor, view !== scrollView {
            if view is UICollectionReusableView || view is UITableViewCell {
                return view
            }
            ancestor = view.superview
        }
        return nil
    }

    /// Scrolls to the reader's place in the next layout pass at the reply's height.
    fileprivate func returnToReaderPlace() {
        pendingShift = pendingShift ?? 0
        setNeedsLayout()
    }

    /// Whether the view sets the offset of the enclosing scroll view after a change of the reply.
    private var movesOffset: Bool {
        guard keepsVisibleContentInPlace, let scrollView, let readerPlace else {
            return false
        }
        return readerPlace.movesOffset(of: scrollView, hasSelection: hasSelection(in: scrollView))
    }

    /// Returns whether the reader has selected text in one of the scroll view's Markdown views.
    fileprivate func hasSelection(in scrollView: UIScrollView) -> Bool {
        Self.selectingView?.scrollView === scrollView
    }

    /// Returns whether a gesture can begin where it is.
    ///
    /// A tap begins only on a link, so taps elsewhere reach the views below. A right click on a link
    /// opens the link's menu, so the text interaction does not take it. Both would accept the click,
    /// and UIKit then opens the link's menu or the edit menu of the text at random (iPadOS 27.2,
    /// 2026-12-23).
    ///
    /// UIKit also asks the view about the recognizers of its ancestors, such as the pan of an
    /// enclosing scroll view, and those begin as they would without the view.
    package override func gestureRecognizerShouldBegin(
        _ gestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        let point = gestureRecognizer.location(in: self)
        if gestureRecognizer === linkTap {
            return link(at: point) != nil
        }
        if gestureRecognizer.view === self, gestureRecognizer.buttonMask.contains(.secondary),
            let linkMenu, !linkMenu.gestureRecognizers.contains(gestureRecognizer),
            shownLink(at: point) != nil
        {
            return false
        }
        return super.gestureRecognizerShouldBegin(gestureRecognizer)
    }

    @objc private func openTappedLink(_ recognizer: UITapGestureRecognizer) {
        if let link = link(at: recognizer.location(in: self)) {
            onOpenLink?(link.destination)
        }
    }

    /// Returns the view for a touch, and adds the menu of links for the first touch or click that
    /// lands on one.
    ///
    /// UIKit collects the gesture recognizers of a touch after it finds the view, so the menu
    /// already opens for that touch.
    package override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let view = super.hitTest(point, with: event)
        if linkMenu == nil, view != nil, link(at: point) != nil {
            linkMenu = LinkMenu(on: self)
        }
        return view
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
    package func link(at point: CGPoint) -> PlacedLink? {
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

    /// Returns the link that the reader sees at a point, with the rectangles that its text covers
    /// in the visible part of the view, or `nil` if there is no link that can have a menu.
    func shownLink(at point: CGPoint) -> ShownLink? {
        guard let placed = link(at: point) else {
            return nil
        }
        return ShownLink(
            destination: placed.destination,
            frames: visibleFrames(of: areas(of: placed.link.frames, in: placed.unit))
        )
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
    private func replyDidChange(anchorShift: CGFloat, startsOver: Bool = false) {
        cachedElements = nil
        setNeedsLayout()
        selectionDidMove()
        let resets = reply?.resets ?? shownResets
        let startsOver =
            startsOver
            || (resets != shownResets && reply?.anchorOwner === self
                && reply?.lastResetRemovedTextAtAnchor == true)
        if resets != shownResets {
            forgetElements()
        }
        shownResets = resets
        let updateCount = reply?.updateCount ?? shownUpdateCount
        let isUpdate = updateCount != shownUpdateCount
        shownUpdateCount = updateCount
        if keepsVisibleContentInPlace, let scrollView, let readerPlace {
            readerPlace.changeDidArrive(
                in: scrollView,
                startsOver: startsOver,
                hasSelection: hasSelection(in: scrollView),
                isUpdate: isUpdate
            )
            if startsOver {
                readerPlace.stopMovingWithText(of: self)
            }
            if let cell = enclosingCell {
                readerPlace.notePlacesBeforeGrowth(in: cell)
            }
            pendingShift = (pendingShift ?? 0) + (isInCellWithoutRow ? 0 : anchorShift)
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
        let visible = latestVisibleRect(of: reply)
        let shown = includingAreaBeforeResize(visible)
        let heights = max(0, shown.minY)..<max(0, shown.maxY)
        guard reply.needsLayout(in: heights) else {
            return
        }
        if showsChangesWithStrips, !showsLatestLayoutInNextPass, let presentation,
            showsDrawnArea(of: presentation)
        {
            reply.holdHeight(presentation.height, for: self)
        }
        setAnchor(of: reply)
        reply.ensureLayout(
            in: heights,
            followsAnchor: onAnchorShift != nil || movesOffset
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
    /// strips, or whose scale changed since it drew, never waits. A view in the background waits
    /// only until the text near the visible area has its new width. iOS can change the appearance
    /// there to take a light and a dark picture of the app for the app switcher, and strips could
    /// be ready too late for them.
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
    /// The method asks the cache for the strips that are not ready, except in the background.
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
        return isInBackground(self) || requestLatestStrips() ? .ready : nil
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
        let shown = includingAreaBeforeResize(latestVisibleRect(of: reply))
        let heights = max(0, shown.minY)..<max(0, shown.maxY)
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
    /// without a view or a placeholder and no off-screen image without a view.
    ///
    /// If a scroll shows such a block or image while the view waits for strips, the wait ends, so
    /// that the next layout pass makes the placeholder or the view as it does without a wait.
    private func excludingBlocksWithoutViews(
        from area: CGRect,
        visible: CGRect,
        of reply: ReplyLayout
    ) -> CGRect {
        var top = area.minY
        var bottom = area.maxY
        let blocks = reply.customBlocks(in: area).filter {
            $0.isShown && customHosts[$0.id] == nil && placeholders[$0.id] == nil
        }
        let images = reply.images(in: area).filter { imageHosts[$0.id] == nil }
        for frame in blocks.map(\.frame) + images.map(\.frame) {
            if frame.maxY <= visible.minY {
                top = max(top, frame.maxY)
            } else if frame.minY >= visible.maxY {
                bottom = min(bottom, frame.minY)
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
        let area = includingAreaBeforeResize(latestVisibleRect(of: reply))
            .insetBy(dx: 0, dy: -StripCache.trailingDistance)
        let indices = Self.stripIndices(from: area.minY, to: area.maxY, of: reply)
        for (index, strip) in pendingStripLayers where !indices.contains(index) {
            strip.remove()
            pendingStripLayers[index] = nil
        }
        var isReady = true
        var colors = ResolvedColors(traits: traits)
        dropOutdatedStripPlans(of: reply, geometry: geometry)
        for index in indices {
            guard let plan = stripPlan(at: index, of: reply), !plan.isEmpty else {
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
                drawing: {
                    Self.stripDrawing(of: plan, width: width, scale: scale, colors: &colors)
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
    /// The part moves where ``performPendingScroll()`` will scroll if
    /// ``keepsVisibleContentInPlace`` is on, and it follows the text if ``onAnchorShift`` scrolls
    /// by the distance that the text moved. The content then has grown by the difference between
    /// the reply's latest height and the shown one.
    private func latestVisibleRect(of reply: ReplyLayout) -> CGRect {
        var visible = visibleRect()
        if movesOffset, let shift = pendingShift, let scrollView, let readerPlace {
            let target = readerPlace.target(
                in: scrollView,
                shift: shift,
                growth: reply.height - (presentation?.height ?? reply.height),
                hasSelection: hasSelection(in: scrollView)
            )
            visible.origin.y += target - scrollView.contentOffset.y
        } else if onAnchorShift != nil {
            visible.origin.y += anchorShiftDuringWait
        }
        return visible
    }

    /// Returns how far below the top of ``latestVisibleRect(of:)`` the reader's place lies.
    ///
    /// The distance is more than 0 only while the end of shorter content keeps the offset above
    /// the place. The anchor then stays on the text at the place, so that changes move the place
    /// with that text.
    private func readerPlaceBelowTop(of reply: ReplyLayout) -> CGFloat {
        guard movesOffset, let scrollView, let readerPlace else {
            return 0
        }
        return readerPlace.distanceBelowTarget(
            in: scrollView,
            shift: pendingShift ?? 0,
            growth: pendingShift == nil ? 0 : reply.height - (presentation?.height ?? reply.height),
            hasSelection: hasSelection(in: scrollView)
        )
    }

    /// Returns how showing ``reply`` in place of `oldReply` moves the reader's place.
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
        guard keepsVisibleContentInPlace, scrollView != nil else {
            return (0, false)
        }
        let place = latestVisibleRect(of: oldReply).minY + readerPlaceBelowTop(of: oldReply)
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

    /// The distance from the reader's place down to the reply, which is 0 if the place is in the
    /// reply, or `nil` if the reader saw none of the reply at the place or below it.
    ///
    /// A collection view hides the cells that it keeps for other rows, so a view in one of them has
    /// no distance.
    fileprivate var distanceBelowReaderPlace: CGFloat? {
        guard window != nil, let reply, reply.anchorOwner === self,
            reply.anchor < reply.height, reply.anchor > -reply.visibleHeight,
            !isInHiddenView
        else {
            return nil
        }
        return max(0, -reply.anchor)
    }

    /// Whether the view or a view that holds it is hidden.
    private var isInHiddenView: Bool {
        sequence(first: self as UIView, next: \.superview).contains(where: \.isHidden)
    }

    /// The distance from a content offset down to the first text of the reply before the rows on
    /// screen got other heights, or `nil` if the reader saw none of the reply there or below.
    ///
    /// Text that the reply got since its cell took its height does not count, because the reader has
    /// not seen it yet.
    fileprivate func distanceOfText(
        below offset: CGFloat,
        in scrollView: UIScrollView
    ) -> CGFloat? {
        guard window != nil, ownsAnchor, !isInHiddenView, !isInCellWithoutRow else {
            return nil
        }
        let top = topBeforeGrowth(in: scrollView)
        let bottom = top + bounds.height - growthBeforeCell
        guard offset < bottom, top < offset + scrollView.bounds.height else {
            return nil
        }
        return max(0, top - offset)
    }

    /// Whether the reply's anchor is the one that this view set, and not that of another view that
    /// shows the same reply.
    fileprivate var ownsAnchor: Bool {
        reply?.anchorOwner === self
    }

    /// Sets the reply's anchor to the text that was at a content offset before the rows on screen got
    /// other heights.
    fileprivate func setAnchor(toOffset offset: CGFloat, in scrollView: UIScrollView) {
        let shift = (pendingShift ?? 0) + distanceScrolledBeforeCell
        reply?.anchor = offset - topBeforeGrowth(in: scrollView) + shift
    }

    /// The top of the view in the content of a scroll view before its cell got content of another
    /// height.
    private func topBeforeGrowth(in scrollView: UIScrollView) -> CGFloat {
        convert(CGPoint.zero, to: scrollView).y - moveInCell
    }

    /// The content offset at which the reply is where it was when the view last set its anchor.
    ///
    /// The scroll that the view still has to make is not part of the offset.
    fileprivate func offsetOfReaderPlace(in scrollView: UIScrollView) -> CGFloat {
        let place = (reply?.anchor ?? 0) - (pendingShift ?? 0)
        return convert(CGPoint(x: 0, y: place), to: scrollView).y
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
            placeBeforeGrowth = nil
        }
        scrollView = enclosing
        updateReaderPlace()
        contentSizeObservation = enclosing?.observe(\.contentSize, options: [.prior]) {
            [weak self] scrollView, change in
            let isPrior = change.isPrior
            MainActor.assumeIsolated {
                if isPrior {
                    self?.readerPlace?.takeUnobservedScroll(in: scrollView)
                    self?.endGrowthOfCell()
                }
                self?.readerPlace?.contentSizeChanges(in: scrollView, isPrior: isPrior)
                if !isPrior, let self {
                    self.readerPlace?.awaitsContentSize = false
                    if self.pendingShift != nil || self.readerPlace?.movesWithText(of: self) == true
                    {
                        self.setNeedsLayout()
                    }
                }
            }
        }
        offsetObservation = enclosing?.observe(\.contentOffset, options: [.old, .new]) {
            [weak self] scrollView, change in
            let moves = change.oldValue?.y != change.newValue?.y
            MainActor.assumeIsolated {
                guard let self else {
                    return
                }
                if moves {
                    self.readerPlace?.offsetDidMove(in: scrollView)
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

    /// Joins the reader's place of the enclosing scroll view if ``keepsVisibleContentInPlace`` is
    /// on, and leaves the place that the view shared before.
    private func updateReaderPlace() {
        readerPlace?.remove(self)
        guard keepsVisibleContentInPlace, let scrollView else {
            readerPlace = nil
            return
        }
        let place = ReaderPlace.shared(by: scrollView)
        place.add(self, in: scrollView)
        readerPlace = place
    }

    /// Returns the visible part of the view, or the whole view when no scroll view encloses it.
    private func visibleRect() -> CGRect {
        guard let scrollView else {
            return bounds
        }
        return scrollView.convert(scrollView.bounds, to: self)
    }

    /// Returns the part of the view that the reader sees, which is larger than the visible part
    /// while an animation makes the scroll view smaller.
    ///
    /// The scroll view has its final size as soon as the animation starts, for example when the
    /// keyboard opens. The reader still sees as much as before, until the animation covers it. If
    /// the scroll view scrolls at the same time, that begins with the part that was visible before.
    /// An earlier part that is not next to the new one does not count, because the view would have
    /// to draw everything between them.
    private func shownRect() -> CGRect {
        includingAreaBeforeResize(visibleRect())
    }

    /// Returns a visible part of the view with what the reader still sees around it, as
    /// ``shownRect()`` describes.
    private func includingAreaBeforeResize(_ visible: CGRect) -> CGRect {
        guard let areaBeforeResize else {
            return visible
        }
        var shown = visible
        shown.size.height = max(shown.height, areaBeforeResize.height)
        let near = shown.insetBy(dx: 0, dy: -shown.height / 2)
        return areaBeforeResize.intersects(near) ? shown.union(areaBeforeResize) : shown
    }

    /// Keeps the visible part from before an animation that resizes the scroll view, and drops it
    /// once the animation has ended.
    ///
    /// An animation can take over from another one, as when the keyboard closes and opens again at
    /// once. The larger of the two parts then counts.
    private func updateAreaBeforeResize() {
        guard isScrollViewResizedByAnimation, let latestPassArea else {
            areaBeforeResize = nil
            return
        }
        if latestPassArea.height >= areaBeforeResize?.height ?? 0 {
            areaBeforeResize = latestPassArea
        }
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
    /// anchor, because the reply's other heights belong to that layout. It sets nothing between a
    /// new width of a collection view and the next layout pass, because the anchor is then the only
    /// record of the text at the reader's place. The anchor also stays while the place moves with
    /// that text.
    private func updateAnchor() {
        guard let reply, window != nil else {
            return
        }
        if let scrollView, readerPlace?.isAtOtherWidth(than: scrollView) == true {
            return
        }
        setAnchor(of: reply)
        guard stripWaitStart == nil else {
            return
        }
        let visible = visibleRect()
        reply.visibleHeight = visible.height
        reply.scrollEndArea = scrollEndArea(of: reply)
    }

    /// Sets the reply's anchor to the text at the reader's place, unless the place moves with that text
    /// or the view has only moved in its cell since it last set the anchor.
    ///
    /// A cell with a hosting configuration centers content that is taller than the cell. If the app
    /// adds a row of buttons below the reply, the view therefore moves up until the cell takes its
    /// height in the same layout pass (iOS 26.5 and 27.2 simulators, 2026-12-25). The reader never
    /// sees that, so the text from before the move is still at the place.
    private func setAnchor(of reply: ReplyLayout) {
        let isOwner = reply.anchorOwner === self
        reply.anchorOwner = self
        guard readerPlace?.movesWithText(of: self) != true else {
            positionAtAnchor = nil
            return
        }
        let position = positionInCell
        if isOwner, let position, let positionAtAnchor,
            position.differsOnlyInTop(from: positionAtAnchor)
        {
            return
        }
        positionAtAnchor = position
        reply.anchor = latestVisibleRect(of: reply).minY + readerPlaceBelowTop(of: reply)
    }

    /// Where a view is in a cell of a collection view, and the offset of the collection view.
    private struct PositionInCell {
        weak var cell: UIView?
        let cellHeight: CGFloat
        let top: CGFloat
        let offset: CGFloat

        /// Returns whether the view has moved in its cell, but the cell still has its height and the
        /// collection view its offset.
        func differsOnlyInTop(from other: PositionInCell) -> Bool {
            cell === other.cell && cellHeight == other.cellHeight && offset == other.offset
                && top != other.top
        }
    }

    /// Where the view is in its cell, or `nil` if no cell of a collection view holds it.
    private var positionInCell: PositionInCell? {
        guard let list = scrollView as? UICollectionView, let cell = enclosingCell else {
            return nil
        }
        return PositionInCell(
            cell: cell,
            cellHeight: cell.bounds.height,
            top: convert(CGPoint.zero, to: cell).y,
            offset: list.contentOffset.y
        )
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
        let visible = shownRect()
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
            if fadesNewContent, reply.height == 0, !reply.isComplete {
                fades = FadeSchedule(shownEnd: 0)
                fadesVersion = (reply.revision, reply.resets)
            }
            return
        }
        updateFades(of: reply, in: area)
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
        updateImages(in: area, visible: visible, of: reply, scale: scale)
        placeCards(in: area, of: reply, scale: scale)
        updateCardScrolls()
        let stripsDraw = updateStrips(visible: visible, of: reply, scale: scale)
        if stripsDraw {
            fadeStrips(in: area, of: reply, scale: scale)
        }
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
            var fadingAreas: [FadeArea]?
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
                        if part.run != nil, !stripsDraw || !isInStrips {
                            fadingAreas =
                                fadingAreas ?? self.fadingAreas(of: unit, in: reply, near: area)
                            if let fadingAreas {
                                tile.fadeIn(fadingAreas)
                            }
                        }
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

    /// Finds the content that the reply gained since the last pass, and schedules its fade.
    ///
    /// The first pass that shows the reply only notes where its text ends, because nothing in it is
    /// new to the reader. Blocks that arrive further than half a screen from the visible area do not
    /// fade in either. A row that joins a table fades in as one piece, and so does a card that the
    /// view did not show before. The text of a block that waits for its layout stays new when a view
    /// of the app below it shows first.
    ///
    /// - Parameters:
    ///   - reply: The reply that the view shows.
    ///   - area: The part of the reply that the view draws.
    private func updateFades(of reply: ReplyLayout, in area: CGRect) {
        guard fadesNewContent else {
            return
        }
        let isReplaced =
            fadesVersion.resets != reply.resets || (fades?.shownEnd == 0 && reply.isComplete)
        if isReplaced {
            removeFades()
        }
        guard var schedule = fades else {
            fades = FadeSchedule(shownEnd: shownEnd(of: reply, in: area))
            sourcedTexts = [:]
            fadesVersion = (reply.revision, reply.resets)
            return
        }
        guard fadesVersion.revision != reply.revision else {
            return
        }
        fadesVersion = (reply.revision, reply.resets)
        let shownEnd = schedule.shownEnd
        let waitingStart = reply.firstWaitingOffset(in: area.minY..<area.maxY)
        var end = shownEnd
        var words: [Int] = []
        for unit in reply.units(drawingIn: area) {
            guard let root = reply.shownUnit(unit.id)?.unit.block.records.first,
                root.end > shownEnd
            else {
                continue
            }
            guard unit.layout.textLength <= FadeSchedule.longestText else {
                end = max(end, Int(root.end))
                continue
            }
            guard let text = sourcedText(of: unit, in: reply) else {
                continue
            }
            let start = Int(root.start)
            end = max(end, text.sourceEnd ?? start + 1)
            if let card = unit.card, cardViews[card]?.drawsCard == false {
                continue
            }
            if let card = unit.card, cardViews[card] == nil,
                let cardStart = reply.sourceRange(ofBlock: card.block)?.lowerBound,
                cardStart >= shownEnd
            {
                words.append(cardStart)
            } else if start >= shownEnd {
                let isRow = unit.layout is TableRowLayout
                words.append(start)
                words += isRow ? [] : text.wordStarts(from: shownEnd).dropFirst()
            } else {
                words += text.wordStarts(from: shownEnd)
            }
        }
        var wordsEnd = end
        for block in reply.customBlocks(in: area) where block.isShown {
            guard let source = reply.sourceRange(ofBlock: block.id) else {
                continue
            }
            if source.lowerBound >= shownEnd, customHosts[block.id] == nil {
                words.append(source.lowerBound)
            }
            wordsEnd = max(wordsEnd, source.upperBound)
            if source.lowerBound < waitingStart ?? .max {
                end = max(end, source.upperBound)
            }
        }
        if waitingStart == nil, area.maxY < reply.height {
            end = max(end, reply.sourceEnd)
        }
        words.sort()
        let distinct = words.indices.filter { $0 == 0 || words[$0] != words[$0 - 1] }
        schedule.add(distinct.map { words[$0] }, through: wordsEnd, at: currentTime())
        schedule.show(through: end)
        fades = schedule
        removeEndedFades()
        waitForFadeEnd()
    }

    /// Returns the offset in the source up to which the view shows the reply when it first shows
    /// it.
    ///
    /// Blocks that wait for their first layout count, because the reply had them before the view
    /// showed it. Text at the end that the parser holds back does not.
    private func shownEnd(of reply: ReplyLayout, in area: CGRect) -> Int {
        guard !reply.isComplete, area.maxY >= reply.height,
            reply.firstWaitingOffset(in: area.minY..<area.maxY) == nil,
            let last = reply.lastUnit, last.layout.textLength <= FadeSchedule.longestText,
            let text = sourcedText(of: last, in: reply),
            let block = reply.sourceRange(ofBlock: last.id.block),
            block.upperBound == reply.sourceEnd
        else {
            return reply.sourceEnd
        }
        return text.sourceEnd ?? block.lowerBound
    }

    /// Returns the text of a unit with its places in the source, or `nil` while a new style waits
    /// for the layout.
    private func sourcedText(of unit: PlacedUnit, in reply: ReplyLayout) -> SourcedText? {
        if let known = sourcedTexts[unit.id], known.layout === unit.layout {
            return known.text
        }
        guard let (shown, ranges) = reply.locatedRecords(of: unit),
            let root = shown.block.records.first
        else {
            return nil
        }
        let text = SourcedText(unit.layout.text, of: shown, ranges: ranges)
        sourcedTexts[unit.id] = LocatedText(
            layout: unit.layout,
            text: text,
            source: Int(root.start)..<Int(max(root.start, root.end))
        )
        return text
    }

    /// Removes the masks once the last word has faded in, however many updates come until then.
    ///
    /// The timer is only ever added to the main run loop, so it fires on the main actor.
    private func waitForFadeEnd() {
        let now = currentTime()
        guard fadeEndTimer == nil, let end = fades?.end, end > now else {
            return
        }
        let timer = Timer(timeInterval: end - now, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.fadeEndTimer = nil
                self?.removeEndedFades()
                self?.waitForFadeEnd()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        fadeEndTimer = timer
    }

    /// Removes the masks of the layers whose content has faded in.
    ///
    /// A layer with a mask draws off screen first, so masks that stay would slow a scroll down.
    private func removeEndedFades() {
        let now = currentTime()
        for tile in tiles.values {
            tile.removeEndedFade(at: now)
        }
        sourcedTexts = sourcedTexts.filter { id, located in
            fades?.isFading(located.source, now: now) ?? false
                && reply?.unit(id)?.layout === located.layout
        }
        guard fades?.end.map({ $0 <= now }) ?? true else {
            return
        }
        for strip in stripLayers.values where strip.mask != nil {
            strip.fadeIn([], scale: 1)
        }
    }

    /// Shows everything that still fades in, and forgets what the view has shown.
    private func removeFades() {
        fades = nil
        sourcedTexts = [:]
        for tile in tiles.values {
            tile.removeFade()
        }
        for card in cardViews.values {
            card.fadeStart = nil
        }
        let views = imageHosts.values.map(\.view) + customHosts.values.map(\.view)
        let boxes = Array(backgrounds.values) + Array(placeholders.values)
        for layer in views.map(\.layer) + boxes {
            layer.fadeIn(from: nil)
        }
        for strip in stripLayers.values {
            strip.fadeIn([], scale: 1)
        }
    }

    /// Returns when the text at an offset in the source starts to fade in, or `nil` when it shows
    /// already.
    private func fadeStart(at offset: Int) -> CFTimeInterval? {
        fades?.start(at: offset, now: currentTime())
    }

    /// Returns when a block that the view starts to show fades in, or `nil` when it appears at
    /// once.
    private func fadeStart(ofBlock id: UInt64) -> CFTimeInterval? {
        guard fades?.end != nil, let start = reply?.sourceRange(ofBlock: id)?.lowerBound else {
            return nil
        }
        return fadeStart(at: start)
    }

    /// Returns the areas of a unit that fade in, in the coordinates of the unit.
    ///
    /// The areas cover the lines of every tile that reaches into the drawn part of the reply.
    ///
    /// A unit that is new fades in with its first word, except for the words that start later. What
    /// starts with the unit's card fades in with the card, so it gives no area.
    ///
    /// - Returns: `nil` while a new style waits for the layout, which then shows what it showed
    ///   before.
    private func fadingAreas(
        of unit: PlacedUnit,
        in reply: ReplyLayout,
        near area: CGRect
    ) -> [FadeArea]? {
        guard let fades, unit.layout.textLength <= FadeSchedule.longestText,
            let root = reply.shownUnit(unit.id)?.unit.block.records.first,
            fades.isFading(Int(root.start)..<Int(max(root.start, root.end)), now: currentTime())
        else {
            return []
        }
        guard let text = sourcedText(of: unit, in: reply) else {
            return nil
        }
        var ranges = fades.fadingRanges(in: text, now: currentTime())
        var unitStart = fadeStart(at: Int(root.start))
        if let card = unit.card, let start = cardViews[card]?.fadeStart {
            ranges.removeAll { $0.start == start }
            unitStart = unitStart == start ? nil : unitStart
        }
        let heights = area.insetBy(dx: 0, dy: -ReplyLayout.maximumTileHeight)
        return FadeArea.areas(
            of: ranges,
            unitStart: unitStart,
            in: unit.layout,
            lines: unit.layout.lineIndices(
                drawingIn: heights.minY..<heights.maxY,
                placedAt: unit.top
            ),
            text: text
        )
    }

    /// Fades in the text that strips draw.
    ///
    /// A strip also draws the background of a card, which an area would hide. Text that joins a card
    /// therefore appears at once, and only a new card fades in, as a whole.
    private func fadeStrips(in area: CGRect, of reply: ReplyLayout, scale: CGFloat) {
        let now = currentTime()
        guard let end = fades?.end, end > now else {
            return
        }
        var areas: [FadeArea] = []
        for card in cardViews.values {
            if let start = card.fadeStart, FadeSchedule.isRunning(start, at: now) {
                areas.append(FadeArea(frame: card.frame, start: start))
            }
        }
        for unit in reply.units(drawingIn: area) where unit.card == nil {
            let extent = unit.verticalExtent
            let box = CGRect(
                x: -StripRenderer.horizontalMargin,
                y: extent.lowerBound,
                width: bounds.width + 2 * StripRenderer.horizontalMargin,
                height: extent.upperBound - extent.lowerBound
            )
            areas += (fadingAreas(of: unit, in: reply, near: area) ?? []).map { area in
                FadeArea(
                    frame: area.frame.offsetBy(dx: 0, dy: unit.top).intersection(box),
                    start: area.start
                )
            }
        }
        for strip in stripLayers.values {
            let origin = strip.frame.origin
            strip.fadeIn(
                areas.map {
                    FadeArea(
                        frame: $0.frame.offsetBy(dx: -origin.x, dy: -origin.y),
                        start: $0.start
                    )
                },
                scale: scale
            )
        }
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
                - ReplyLayout.lineReach,
            width: bounds.width,
            height: CGFloat(indices.count) * StripCache.stripHeight + 2 * ReplyLayout.lineReach
        )
        cardsKeepingTiles = Self.cardsKeepingTiles(
            in: reach,
            of: reply,
            scale: scale,
            traits: traitCollection
        )
        var plans: [(index: Int, plan: StripPlan)] = []
        dropOutdatedStripPlans(of: reply, geometry: geometry)
        for index in stripPlans.keys where !indices.contains(index) {
            stripPlans[index] = nil
        }
        for index in Self.visibleFirst(indices, visible: visibleIndices) {
            guard let plan = stripPlan(at: index, of: reply), !plan.isEmpty else {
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
        var colors = ResolvedColors(traits: traitCollection)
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
                    requestStrip(
                        key,
                        of: reply,
                        plan: plan,
                        at: index,
                        scale: scale,
                        colors: &colors
                    )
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
            requestStrip(key, of: reply, plan: plan, at: index, scale: scale, colors: &colors)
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
    ///   - colors: The colors that the strips of the same pass share.
    private func requestStrip(
        _ key: StripKey,
        of reply: ReplyLayout,
        plan: StripPlan,
        at index: Int,
        scale: CGFloat,
        colors: inout ResolvedColors
    ) {
        let width = bounds.width
        let geometry = stripGeometry
        StripCache.shared.request(
            key,
            of: reply,
            signature: plan.signature,
            drawing: {
                Self.stripDrawing(of: plan, width: width, scale: scale, colors: &colors)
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
        stripPlans.removeAll()
        stripPlanInputs = nil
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
        var colors = ResolvedColors(traits: traits)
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
                drawing: { stripDrawing(of: plan, width: width, scale: scale, colors: &colors) }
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

    /// Returns whether the reply still shows every unit that a strip draws, on a card or not, in
    /// the current style.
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
        var units: [(unit: PlacedUnit, lines: RangeSet<Int>, offset: CGFloat)]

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
        var units: [(unit: PlacedUnit, lines: RangeSet<Int>, offset: CGFloat)]
    }

    /// What strips draw of the cards, beyond what the reply's layout gives.
    private struct CardDrawing: Equatable {
        /// The offsets at which strips draw the content of each card, by the ids of the cards, or
        /// none for an unscrolled card.
        var cardOffsets: [CardID: CGFloat] = [:]

        /// The cards that strips leave out whole, because tiles draw them.
        var cardsKeepingTiles: Set<CardID> = []
    }

    /// Everything that the plan of a strip depends on, apart from the strip's index.
    private struct StripPlanInputs: Equatable {
        /// The reply, the view's width and its appearance.
        var geometry: StripKey

        /// The reply's ``ReplyLayout/revision``, which grows with every change of its layout except
        /// a new width.
        var revision: UInt64

        /// The reply's ``ReplyLayout/width``, which sets the frames of its cards at once, before
        /// the text is laid out again.
        var replyWidth: CGFloat

        /// What the strips draw of the cards.
        var cards: CardDrawing
    }

    /// Drops the plans in ``stripPlans`` if the reply's layout, the view or its cards changed since
    /// the view made them.
    private func dropOutdatedStripPlans(of reply: ReplyLayout, geometry: StripKey) {
        let inputs = StripPlanInputs(
            geometry: geometry,
            revision: reply.revision,
            replyWidth: reply.width,
            cards: cardDrawing
        )
        guard inputs != stripPlanInputs else {
            return
        }
        stripPlans.removeAll(keepingCapacity: true)
        stripPlanInputs = inputs
    }

    /// Returns what a strip of the reply's latest layout draws, or `nil` past the reply's end.
    ///
    /// Every frame of a scroll and every strip that finishes asks for the plans again. The view
    /// therefore keeps the plan of a strip near the visible area until an input changes. Call
    /// ``dropOutdatedStripPlans(of:geometry:)`` first.
    private func stripPlan(at index: Int, of reply: ReplyLayout) -> StripPlan? {
        guard let inputs = stripPlanInputs else {
            return nil
        }
        if let plan = stripPlans[index] {
            return plan
        }
        let plan = Self.stripPlan(
            of: reply,
            index: index,
            width: inputs.geometry.width,
            scale: inputs.geometry.scale,
            traits: traitCollection,
            cards: inputs.cards
        )
        stripPlans.updateValue(plan, forKey: index)
        return plan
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
        let reach = ReplyLayout.lineReach
        let area = CGRect(x: 0, y: start - reach, width: width, height: height + 2 * reach)
        var units: [(unit: PlacedUnit, lines: RangeSet<Int>, offset: CGFloat)] = []
        var cardUnits: [CardID: [(unit: PlacedUnit, lines: RangeSet<Int>, offset: CGFloat)]] = [:]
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
            _ units: [(unit: PlacedUnit, lines: RangeSet<Int>, offset: CGFloat)]
        ) -> [StripUnit] {
            units.map { unit, lines, offset in
                let first = lines.ranges.first?.lowerBound ?? 0
                let run = first..<(lines.ranges.last?.upperBound ?? first)
                return StripUnit(
                    serial: unit.serial,
                    top: offset,
                    heights: offset + unit.layout.top(ofLines: run)..<offset
                        + unit.layout.bottom(ofLines: run)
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

    /// Returns what a strip draws.
    private static func stripDrawing(
        of plan: StripPlan,
        width: CGFloat,
        scale: CGFloat,
        colors: inout ResolvedColors
    ) -> StripDrawing {
        let height = plan.signature.height
        func placed(
            _ units: [(unit: PlacedUnit, lines: RangeSet<Int>, offset: CGFloat)]
        ) -> [StripDrawing.Unit] {
            units.map { unit, lines, offset in
                StripDrawing.Unit(
                    lines: lines,
                    of: unit.layout,
                    top: offset
                )
            }
        }
        return StripDrawing(
            units: placed(plan.units),
            cards: plan.cards.map { card in
                StripDrawing.Card(
                    frame: card.frame,
                    contentArea: card.contentArea,
                    maskKey: cardMaskKey(of: card.block, frame: card.frame, scale: scale),
                    background: card.block.background?.color ?? .clear,
                    border: card.block.background?.borderColor ?? .clear,
                    contentOffset: card.contentOffset,
                    units: placed(card.units)
                )
            },
            width: width,
            height: height,
            scale: scale,
            colors: &colors
        )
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

    /// Returns what the mask with the coverage of a card's background, content and border at a
    /// frame is drawn for.
    private static func cardMaskKey(
        of block: PlacedCard,
        frame: CGRect,
        scale: CGFloat
    ) -> CardMask.Key {
        let background = block.background
        return CardMask.key(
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
    /// glyph is too large for the atlas, so the strips of the other units stay.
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
        return unit.layout.largestGlyphInk.fitsAtlas(atScale: scale)
    }

    /// Returns whether strips draw a unit of a card's content.
    ///
    /// They draw it if its layout's runs hold all that it draws and the glyph atlas holds the
    /// bitmaps of its glyphs at the view's scale, as for any other unit. The card clips the
    /// content, so its ink may reach past the view's sides.
    private static func isCardUnitDrawnByStrips(_ unit: PlacedUnit, scale: CGFloat) -> Bool {
        unit.layout.isDrawableFromRuns
            && unit.layout.largestGlyphInk.fitsAtlas(atScale: scale)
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
            heights[block.id] = block.heightAhead ?? blockHost.height(at: block.frame.width)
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
                height = block.heightAhead ?? blockHost.height(at: block.frame.width)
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

    /// Shows the views of the images near the visible area over their boxes and drops the others.
    ///
    /// The pass makes the views of all images on screen that lack one, so that an image whose
    /// content is at hand, such as in a cache of the app, never shows an empty box first. The views
    /// of the other images wait for the ``spareTimeQueue``.
    private func updateImages(
        in area: CGRect,
        visible: CGRect,
        of reply: ReplyLayout,
        scale: CGFloat
    ) {
        let images = reply.images(in: area)
        guard !images.isEmpty || !imageHosts.isEmpty else {
            return
        }
        for id in Set(imageHosts.keys).subtracting(images.map(\.id)) {
            removeImageHost(of: id)
        }
        for image in images {
            guard let host = imageHosts[image.id] ?? makeImageHost(for: image, in: visible) else {
                hasWaitingImages = true
                spareTimeQueue.add(self)
                continue
            }
            host.show(image)
            let frame = Self.frame(of: image, in: reply, scale: scale)
            UIView.performWithoutAnimation {
                host.view.isHidden = false
                if host.view.frame != frame {
                    host.view.frame = frame
                }
                host.view.layoutIfNeeded()
            }
        }
    }

    /// Returns the frame of an image's view, whose size stays the same wherever the image moves.
    private static func frame(
        of image: PlacedImage,
        in reply: ReplyLayout,
        scale: CGFloat
    ) -> CGRect {
        CGRect(
            x: round(image.frame.minX, scale: scale),
            y: pixelAligned(image.frame.minY, in: reply, scale: scale),
            width: round(image.frame.width, scale: scale),
            height: round(image.frame.height, scale: scale)
        )
    }

    /// Makes the view of an image that the reader sees, or returns `nil` for any other image.
    private func makeImageHost(for image: PlacedImage, in visible: CGRect) -> ImageHost? {
        Self.isOnScreen(image.frame, in: visible) ? makeImageHost(for: image) : nil
    }

    private func makeImageHost(for image: PlacedImage) -> ImageHost {
        let host = ImageHost(image, environment: rendererEnvironment)
        if let start = fadeStart(at: SourcedText.imageStart(at: Int(image.id))) {
            host.view.layer.fadeIn(from: start)
        }
        addHidden(host.view, of: host.controller)
        imageHosts[image.id] = host
        return host
    }

    private func removeImageHost(of id: UInt32) {
        guard let host = imageHosts.removeValue(forKey: id) else {
            return
        }
        remove(host.view, of: host.controller)
    }

    /// The hosting controllers of the SwiftUI views that renderers draw.
    private var hostingControllers: [UIViewController] {
        customHosts.values.compactMap(\.controller) + imageHosts.values.map(\.controller)
    }

    /// The view controller whose view holds this view.
    var nearestController: UIViewController? {
        sequence(first: self as UIResponder, next: \.next).lazy
            .compactMap { $0 as? UIViewController }.first
    }

    /// The view controller that holds this view, or `nil` if none can be a parent.
    ///
    /// A navigation, tab bar or split view controller shows each child as a page, so a view that sits
    /// directly in one, such as a title in a navigation bar, has no parent to offer.
    private var pageController: UIViewController? {
        let nearest = nearestController
        if nearest is UINavigationController || nearest is UITabBarController
            || nearest is UISplitViewController
        {
            return nil
        }
        return nearest
    }

    /// Moves the hosting controllers of the renderers' views to a parent.
    ///
    /// Each layout pass calls this as well, because UIKit does not tell a view that a view around it
    /// moved to another page of the same window.
    ///
    /// - Parameter parent: The new parent, or `nil` to leave the controllers without one.
    private func setParentOfHostingControllers(_ parent: UIViewController?) {
        for controller in hostingControllers where controller.parent !== parent {
            if let parent {
                parent.addChild(controller)
                controller.didMove(toParent: parent)
            } else {
                controller.willMove(toParent: nil)
                controller.removeFromParent()
            }
        }
    }

    /// Adds the view of a renderer to the container and hides it until its place is known.
    ///
    /// UIKit supports a sheet or a cover only from a controller in the hierarchy of the page, so
    /// ``pageController`` becomes the parent while this view is in a window.
    ///
    /// - Parameters:
    ///   - view: The view to add.
    ///   - controller: The hosting controller of a SwiftUI view, or `nil` for a UIKit view.
    private func addHidden(_ view: UIView, of controller: UIViewController?) {
        view.isHidden = true
        if let controller, window != nil, let parent = pageController {
            parent.addChild(controller)
            cardContainer.addSubview(view)
            controller.didMove(toParent: parent)
        } else {
            cardContainer.addSubview(view)
        }
        cachedElements = nil
    }

    private func remove(_ view: UIView, of controller: UIViewController?) {
        controller?.willMove(toParent: nil)
        view.removeFromSuperview()
        controller?.removeFromParent()
        cachedElements = nil
    }

    /// Makes the view of the nearest image that waits for one and lays it out hidden.
    ///
    /// - Returns: `false` if no image waits.
    private func makeNextImageHost() -> Bool {
        guard let reply, window != nil else {
            return false
        }
        let visible = visibleRect()
        let area = nearArea(of: visible, in: reply)
        guard !area.isNull, !area.isEmpty,
            let image = reply.images(in: area).filter({ imageHosts[$0.id] == nil }).min(by: {
                Self.distance(of: $0.frame, from: visible)
                    < Self.distance(of: $1.frame, from: visible)
            })
        else {
            return false
        }
        let scale = max(1, traitCollection.displayScale)
        makeImageHost(for: image).layout(at: Self.frame(of: image, in: reply, scale: scale).size)
        setNeedsLayout()
        return true
    }

    /// Shows the card box of a built-in code block in place of a view that is not made yet.
    private func showPlaceholder(_ card: BlockBackground, of id: UInt64, in frame: CGRect) {
        let box: BackgroundLayer
        if let existing = placeholders[id] {
            box = existing
        } else {
            box = BackgroundLayer()
            box.fadeIn(from: fadeStart(ofBlock: id))
            backgroundContainer.addSublayer(box)
            placeholders[id] = box
        }
        let card = card.limitingCornerRadius(to: frame.size)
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
        for host in imageHosts.values {
            host.setEnvironment(rendererEnvironment)
        }
    }

    /// Returns whether a selection can start at a point.
    ///
    /// A selection cannot start on a view that a renderer of the app draws, because that view
    /// has no text. A selection that started in the text can still grow over such a view. A long
    /// press on a link opens the link's menu instead, unless the link has none.
    package func interactionShouldBegin(
        _ interaction: UITextInteraction,
        at point: CGPoint
    ) -> Bool {
        guard shownLink(at: point) == nil else {
            return false
        }
        let views = customHosts.values.map(\.view) + imageHosts.values.map(\.view)
        return !views.contains { view in
            !view.isHidden && view.convert(view.bounds, to: self).contains(point)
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
        if let start = fadeStart(ofBlock: block.id) {
            host.view.layer.fadeIn(from: start)
        }
        addHidden(host.view, of: host.controller)
        customHosts[block.id] = host
        return host
    }

    private func removeHost(of id: UInt64) {
        guard let host = customHosts.removeValue(forKey: id) else {
            return
        }
        remove(host.view, of: host.controller)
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
                let offset = card.configure(
                    placed,
                    frame: frame,
                    contentOffset: cardOffsets[placed.id] ?? 0,
                    traits: traitCollection
                )
                if offset != cardOffsets[placed.id] ?? 0 {
                    cardOffsets[placed.id] = offset
                }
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
        card.fadeStart =
            id.formulaPiece.map { fadeStart(at: $0.formula) }
            ?? fadeStart(ofBlock: id.block)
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
            if isInStrips, hasMoved != nil {
                card.fadeStart = nil
            }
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
        var needed: Set<PlacedBackground.ID> = []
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
                box.fadeIn(from: fadeStart(ofBlock: placed.id.block))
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
        removeFades()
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
        for id in imageHosts.keys {
            removeImageHost(of: id)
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

    /// The units as VoiceOver elements, each followed by the elements of its links, and a container
    /// for each table.
    ///
    /// Each heading and each item of a list in a unit has an element, and so has each formula and
    /// each run of text between two of them. The elements stay while the reply has the unit, so
    /// that VoiceOver keeps its place while text streams in. The number of an item whose text turns
    /// into a table keeps the element of the item. An image that a renderer draws is part of the
    /// text around it, as its alternative text, and has an element of its own after the links of
    /// the unit, so that VoiceOver reaches a button in the renderer's view.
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

    /// Lets go of the elements, because the view shows another text whose blocks can have the same
    /// ids.
    private func forgetElements() {
        spokenUnits = [:]
        codeHeaders = [:]
        tableElements = [:]
        taskWords = nil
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
        var words = Self.openingWords(of: units)
        var knownUnits = self.spokenUnits
        var spokenUnits: [ReplyUnitID: SpokenUnit] = [:]
        var tableElements: [CardID: TableElement] = [:]
        var hasTasks = false
        for (index, unit) in units.enumerated() {
            let startsCard = unit.card != lastCard
            lastCard = unit.card
            if let id = unit.card, unit.layout is TableRowLayout {
                if startsCard {
                    appendCustomBlocks(above: unit.top)
                    let end = units[index...].firstIndex { $0.card != id } ?? units.endIndex
                    let rows = units[index..<end]
                    let known = self.tableElements[id].flatMap { $0.holds(unit) ? $0 : nil }
                    let table = known ?? TableElement(surface: self)
                    table.update(
                        rows: rows,
                        rowCount: reply.unitCount(ofBlock: id.block),
                        words: words
                    )
                    tableElements[id] = table
                    elements.append(table)
                }
                continue
            }
            appendCustomBlocks(above: unit.top)
            if let id = unit.card, startsCard, let card = cards[id] {
                elements.append(contentsOf: makeHeaderElements(of: card))
            }
            guard !unit.isMarker || Self.isRead(marker: unit.layout) else {
                continue
            }
            if unit.isMarker, knownUnits[unit.id] == nil, index > 0 {
                let above = units[index - 1].id
                knownUnits[unit.id] =
                    knownUnits[above.next]
                    ?? spokenUnits[above].map { SpokenUnit(unit, in: self, splitFrom: $0) }
            }
            let spoken = knownUnits[unit.id] ?? SpokenUnit(unit, in: self)
            spoken.update(unit, in: self)
            spokenUnits[unit.id] = spoken
            if unit.card == nil || spoken.hasFormulas {
                words = spoken.ownWords ?? words
                spoken.words = words
            }
            hasTasks = hasTasks || spoken.hasTasks
            elements += spoken.elements(of: unit, in: self, frame: accessibilityFrame(of: unit))
            elements += unit.layout.images.compactMap { image in
                spoken.isInLink(image)
                    ? nil : imageElement(for: PlacedImage(image, unitTop: unit.top))
            }
        }
        self.spokenUnits = spokenUnits
        self.tableElements = tableElements
        taskWords =
            hasTasks
            ? Self.firstWords(of: units.lazy.filter { $0.card == nil })
                ?? Self.openingWords(of: units) : nil
        codeHeaders = codeHeaders.filter { cards[$0.key] != nil }
        appendCustomBlocks(above: .infinity)
        return elements
    }

    /// Returns the words that tell the language of a formula with no words above it, or `nil` for a
    /// reply without words.
    ///
    /// They are the first words outside code and tables. In a reply without such words, they are
    /// those of its first 32 table rows together, because one row often has too few of them to tell
    /// a language. The limit keeps an update of a long table of numbers fast.
    private static func openingWords(of units: [PlacedUnit]) -> SpokenUnit.Words? {
        let text = units.lazy.filter { $0.card == nil }.compactMap(words(of:)).first
        if let text {
            return text
        }
        return firstWords(of: units.lazy.filter { $0.layout is TableRowLayout })
    }

    /// Returns the words of the first 32 units together, or `nil` if they have no words.
    private static func firstWords(of units: some Sequence<PlacedUnit>) -> SpokenUnit.Words? {
        let words = units.prefix(32).compactMap(words(of:))
        guard !words.isEmpty else {
            return nil
        }
        return SpokenUnit.Words(
            serials: words.flatMap(\.serials),
            text: words.map(\.text).joined(separator: "\n")
        )
    }

    /// Returns what VoiceOver says after the text of a task.
    ///
    /// All the tasks of a reply have one language, which its first words tell together, because a
    /// task of one word has too few of them.
    func state(ofTaskThatIsDone isDone: Bool) -> String {
        let language = taskLanguage ?? FormulaAccessibility.Language(of: taskWords?.text ?? "")
        taskLanguage = language
        return switch language {
        case .english: isDone ? "checked" : "not checked"
        case .russian: isDone ? "отмечено" : "не отмечено"
        }
    }

    /// Returns the words of a unit beside its formulas, or `nil` for a unit without words.
    private static func words(of unit: PlacedUnit) -> SpokenUnit.Words? {
        let text = unit.layout.textBesideFormulas
        return SpokenUnit.hasWords(text)
            ? SpokenUnit.Words(serials: [unit.serial], text: text) : nil
    }

    /// Returns whether VoiceOver reads the markers beside a card, which it does for a number and
    /// for a task.
    ///
    /// A bullet alone would only stop the reader before the card.
    private static func isRead(marker: any UnitLayout) -> Bool {
        !marker.tasks.isEmpty
            || marker.text.unicodeScalars.contains { $0.properties.numericType != nil }
    }

    private func accessibilityFrame(of unit: PlacedUnit) -> CGRect {
        guard !unit.isMarker else {
            let text = unit.layout.frames(of: [0..<unit.layout.textLength]).joined()
            return text.reduce(CGRect.null) { $0.union($1) }.offsetBy(dx: 0, dy: unit.top)
        }
        let extent = unit.verticalExtent
        return CGRect(
            x: 0,
            y: extent.lowerBound,
            width: bounds.width,
            height: extent.upperBound - extent.lowerBound
        )
    }

    /// Returns the card that a unit lies on, or the cards of the wide formulas in it.
    func cards(of unit: PlacedUnit) -> [CardID] {
        if let card = unit.card {
            return [card]
        }
        return unit.layout.formulaCards.map { CardID(block: unit.id.block, formulaPiece: $0.id) }
    }

    /// Scrolls the content of a card sideways as ``CardView/scrollByPage(_:)`` does.
    ///
    /// - Returns: Whether the content scrolls, which it does not on a card far from the visible
    ///   area, because the card has no view there.
    func scrollCard(_ card: CardID, byPage direction: UIAccessibilityScrollDirection) -> Bool {
        cardViews[card]?.scrollByPage(direction) ?? false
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

    /// Returns the parts of areas that the reader sees.
    ///
    /// - Parameter areas: The areas, as they lie while no card is scrolled.
    /// - Returns: Where they show in the visible part of the view, without the areas that a card
    ///   hides beside itself.
    func visibleFrames(of areas: [CardContentElement.Area]) -> [CGRect] {
        let visibleRect = visibleRect()
        return areas.compactMap(cardFrame).map { $0.intersection(visibleRect) }
            .filter { !$0.isEmpty }
    }

    /// Returns the part of an area that its card shows, or `nil` if the card hides the area beside
    /// itself.
    private func cardFrame(of area: CardContentElement.Area) -> CGRect? {
        guard let card = area.card, let reply else {
            return area.rect
        }
        let visible = reply.visibleRect(area.rect, on: card, scrolledBy: cardOffsets)
        return visible.width > 0 ? visible : nil
    }

    /// Returns where an area shows in the view.
    ///
    /// - Parameter area: The area, as it lies while no card is scrolled.
    /// - Returns: The part of the area that its card shows. An area that the card hides beside
    ///   itself comes back whole, so that every element of a table has a place that VoiceOver can
    ///   move to.
    func shownFrame(of area: CardContentElement.Area) -> CGRect {
        if let visible = cardFrame(of: area) {
            return visible
        }
        let offset = area.card.flatMap { reply?.offset(of: $0.id, in: cardOffsets) } ?? 0
        return area.rect.offsetBy(dx: -offset, dy: 0)
    }

    /// Scrolls the card of a code block or a table sideways, as little as it takes to show a
    /// rectangle of its content.
    ///
    /// A card that is far from the visible area takes the offset once the view shows it.
    ///
    /// - Parameters:
    ///   - card: The card that the rectangle lies on.
    ///   - rect: The rectangle in the view's coordinates while the card is not scrolled.
    func scroll(_ card: CardInterior, toShow rect: CGRect) {
        let current = cardOffsets[card.id] ?? 0
        guard let offset = reply?.offset(toShow: rect, on: card, scrolledBy: current),
            abs(offset - current) > 0.5
        else {
            return
        }
        if let view = cardViews[card.id] {
            view.scrollView.contentOffset.x += offset - current
        } else {
            cardOffsets[card.id] = offset
        }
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

    /// Returns what VoiceOver finds in the box of an image, or `nil` for an image that has neither a
    /// view nor alternative text.
    ///
    /// It is the renderer's view near the visible area, and an element that reads the alternative
    /// text elsewhere, so that VoiceOver can move to the image before the view exists.
    private func imageElement(for placed: PlacedImage) -> Any? {
        if let host = imageHosts[placed.id] {
            return host.view
        }
        guard !placed.image.alternativeText.isEmpty else {
            return nil
        }
        let element = UIAccessibilityElement(accessibilityContainer: self)
        element.accessibilityLabel = placed.image.alternativeText
        element.accessibilityTraits = .image
        element.accessibilityFrameInContainerSpace = placed.frame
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
        let (language, button) = codeHeaders[card.id] ?? makeCodeHeader(of: card.id)
        codeHeaders[card.id] = (language, button)
        language.accessibilityLabel = card.languageName
        language.setFrame(frames.label.offsetBy(dx: origin.x, dy: origin.y), cards: [card.id])
        button.setFrame(frames.touchArea.offsetBy(dx: origin.x, dy: origin.y), cards: [card.id])
        return card.language == nil ? [button] : [language, button]
    }

    private func makeCodeHeader(
        of card: CardID
    ) -> (language: CardContentElement, button: CopyCodeElement) {
        let language = CardContentElement(accessibilityContainer: self)
        language.accessibilityTraits = .staticText
        let button = CopyCodeElement(accessibilityContainer: self)
        button.accessibilityTraits = .button
        button.showsCopied = { [weak self] in
            self?.showsCopied(card.block) ?? false
        }
        button.copy = { [weak self] in
            self?.copyCode(of: card.block)
        }
        return (language, button)
    }
}

/// A VoiceOver element for the copy button of a code block.
///
/// Activating the element copies the block's code.
private final class CopyCodeElement: CardContentElement {
    var showsCopied: () -> Bool = { false }
    var copy: (() -> Void)?

    override var accessibilityLabel: String? {
        get {
            showsCopied()
                ? String(localized: "Copied", bundle: #bundle)
                : String(localized: "Copy", bundle: #bundle)
        }
        set {}
    }

    override func accessibilityActivate() -> Bool {
        copy?()
        return copy != nil
    }
}

/// A VoiceOver element for a part of the reply, which can lie on cards that scroll sideways.
///
/// A swipe left or right with three fingers scrolls the element's card.
package class CardContentElement: UIAccessibilityElement {
    /// A rectangle that the part covers.
    struct Area {
        /// The rectangle in the container's coordinates while no card is scrolled.
        var rect: CGRect

        /// The card that the rectangle lies on, or `nil` for a rectangle outside cards.
        var card: CardInterior?
    }

    /// The rectangles that the part covers, or none for an element that keeps its place while its
    /// card scrolls.
    private(set) var areas: [Area] = []

    /// The cards that a swipe with three fingers can scroll.
    private(set) var cards: [CardID] = []

    /// The view that shows the part.
    var surface: MarkdownSurfaceView? {
        accessibilityContainer as? MarkdownSurfaceView
    }

    /// Takes the text that arrived since VoiceOver last read the elements of the view.
    ///
    /// VoiceOver can ask an element that it holds without asking the view for its elements. The view
    /// makes them again only once after a change of the reply.
    func takeLatestText() {
        _ = surface?.accessibilityElements
    }

    /// Places the element on the rectangles that the part covers, which move with their cards.
    func setAreas(_ areas: [Area]) {
        self.areas = areas
        cards = areas.compactMap(\.card?.id).reduce(into: []) { cards, card in
            if !cards.contains(card) {
                cards.append(card)
            }
        }
        let frame = areas.reduce(CGRect.null) { $0.union($1.rect) }
        accessibilityFrameInContainerSpace = frame.isNull ? .zero : frame
    }

    /// Places the element on a frame in the container's coordinates, which stays while the cards
    /// that the element reads scroll.
    func setFrame(_ frame: CGRect, cards: [CardID]) {
        areas = []
        self.cards = cards
        accessibilityFrameInContainerSpace = frame
    }

    /// Scrolls the first of the element's cards whose content goes on in the direction.
    ///
    /// The answer is `false` for a swipe up or down and at the end of the content, so that UIKit
    /// goes on to the scroll view that shows the reply.
    package override func accessibilityScroll(
        _ direction: UIAccessibilityScrollDirection
    ) -> Bool {
        takeLatestText()
        guard let surface else {
            return false
        }
        return cards.contains { surface.scrollCard($0, byPage: direction) }
    }

    /// Where the part shows on the screen.
    package override var accessibilityFrame: CGRect {
        get {
            takeLatestText()
            let areas = areas
            guard areas.contains(where: { $0.card != nil }), let surface else {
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

    /// The rectangles of the part that react to a touch.
    var touchAreas: [Area] {
        areas
    }

    /// The middle of the widest rectangle that the reader sees of the ``touchAreas``, where
    /// VoiceOver touches the screen to open the menu of a link.
    ///
    /// The middle of the whole part can lie beside a link that runs over two lines.
    package override var accessibilityActivationPoint: CGPoint {
        get {
            takeLatestText()
            let areas = touchAreas
            guard let surface, !areas.isEmpty else {
                return super.accessibilityActivationPoint
            }
            let visible = surface.visibleFrames(of: areas)
            let frames = visible.isEmpty ? areas.map(surface.shownFrame) : visible
            guard let widest = frames.max(by: { $0.width < $1.width }) else {
                return super.accessibilityActivationPoint
            }
            let frame = UIAccessibility.convertToScreenCoordinates(widest, in: surface)
            return CGPoint(x: frame.midX, y: frame.midY)
        }
        set {
            super.accessibilityActivationPoint = newValue
        }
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

    /// The parts of the unit that fade in, in the unit's coordinates.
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
        let changesUnit = self.origin != origin
        let changesMask = changesUnit || self.frame.size != frame.size
        if self.frame != frame {
            self.frame = frame
        }
        self.origin = origin
        if changesMask, !fadingAreas.isEmpty {
            fadeIn(fadingAreas)
        }
        guard changesUnit else {
            return
        }
        if !waitsToDraw {
            setNeedsDisplay()
        }
    }

    /// Fades some areas of the unit in, while the rest of the tile shows.
    ///
    /// - Parameter areas: The areas in the unit's coordinates.
    func fadeIn(_ areas: [FadeArea]) {
        fadingAreas = areas
        guard !areas.isEmpty else {
            return
        }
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
        removeFade()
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

/// The reader's place in one scroll view, which the Markdown views that may scroll it share.
///
/// The section Keeping the reader's place in `docs/TextEngine.md` gives the rule that the views
/// follow with it.
@MainActor
private final class ReaderPlace {
    /// The content offset of the reader's place, from which the next scroll of a Markdown view
    /// starts.
    ///
    /// It can lie above the top or below the end of the content, where the offset stops.
    private var offset: CGFloat = 0

    /// Whether the reader follows the end of the content.
    ///
    /// It stays `true` while a finger holds the scroll view, although no view scrolls to the end
    /// then.
    private(set) var followsEnd = false

    /// The end of the content when the reader was last at it or past it.
    ///
    /// The content can grow later, before a view has scrolled for it. A growth under a finger does
    /// not raise it, even if the scroll view is at the new end, because SwiftUI moves a `List` there
    /// for a moment before the finger moves it back (iOS 27.2 simulator, 2026-12-24).
    private var lastEnd: CGFloat = 0

    /// Whether a scroll view that bounces back has moved to its new end as its content grew.
    private var movedToEndInBounce = false

    /// Whether the content had grown past a reader who follows the end when the last finger lifted.
    ///
    /// Only the direction in which the scroll view then decelerates tells whether they leave.
    private var isAboveEndAfterTouch = false

    /// The offset before the last move that a view made to the reader's place or UIKit made for the
    /// new height of a view's row.
    ///
    /// It is `nil` if the reader or the app has scrolled since, and once the main actor has finished
    /// the work in which the move happened.
    private var offsetBeforeMove: CGFloat?

    /// The height of the content when a scroll view last undid a move in that work, or `nil` if it
    /// undid none.
    private var heightAtUndoneMove: CGFloat?

    /// The recognizer that tells when a finger lands on the scroll view and when the last one lifts.
    private weak var touchRecognizer: TouchDownRecognizer?

    /// Whether the next change of a reply takes the place from the scroll view.
    ///
    /// A new place takes it so, and so does the change after a reply starts over, because no
    /// scroll by the reader or the app has set the place for the text it shows.
    private var takesNextChange = true

    /// The content offset when the place last saw the scroll view.
    ///
    /// A scroll that sets the bounds instead of the content offset reaches no observer, so a
    /// change that finds another offset takes the place from the scroll view.
    private var observedOffset: CGFloat?

    /// The height of the scroll view's content before the current change of its size, or `nil` if
    /// the size is not changing.
    private var heightBeforeResize: CGFloat?

    /// Whether the content size of the scroll view is changing.
    var isResizing: Bool {
        heightBeforeResize != nil
    }

    /// The place before a move of the offset, with the distance of the move.
    private struct PlaceBeforeMove {
        var distance: CGFloat
        let offset: CGFloat
        let followsEnd: Bool
        let takesNextChange: Bool
        weak var viewWithText: MarkdownSurfaceView?
        let anchor: CGFloat
        let rowCount: Int
    }

    /// The place before the latest move of a collection view's offset, or `nil` if the reader made
    /// the move or the content has changed its size since.
    private var placeBeforeMove: PlaceBeforeMove?

    /// Whether a collection view has scrolled for the new heights of its rows and has not changed
    /// the size of its content since.
    var awaitsContentSize = false

    /// The growth of the rows for which the views recognized a move of the offset since the content
    /// last changed its size.
    private var recognizedGrowth: CGFloat = 0

    /// Whether the views scroll to the end again when the height of the content changes.
    ///
    /// A table view also reports a size that is the same as before, which does not count.
    var scrollsAfterContentGrows = false

    /// Whether the views also scroll to the end when the app adds other content, such as a row of
    /// buttons below a finished reply.
    ///
    /// They do so once a reply has got more text or has ended, until the reader touches the scroll
    /// view. A section that opens under a tap and a feed that loads its next page therefore stay in
    /// place.
    private var followsOtherContent = false

    /// Whether the views scroll to the end when the content of a table view changes its height.
    private var followsContentHeight: Bool {
        followsOtherContent || scrollsAfterContentGrows
    }

    /// Where the first visible cell of a table view was at some moment.
    private struct FirstCell {
        /// The cell, or `nil` if no cell was in the visible area.
        weak var cell: UITableViewCell?
        let top: CGFloat
        let contentHeight: CGFloat

        /// Notes where the first visible cell is.
        ///
        /// It reads the subviews, because the table view can be in the middle of an update.
        @MainActor
        init(of table: UITableView) {
            cell = table.subviews.lazy
                .compactMap { $0 as? UITableViewCell }
                .filter { !$0.isHidden && $0.frame.intersects(table.bounds) }
                .min { $0.frame.minY < $1.frame.minY }
            top = (cell?.frame.minY ?? 0) - table.bounds.minY
            contentHeight = table.contentSize.height
        }

        /// Returns whether the cell is where UIKit leaves it when the content changes its height.
        ///
        /// That is the same place on screen. If the content gets shorter after a view has scrolled
        /// to its end, UIKit moves the cell by the height that the content lost (iOS 27.2 simulator,
        /// 2026-12-24).
        @MainActor
        func isInPlace(in table: UITableView) -> Bool {
            guard let cell, cell.superview === table else {
                return false
            }
            let move = cell.frame.minY - table.bounds.minY - top
            let growth = table.contentSize.height - contentHeight
            return abs(move) < 1 || abs(move + growth) < 1
        }
    }

    /// What the views note about a table view from the first change of its content until it has laid
    /// out its rows, for a reader who followed the end before.
    private struct PendingLayout {
        /// The first visible cell before the change and after each scroll of the views since then.
        var firstCells: [FirstCell]

        /// The offset at which the table view last reported a move that put its first visible row out
        /// of place, or `nil` if it reported none.
        var offsetWithRowOutOfPlace: CGFloat?

        /// Whether the views followed the height of the content when one of the changes began.
        var followedHeight = false
    }

    /// The layout of the rows that the views wait for, or `nil` if the content of the table view has
    /// not changed in the current work of the main actor.
    private var pendingLayout: PendingLayout?

    /// Whether the views follow the height of the content, or followed it when it changed earlier in
    /// the current work of the main actor.
    private var hasFollowedHeight: Bool {
        followsContentHeight || pendingLayout?.followedHeight == true
    }

    /// Whether a table view lays out its rows right after the views scrolled it to its new end.
    private var isLayingOutAfterScroll = false

    /// Whether a Markdown view scrolls the scroll view.
    private var isScrolling = false

    /// Whether UIKit itself started the animation that scrolls the scroll view, or `nil` if none runs
    /// or the views cannot tell yet.
    private var isAnimationOfUIKit: Bool?

    /// The width of the scroll view that the place belongs to, or `nil` for a new place.
    private var width: CGFloat?

    /// Whether a collection view was at the end of its content when the place last saw it at
    /// ``width``, or `nil` if all of the content fits.
    private var wasAtEnd: Bool?

    /// The Markdown view whose text the place moves with, or `nil` if the place is an offset.
    ///
    /// After a collection view took a new width, its rows take their heights in several steps, and
    /// each step can move the view in its row. Other content of the row can move it too when it gets
    /// taller or shorter.
    ///
    /// After the app scrolls to a message, the row above it can come on screen for a moment, because
    /// UIKit moves the offset up when the message is shorter than estimated. The row above then takes
    /// its own exact height, which moves the message.
    ///
    /// The place moves with the text until the reader or the app scrolls, or the app adds or removes
    /// rows.
    private weak var viewWithText: MarkdownSurfaceView?

    /// The number of rows in the collection view when the place started to move with a text.
    private var rowCount = 0

    /// The Markdown views that share the place.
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
    ///   - scrollView: The scroll view that encloses `view`, which tells the place from then on
    ///     when a touch lands in it.
    func add(_ view: MarkdownSurfaceView, in scrollView: UIScrollView) {
        views.add(view)
        let recognizers = scrollView.gestureRecognizers ?? []
        let recognizer =
            recognizers.lazy.compactMap({ $0 as? TouchDownRecognizer }).first
            ?? TouchDownRecognizer()
        recognizer.onTouchDown = { [weak self, weak scrollView] _ in
            if let scrollView {
                self?.readerTookHold(in: scrollView)
            }
        }
        recognizer.onTouchUp = { [weak self, weak scrollView] in
            if let self, let scrollView {
                readerLetGo(of: scrollView)
            }
        }
        touchRecognizer = recognizer
        if recognizer.view !== scrollView {
            scrollView.addGestureRecognizer(recognizer)
        }
    }

    /// Removes a Markdown view that leaves the scroll view or stops scrolling it.
    ///
    /// Once the last view stops, a table view that waits for ``layOutRows(of:)`` keeps its offset. A
    /// view that only leaves with its cell does not change that.
    func remove(_ view: MarkdownSurfaceView) {
        views.remove(view)
        stopMovingWithText(of: view)
        if !view.keepsVisibleContentInPlace, views.allObjects.isEmpty {
            pendingLayout = nil
        }
    }

    /// Takes the place from the scroll view when the reader takes hold of it by a touch or by
    /// starting a selection, and moves the anchor of every Markdown view to that place.
    func readerTookHold(in scrollView: UIScrollView) {
        isAboveEndAfterTouch = false
        movedToEndInBounce = false
        followsOtherContent = false
        pendingLayout = nil
        take(from: scrollView)
        observedOffset = scrollView.contentOffset.y
        for view in views.allObjects {
            view.readerTookHold()
        }
    }

    /// Returns to the end in the next layout pass if the content grew under the last finger and the
    /// reader did not leave the end.
    ///
    /// No view scrolls if the reader is still at the end. A scroll while text is selected would end
    /// following, although the reply has not changed.
    private func readerLetGo(of scrollView: UIScrollView) {
        let end = Self.end(of: scrollView, growth: 0)
        isAboveEndAfterTouch = scrollView.contentOffset.y < end - 1
        if isAboveEndAfterTouch {
            returnToEnd()
        } else {
            lastEnd = end
        }
    }

    /// Returns whether a finger is on the scroll view.
    ///
    /// UIKit ends the tracking of a finger that starts a selection before the text is selected.
    private func isTouched(_ scrollView: UIScrollView) -> Bool {
        scrollView.isTracking || touchRecognizer?.isTouched == true
    }

    /// Scrolls to the end in the next layout pass if the reader has not left it.
    ///
    /// Every view does so, because a table view can hide the cell of the changed reply before the
    /// content grows, and a view in a hidden cell may never take the height of its reply. The content
    /// can also grow under a finger, and no later change has to come after the finger lifts.
    private func returnToEnd() {
        guard followsEnd else {
            return
        }
        for view in views.allObjects {
            view.returnToReaderPlace()
        }
    }

    /// Returns whether a collection view has another width than the one the place belongs to.
    ///
    /// That is the case from a new width until ``takeNewWidth(of:)``. Meanwhile UIKit moves the
    /// offset of the collection view back and forth as its rows take the width, so no move counts
    /// as a scroll.
    func isAtOtherWidth(than scrollView: UIScrollView) -> Bool {
        scrollView is UICollectionView && width.map { $0 != scrollView.bounds.width } ?? false
    }

    /// Moves the place with the reply that it was in or above, after a collection view took a new
    /// width and moved its rows.
    ///
    /// The reply is the first one that the reader saw, and it stays at its distance from the place.
    /// Its view scrolls there even if the reply keeps its width, as one at its largest width does.
    /// Without such a reply, the place becomes the offset that UIKit chose. A reader who followed
    /// the end still does, and so does one who was there before any reply changed. For them, any
    /// view scrolls to the end if the collection view has hidden every reply, because all rows end
    /// above the visible area at their new heights. Under a finger, the list stays where UIKit put
    /// it.
    func takeNewWidth(of scrollView: UIScrollView) {
        guard isAtOtherWidth(than: scrollView) else {
            width = scrollView.bounds.width
            noteWhetherAtEnd(of: scrollView)
            return
        }
        if takesNextChange, let wasAtEnd {
            followsEnd = wasAtEnd
            takesNextChange = false
        }
        let distances = views.allObjects.compactMap { view in
            view.distanceBelowReaderPlace.map { (view: view, distance: $0) }
        }
        let nearest = distances.min { $0.distance < $1.distance }
        if let nearest {
            offset = nearest.view.offsetOfReaderPlace(in: scrollView)
            viewWithText = followsEnd ? nil : nearest.view
            rowCount = Self.rowCount(of: scrollView)
            nearest.view.returnToReaderPlace()
        } else if followsEnd {
            offset = scrollView.contentOffset.y
            returnToEnd()
        } else {
            take(from: scrollView)
        }
        width = scrollView.bounds.width
        observedOffset = scrollView.contentOffset.y
    }

    /// Notes whether a collection view is at the end of its content, unless it is taking a new
    /// width.
    private func noteWhetherAtEnd(of scrollView: UIScrollView) {
        guard scrollView is UICollectionView, !isAtOtherWidth(than: scrollView) else {
            return
        }
        let end = Self.end(of: scrollView, growth: 0)
        let fits = end <= -scrollView.adjustedContentInset.top
        wasAtEnd = fits ? nil : scrollView.contentOffset.y >= end - 1
    }

    /// Returns whether the place moves with the text of a view.
    func movesWithText(of view: MarkdownSurfaceView) -> Bool {
        viewWithText === view
    }

    /// Makes the place an offset again if it moved with the text of a view.
    func stopMovingWithText(of view: MarkdownSurfaceView) {
        if viewWithText === view {
            viewWithText = nil
        }
    }

    /// Notes where the Markdown views of a cell are before one of them grows, unless the cell has
    /// still to take a growth.
    func notePlacesBeforeGrowth(in cell: UIView) {
        guard !hasGrowth(in: cell) else {
            return
        }
        for view in views.allObjects where view.enclosingCell === cell {
            view.notePlaceBeforeGrowth(in: cell)
        }
    }

    /// Returns whether a Markdown view in a cell has a new height that the cell has not taken yet.
    func hasGrowth(in cell: UIView) -> Bool {
        views.allObjects.contains { $0.growthBeforeCell != 0 && $0.enclosingCell === cell }
    }

    /// Returns the points that the Markdown views above a view in the same cell have grown and the
    /// cell has not.
    func growth(above view: MarkdownSurfaceView, in cell: UIView) -> CGFloat {
        let top = view.convert(CGPoint.zero, to: cell).y
        return views.allObjects.reduce(0) { growth, other in
            guard other !== view, other.enclosingCell === cell,
                other.convert(CGPoint.zero, to: cell).y < top
            else {
                return growth
            }
            return growth + other.growthBeforeCell
        }
    }

    /// Makes the place an offset again if another view that shows the same reply has set the anchor
    /// since, because the anchor then no longer tells the text at the place.
    private func stopMovingWithTextOfOtherView() {
        if let viewWithText, !viewWithText.ownsAnchor {
            self.viewWithText = nil
        }
    }

    /// Moves the place to where the text is after the view moved in its row, if the place moves
    /// with the text of the view.
    ///
    /// A cell with a hosting configuration centers the view until it takes the height of the view, and
    /// some cells never take it. The place therefore follows the text where it is now, not where it
    /// should end up.
    func moveWithText(of view: MarkdownSurfaceView, in scrollView: UIScrollView) {
        stopMovingWithTextOfOtherView()
        guard viewWithText === view, !view.isInCellWithoutRow else {
            return
        }
        let newOffset = view.offsetOfReaderPlace(in: scrollView)
        guard abs(newOffset - offset) > 0.5 else {
            return
        }
        offset = newOffset
        view.returnToReaderPlace()
    }

    /// Takes the place from the scroll view after the reader or the app scrolled it.
    ///
    /// A move that UIKit makes while the content size changes, while a collection view takes a new
    /// width or because a row takes a new height does not count, and neither does a scroll by a
    /// Markdown view.
    ///
    /// A move that puts the first visible row of a table view out of place can be the app's, but UIKit
    /// also makes one for a row above that gets shorter, before it moves the rows (iOS 26.5 and 27.2
    /// simulators, 2026-12-25). So the place notes the offset, and ``layOutRows(of:)`` decides. An
    /// app that puts the offset back to where it was before the views scrolled puts the row back too,
    /// so the offset tells it here.
    func offsetDidMove(in scrollView: UIScrollView) {
        defer {
            observedOffset = scrollView.contentOffset.y
            noteWhetherAtEnd(of: scrollView)
        }
        guard !isResizing, !isScrolling, !isAtOtherWidth(than: scrollView),
            !movedWithRowHeights(scrollView), !undidMove(scrollView, isReported: true)
        else {
            return
        }
        if scrollView.contentOffset.y == offsetBeforeMove {
            pendingLayout = nil
        }
        noteAnimation(of: scrollView)
        let place = placeBeforeMove(in: scrollView)
        guard !(followsEnd || takesNextChange) || !isPastEnd(of: scrollView) else {
            offset = scrollView.contentOffset.y
            placeBeforeMove = scrollView.isScrollAnimating ? nil : place
            return
        }
        take(from: scrollView)
        endAnimationOfUIKit(in: scrollView)
        if !followsEnd, let table = scrollView as? UITableView, !isFirstRowInPlace(in: table) {
            pendingLayout?.offsetWithRowOutOfPlace = offset
        }
        placeBeforeMove = place
        if followsEnd, isAboveEndAfterTouch, scrollView.isDecelerating {
            isAboveEndAfterTouch = false
            lastEnd = offset
            returnToEnd()
        }
    }

    /// Returns whether a collection view or a table view that the reader does not hold has its offset
    /// past the end of the content.
    ///
    /// Rows that take new heights leave the offset there in two cases. UIKit moves the offset
    /// before it changes the size of the content, and it scrolls back to the end with an animation
    /// after a row on screen got shorter. A reader who followed the end makes neither move.
    private func isPastEnd(of scrollView: UIScrollView) -> Bool {
        (scrollView is UICollectionView || scrollView is UITableView)
            && !scrollView.isTracking && !scrollView.isDecelerating
            && !Self.isTableViewAtTop(scrollView)
            && scrollView.contentOffset.y > Self.end(of: scrollView, growth: 0)
    }

    /// Returns whether a scroll view is a table view at its top.
    ///
    /// Such a table view does not count as being at its end, because its estimated rows can be too
    /// short to fill it when it opens.
    private static func isTableViewAtTop(_ scrollView: UIScrollView) -> Bool {
        scrollView is UITableView
            && scrollView.contentOffset.y <= 1 - scrollView.adjustedContentInset.top
    }

    /// Notes whether UIKit itself started the animation that scrolls the scroll view.
    ///
    /// In a table view, UIKit starts its own animations only while the content changes its size, so
    /// any other one is the app's (iOS 26.5 and 27.2 simulators, 2026-12-25).
    ///
    /// In any other scroll view, UIKit's return to the end is the animation that has been past the
    /// end. An app's scroll from the end to an earlier message gets past the end only if a row gets
    /// shorter meanwhile. Otherwise the views leave it alone. A move that UIKit makes before the
    /// content grows can look as if the offset were past the end, so it must not count here.
    private func noteAnimation(of scrollView: UIScrollView) {
        guard scrollView.isScrollAnimating else {
            isAnimationOfUIKit = nil
            return
        }
        if scrollView is UITableView {
            isAnimationOfUIKit = isAnimationOfUIKit ?? isResizing
        } else if scrollView.contentOffset.y > Self.end(of: scrollView, growth: 0) + 1 {
            isAnimationOfUIKit = true
        }
    }

    /// Ends the animation that UIKit itself started in a table view if the views will scroll to the
    /// end, or if the reader follows the end and is not past it.
    ///
    /// It ends before the app can start one of its own, which would look the same. It would also go
    /// on to an offset that belongs to earlier heights of the rows, which can be above the end
    /// (iOS 26.5 and 27.2 simulators, 2026-12-25).
    private func endAnimationOfUIKit(in scrollView: UIScrollView) {
        guard isAnimationOfUIKit == true, scrollView is UITableView,
            pendingLayout != nil && hasFollowedHeight
                || followsEnd && !isPastEnd(of: scrollView)
        else {
            return
        }
        scrollView.stopScrollingAndZooming()
        isAnimationOfUIKit = nil
    }

    /// Returns the number of rows in a collection view, which is 0 for any other scroll view.
    private static func rowCount(of scrollView: UIScrollView) -> Int {
        guard let list = scrollView as? UICollectionView else {
            return 0
        }
        return (0..<list.numberOfSections).reduce(0) { $0 + list.numberOfItems(inSection: $1) }
    }

    /// Scrolls to the text that the place moves with if new heights of rows above it push its row
    /// off the screen.
    ///
    /// The collection view hides the row's cell in the same layout pass, so the view in it cannot
    /// scroll there later.
    private func followRowOffScreen(in list: UICollectionView) {
        guard let view = viewWithText, let cell = view.enclosingCell as? UICollectionViewCell,
            !cell.isHidden, let indexPath = list.indexPath(for: cell),
            let row = list.collectionViewLayout.layoutAttributesForItem(at: indexPath)?.frame,
            !row.intersects(list.bounds)
        else {
            return
        }
        offset =
            view.offsetOfReaderPlace(in: list) + view.moveWithCellHeight + row.minY
            - cell.frame.minY
        isScrolling = true
        defer { isScrolling = false }
        list.contentOffset.y = target(in: list, shift: 0, growth: 0, hasSelection: false)
        observedOffset = list.contentOffset.y
    }

    /// Returns the place before a move of the offset, or `nil` if the reader makes the move or the
    /// place is only an offset.
    ///
    /// A reader inside a reply keeps that text as the place, because other content of its row, such as
    /// a row of buttons, can grow below them. UIKit then moves the offset as if it grew above them.
    ///
    /// Several moves without a change of the content size in between count as one. A scroll by the app
    /// that took the reader to the end does not count with the moves after it.
    private func placeBeforeMove(in scrollView: UIScrollView) -> PlaceBeforeMove? {
        guard scrollView is UICollectionView, !scrollView.isTracking, !scrollView.isDecelerating,
            let observedOffset
        else {
            return nil
        }
        let distance = scrollView.contentOffset.y - observedOffset
        if var place = placeBeforeMove, !followsEnd || place.followsEnd {
            place.distance += distance
            return place
        }
        stopMovingWithTextOfOtherView()
        let isAtEnd = followsEnd || wasAtEnd == true
        let view = viewWithText ?? (isAtEnd ? nil : viewInFirstVisibleRow(in: scrollView))
        guard followsEnd || takesNextChange || view != nil else {
            return nil
        }
        return PlaceBeforeMove(
            distance: distance,
            offset: offset,
            followsEnd: followsEnd,
            takesNextChange: takesNextChange,
            viewWithText: view,
            anchor: view?.reply?.anchor ?? 0,
            rowCount: viewWithText == nil ? Self.rowCount(of: scrollView) : rowCount
        )
    }

    /// Returns the Markdown view whose row a reader at the place saw at the top of the visible area, or
    /// `nil` if the text of the view was not on screen or the content of another row was above it.
    ///
    /// The place is the content offset, which can lie behind a bar. The reader does not see the text
    /// there. A row has a margin above its text, so the text of a row that begins at the top of the
    /// visible area starts a little lower.
    private func viewInFirstVisibleRow(in scrollView: UIScrollView) -> MarkdownSurfaceView? {
        let top = scrollView.adjustedContentInset.top
        guard let view = firstViewWithVisibleText(in: scrollView) else {
            return nil
        }
        let isInFirstRow = (view.enclosingCell?.frame.minY).map { $0 <= offset + top + 1 } ?? false
        let place = offsetBeforeGrowth + top
        return isInFirstRow || view.distanceOfText(below: place, in: scrollView) == 0 ? view : nil
    }

    /// Returns the Markdown view whose text a reader at the place saw first below the top of the
    /// visible area, or `nil` if the reader saw no reply.
    private func firstViewWithVisibleText(in scrollView: UIScrollView) -> MarkdownSurfaceView? {
        let top = offsetBeforeGrowth + scrollView.adjustedContentInset.top
        let distances = views.allObjects.compactMap { view in
            view.distanceOfText(below: top, in: scrollView).map { (view: view, distance: $0) }
        }
        return distances.min { $0.distance < $1.distance }?.view
    }

    /// The offset of the place without the distance that views have scrolled for rows that have still
    /// to grow.
    private var offsetBeforeGrowth: CGFloat {
        views.allObjects.reduce(offset) { $0 - $1.distanceScrolledBeforeCell }
    }

    /// Returns the points by which the rows on screen that begin below a height grow in the layout
    /// that the collection view shows next.
    private static func growthOfRows(below top: CGFloat, in list: UICollectionView) -> CGFloat {
        list.visibleCells.reduce(0) { growth, cell in
            guard cell.frame.minY > top, let indexPath = list.indexPath(for: cell),
                let row = list.collectionViewLayout.layoutAttributesForItem(at: indexPath)
            else {
                return growth
            }
            return growth + row.size.height - cell.bounds.height
        }
    }

    /// Notes a change of the scroll view's content size, and restores the place if the collection
    /// view moved its offset only because rows above the reader took new heights.
    ///
    /// UIKit moves the offset first, by the growth of the rows that begin at or above the top of
    /// the visible area. It then changes the size of the content by the growth of every row. A
    /// reader who followed the end before the move still does.
    ///
    /// A table view moves its offset first too, when rows above the reader take new heights and when
    /// it scrolls to a row below others that it has only estimated. Whether the reader is at its end
    /// shows only at the new size, so the place looks again there.
    ///
    /// A table view or a SwiftUI `List` that bounces back from farther past its end than the content
    /// grows moves to the new end itself. The rest of the bounce would then push it out again, so the
    /// next scroll ends the bounce (iOS 27.2 simulator, 2026-12-24).
    ///
    /// While a table view takes the size of an inserted row, UIKit starts an animated scroll of its
    /// own. It goes nowhere, or away from the end by the height that the content lost (iOS 27.2
    /// simulator, 2026-12-24). It ends here if the views will scroll to the end, so that every
    /// animated scroll that runs later is the app's.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - isPrior: Whether the size is about to change. Otherwise it has changed.
    func contentSizeChanges(in scrollView: UIScrollView, isPrior: Bool) {
        guard !isPrior else {
            if let table = scrollView as? UITableView {
                noteAnimation(of: table)
                returnToEndAfterLayout(of: table)
                if followsContentHeight {
                    pendingLayout?.followedHeight = true
                }
            }
            heightBeforeResize = heightBeforeResize ?? scrollView.contentSize.height
            return
        }
        guard let heightBeforeResize else {
            return
        }
        noteAnimation(of: scrollView)
        self.heightBeforeResize = nil
        defer { noteWhetherAtEnd(of: scrollView) }
        if scrollView is UITableView, !followsEnd, !takesNextChange,
            scrollView.contentOffset.y == offset
        {
            take(from: scrollView)
        }
        endAnimationOfUIKit(in: scrollView)
        let end = Self.end(of: scrollView, growth: 0)
        if followsEnd, scrollView.isDecelerating, offset > lastEnd + 1,
            abs(scrollView.contentOffset.y - end) < 1
        {
            offset = end
            lastEnd = end
            movedToEndInBounce = true
        }
        if let place = placeBeforeMove, let list = scrollView as? UICollectionView {
            placeBeforeMove = nil
            let top =
                list.contentOffset.y - recognizedGrowth - place.distance
                + list.adjustedContentInset.top
            let growth = list.contentSize.height - heightBeforeResize - recognizedGrowth
            let isAtEnd = list.contentOffset.y >= Self.end(of: list, growth: 0) - 1
            if (place.followsEnd || place.takesNextChange) && isAtEnd
                || abs(place.distance - growth + Self.growthOfRows(below: top, in: list)) < 1
            {
                offset = place.offset + place.distance
                followsEnd = place.followsEnd
                takesNextChange = place.takesNextChange
                viewWithText = place.viewWithText
                viewWithText?.reply?.anchor = place.anchor
                rowCount = place.rowCount
            }
        }
        recognizedGrowth = 0
        let growth = scrollView.contentSize.height - heightBeforeResize
        if growth != 0 {
            if scrollsAfterContentGrows {
                scrollsAfterContentGrows = false
                returnToEnd()
            } else if followsOtherContent {
                followOtherContent(in: scrollView, growth: growth)
            }
        }
        guard viewWithText != nil, let list = scrollView as? UICollectionView else {
            return
        }
        if Self.rowCount(of: list) == rowCount {
            followRowOffScreen(in: list)
        } else {
            viewWithText = nil
        }
    }

    /// Scrolls to the end after other content changed its height, unless that height was only an
    /// estimate.
    ///
    /// A `LazyVStack` gives a row that appears with an animation the height of an average row. A
    /// scroll to that end builds the row, the content shrinks at once, and the row leaves the screen
    /// again. The stack then goes back to its estimate, so it would never settle (iOS 27.2 simulator,
    /// 2026-12-24). The views therefore leave content that shrinks right after they scrolled to its
    /// end alone until a reply changes.
    private func followOtherContent(in scrollView: UIScrollView, growth: CGFloat) {
        guard !(scrollView is UITableView) else {
            return
        }
        guard growth > 0 || offsetBeforeMove == nil || scrollView is UICollectionView else {
            followsOtherContent = false
            return
        }
        returnToEnd()
    }

    /// Scrolls to the end of a table view once it has laid out its rows, if the reader followed the
    /// end before its content changed its height.
    ///
    /// UIKit sets the offset several times while it inserts and lays out rows, and it undoes every
    /// scroll that a view makes meanwhile, but it keeps the first visible row in place. A scroll by
    /// the app moves that row. So once the main actor has finished its current work, the table view
    /// lays out its rows, and the place looks where the row is. A table view past its end has not
    /// been scrolled by the app either.
    ///
    /// UIKit can put the offset back once more in the next layout pass, for example if a row went
    /// away shortly before (iOS 27.2 simulator, 2026-12-24). That pass therefore follows at once,
    /// so ``undidMove(_:isReported:)`` can tell it from a scroll by the app, and no frame shows the
    /// old offset. Rows that come on screen in it can change the height of the content again, and the
    /// views then scroll once more in the same way. The task keeps the place alive, because no row
    /// with a Markdown view may be on screen by then.
    ///
    /// The app can add a row in the same moment as the text of a reply, and the views learn of the
    /// text only after the content has changed its height. So whether they follow the end is known
    /// only once the main actor has finished. UIKit also does not report every move of the offset, so
    /// the place takes the offset as seen once the row turns out to be in place.
    private func returnToEndAfterLayout(of table: UITableView) {
        guard pendingLayout == nil, followsEnd, !isTouched(table), !table.isDecelerating else {
            return
        }
        pendingLayout = PendingLayout(firstCells: [FirstCell(of: table)])
        Task { [weak table] in
            let isUnmoved = table.map { layOutRows(of: $0) } ?? false
            pendingLayout = nil
            guard let table, isUnmoved else {
                return
            }
            followsEnd = true
            observedOffset = table.contentOffset.y
            let hasSelection = views.allObjects.contains { $0.hasSelection(in: table) }
            scroll(table, by: 0, hasSelection: hasSelection)
            isLayingOutAfterScroll = true
            table.layoutIfNeeded()
            isLayingOutAfterScroll = false
        }
    }

    /// Lays out the rows of a table view whose content changed its height, and returns whether the
    /// views follow its end and neither the reader nor the app has scrolled it since.
    ///
    /// UIKit can undo a scroll by the app in this layout pass, which puts the first visible row back
    /// in its place. The offset has then changed since the row was out of place. If UIKit has moved
    /// the rows instead, the offset is still the same.
    ///
    /// The table view also lays out its rows if a reply has started over meanwhile, because the next
    /// change of a reply then takes the place from the offset that this pass leaves.
    private func layOutRows(of table: UITableView) -> Bool {
        guard hasFollowedHeight, !table.isDecelerating else {
            return false
        }
        table.layoutIfNeeded()
        noteAnimation(of: table)
        guard let pendingLayout, isAnimationOfUIKit != false else {
            return false
        }
        if let offset = pendingLayout.offsetWithRowOutOfPlace, offset != table.contentOffset.y {
            return false
        }
        return isFirstRowInPlace(in: table)
    }

    /// Returns whether the first visible row of a table view is where UIKit leaves it when the content
    /// changes its height, or the table view is past its end.
    private func isFirstRowInPlace(in table: UITableView) -> Bool {
        let cells = pendingLayout?.firstCells ?? []
        return cells.contains { $0.isInPlace(in: table) } || isPastEnd(of: table)
    }

    /// Returns whether the latest move of the offset is the one that a collection view makes when
    /// rows that begin at or above the top of the visible area take new heights.
    ///
    /// UIKit moves the offset by the whole difference of the heights before it resizes the rows, as
    /// if the change were above the reader. In a long reply, the change can lie below them. The
    /// views know where it lies, so they return to the reader's place and scroll by the distance
    /// that the text there moved.
    ///
    /// A view can scroll for its new height before its row takes it. That can move a row off the
    /// screen or bring another one there, so UIKit does not always count every row that begins above
    /// the reader (iOS 26.5 simulator, 2026-12-25). Any of these rows that follow each other and whose
    /// growth adds up to the distance therefore count.
    ///
    /// The move can bring another row on screen, which then takes a new height too. The place
    /// therefore moves with the first text that the reader sees from here on. That text has not moved
    /// yet, although views above it can already have scrolled for their growth.
    ///
    /// The place stays an offset if only the row of that text got taller, as the row of a streaming
    /// reply does. Its cell first centers the taller reply. A place that moved with the text would
    /// go up by half of the growth and back, which can bring the row above on screen for a moment.
    ///
    /// Every view reports each move. After the first report the offset has not moved any more, so
    /// the other reports return `true` and change nothing.
    private func movedWithRowHeights(_ scrollView: UIScrollView) -> Bool {
        guard scrollView is UICollectionView, let observedOffset else {
            return false
        }
        let distance = scrollView.contentOffset.y - observedOffset
        guard distance != 0 else {
            return true
        }
        let top = observedOffset + scrollView.adjustedContentInset.top
        let changed = views.allObjects
            .compactMap { view -> (view: MarkdownSurfaceView, rowTop: CGFloat)? in
                guard let cell = view.enclosingCell, cell.frame.minY <= top,
                    view.growthBeforeCell != 0, !view.isInCellWithoutRow
                else {
                    return nil
                }
                return (view, cell.frame.minY)
            }
            .sorted { $0.rowTop < $1.rowTop }
            .map(\.view)
        guard let resized = Self.views(in: changed, thatGrewBy: distance) else {
            return false
        }
        let growth = resized.reduce(0) { $0 + $1.growthBeforeCell }
        awaitsContentSize = true
        recognizedGrowth += growth
        noteMove(from: observedOffset)
        if !followsEnd, viewWithText == nil, let view = firstViewWithVisibleText(in: scrollView),
            distance < 0 || resized.contains(where: { $0.enclosingCell !== view.enclosingCell })
        {
            viewWithText = view
            rowCount = Self.rowCount(of: scrollView)
            view.setAnchor(toOffset: offsetBeforeGrowth, in: scrollView)
        }
        for view in resized {
            view.returnToReaderPlace()
        }
        return true
    }

    /// Returns views that follow each other and whose growth adds up to a distance, or `nil` if there
    /// are none.
    private static func views(
        in views: [MarkdownSurfaceView],
        thatGrewBy distance: CGFloat
    ) -> ArraySlice<MarkdownSurfaceView>? {
        for first in views.indices {
            var growth: CGFloat = 0
            for last in first..<views.endIndex {
                growth += views[last].growthBeforeCell
                if abs(distance - growth) <= 1 {
                    return views[first...last]
                }
            }
        }
        return nil
    }

    /// Remembers the offset before a move until the main actor has finished its current work.
    ///
    /// A list that undoes a move does so in the same work (iOS 27.2 simulator, 2026-12-24). The app
    /// can choose that offset at any later time, such as for a jump to the top, and that counts as a
    /// scroll.
    private func noteMove(from offset: CGFloat) {
        if offsetBeforeMove == nil {
            Task { [weak self] in
                self?.offsetBeforeMove = nil
                self?.heightAtUndoneMove = nil
            }
        }
        offsetBeforeMove = offset
    }

    /// Returns whether a list or a table view has put its offset back to where it was before the last
    /// move, although the reader follows the end and has no finger on it.
    ///
    /// If so, the views scroll to the end again. Both kinds do it while their rows take a new width, for
    /// example when the phone turns back (iOS 27.2 simulator, 2026-12-24). A SwiftUI `List` moves
    /// after its content has grown, and UIKit reports the move. A second move back at the same height
    /// of the content counts as a scroll by the app.
    ///
    /// A table view moves without a report before its content grows, sometimes twice. The views do
    /// not answer the second move at once, because that could go on forever. They scroll again
    /// after the content has grown.
    ///
    /// UIKit reports the move of a table view that has inserted a row. An app that restores the
    /// offset looks the same, so the move counts only during the layout pass that the views ask
    /// for. Every view passes the report on, so a report without another move changes nothing.
    private func undidMove(_ scrollView: UIScrollView, isReported: Bool) -> Bool {
        let canMoveBack =
            scrollView is UITableView
            ? !isReported || isLayingOutAfterScroll
            : isReported && scrollView is UICollectionView
        guard canMoveBack, followsEnd, !isTouched(scrollView), !scrollView.isDecelerating,
            scrollView.contentOffset.y == offsetBeforeMove
        else {
            return false
        }
        if scrollView.contentSize.height != heightAtUndoneMove {
            heightAtUndoneMove = scrollView.contentSize.height
            returnToEnd()
        } else if isReported {
            return scrollView.contentOffset.y == observedOffset
        }
        if !isReported {
            scrollsAfterContentGrows = true
        }
        return true
    }

    /// Updates the place for a change of a reply, before the host gives the views their new
    /// heights.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - startsOver: Whether the reply that holds the place starts over, which leaves the
    ///     reader no place in it. The scroll after this change starts from the current offset and
    ///     does not follow the end, and the next change takes the place from the scroll view.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    ///   - isUpdate: Whether the reply got more text or ended, as
    ///     ``ReplyLayout/updateCount`` counts it.
    func changeDidArrive(
        in scrollView: UIScrollView,
        startsOver: Bool,
        hasSelection: Bool,
        isUpdate: Bool
    ) {
        let current = scrollView.contentOffset.y
        followsOtherContent = followsOtherContent || isUpdate
        if startsOver {
            offset = current
            followsEnd = false
            pendingLayout = nil
            takesNextChange = true
        } else if takesNextChange {
            take(from: scrollView)
            followsEnd = followsEnd || isPastEnd(of: scrollView)
        } else {
            takeUnobservedScroll(in: scrollView)
        }
        followsEnd = followsEnd && !hasSelection
        observedOffset = current
    }

    /// Returns whether the Markdown views set the offset of the scroll view after their changes.
    ///
    /// A table view moves its own offset as the estimated heights of its rows become exact, so the
    /// views move it only for a reader who follows the end and has no finger on it.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    /// - Returns: `true` for every scroll view that is not a table view.
    func movesOffset(of scrollView: UIScrollView, hasSelection: Bool) -> Bool {
        !(scrollView is UITableView)
            || (followsEnd && !hasSelection && !isTouched(scrollView))
    }

    /// Returns the content offset that the Markdown views scroll to after their changes.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - shift: The distance that the changes moved the text at the anchor.
    ///   - growth: The points by which the content will have grown when the view scrolls.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    /// - Returns: The end of the content if the reader follows the end and has no finger on the
    ///   scroll view, or as far past it as the offset is while UIKit bounces it back. Otherwise the
    ///   place moved by `shift`, which stops at the top and at the end of the content unless the
    ///   reader drags the scroll view or it decelerates.
    func target(
        in scrollView: UIScrollView,
        shift: CGFloat,
        growth: CGFloat,
        hasSelection: Bool
    ) -> CGFloat {
        let end = Self.end(of: scrollView, growth: growth)
        if followsEnd, !hasSelection, !isTouched(scrollView) {
            guard scrollView.isDecelerating else {
                return end
            }
            if !isAboveEndAfterTouch {
                return end + max(0, offset - lastEnd)
            }
        }
        if scrollView.isTracking || scrollView.isDecelerating {
            return offset + shift
        }
        return max(-scrollView.adjustedContentInset.top, min(offset + shift, end))
    }

    /// Returns how far the place moved by `shift` lies below ``target(in:shift:growth:hasSelection:)``,
    /// or 0 if the place is not on screen below it.
    ///
    /// The distance is more than 0 only while the end of shorter content keeps the offset above
    /// the place.
    func distanceBelowTarget(
        in scrollView: UIScrollView,
        shift: CGFloat,
        growth: CGFloat,
        hasSelection: Bool
    ) -> CGFloat {
        guard !takesNextChange, !followsEnd || hasSelection else {
            return 0
        }
        let target = target(
            in: scrollView,
            shift: shift,
            growth: growth,
            hasSelection: hasSelection
        )
        let distance = offset + shift - target
        return distance > 0 && distance < scrollView.bounds.height ? distance : 0
    }

    /// Scrolls the scroll view after the changes of a Markdown view and moves the place with it.
    ///
    /// If ``movesOffset(of:hasSelection:)`` returns `false`, the place only takes the current offset. A
    /// scroll to the end of a collection view or a table view stops the animation with which UIKit
    /// returns to the end, because UIKit adds the rest of that animation to every other move. The
    /// bounce ends too if the scroll view has already moved to its new end by itself.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - shift: The distance that the changes moved the text at the anchor.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    func scroll(_ scrollView: UIScrollView, by shift: CGFloat, hasSelection: Bool) {
        takeUnobservedScroll(in: scrollView)
        followsEnd = followsEnd && !hasSelection
        guard movesOffset(of: scrollView, hasSelection: hasSelection) else {
            offset = scrollView.contentOffset.y
            return
        }
        if movedToEndInBounce, scrollView.isDecelerating {
            scrollView.stopScrollingAndZooming()
        }
        movedToEndInBounce = false
        let target = target(in: scrollView, shift: shift, growth: 0, hasSelection: hasSelection)
        if isTouched(scrollView) || isAboveEndAfterTouch && scrollView.isDecelerating {
            offset += shift
            lastEnd += shift
        } else {
            offset = followsEnd ? target : offset + shift
            lastEnd = Self.end(of: scrollView, growth: 0)
            isAboveEndAfterTouch = false
        }
        isScrolling = true
        defer { isScrolling = false }
        noteAnimation(of: scrollView)
        let isListOrTable = scrollView is UICollectionView || scrollView is UITableView
        if isListOrTable, isAnimationOfUIKit == true {
            scrollView.stopScrollingAndZooming()
            isAnimationOfUIKit = nil
        }
        guard scrollView.contentOffset.y != target,
            !followsEnd || !scrollView.isScrollAnimating || isAnimationOfUIKit == true
        else {
            return
        }
        noteMove(from: scrollView.contentOffset.y)
        scrollView.contentOffset.y = target
        if let table = scrollView as? UITableView {
            pendingLayout?.firstCells.append(FirstCell(of: table))
        }
    }

    /// Takes the place from the scroll view, and follows the end if the scroll view is there or the
    /// reader pulls it past the end.
    ///
    /// The content can grow under a finger or during a bounce, so a reader who followed the end can
    /// be above it without having moved. They leave the end once the scroll view moves above the
    /// last end that they were at. A reader who was above the end when the finger lifted also
    /// leaves it once the scroll view decelerates upward.
    ///
    /// All checks allow for a point, because UIKit rounds the offset to whole pixels.
    private func take(from scrollView: UIScrollView) {
        offset = scrollView.contentOffset.y
        let end = Self.end(of: scrollView, growth: 0)
        let isMovedByReader = isTouched(scrollView) || scrollView.isDecelerating
        if offset >= end - 1, isMovedByReader || offset <= end + 1 {
            followsEnd = !Self.isTableViewAtTop(scrollView)
            lastEnd = end
            isAboveEndAfterTouch = false
        } else if isAboveEndAfterTouch {
            followsEnd =
                followsEnd && scrollView.isDecelerating && offset >= observedOffset ?? offset
        } else {
            followsEnd = followsEnd && isMovedByReader && offset >= lastEnd - 1
        }
        takesNextChange = false
        viewWithText = nil
        placeBeforeMove = nil
        offsetBeforeMove = nil
        width = scrollView.bounds.width
    }

    /// Takes the place from the scroll view if its offset moved without a notification, as it
    /// does when the app sets the bounds of the scroll view.
    ///
    /// Before the place has seen the scroll view, it only notes the offset, because the first
    /// change of a reply sets the place.
    func takeUnobservedScroll(in scrollView: UIScrollView) {
        if let observedOffset, scrollView.contentOffset.y != observedOffset,
            !isAtOtherWidth(than: scrollView), !undidMove(scrollView, isReported: false)
        {
            take(from: scrollView)
        }
        observedOffset = scrollView.contentOffset.y
    }

    /// Returns the largest content offset at which the scroll view rests once its content has
    /// grown by `growth` points.
    private static func end(of scrollView: UIScrollView, growth: CGFloat) -> CGFloat {
        let insets = scrollView.adjustedContentInset
        return max(
            -insets.top,
            scrollView.contentSize.height + growth + insets.bottom - scrollView.bounds.height
        )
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

    /// Whether a finger is on the view, if ``onTouchUp`` is not `nil`.
    var isTouched: Bool {
        touchCount > 0
    }

    private var touchCount = 0

    init() {
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false
        delaysTouchesEnded = false
    }

    package override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        if onTouchUp != nil {
            touchCount += touches.count
        }
        onTouchDown?(touches)
        if onTouchUp == nil {
            state = .failed
        }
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
        (hasWaitingBlocks || hasWaitingImages) && window != nil && reply != nil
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
    /// ``order(of:visible:)``, or makes the view of the nearest waiting image when no block waits.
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
            hasWaitingImages = makeNextImageHost()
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
            reply.setHeightAhead(host.height(at: block.frame.width), ofCustomBlock: block.id)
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
