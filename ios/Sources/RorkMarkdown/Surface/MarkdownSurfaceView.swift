package import SwiftUI
package import UIKit
import UIKit.UIGestureRecognizerSubclass

/// A view that draws a ``DocumentLayout`` in tiles near the visible area.
///
/// The view draws only the fragments that are on screen or within half a screen of it, in tiles of
/// at most ``DocumentLayout/maximumTileHeight``. A run of lines that is taller, as a line whose ink
/// reaches far past its box can be, draws in rows of tiles, and only the rows near the visible area
/// get one. It finds the visible area through the nearest enclosing scroll view, so it can sit
/// inside a scroll view or a collection view cell many screens tall. Its intrinsic height is the
/// document's height.
///
/// A tile on screen draws in the frame that first shows it. The tiles in the half screen around it
/// wait in an ``IdleQueue``, nearest first, for main run loop turns with time to spare. A waiting
/// tile that comes on screen draws at once. A cell that scrolls in then draws only its visible
/// tiles in the frame that adds it. The views that renderers of the app draw for closed code blocks
/// in that half screen wait in the same queue to be made and measured. A live view, which shows a
/// block's code as it streams, is made, fed and measured in the layout pass. If a view that the
/// document shows needs a new height, for example after a change of width, the layout pass measures
/// it too.
///
/// The views of closed blocks on screen whose height the document already knows come first, because
/// those blocks show no built-in text. A layout pass makes them while the main run loop turn has
/// run for less than about 5 ms. If any are left, each shows the card box of a built-in code block,
/// at the height that the document gives the view, until a later turn makes its view.
///
/// Block backgrounds are layers below the tiles, one for each block near the visible area. Colors
/// resolve when a tile draws, so a change of appearance or contrast draws the tiles again and
/// recolors the backgrounds without a new layout. A tap on a link calls ``onOpenLink``, and a long
/// press or a right click opens its ``LinkMenu``. VoiceOver reads each fragment as one element,
/// with headings marked as headers and links that can be activated.
///
/// Each code block, each table and each formula wider than its line near the visible area sits on a
/// ``CardView`` card. The card of a code block shows the block's language and a copy button. The
/// tiles of a card scroll sideways when its content is wider than the card. The view keeps the
/// horizontal offset of each card, so the selection moves with the content. VoiceOver reads each
/// fragment of a code block or a table in a frame as wide as the document.
///
/// If ``allowsTextSelection`` is on, the reader selects text with a long press or a double tap
/// and copies it from the edit menu, as in a text view that cannot be edited.
@MainActor
package final class MarkdownSurfaceView: UIView {
    /// The document that the view draws.
    package var layout: DocumentLayout? {
        didSet {
            guard layout !== oldValue else {
                return
            }
            if keepsVisibleContentInPlace, let scrollView {
                scrollAnchor?.takeUnobservedScroll(in: scrollView)
            }
            let change = oldValue.map(anchorChange(replacing:)) ?? (shift: 0, removesAnchor: false)
            oldValue?.removeChangeObserver(self)
            oldValue?.selectedFragments = nil
            layout?.addChangeObserver(self) { [weak self] shift in
                self?.documentDidChange(anchorShift: shift)
            }
            unreportedAnchorShift = 0
            hasChangeToShow = false
            removeAllLayers()
            forgetCards()
            forgetElements()
            if let layout {
                loadCopySymbols(for: layout)
            }
            if change.removesAnchor {
                pendingShift = nil
            }
            scrollAnchor?.stopMovingWithText(of: self)
            positionAtAnchor = nil
            heightAfterLatestPass = nil
            shownResets = layout?.resets ?? 0
            shownUpdateCount = layout?.updateCount ?? 0
            touchedTask = nil
            clearSelection()
            documentDidChange(anchorShift: change.shift, startsOver: change.removesAnchor)
        }
    }

    /// The document whose layout the view shows, or `nil` for a view whose host sets ``layout``.
    ///
    /// The view in a window that got the document last shows it. Every other view that has it is empty,
    /// and shows it again once the views that got it later have left their windows.
    package var document: MarkdownDocument? {
        didSet {
            documentDidSwitch(from: oldValue)
        }
    }

    /// The look that the view gives ``document``, or `nil` until the host knows it.
    package var appearance: DocumentAppearance? {
        didSet {
            isAppearanceApplied = false
        }
    }

    /// Whether ``document`` has ``appearance``.
    var isAppearanceApplied = false

    /// The size that the document had here before another view showed it, or `nil` while this view
    /// shows it.
    var sizeWithoutDocument: CGSize?

    /// Called with a link's destination when the reader taps the link or activates it with
    /// VoiceOver.
    ///
    /// The destination has its backslash escapes and character references resolved, and the
    /// destination of an email autolink starts with `mailto:`.
    package var onOpenLink: ((String) -> Void)?

    /// Called after the document changes, with the distance in points that the content at the top
    /// of the visible area moved down.
    ///
    /// A scroll view that adds the distance to its content offset keeps that content in place.
    package var onAnchorShift: ((CGFloat) -> Void)?

    /// Called when the view invalidates its intrinsic size, for a view around it that has the same
    /// size.
    var onSizeInvalidation: (() -> Void)?

    /// Whether the view sets the document's width to its own width when it lays out.
    ///
    /// A view that owns its document keeps the document at its width. A view of a host's document
    /// leaves the width to the host, so two views of one document at different widths never resize
    /// it in turn.
    package var setsDocumentWidth = true

    /// Whether the view watches the enclosing scroll view for scrolls and for moves.
    ///
    /// A scroll view that places the view itself turns this off before it adds the view, and calls
    /// ``updateAfterMove()`` in each of its layout passes instead.
    var watchesScrollView = true

    /// Whether the view scrolls the enclosing scroll view after a change to the document, so that
    /// the reader keeps their place or keeps following the end.
    ///
    /// The section Keeping the reader's place in `docs/TextEngine.md` gives the rule. The view
    /// scrolls in the layout pass that gives it the document's new height, so the text stays where
    /// it is in every frame. Turn this on when the host sizes the view to its intrinsic height, as
    /// SwiftUI does, unless the host sets the content offset itself.
    package var keepsVisibleContentInPlace = false {
        didSet {
            guard keepsVisibleContentInPlace != oldValue else {
                return
            }
            pendingShift = nil
            updateScrollAnchor()
            updateAnchor()
        }
    }

    /// Whether the host scrolls to the end of the content as the document grows.
    ///
    /// The view then leaves the scroll view alone while the reader is at the end, except after a new
    /// width. In a table view, ``keepsVisibleContentInPlace`` has no effect then.
    package var leavesEndToHost = false {
        didSet {
            if leavesEndToHost != oldValue {
                updateScrollAnchor()
            }
        }
    }

    /// Whether the view lays out the document or updates its layers, so that it reports a change of
    /// the document once that work is done.
    private var isUpdatingLayers = false

    /// Whether the row takes new heights without an animation, from a new width of a collection view
    /// until the row has the exact height for it.
    private var takesHeightsAtOnce = false

    /// The layout that the layers show and the traits that resolved their colors, or `nil` before a
    /// layout pass shows the document.
    private var presentation: Presentation?

    /// The height of the document after the latest layout pass, or `nil` before the first pass
    /// since the view came on screen or got another document.
    private var heightAfterLatestPass: CGFloat?

    /// The check of the height of the view's row.
    private var rowHeightCheck = RowHeightCheck()

    /// Whether the next frame runs ``checkRowHeight()``.
    private var isRowHeightCheckScheduled = false

    /// A comparison of the height of the view's row with the height that the content needs.
    private struct RowHeightCheck {
        /// The requests that the view makes for one height of the document.
        ///
        /// A host can give a cell another height on purpose, so the view stops asking at some
        /// point. With a limit of three, some rows kept a wrong height while the scroll bar was
        /// dragged through long documents (iOS 27.2 simulator, 2026-12-26).
        static let mostRequests = 10

        /// The largest difference that the view accepts between the heights, in points.
        ///
        /// A host can round the height of a cell to a whole point, which adds less than 1 point.
        static let largestDifference: CGFloat = 0.99

        /// Whether the view still has to compare the heights.
        var isPending = false

        /// Whether the document changed its height since the heights were last the same.
        ///
        /// It is also `false` once the view has asked a cell for that change without a comparison.
        var followsChange = false

        /// The height of the document at the latest check.
        var height: CGFloat?

        /// How often the view has asked the cell to measure its content again for ``height``.
        ///
        /// New text starts the count over, even if the document ends at the same height.
        var requests = 0
    }

    /// The cell that a view measures to compare the height of its row, or `nil` between the
    /// comparisons.
    ///
    /// A cell can lay out its Markdown views while it measures its content, for example at another
    /// width. The heights that the documents have in between start no check. A view that keeps such
    /// a height starts one in its next layout pass.
    private static weak var measuredCell: UIView?

    /// The distance that the content at the anchor has moved since the view last called
    /// ``onAnchorShift``.
    private var unreportedAnchorShift: CGFloat = 0

    /// Whether the document changed since the view last reported its height, moved its selection
    /// and reported the distance that the content at the anchor moved.
    private var hasChangeToShow = false

    /// The layout that the layers of a view show.
    private struct Presentation {
        /// The document's ``DocumentLayout/revision`` when the layers showed it.
        var revision: UInt64

        /// The document's height then, in points.
        var height: CGFloat

        /// The traits that resolved the colors of the tiles, backgrounds and cards.
        var traits: UITraitCollection
    }

    /// The clock in seconds that the view starts fades with.
    ///
    /// The default reads `CACurrentMediaTime()`. Tests replace it to look at a fade at a known time.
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

    /// The app's menu for selected text, or `nil` for the menu of the system.
    package var editMenu: MarkdownEditMenu?

    /// What a tap on the box of a task does, or `nil` for boxes that do not react.
    package var taskResponder: TaskResponder? {
        didSet {
            updateTaskPointerView()
        }
    }

    /// Gives the pointer of an iPad its shape on the boxes of tasks, or `nil` while no box reacts.
    var taskPointerView: TaskPointerView?

    /// The task under the finger that touched the view last, or `nil` when it touched none.
    ///
    /// The text can grow until the finger lifts, and another box can then lie under it.
    var touchedTask: MarkdownTask?

    /// Whether the menu of a link to a web page shows a preview, which loads the page.
    package var showsLinkPreviews = false

    /// Whether content fades in that the document gains after the view first shows it.
    package var fadesNewContent = false {
        didSet {
            if fadesNewContent != oldValue {
                removeFades()
                setNeedsLayout()
            }
        }
    }

    /// When the content that the document gained fades in, or `nil` before the view shows the
    /// document.
    private var fades: FadeSchedule?

    /// The changes and the resets of the document that ``fades`` counts in.
    private var fadesVersion: (revision: UInt64, resets: UInt64) = (0, 0)

    /// The texts of the fragments that fade in.
    private var sourceMappedTexts: [LayoutFragmentID: LocatedText] = [:]

    private var fadeEndTimer: Timer?

    /// The selected text, from its start to its end.
    var selection: (start: DocumentTextPosition, end: DocumentTextPosition)? {
        didSet {
            holdSelectedFragmentTexts()
            layout?.selectedFragments = selection.map { ($0.start.fragment, $0.end.fragment) }
            if selection != nil {
                let takesHold = Self.selectingView !== self
                Self.selectingView = self
                if takesHold, let scrollView {
                    scrollAnchor?.readerTookHold(in: scrollView)
                }
            } else {
                if Self.selectingView === self {
                    Self.selectingView = nil
                }
                showHighlight([])
            }
        }
    }

    /// Whether a gesture of UIKit selects text.
    var isInTextInteraction = false

    /// Whether the view updates the handles of the selection at the next frame.
    var waitsToUpdateHandles = false

    /// The texts of the fragments that hold the two ends of the selection, from the layout that the
    /// selection last matched.
    private var selectedFragmentTexts: (start: FragmentText, end: FragmentText)?

    /// Remembers the current texts of the fragments that hold the two ends of the selection.
    func holdSelectedFragmentTexts() {
        guard let selection, let start = layout?.fragmentText(at: selection.start),
            let end = layout?.fragmentText(at: selection.end)
        else {
            selectedFragmentTexts = nil
            return
        }
        selectedFragmentTexts = (start, end)
    }

    /// Returns whether the text before both ends of the selection is the text that the selection
    /// last matched.
    func selectionKeepsItsText() -> Bool {
        guard let selection, let layout, let texts = selectedFragmentTexts else {
            return false
        }
        return layout.hasSameText(before: selection.start, as: texts.start)
            && layout.hasSameText(before: selection.end, as: texts.end)
    }

    /// The part of the view that ``highlightedRects`` cover, or `.null` before there are any.
    ///
    /// The view highlights only the text near its visible part, so a long selection costs as much as
    /// that part each time the text grows. A scroll that shows more than this part has the view find
    /// the rectangles again.
    var selectionArea = CGRect.null

    /// Returns the part of the view where it highlights selected text, which is the part that the
    /// reader sees with half its height above and below it.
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

    /// The height of the scroll view's content before the latest change of the document, or `nil` if the
    /// view had no layout pass with its document before that change.
    ///
    /// The view of a new row takes its first height then, which is no growth of a document. A later change
    /// does not always replace ``anchorBeforeGrowth``, because the row can have its height before the view.
    private var contentHeightBeforeChange: CGFloat?

    /// Where the view was before a document in its cell got a height that the cell has not taken
    /// yet, or `nil` before a document has changed in a cell.
    private var anchorBeforeGrowth: AnchorBeforeGrowth?

    /// Where a view was before a document in its cell grew, and how far it has scrolled for that.
    private struct AnchorBeforeGrowth {
        let cellHeight: CGFloat
        let height: CGFloat
        let top: CGFloat
        var scrolledDistance: CGFloat = 0
    }

    /// Where the view was when it last set the anchor of its document, or `nil` if it has not set it
    /// or is in no cell of a collection view.
    ///
    /// The view keeps it up to date while the place moves with its text, although the anchor then stays.
    private var positionAtAnchor: PositionInCell?

    /// The reader's place in the enclosing scroll view, or `nil` while
    /// ``keepsVisibleContentInPlace`` is off.
    ///
    /// The views in one scroll view that have it on share the place. It ends with the last of
    /// them, so a view that turns it on again never scrolls to where the reader was before.
    private var scrollAnchor: ScrollAnchor?

    /// The document's ``DocumentLayout/resets`` when the view last saw a change of it.
    private var shownResets: UInt64 = 0

    /// The document's ``DocumentLayout/updateCount`` when the view last saw a change of it.
    private var shownUpdateCount: UInt64 = 0

    /// Opens links and runs the action of tasks.
    private let tap = UITapGestureRecognizer()

    /// The menu of links, or `nil` until a touch or a click lands on a link.
    private var linkMenu: LinkMenu?

    private var tiles: [TileKey: TileLayer] = [:]
    private var reusableTiles: [TileLayer] = []

    /// Holds the block backgrounds below every tile.
    private let backgroundContainer = CALayer()

    /// The highlight of the selected text outside of cards.
    let highlight = SelectionHighlight()

    /// The color of the highlight that a scroll view gives the documents that it shows, or `nil` for the
    /// one that UIKit gives this view.
    var selectionHighlightColor: UIColor?

    /// The rectangles of the selected text near the visible part of the view.
    var highlightedRects: [DocumentSelectionRect] = []

    /// Holds the cards, below the views that show the selection.
    private let cardContainer = PassthroughView()

    /// The cards near the visible area, by their ids.
    ///
    /// ``CardPool`` gives the rule that decides who owns a card that the view no longer shows.
    private(set) var cardViews: [CardID: CardView] = [:]

    /// The hidden card that the view keeps for its next block, as ``CardPool`` describes.
    private var spareCard: CardView?

    /// Whether the view builds cards at the next frame for the first screen that a job lays out.
    private var preparesCards = false

    /// How far in points the reader scrolled each card sideways, as its
    /// ``CardView/contentOffset``, by the ids of the cards.
    ///
    /// A card keeps its offset while it leaves the visible area and comes back. The offsets of
    /// blocks and parts of formulas that no longer have a card stay until the view shows another
    /// document or the document resets. A card that ``PlacedCard/lacksLines`` leaves its offset as
    /// it is, because its content can be too narrow for it.
    private(set) var cardOffsets: [CardID: CGFloat] = [:]

    /// The waits that end the check marks of copy buttons, by the ids of their blocks.
    private var copyConfirmations: [UInt64: Task<Void, Never>] = [:]

    /// The document's ``DocumentLayout/resets`` when the view last dropped the state of its cards.
    private var cardResets: UInt64 = 0

    /// The views of the code blocks near the visible area that renderers of the app draw, by the
    /// ids of their blocks.
    private var customHosts: [UInt64: CustomBlockHost] = [:]

    /// The views of the images near the visible area that a renderer of the app draws, by the
    /// ``PlacedImage/id`` of the images.
    private(set) var imageHosts: [UInt32: ImageHost] = [:]

    /// The environment that the SwiftUI views of renderers read.
    ///
    /// If it is `nil`, the views read only what their hosting controllers get from traits.
    private var rendererEnvironment: EnvironmentValues?

    /// Whether ``rendererEnvironment`` changed since the views of renderers that exist got it.
    private var hasEnvironmentToShow = false

    /// The queue that draws the tiles near the visible area and makes and measures the views of
    /// renderers there, in the main thread's spare time.
    package var idleQueue = IdleQueue.main

    /// Whether the view of a closed block near the visible area waits to be made or measured.
    ///
    /// Until it is measured, the document shows the built-in block, or the view keeps its height.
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

    /// What VoiceOver reads for the fragments outside tables.
    private var accessibilityByFragment: [LayoutFragmentID: FragmentAccessibility] = [:]

    /// The first words of a document with tasks, or `nil` for a document without tasks.
    private var taskWords: FragmentAccessibility.Words? {
        didSet {
            if taskWords?.serials != oldValue?.serials {
                taskLanguage = nil
            }
        }
    }

    /// The language of ``taskWords`` once VoiceOver has read a task.
    private var taskLanguage: FormulaAccessibility.Language?

    /// The VoiceOver elements of the row at the top of each code block, by the cards of the blocks.
    private var codeHeaders:
        [CardID: (language: CardContentAccessibilityElement, button: CopyCodeAccessibilityElement)] =
            [:]

    /// The VoiceOver containers of the tables, by the cards of the tables.
    private var tableElements: [CardID: TableAccessibilityElement] = [:] {
        didSet {
            for (id, table) in oldValue where tableElements[id] !== table {
                table.retire()
            }
        }
    }

    /// Observes the enclosing scroll view's content offset, moves the document's anchor and asks
    /// for a layout pass, which updates the tiles.
    ///
    /// The view does not draw when the offset changes. A collection view that sizes a cell above
    /// the visible area changes its content offset first and then moves the cells below in the
    /// same transaction, and the view learns of no move of its cell. The layout pass runs after
    /// both, so the view works from the visible area that the frame shows. The anchor moves at
    /// once, because a layout job that completes before the layout pass reports its change from the
    /// anchor.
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

    /// Observes the layer that hides the view while the view rests, or `nil` while the view watches
    /// the scroll view.
    ///
    /// A list keeps the cell of a row that left the screen in its window, hidden, and can show it
    /// again without a word to the views in the cell. UIKit then changes the layer, so an observer of
    /// the view's own `isHidden` would hear nothing (iOS 26.5 and 27.2 simulators, 2026-12-30). It does
    /// so only on the main thread, so the observer runs on the main actor.
    ///
    /// The notification lets the view show its text in the commit that shows the cell. The view only
    /// asks to be displayed then, because a list can show the cell in the middle of its layout, before
    /// the cell has its place. UIKit does not promise the notification, so ``needsLayoutAfterMove()``
    /// also looks whether the view is still hidden, at the end of each turn of the main run loop.
    /// Without the notification, the text comes right after the commit.
    private var hiddenLayerObservation: NSKeyValueObservation?

    /// The top of the visible area, in the view's coordinates, that the document's anchor stands for
    /// while the view rests.
    private var visibleTopAtRest: CGFloat = 0

    /// Whether the view shows nothing in a hidden cell and does not watch the scroll view.
    ///
    /// A list can keep dozens of cells for other rows, and each of them took part in every step of a
    /// scroll otherwise. The view rests until its next layout pass. It takes one when the cell
    /// shows again, and also when its document or its size changes.
    fileprivate var isResting: Bool {
        hiddenLayerObservation != nil
    }

    /// The visible part of the view in its latest layout pass, or `nil` before the first pass since
    /// the view changed windows.
    private var latestPassArea: CGRect?

    /// The visible part of the view from before an animation that resizes the scroll view, or `nil`
    /// once a layout pass has run after the animation.
    private var areaBeforeResize: CGRect?

    /// The text of a fragment with its places in the source.
    private struct LocatedText {
        /// The layout that the text belongs to.
        var layout: any LayoutFragment

        var text: SourceMappedText

        /// The part of the source that the fragment covers.
        var source: Range<Int>
    }

    /// Names a tile across the layouts of its fragment.
    private struct TileKey: Hashable {
        var fragment: LayoutFragmentID

        /// The index in ``PlacedFragment/lineRuns`` of the lines that the tile draws, or `nil` for
        /// a tile of a wide formula.
        var run: Int?

        /// The formula that the tile draws, or `nil` for a tile of a run of lines.
        var formulaPiece: FormulaPieceID?

        /// The index of the tile's row in the area that the run or the formula draws, which is 0
        /// unless the area is taller than ``DocumentLayout/maximumTileHeight``, as a line whose ink
        /// reaches far past its box can be.
        var row: Int

        /// The index of the tile's column, which is 0 unless what the tile draws is wider than its
        /// card.
        var column: Int
    }

    /// A part of a fragment that draws in tiles of its own.
    private struct TilePart {
        var content: TileLayer.Content

        /// The index in ``PlacedFragment/lineRuns`` of the lines, or `nil` for a wide formula.
        var run: Int?

        /// The card that the part scrolls on, or `nil` for a part without one.
        var card: CardID?

        /// The area that the part draws, in the fragment's coordinates.
        var drawing: CGRect

        /// Returns the part of a fragment's wide formula.
        static func formula(_ card: FormulaCard, of fragment: PlacedFragment) -> Self {
            Self(
                content: .formula(card),
                card: CardID(block: fragment.id.block, formulaPiece: card.id),
                drawing: CGRect(
                    x: card.content.lowerBound,
                    y: card.frame.minY,
                    width: card.content.upperBound - card.content.lowerBound,
                    height: card.frame.height
                )
            )
        }

        /// Returns the parts of a fragment's lines that draw into a band of heights, without its
        /// wide formulas.
        ///
        /// A long paragraph has thousands of lines, so a pass must not go through all of them. A
        /// fragment with a single run, as a table row is, gives it without a search.
        ///
        /// - Parameters:
        ///   - fragment: The fragment that holds the lines.
        ///   - heights: Distances in points in the coordinates that `top` is in.
        ///   - top: The height of the fragment's top.
        /// - Returns: The parts in the order of the lines.
        static func lines(
            of fragment: PlacedFragment,
            drawingIn heights: Range<CGFloat>,
            placedAt top: CGFloat
        ) -> [Self] {
            let runs = fragment.lineRuns
            var near = runs.indices
            if runs.count > 1 {
                let lines = fragment.layout.lineIndices(drawingIn: heights, placedAt: top).ranges
                guard let first = lines.first?.lowerBound, let end = lines.last?.upperBound else {
                    return []
                }
                let start = runs.partitioningIndex { $0.upperBound > first }
                near = start..<runs.partitioningIndex { $0.lowerBound >= end }
            }
            let drawing = fragment.layout.drawingBounds
            return near.map { index in
                let run = runs[index]
                let top = fragment.layout.top(ofLines: run)
                return Self(
                    content: .lines(run),
                    run: index,
                    card: fragment.card,
                    drawing: CGRect(
                        x: drawing.minX,
                        y: top,
                        width: drawing.width,
                        height: fragment.layout.bottom(ofLines: run) - top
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
        layer.insertSublayer(highlight.layer, above: backgroundContainer)
        addSubview(cardContainer)
        cardContainer.layer.addSublayer(highlight.upperLayer)
        tap.addTarget(self, action: #selector(didTap))
        tap.delegate = self
        addGestureRecognizer(tap)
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
            view.setNeedsLayout()
            view.updateHighlightColor()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MarkdownSurfaceView is created in code only.")
    }

    /// The document's height, rounded up to whole pixels.
    package override var intrinsicContentSize: CGSize {
        let scale = max(1, traitCollection.displayScale)
        let documentHeight = layout?.height ?? sizeWithoutDocument?.height ?? 0
        let height = (documentHeight * scale).rounded(.up) / scale
        return CGSize(width: UIView.noIntrinsicMetric, height: height)
    }

    /// Invalidates the size and calls ``onSizeInvalidation``.
    package override func invalidateIntrinsicContentSize() {
        super.invalidateIntrinsicContentSize()
        onSizeInvalidation?()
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

    /// Takes the new tint color for the highlight.
    package override func tintColorDidChange() {
        super.tintColorDidChange()
        updateHighlightColor()
    }

    /// Finds the enclosing scroll view and asks for a layout pass, which draws the visible tiles.
    ///
    /// The hosting controllers of the renderers' views become children of the page's controller
    /// again.
    /// The text interaction follows at the next frame if ``allowsTextSelection`` is on.
    package override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            removeHiddenCards()
            layout?.updateHeightsOffScreen()
            document?.viewDidLeaveWindow(self)
        } else {
            takeDocument()
            setParentOfHostingControllers(pageController)
            heightAfterLatestPass = nil
        }
        observeScrollView()
        removeFades()
        latestPassArea = nil
        areaBeforeResize = nil
        if window == nil || scrollView == nil || !watchesScrollView {
            ViewMoveObserver.main.remove(self)
        } else {
            ViewMoveObserver.main.add(self)
        }
        setNeedsLayout()
        addTextInteractionAtNextFrame()
    }

    /// Lays the document out at the view's width and draws the visible tiles.
    ///
    /// The card of a table keeps an earlier width until its rows are laid out again. The view cuts
    /// it off at its bounds.
    package override func layoutSubviews() {
        super.layoutSubviews()
        endRest()
        isUpdatingLayers = true
        defer { isUpdatingLayers = false }
        let heightBeforePass = intrinsicContentSize.height
        if let scrollView {
            scrollAnchor?.takeNewWidth(of: scrollView)
            scrollAnchor?.moveWithText(of: self, in: scrollView)
        }
        if setsDocumentWidth, let layout, bounds.width > 0, layout.width != bounds.width {
            let anchor = layout.anchor
            let height = layout.height
            layout.setWidth(bounds.width)
            takesHeightsAtOnce = keepsVisibleContentInPlace && listTakesNewWidth
            if movesOffset, layout.estimatesNewWidths {
                moveText(by: keepsEndInPlace ? layout.height - height : layout.anchor - anchor)
            }
        }
        performPendingScroll()
        updateAreaBeforeResize()
        latestPassArea = visibleRect()
        layoutVisibleArea()
        showLatestLayout()
        updateTiles()
        showLatestLayout()
        clipsToBounds = cardViews.values.contains { $0.frame.maxX > layout?.width ?? 0 }
        if let layout, window != nil, layout.waitsForFirstScreen {
            prepareCards(for: layout)
        }
        if window != nil {
            setParentOfHostingControllers(pageController)
            layout?.didDraw()
            if setsDocumentWidth {
                layout?.estimatesNewWidths = scrollView?.isListOrTable == true
            }
            layer.setNeedsDisplay()
        }
        let height = intrinsicContentSize.height
        if Self.measuredCell == nil || Self.measuredCell !== enclosingCell {
            if heightAfterLatestPass == nil {
                rowHeightCheck = RowHeightCheck(isPending: true)
            }
            if height != heightBeforePass || height != heightAfterLatestPass ?? height {
                rowHeightCheck.isPending = true
                rowHeightCheck.followsChange = true
            }
            heightAfterLatestPass = height
        }
        if rowHeightCheck.isPending {
            checkRowHeightAtNextFrame()
        }
        if let table = scrollView as? UITableView, table.animatesWidth {
            endGrowthFromNothing()
            scrollAnchor?.keepEndOnScreen(in: table)
        }
    }

    /// Compares the height of the row with the height that the content needs at the next frame, and
    /// makes the cell measure its content again if they differ.
    ///
    /// SwiftUI asks its cell to do that too, but the list can ignore the request. UIKit measures
    /// the cells of a list again at most twice between two commits and ignores every further
    /// request (iOS 26.5 and 27.2 simulators, 2026-12-26). A jump can use up both, because the
    /// documents that it shows get their exact heights in steps. In a cell with Auto Layout, or in
    /// a cell whose view has the exact height from the start, nothing else asks. The row would keep
    /// the earlier height in all of these cases.
    ///
    /// The list can ignore the request of the view for the same reason, so the view compares the
    /// heights again at the frame after each request.
    private func checkRowHeightAtNextFrame() {
        guard !isRowHeightCheckScheduled, window != nil, let layout, enclosingCell != nil,
            !listKeepsRowHeights
        else {
            return
        }
        isRowHeightCheckScheduled = true
        layout.nextFrame { [weak self] in
            self?.isRowHeightCheckScheduled = false
            self?.checkRowHeight()
        }
    }

    /// Makes the enclosing cell measure its content again if the row has another height than the
    /// content.
    ///
    /// The check waits for a later layout pass while the cell has no row yet. It also waits while
    /// the row is under the status bar. UIKit adds the safe area to the margins there, so the
    /// height depends on the place of the row. If the document changed its height, the view asks
    /// the cell once without a comparison. It also asks a header or a footer of a collection view
    /// once, because the height that the list gives it is not known.
    private func checkRowHeight() {
        let isInHeaderOrFooter = isInHeaderOrFooter
        guard rowHeightCheck.isPending, window != nil, let cell = enclosingCell,
            isInHeaderOrFooter || !isInCellWithoutRow
        else {
            return
        }
        let height = intrinsicContentSize.height
        if height != rowHeightCheck.height {
            rowHeightCheck.height = height
            rowHeightCheck.requests = 0
        }
        guard rowHeightCheck.requests < RowHeightCheck.mostRequests else {
            rowHeightCheck.isPending = false
            return
        }
        let isUnderBar = cell.safeAreaInsets.top != 0 || cell.safeAreaInsets.bottom != 0
        guard !isUnderBar, let missingHeight = missingHeight(of: cell) else {
            let asks =
                rowHeightCheck.followsChange || isInHeaderOrFooter && rowHeightCheck.requests == 0
            rowHeightCheck.isPending = isUnderBar
            rowHeightCheck.followsChange = false
            if asks {
                rowHeightCheck.requests += 1
                cell.invalidateIntrinsicContentSize()
            }
            return
        }
        guard abs(missingHeight) > RowHeightCheck.largestDifference else {
            rowHeightCheck.isPending = false
            rowHeightCheck.followsChange = false
            return
        }
        rowHeightCheck.requests += 1
        cell.invalidateIntrinsicContentSize()
        checkRowHeightAtNextFrame()
    }

    /// Whether the enclosing list ignores every request of a cell to measure its content again.
    private var listKeepsRowHeights: Bool {
        switch scrollView {
        case let list as UICollectionView:
            list.selfSizingInvalidation == .disabled
        case let table as UITableView:
            table.selfSizingInvalidation == .disabled
        default:
            false
        }
    }

    /// Whether a collection view shows the view in a header or a footer.
    ///
    /// The lookup of headers and footers also finds the cells of rows (iOS 27.2 simulator,
    /// 2026-12-26).
    private var isInHeaderOrFooter: Bool {
        guard let list = scrollView as? UICollectionView,
            let view = enclosingCell as? UICollectionReusableView
        else {
            return false
        }
        let row = (view as? UICollectionViewCell).flatMap(list.indexPath(for:))
        return row == nil && list.indexPath(forSupplementaryView: view) != nil
    }

    /// Returns the points that the list would add to the height of a row if it measured the cell
    /// again, or `nil` if that is not known.
    ///
    /// A collection view asks its cell for its preferred attributes, and a subclass can return
    /// another height there than the one that its content needs.
    ///
    /// If the cell leaves the document at the width of another attempt, the view lays the cell out
    /// again. The next measurement of the list then starts at the width of the row. The view also
    /// takes another layout pass, which starts a check if the document has kept another height.
    private func missingHeight(of cell: UIView) -> CGFloat? {
        let earlierHeight = intrinsicContentSize.height
        Self.measuredCell = cell
        defer {
            if intrinsicContentSize.height != earlierHeight {
                cell.layoutIfNeeded()
                setNeedsLayout()
            }
            Self.measuredCell = nil
        }
        if let list = scrollView as? UICollectionView {
            guard let cell = cell as? UICollectionViewCell, let path = list.indexPath(for: cell),
                let attributes = list.layoutAttributesForItem(at: path)?.copy()
                    as? UICollectionViewLayoutAttributes
            else {
                return nil
            }
            let height = attributes.size.height
            return cell.preferredLayoutAttributesFitting(attributes).size.height - height
        }
        let height = cell.bounds.height
        let neededHeight = cell.systemLayoutSizeFitting(
            CGSize(width: cell.bounds.width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        ).height
        return neededHeight > 0 ? neededHeight - height : nil
    }

    /// Keeps the text on screen where it is while an animation gives the view a new width.
    ///
    /// The text is at its new place in the document at once, but the animation scrolls there from
    /// the old place. The view therefore starts the animation as far away from its place as the
    /// text moved. Without an animation, the call only moves the areas that the reader still sees. It
    /// also does if ``replaceAnimationsOfRows()`` slides the whole content.
    ///
    /// The text on screen changes its height too, so only one line of it can stay in place. For a
    /// reader at the end that is the last one, because the end stays at the bottom of the screen. If
    /// all of the content fitted on the screen, it was at the top, and the first line stays in place.
    ///
    /// - Parameter distance: The distance that the new width moved the text at the reader's place.
    private func moveText(by distance: CGFloat) {
        guard distance != 0 else {
            return
        }
        latestPassArea?.origin.y += distance
        areaBeforeResize?.origin.y += distance
        guard !startsTurnAtScrollAnchor, !startsTurnAtEnd else {
            return
        }
        let center = center
        UIView.performWithoutAnimation {
            self.center.y -= distance
        }
        self.center = center
    }

    /// Shows the rows of a collection view at their new places at once after a new width, and slides
    /// the whole content there instead.
    ///
    /// UIKit animates the place and the height of each row, but the text in a row takes its new
    /// lines at once. The rows would then run over each other, and the line at the reader's place
    /// would leave it. SwiftUI animates only a part of what UIKit does, and a row that gets its height
    /// in steps gets another animation on another curve for each step. The line would start up to 140
    /// points from its place and then slide back (iOS 26.5 and 27.2 simulators, 2026-12-27).
    ///
    /// So the view removes the vertical part of these animations. The text then moves as one piece,
    /// and one animation of the content offset moves it. For a reader at the end, that is the last
    /// line, which stays at the bottom of the screen. For any other reader, it is the line at their
    /// place, which starts where it was. If its new place is another one, it slides there.
    ///
    /// Heights that become exact later get no animation at all, because the text at the reader's
    /// place does not move then.
    ///
    /// The method does nothing if the app scrolls in the turn, because the content then moves away
    /// from the line.
    private func replaceAnimationsOfRows() {
        guard let list = scrollView as? UICollectionView, let layout, let scrollAnchor else {
            return
        }
        if startsTurnAtScrollAnchor {
            scrollAnchor.endVerticalMoves(in: list)
            let line = convert(CGPoint(x: 0, y: layout.anchor), to: list).y
            list.slideContent(
                by: line - list.contentOffset.y - scrollAnchor.distanceAtEarlierWidth
            )
        } else if startsTurnAtEnd {
            scrollAnchor.endVerticalMoves(in: list)
            scrollAnchor.slideToEnd(of: list)
        } else if takesHeightsAtOnce, !list.startsWidthAnimation, movesOffset {
            scrollAnchor.endVerticalMoves(in: list)
        }
        takesHeightsAtOnce =
            takesHeightsAtOnce && (layout.isHeightEstimated || rowHeightCheck.isPending)
    }

    /// Whether the view is in a collection view that takes a new width or that UIKit animates to one.
    ///
    /// The first width of a view in a row that the app adds is no new width of the collection view.
    private var listTakesNewWidth: Bool {
        guard let list = scrollView as? UICollectionView else {
            return false
        }
        return list.animatesWidth || scrollAnchor?.isSettlingAtNewWidth == true
    }

    /// Removes the vertical part of the new animations of the view and of the views around it.
    fileprivate func endVerticalMoves(in list: UICollectionView) {
        endGrowthFromNothing()
        for layer in sequence(first: layer, next: \.superlayer).prefix(while: { $0 !== list.layer })
        {
            layer.endVerticalMoves(of: ["position", "bounds.size"])
        }
    }

    /// Whether UIKit is about to animate a collection view to a new width, and the view holds the line
    /// at the reader's place and does not scroll to the end.
    private var startsTurnAtScrollAnchor: Bool {
        guard let list = scrollView as? UICollectionView, list.startsWidthAnimation,
            let scrollAnchor, scrollAnchor.viewAtEarlierWidth === self, movesOffset
        else {
            return false
        }
        return !scrollAnchor.returnsToEnd(of: list, hasSelection: hasSelection(in: list))
    }

    /// Whether UIKit is about to animate a collection view to a new width for a reader at the end.
    private var startsTurnAtEnd: Bool {
        (scrollView as? UICollectionView)?.startsWidthAnimation == true && keepsEndInPlace
            && scrollAnchor?.followedEndAtEarlierWidth == true
    }

    /// Makes the document keep the heights of its blocks off screen while UIKit animates the
    /// enclosing collection view to a larger width.
    ///
    /// Without that, a long document takes its whole new height in the animation. If the content
    /// gets shorter by more than a screen, the collection view drops the rows below the reader. It
    /// puts them at their new places at once, while the offset still has thousands of points to go.
    /// Part of the screen then stays blank for most of the animation (iOS 26.5 and 27.2 simulators,
    /// 2026-12-26). At a smaller width, the content gets longer and the screen stays filled.
    ///
    /// The heights follow in ``updateHeightsOffScreen()`` once the animation has ended, or before that
    /// if the view leaves its window.
    ///
    /// The document takes all its heights at once if ``keepsVisibleContentInPlace`` is off. The host
    /// then sets the content offset by the heights that it finds during the animation.
    package func keepHeightsOffScreenDuringWidthAnimation() {
        if window != nil, keepsVisibleContentInPlace,
            let list = scrollView as? UICollectionView, list.animatesToLargerWidth
        {
            layout?.keepHeightsOffScreen()
        }
    }

    /// Whether the document still keeps heights off screen, although the animation has ended.
    var canUpdateHeightsOffScreen: Bool {
        layout?.keepsHeightsOffScreen == true && scrollView?.animatesWidth != true
    }

    /// Gives the blocks of the document off screen the heights that they waited with, and the row
    /// its new height without an animation.
    ///
    /// UIKit animates the new height of a row unless animations are off when the cell is first told
    /// to measure its content again (iOS 27.2 simulator, 2026-12-26). SwiftUI tells the cell later,
    /// so the view does it here.
    func updateHeightsOffScreen() {
        if let scrollView {
            scrollAnchor?.startMovingWithVisibleText(in: scrollView)
        }
        UIView.performWithoutAnimation {
            enclosingCell?.invalidateIntrinsicContentSize()
            layout?.updateHeightsOffScreen()
        }
    }

    /// Lays the view out again if a view around it moved it after its latest layout pass.
    ///
    /// Core Animation displays the layers of a commit after it has laid out every view, so the
    /// commit already shows the text at the place where the view ended up. By then, UIKit has also
    /// added its animations for every row. Each layout pass marks the layer for display. The layer
    /// itself draws nothing.
    package override func display(_ layer: CALayer) {
        if needsLayoutAfterMove() {
            setNeedsLayout()
            layoutIfNeeded()
        }
        replaceAnimationsOfRows()
        restIfHidden()
    }

    /// Updates the document's anchor and asks for a layout pass if the view moved after its latest
    /// one.
    func updateAfterMove() {
        if needsLayoutAfterMove() {
            updateAnchor()
            setNeedsLayout()
        }
    }

    /// Returns whether the view needs a layout pass because it moved after its latest one.
    ///
    /// UIKit lays the view out when its own size changes, but not when a view around it moves. A
    /// cell that takes a new height in steps can move the view by more than a screen, for example.
    /// A view that is more than half a screen away from the visible area before and after a move
    /// needs no pass, and the move then only updates the document's anchor.
    ///
    /// While an animation shows the move, the reader still sees the part that was visible before,
    /// and a pass can drop text there that is not visible at the new place. The view then needs the
    /// pass only once the animation ends. The document's anchor takes the new place at once, because
    /// the document can change before that.
    ///
    /// A view that rests needs a pass only once it is no longer hidden. Until then, its anchor also
    /// follows a move that UIKit has not reported, such as a new origin of the scroll view's bounds.
    func needsLayoutAfterMove() -> Bool {
        guard !isResting else {
            followScrollAtRest()
            return !isInHiddenView
        }
        if areaBeforeResize != nil, !isScrollViewResizedByAnimation, !isMovedByAnimation {
            return true
        }
        let visible = visibleRect()
        guard let latestPassArea, visible != latestPassArea else {
            return false
        }
        guard isNear(latestPassArea) || isNear(visible) else {
            self.latestPassArea = visible
            if layout?.anchorOwner === self {
                updateAnchor()
            }
            return false
        }
        let shown = latestPassArea.intersection(bounds)
        guard !shown.isEmpty, !visible.contains(shown), isMovedByAnimation else {
            return true
        }
        if layout?.anchorOwner === self {
            updateAnchor()
        }
        return false
    }

    /// Whether the view shows nothing and is still too far from the visible area to show something
    /// after a scroll.
    ///
    /// Such a view needs no layout pass for the scroll. That holds for most cells that a list hides and
    /// keeps for other rows. A list can also give such a cell to a row in the same commit, so the view
    /// asks to be displayed, and ``display(_:)`` looks for a move once every view is laid out.
    fileprivate var staysOffScreen: Bool {
        pendingShift == nil && isFarOffScreen
    }

    /// Whether the view shows nothing and is still too far from the visible area to show something
    /// after a scroll, although it can still have to scroll for a change of its document.
    private var isFarOffScreen: Bool {
        presentation == nil && !isNear(visibleRect())
            && scrollAnchor?.movesWithText(of: self) != true && !isScrollViewResizedByAnimation
    }

    /// Stops watching the scroll view if a hidden view holds this one and this one shows nothing.
    ///
    /// The views of one scroll view move the reader's place as they see it scroll, so the last one
    /// that watches it goes on. A scroll that waits for the document's height in the view does not
    /// keep the view from resting, because the view gets that height only in a layout pass.
    private func restIfHidden() {
        guard offsetObservation != nil, isFarOffScreen,
            pendingShift == nil || !hasDocumentHeight,
            let hiddenView = sequence(first: self as UIView, next: \.superview).first(
                where: \.isHidden
            ),
            scrollAnchor?.isInTurn != true, scrollAnchor?.isWatched(byOtherThan: self) != false
        else {
            return
        }
        offsetObservation = nil
        contentSizeObservation = nil
        visibleTopAtRest = visibleRect().minY
        hiddenLayerObservation = hiddenView.layer.observe(\.isHidden) { [weak self] layer, _ in
            guard !layer.isHidden else {
                return
            }
            MainActor.assumeIsolated {
                self?.layer.setNeedsDisplay()
            }
        }
    }

    /// Watches the scroll view again if the view rested.
    fileprivate func endRest() {
        guard isResting else {
            return
        }
        hiddenLayerObservation = nil
        watchScrollView()
        endGrowthOfCell()
        updateAnchor()
    }

    /// Moves the document's anchor with the scroll view while the view rests, so that a change of the
    /// document still reports how far it moved the text at the anchor.
    fileprivate func followScrollAtRest() {
        let visibleTop = visibleRect().minY
        guard let scrollView, visibleTop != visibleTopAtRest,
            scrollAnchor?.isAtOtherWidth(than: scrollView) != true
        else {
            return
        }
        if let layout, layout.anchorOwner === self {
            layout.anchor += visibleTop - visibleTopAtRest
        }
        visibleTopAtRest = visibleTop
    }

    /// Returns whether a part of the view is at most half a screen away from a visible area.
    private func isNear(_ visible: CGRect) -> Bool {
        let shown = includingAreaBeforeResize(visible)
        return shown.insetBy(dx: 0, dy: -shown.height / 2).intersects(bounds)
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

    /// Scrolls the enclosing scroll view as ``keepsVisibleContentInPlace`` describes, once the view
    /// has the document's height.
    ///
    /// Until the host gives the view its new height, the content below the view has not moved, so
    /// scrolling earlier would move the visible text for a frame. ``scrollsBeforeRowHasHeight(by:)`` is the
    /// exception, because the visible text is in this view then. A collection view that scrolled
    /// for the new height itself also has to take the height into its content first, because the
    /// end of the content is not known before.
    ///
    /// A cell can take the height later than its view, and the content later than the cell. If the
    /// reader follows the end, the views then scroll again once the content has grown. They must not
    /// scroll again before, because a table view that inserts rows ignores the scroll and still asks
    /// for another layout pass.
    private func performPendingScroll() {
        let hasHeight = hasDocumentHeight && scrollAnchor?.awaitsContentSize != true
        guard let shift = pendingShift, hasHeight || scrollsBeforeRowHasHeight(by: shift) else {
            return
        }
        pendingShift = nil
        if let scrollView, let scrollAnchor {
            let distance = isInCellWithoutRow ? 0 : shift
            scrollAnchor.scroll(
                scrollView,
                by: distance,
                hasSelection: hasSelection(in: scrollView)
            )
            anchorBeforeGrowth?.scrolledDistance += distance
            if scrollAnchor.followsEnd, hasGrowthBeforeContent, !isInCellWithoutRow {
                scrollAnchor.scrollsAfterContentGrows = true
            }
        }
    }

    /// Whether the host has given the view the height of its document, up to a pixel.
    ///
    /// In a row with a separator line, the view can also be taller than its document by
    /// ``separatorHeight``, up to a pixel.
    private var hasDocumentHeight: Bool {
        let excess = bounds.height - intrinsicContentSize.height
        return [0, separatorHeight].contains {
            abs(excess - $0) <= 1.01 / max(1, traitCollection.displayScale)
        }
    }

    /// The points that a table view adds to a row that sizes itself for its separator line, or 0 if it
    /// draws no lines.
    ///
    /// UIKit adds the line's height to the one that the content of the cell needs, and Auto Layout then
    /// gives all of it to the content. The line is one point high at every scale of the screen (iOS 26.5 and
    /// 27.2 simulators, 2026-12-30).
    ///
    /// The view cannot tell whether the app sets the height of the row instead. If its document then gets
    /// one point shorter, the view scrolls before the row has the new height, and the table view moves to
    /// its new end by itself.
    private var separatorHeight: CGFloat {
        guard let table = scrollView as? UITableView, table.separatorStyle != .none,
            enclosingCell is UITableViewCell
        else {
            return 0
        }
        return 1
    }

    /// Returns whether the view scrolls in a turn of a collection view before its row has the document's
    /// height.
    ///
    /// The place moves with the text of this document, also if the row centers the view until it has the
    /// height. UIKit does not always measure the row again in the frame of the new width (iOS 26.5 and 27.2
    /// simulators, 2026-12-30). A scroll in the next frame would be part of UIKit's animation, and the text
    /// would slide in from far away.
    private func scrollsBeforeRowHasHeight(by shift: CGFloat) -> Bool {
        guard let list = scrollView as? UICollectionView, let scrollAnchor else {
            return false
        }
        return scrollAnchor.isInTurn && scrollAnchor.movesWithText(of: self)
            && scrollAnchor.reachesPlace(in: list, shift: shift)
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
        guard let anchorBeforeGrowth,
            enclosingCell?.bounds.height == anchorBeforeGrowth.cellHeight
        else {
            return 0
        }
        return bounds.height - anchorBeforeGrowth.height
    }

    /// Whether the view has another height than before a change of a document in its cell, and the content
    /// of the scroll view has not taken it yet.
    ///
    /// With Auto Layout, a table view gives a new height to the cell and to the view in one layout pass, and
    /// adds it to its content after that (iOS 26.5 and 27.2 simulators, 2026-12-30).
    private var hasGrowthBeforeContent: Bool {
        guard growthBeforeCell == 0 else {
            return true
        }
        guard let anchorBeforeGrowth, let table = scrollView as? UITableView else {
            return false
        }
        return bounds.height != anchorBeforeGrowth.height
            && table.contentSize.height == contentHeightBeforeChange
    }

    /// The distance that the view has scrolled for changes whose growth its cell has not taken yet.
    fileprivate var distanceScrolledBeforeCell: CGFloat {
        growthBeforeCell == 0 ? 0 : anchorBeforeGrowth?.scrolledDistance ?? 0
    }

    /// Notes where the view is before a document in its cell grows.
    fileprivate func noteAnchorBeforeGrowth(in cell: UIView) {
        guard bounds.height > 0 else {
            return
        }
        anchorBeforeGrowth = AnchorBeforeGrowth(
            cellHeight: cell.bounds.height,
            height: bounds.height,
            top: convert(CGPoint.zero, to: cell).y
        )
    }

    /// Forgets the place before a growth once the cell has taken another height, so that it does not
    /// count again if other content later gives the cell the height from before.
    private func endGrowthOfCell() {
        if let anchorBeforeGrowth, enclosingCell?.bounds.height != anchorBeforeGrowth.cellHeight {
            self.anchorBeforeGrowth = nil
        }
    }

    /// The distance that the view will move down in its cell when the cell takes its height.
    ///
    /// A cell with a hosting configuration centers content that is taller than the cell, so the
    /// content first sticks out at both ends. The view then goes back to where it was before a
    /// document in the cell grew, or below that if a Markdown view above it grew. In a cell that
    /// keeps the content at the top, the view is already there.
    fileprivate var moveWithCellHeight: CGFloat {
        guard let cell = enclosingCell, let scrollAnchor else {
            return 0
        }
        return scrollAnchor.growth(above: self, in: cell) - moveInCell
    }

    /// The distance that the view has moved down in its cell for a height that the cell has not taken
    /// yet.
    ///
    /// The height can be that of a document in the cell or of other content, such as a row of
    /// buttons.
    private var moveInCell: CGFloat {
        guard let cell = enclosingCell else {
            return 0
        }
        let top = convert(CGPoint.zero, to: cell).y
        if let anchorBeforeGrowth, cell.bounds.height == anchorBeforeGrowth.cellHeight,
            scrollAnchor?.hasGrowth(in: cell) == true
        {
            return top - anchorBeforeGrowth.top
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

    /// Scrolls to the reader's place in the next layout pass at the document's height.
    fileprivate func returnToScrollAnchor() {
        pendingShift = pendingShift ?? 0
        setNeedsLayout()
    }

    /// Whether the document, the view or its row still has to take a height for the current width.
    fileprivate var awaitsHeight: Bool {
        window != nil
            && (layout?.awaitsHeightsForWidth == true || pendingShift != nil
                || growthBeforeCell != 0 || isRowHeightCheckScheduled || isWaiting)
    }

    /// Whether the view sets the offset of the enclosing scroll view after a change of the
    /// document.
    private var movesOffset: Bool {
        guard keepsVisibleContentInPlace, let scrollView, let scrollAnchor else {
            return false
        }
        return scrollAnchor.movesOffset(of: scrollView, hasSelection: hasSelection(in: scrollView))
    }

    /// Whether the end of the text stays in place at a new width instead of the text at the reader's
    /// place.
    private var keepsEndInPlace: Bool {
        guard let scrollView, let scrollAnchor, scrollAnchor.filledScreenAtEarlierWidth else {
            return false
        }
        return scrollAnchor.returnsToEnd(
            of: scrollView,
            hasSelection: hasSelection(in: scrollView)
        )
    }

    /// Returns whether the reader has selected text in one of the scroll view's Markdown views.
    fileprivate func hasSelection(in scrollView: UIScrollView) -> Bool {
        Self.selectingView?.scrollView === scrollView
    }

    /// Returns whether a gesture can begin where it is.
    ///
    /// A tap begins only on a link and on the box of a task that reacts, so taps elsewhere reach the
    /// views below. A right click on a link opens the link's menu, so the text interaction does not
    /// take it. Both would accept the click, and UIKit then opens the link's menu or the edit menu of
    /// the text at random (iPadOS 27.2, 2026-12-23).
    ///
    /// UIKit also asks the view about the recognizers of its ancestors, such as the pan of an
    /// enclosing scroll view, and those begin as they would without the view.
    package override func gestureRecognizerShouldBegin(
        _ gestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        let point = gestureRecognizer.location(in: self)
        if gestureRecognizer === tap {
            return touchedTask != nil || link(at: point) != nil
        }
        if gestureRecognizer.view === self, gestureRecognizer.buttonMask.contains(.secondary),
            let linkMenu, !linkMenu.gestureRecognizers.contains(gestureRecognizer),
            shownLink(at: point) != nil
        {
            return false
        }
        return super.gestureRecognizerShouldBegin(gestureRecognizer)
    }

    @objc private func didTap(_ recognizer: UITapGestureRecognizer) {
        if let touchedTask {
            self.touchedTask = nil
            taskResponder?.perform(touchedTask)
            stopWaitingForSecondTap()
        } else if let link = link(at: recognizer.location(in: self)) {
            onOpenLink?(link.destination)
        }
    }

    /// Ends the gestures that select text and still wait for a second tap.
    ///
    /// UIKit gives ``tap`` no new touch before they end. A tap on the next box within about a third of
    /// a second would do nothing (iOS 27.2, 2026-12-26).
    private func stopWaitingForSecondTap() {
        for gesture in textInteraction?.gesturesForFailureRequirements ?? [] where gesture.isEnabled
        {
            gesture.isEnabled = false
            gesture.isEnabled = true
        }
    }

    /// Returns whether the view takes a touch at a point, which can lie beside the view where the
    /// touch area of a task's box reaches past its edge.
    package override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        super.point(inside: point, with: event)
            || (bounds.minY..<bounds.maxY).contains(point.y) && reactingTaskBox(at: point) != nil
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

    /// The view that gets the touches on the text in place of this one, or `nil` if this one does.
    ///
    /// The gestures that scroll the content of cards then belong to that view.
    weak var touchView: UIView? {
        didSet {
            guard touchView !== oldValue else {
                return
            }
            for card in cardViews.values {
                addGestures(of: card)
            }
        }
    }

    /// Called after the content of a card scrolls sideways, which moves the selected text there.
    var onCardScroll: (() -> Void)?

    /// Returns whether a touch at a point is for a link or the box of a task and not for the text.
    func reactsToTouch(at point: CGPoint) -> Bool {
        link(at: point) != nil || reactingTaskBox(at: point) != nil
    }

    /// Returns the link that the reader sees at a point of the view.
    ///
    /// - Parameter point: The point in the view's coordinates.
    /// - Returns: The link whose text the reader sees at the point, or `nil` if there is none.
    package func link(at point: CGPoint) -> PlacedLink? {
        layout?.link(at: point, scrolledBy: cardOffsets)
    }

    /// Returns the link that the reader sees at a point, with the rectangles that its text covers
    /// in the visible part of the view, or `nil` if there is no link that can have a menu.
    func shownLink(at point: CGPoint) -> VisibleLink? {
        guard let placed = link(at: point) else {
            return nil
        }
        return VisibleLink(
            destination: placed.destination,
            frames: visibleFrames(of: areas(of: placed.link.frames, in: placed.fragment))
        )
    }

    /// Asks for a layout pass, which draws the tiles once the view has its new size and place.
    ///
    /// New text asks for its pass once its lines are ready, because an earlier pass would mostly show the
    /// same lines again. Another reason for a pass, such as a scroll, can still show a new block before.
    ///
    /// A collection view sets a cell's document before it gives the cell its frame, so drawing here
    /// would lay out the first screen of the wrong area.
    ///
    /// - Parameters:
    ///   - anchorShift: The distance that the change moved the text at the anchor.
    ///   - startsOver: Whether the view shows another document in place of the one that held the
    ///     reader's place. A reset that removes the text at the place starts over too.
    private func documentDidChange(anchorShift: CGFloat, startsOver: Bool = false) {
        cachedElements = nil
        selectionDidMove()
        let resets = layout?.resets ?? shownResets
        let startsOver =
            startsOver
            || (resets != shownResets && layout?.anchorOwner === self
                && layout?.lastResetRemovedTextAtAnchor == true)
        if resets != shownResets {
            forgetElements()
            rowHeightCheck.requests = 0
            forgetAnchorAtOtherWidth()
        }
        shownResets = resets
        let updateCount = layout?.updateCount ?? shownUpdateCount
        let isUpdate = updateCount != shownUpdateCount
        shownUpdateCount = updateCount
        if isUpdate {
            rowHeightCheck.requests = 0
        }
        let awaitsLines = isUpdate && layout?.isComplete == false && layout?.awaitsJob == true
        if !awaitsLines {
            setNeedsLayout()
        }
        if keepsVisibleContentInPlace, let scrollView, let scrollAnchor {
            scrollAnchor.changeDidArrive(
                in: scrollView,
                startsOver: startsOver && !scrollAnchor.movesWithTextOfOtherView(than: self),
                hasSelection: hasSelection(in: scrollView),
                isUpdate: isUpdate,
                waitsForRow: isInCellWithoutRow && !isInHeaderOrFooter
            )
            if startsOver || isUpdate && layout?.isComplete == false {
                scrollAnchor.stopMovingWithText(of: self)
            }
            contentHeightBeforeChange =
                heightAfterLatestPass == nil ? nil : scrollView.contentSize.height
            if let cell = enclosingCell {
                scrollAnchor.noteAnchorsBeforeGrowth(in: cell)
            }
            pendingShift = (pendingShift ?? 0) + (isInCellWithoutRow ? 0 : anchorShift)
        }
        unreportedAnchorShift += anchorShift
        hasChangeToShow = true
        if !isUpdatingLayers {
            showLatestLayout()
        }
    }

    /// Lays out the visible part of the document where it has only estimated heights.
    ///
    /// The view lays out the part that will be visible once it shows the latest layout and makes
    /// the scroll that it waits for, and the anchor moves to the top of that part.
    private func layoutVisibleArea() {
        guard let layout, window != nil else {
            return
        }
        let visible = latestVisibleRect(of: layout)
        let shown = includingAreaBeforeResize(visible)
        if layout.preparedText != nil, shown.intersects(bounds), !isInHiddenView,
            !isInCellWithoutRow
        {
            layout.viewDidShow()
        }
        let heights = max(0, shown.minY)..<max(0, shown.maxY)
        guard layout.needsLayout(in: heights) else {
            return
        }
        setAnchor(of: layout)
        layout.ensureLayout(
            in: heights,
            followsAnchor: onAnchorShift != nil || movesOffset
        )
    }

    /// Returns the part of the view that will be visible once the view shows the document's latest
    /// layout.
    ///
    /// The part moves where ``performPendingScroll()`` will scroll if
    /// ``keepsVisibleContentInPlace`` is on, and it follows the text if ``onAnchorShift`` scrolls
    /// by the distance that the text moved. The content then has grown by the difference between
    /// the document's latest height and the shown one.
    private func latestVisibleRect(of layout: DocumentLayout) -> CGRect {
        var visible = visibleRect()
        if movesOffset, let shift = pendingShift, let scrollView, let scrollAnchor {
            let target = scrollAnchor.target(
                in: scrollView,
                shift: shift,
                growth: layout.height - (presentation?.height ?? layout.height),
                hasSelection: hasSelection(in: scrollView)
            )
            visible.origin.y += target - scrollView.contentOffset.y
        } else if onAnchorShift != nil {
            visible.origin.y += unreportedAnchorShift
        }
        return visible
    }

    /// Returns how far below the top of ``latestVisibleRect(of:)`` the reader's place lies.
    ///
    /// The distance is more than 0 only while the end of shorter content keeps the offset above
    /// the place. The anchor then stays on the text at the place, so that changes move the place
    /// with that text. A scroll view that places the view itself has the place below its top inset.
    private func scrollAnchorBelowTop(of layout: DocumentLayout) -> CGFloat {
        guard watchesScrollView else {
            return scrollView?.adjustedContentInset.top ?? 0
        }
        guard movesOffset, let scrollView, let scrollAnchor else {
            return 0
        }
        return scrollAnchor.distanceBelowTarget(
            in: scrollView,
            shift: pendingShift ?? 0,
            growth: pendingShift == nil
                ? 0 : layout.height - (presentation?.height ?? layout.height),
            hasSelection: hasSelection(in: scrollView)
        )
    }

    /// Returns how showing ``layout`` in place of `oldDocument` moves the reader's place.
    ///
    /// If the place lies below `oldDocument`, the anchor of ``layout`` lies the same distance below
    /// it from then on, so that its later changes of height move the place too.
    ///
    /// - Parameter oldDocument: The document that the view showed.
    /// - Returns: The distance that the text below the view moves if the place lies below
    ///   `oldDocument`, and whether the place lay in the text of `oldDocument`.
    private func anchorChange(
        replacing oldDocument: DocumentLayout
    ) -> (shift: CGFloat, removesAnchor: Bool) {
        guard keepsVisibleContentInPlace, scrollView != nil else {
            return (0, false)
        }
        let place = latestVisibleRect(of: oldDocument).minY + scrollAnchorBelowTop(of: oldDocument)
        guard place >= 0 else {
            return (0, false)
        }
        guard place >= oldDocument.height else {
            return (0, true)
        }
        guard let layout else {
            return (-oldDocument.height, false)
        }
        layout.anchor = layout.height + place - oldDocument.height
        layout.anchorOwner = self
        return (layout.height - oldDocument.height, false)
    }

    /// Returns the distance from a line of the screen down to the document.
    ///
    /// A collection view hides the cells that it keeps for other rows, so a view in one of them has
    /// no distance.
    ///
    /// - Parameter distance: The distance from the document's anchor down to the line.
    /// - Returns: The distance, which is 0 if the line is in the document, or `nil` if the reader saw
    ///   none of the document at the line or below it.
    fileprivate func distanceOfText(belowAnchor distance: CGFloat) -> CGFloat? {
        guard window != nil, let layout, layout.anchorOwner === self,
            layout.anchor + distance < layout.height, layout.anchor > -layout.visibleHeight,
            !isInHiddenView
        else {
            return nil
        }
        return max(0, -layout.anchor - distance)
    }

    /// Moves the document's anchor down to another line of the screen.
    fileprivate func moveAnchor(by distance: CGFloat) {
        layout?.anchor += distance
    }

    /// Whether the view or a view that holds it is hidden.
    private var isInHiddenView: Bool {
        sequence(first: self as UIView, next: \.superview).contains(where: \.isHidden)
    }

    /// The distance from a content offset down to the first text of the document before the rows on
    /// screen got other heights, or `nil` if the reader saw none of the document there or below.
    ///
    /// Text that the document got since its cell took its height does not count, because the reader
    /// has not seen it yet.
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

    /// Whether the document's anchor is the one that this view set, and not that of another view
    /// that shows the same document.
    fileprivate var ownsAnchor: Bool {
        layout?.anchorOwner === self
    }

    /// Sets the document's anchor to the text that was at a content offset before the rows on
    /// screen got other heights.
    fileprivate func setAnchor(toOffset offset: CGFloat, in scrollView: UIScrollView) {
        let shift = (pendingShift ?? 0) + distanceScrolledBeforeCell
        layout?.anchor = offset - topBeforeGrowth(in: scrollView) + shift
    }

    /// The top of the view in the content of a scroll view before its cell got content of another
    /// height.
    private func topBeforeGrowth(in scrollView: UIScrollView) -> CGFloat {
        convert(CGPoint.zero, to: scrollView).y - moveInCell
    }

    /// The content offset at which the document is where it was when the view last set its anchor.
    ///
    /// The scroll that the view still has to make is not part of the offset.
    fileprivate func offsetOfScrollAnchor(in scrollView: UIScrollView) -> CGFloat {
        let place = (layout?.anchor ?? 0) - (pendingShift ?? 0)
        return convert(CGPoint(x: 0, y: place), to: scrollView).y
    }

    /// Moves the anchor to the reader's place after the reader takes hold of the scroll view.
    ///
    /// A view that rests has its anchor there already, and it shows nothing.
    fileprivate func readerTookHold() {
        guard !isResting else {
            return
        }
        updateAnchor()
        setNeedsLayout()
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

    /// The cards near the visible area.
    package var cards: [CardView] {
        Array(cardViews.values)
    }

    /// Returns whether drawn tiles cover the content of a card within the visible area, or `nil`
    /// for a card that the view does not show.
    ///
    /// The method returns true from a change of the document until the layout pass that shows it,
    /// because the tiles still show the layout before the change.
    package func tilesCoverContent(of card: CardView) -> Bool? {
        guard let id = cardViews.first(where: { $0.value === card })?.key else {
            return nil
        }
        return presentation?.revision != layout?.revision
            || tilesCoverContent(of: id, on: card, in: card.frame.intersection(visibleRect()))
    }

    /// Returns whether drawn tiles cover the content that a card shows in a part of the view.
    private func tilesCoverContent(
        of id: CardID,
        on card: CardView,
        in rect: CGRect
    ) -> Bool {
        guard let layout, !rect.isNull, !rect.isEmpty else {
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
        return layout.fragments(drawingIn: rect).allSatisfy { fragment in
            let fragmentTop = Self.pixelAligned(fragment.top, in: layout, scale: scale)
            let formulas = fragment.layout.formulaCards.map { TilePart.formula($0, of: fragment) }
            let lines = TilePart.lines(
                of: fragment,
                drawingIn: rect.minY - 1..<rect.maxY + 1,
                placedAt: fragmentTop
            )
            return (lines + formulas).filter { $0.card == id }.allSatisfy {
                let partTop = Self.round(fragmentTop + $0.drawing.minY, scale: scale)
                let partBottom = Self.round(fragmentTop + $0.drawing.maxY, scale: scale)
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

    /// Reports what a change of the layout moved.
    ///
    /// That covers the height, the selection that UIKit draws and the distance that the content
    /// at the anchor moved.
    private func showLatestLayout() {
        guard hasChangeToShow else {
            return
        }
        hasChangeToShow = false
        let shift = unreportedAnchorShift
        unreportedAnchorShift = 0
        invalidateIntrinsicContentSize()
        if selection != nil {
            updateSelectionDisplay()
        }
        if shift != 0 {
            onAnchorShift?(shift)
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
            anchorBeforeGrowth = nil
        }
        scrollView = enclosing
        hiddenLayerObservation = nil
        updateScrollAnchor()
        guard watchesScrollView else {
            return
        }
        watchScrollView()
    }

    /// Moves the document's anchor to the offset of the scroll view, and asks for a layout pass or, if
    /// the view stays off screen without one, only to be displayed.
    fileprivate func takeOffset() {
        if !keepsVisibleContentInPlace || scrollAnchor?.isResizing != true {
            updateAnchor()
        }
        if staysOffScreen, scrollAnchor?.needsLayoutPass(of: self) != true {
            layer.setNeedsDisplay()
        } else {
            setNeedsLayout()
        }
    }

    /// Starts to watch the enclosing scroll view for scrolls and for changes of its content size.
    private func watchScrollView() {
        contentSizeObservation = scrollView?.observe(\.contentSize, options: [.prior]) {
            [weak self] scrollView, change in
            let isPrior = change.isPrior
            MainActor.assumeIsolated {
                if isPrior {
                    self?.scrollAnchor?.takeUnobservedScroll(in: scrollView)
                    self?.endGrowthOfCell()
                }
                self?.scrollAnchor?.contentSizeChanges(in: scrollView, isPrior: isPrior)
                if !isPrior, let self {
                    self.scrollAnchor?.awaitsContentSize = false
                    if self.pendingShift != nil
                        || self.scrollAnchor?.movesWithText(of: self) == true
                    {
                        self.setNeedsLayout()
                    }
                }
            }
        }
        offsetObservation = scrollView?.observe(\.contentOffset, options: [.old, .new]) {
            [weak self] scrollView, change in
            let moves = change.oldValue?.y != change.newValue?.y
            MainActor.assumeIsolated {
                guard let self else {
                    return
                }
                if moves {
                    self.scrollAnchor?.offsetDidMove(in: scrollView)
                }
                self.scrollAnchor?.updateRestingViews(in: scrollView)
                self.takeOffset()
            }
        }
    }

    /// Joins the reader's place of the enclosing scroll view if ``keepsVisibleContentInPlace`` is
    /// on, and leaves the place that the view shared before.
    private func updateScrollAnchor() {
        scrollAnchor?.remove(self)
        guard keepsVisibleContentInPlace, let scrollView,
            !leavesEndToHost || !(scrollView is UITableView)
        else {
            scrollAnchor = nil
            return
        }
        let anchor = ScrollAnchor.shared(by: scrollView)
        anchor.leavesEndToHost = leavesEndToHost
        anchor.add(self, in: scrollView)
        scrollAnchor = anchor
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

    /// Returns the heights of the document that the view shows when the enclosing scroll view shows
    /// the end of its content, or `nil` when it then shows none of the document.
    private func scrollEndArea(of layout: DocumentLayout) -> Range<CGFloat>? {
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
        guard shown.minY < layout.height, shown.maxY > 0 else {
            return nil
        }
        return max(0, shown.minY)..<shown.maxY
    }

    /// Sets the document's anchor, visible height and scroll end area from the visible area.
    ///
    /// The anchor goes to the top of the part that will be visible once the view shows the latest
    /// layout and makes the scroll that it waits for. A change before the host resizes the view
    /// then keeps the text there in place. The method sets nothing between a new width of a
    /// collection view and the next layout pass, because the anchor is then the only record of the
    /// text at the reader's place. The anchor also stays while the place moves with that text.
    private func updateAnchor() {
        guard let layout, window != nil else {
            return
        }
        if let scrollView, scrollAnchor?.isAtOtherWidth(than: scrollView) == true {
            return
        }
        setAnchor(of: layout)
        let visible = visibleRect()
        layout.visibleHeight = visible.height
        layout.scrollEndArea = scrollEndArea(of: layout)
    }

    /// Gives up the document's anchor if the view got another document while the enclosing list takes
    /// a new width.
    ///
    /// The list can give the cell to another row then. The anchor still tells where the reader was in
    /// the document of the earlier row, and the view sets no new one before the place has taken the
    /// width. Two views would claim the reader's place, and the place could move to the wrong row.
    private func forgetAnchorAtOtherWidth() {
        if let scrollView, scrollAnchor?.isAtOtherWidth(than: scrollView) == true,
            layout?.anchorOwner === self
        {
            layout?.anchorOwner = nil
        }
    }

    /// Sets the document's anchor to the text at the reader's place, unless the place moves with
    /// that text or the view has only moved in its cell since it last set the anchor.
    ///
    /// A cell with a hosting configuration centers content that is taller than the cell. If the app
    /// adds a row of buttons below the document, the view therefore moves up until the cell takes
    /// its height in the same layout pass (iOS 26.5 and 27.2 simulators, 2026-12-25). The reader
    /// never sees that, so the text from before the move is still at the place.
    private func setAnchor(of layout: DocumentLayout) {
        let isOwner = layout.anchorOwner === self
        layout.anchorOwner = self
        let position = positionInCell
        if isOwner, let position, let positionAtAnchor,
            position.differsOnlyInTop(from: positionAtAnchor)
        {
            return
        }
        positionAtAnchor = position
        guard scrollAnchor?.movesWithText(of: self) != true else {
            return
        }
        layout.anchor = latestVisibleRect(of: layout).minY + scrollAnchorBelowTop(of: layout)
    }

    /// Where a view is in a cell of a collection view, and the offset of the collection view.
    private struct PositionInCell {
        weak var cell: UIView?

        /// Whether the collection view has placed the cell in a row.
        ///
        /// Until then, the cell is centered at its estimated place. A long one reaches above the top of
        /// the screen there, which no reader sees.
        let hasRow: Bool
        let cellHeight: CGFloat
        let top: CGFloat
        let offset: CGFloat

        /// Returns whether the view has moved in its cell, but the cell still has its height and its
        /// row, and the collection view its offset.
        func differsOnlyInTop(from other: PositionInCell) -> Bool {
            cell === other.cell && hasRow == other.hasRow && cellHeight == other.cellHeight
                && offset == other.offset && top != other.top
        }
    }

    /// Where the view is in its cell, or `nil` if no cell of a collection view holds it or the cell
    /// has not given it a height yet.
    private var positionInCell: PositionInCell? {
        guard bounds.height > 0, let list = scrollView as? UICollectionView,
            let cell = enclosingCell
        else {
            return nil
        }
        return PositionInCell(
            cell: cell,
            hasRow: !isInCellWithoutRow,
            cellHeight: cell.bounds.height,
            top: convert(CGPoint.zero, to: cell).y,
            offset: list.contentOffset.y
        )
    }

    /// Shows the document's latest layout near the visible area.
    ///
    /// The pass first gives the views of renderers the environment that
    /// ``setRendererEnvironment(_:)`` set last, so that it measures them in that environment.
    /// After a reset, the cards drop their scroll offsets and check marks in this pass,
    /// when they start to show the new blocks. Their copy buttons copy again only from then on.
    private func updateTiles() {
        showRendererEnvironment()
        if let layout, layout.resets != cardResets {
            forgetCards()
        }
        guard let layout, window != nil else {
            removeAllLayers()
            return
        }
        updateAnchor()
        let visible = shownRect()
        if selection != nil, !selectionArea.contains(visible) {
            updateSelectionDisplay()
        }
        guard !layout.waitsForFirstScreen else {
            removeAllLayers()
            return
        }
        var area = nearArea(of: visible, in: layout)
        guard !area.isNull, !area.isEmpty else {
            removeAllLayers()
            if fadesNewContent, layout.height == 0, !layout.isComplete {
                fades = FadeSchedule(shownEnd: 0)
                fadesVersion = (layout.revision, layout.resets)
            }
            return
        }
        updateFades(of: layout, in: area)
        let scale = max(1, traitCollection.displayScale)
        if let presentation, !Self.drawsAlike(presentation.traits, traitCollection) {
            redrawTiles()
        }
        if updateCustomBlocks(in: area, visible: visible, of: layout, scale: scale) {
            area = nearArea(of: visible, in: layout)
            guard !area.isNull, !area.isEmpty else {
                removeAllLayers()
                return
            }
        }
        updateImages(in: area, visible: visible, of: layout, scale: scale)
        placeCards(in: area, of: layout, scale: scale)
        var needed: Set<TileKey> = []
        var tilesOffScreen: [(tile: TileLayer, distance: CGFloat)] = []
        for fragment in layout.fragments(drawingIn: area) {
            let fragmentTop = Self.pixelAligned(fragment.top, in: layout, scale: scale)
            var parts = fragment.layout.formulaCards.map { TilePart.formula($0, of: fragment) }
            parts += TilePart.lines(
                of: fragment,
                drawingIn: area.minY - 1..<area.maxY + 1,
                placedAt: fragmentTop
            )
            var fadingAreas: [FadeArea]?
            for part in parts {
                let host = tileHost(for: part)
                let drawing = Self.integral(part.drawing, scale: scale)
                let partTop = Self.round(fragmentTop + part.drawing.minY, scale: scale)
                let partBottom = Self.round(fragmentTop + part.drawing.maxY, scale: scale)
                guard partBottom > area.minY, partTop < area.maxY, partBottom > partTop else {
                    continue
                }
                let rowHeight = DocumentLayout.maximumTileHeight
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
                            fragment: fragment.id,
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
                        let origin = CGPoint(x: span.lowerBound, y: top - fragmentTop)
                        let distance = max(rowDistance, host.distance(to: span))
                        let shown = tiles[key]
                        let isCurrent = shown?.layout === fragment.layout
                        let staysDrawn =
                            isCurrent
                            || shown?.takeLayout(
                                fragment.layout,
                                content: part.content,
                                size: frame.size,
                                origin: origin,
                                traits: traitCollection
                            ) == true
                        let tile = shown ?? reusableTiles.popLast() ?? TileLayer()
                        if !staysDrawn {
                            shown?.clear()
                            tile.configure(
                                layout: fragment.layout,
                                content: part.content,
                                origin: origin,
                                traits: traitCollection,
                                scale: scale
                            )
                            tile.frame = frame
                        }
                        if !isCurrent {
                            var areas: [FadeArea] = []
                            if part.run != nil {
                                fadingAreas =
                                    fadingAreas
                                    ?? self.fadingAreas(of: fragment, in: layout, near: area)
                                areas = fadingAreas ?? []
                            }
                            tile.fadeIn(areas)
                        }
                        if tile.superlayer !== host.layer {
                            insert(tile, into: host.layer)
                        }
                        guard !staysDrawn else {
                            tile.setFrame(frame, origin: origin)
                            if distance == 0, tile.waitsToDraw {
                                tile.drawInNextCommit()
                            }
                            continue
                        }
                        if distance == 0 {
                            tile.drawInNextCommit()
                        } else {
                            tilesOffScreen.append((tile, distance))
                        }
                        tiles[key] = tile
                    }
                }
            }
        }
        for (tile, _) in tilesOffScreen.sorted(by: { $0.distance < $1.distance }) {
            tile.waitsToDraw = true
            idleQueue.add(tile)
        }
        for (key, tile) in tiles where !needed.contains(key) {
            tiles[key] = nil
            recycle(tile)
        }
        updateBackgrounds(in: area, of: layout, scale: scale)
        presentation = Presentation(
            revision: layout.revision,
            height: layout.height,
            traits: traitCollection
        )
    }

    /// Finds the content that the document gained since the last pass, and schedules its fade.
    ///
    /// The first pass that shows the document only notes where its text ends, because nothing in it
    /// is new to the reader. Blocks that arrive further than half a screen from the visible area do
    /// not fade in either. A row that joins a table fades in as one piece, and so does a card that
    /// the view did not show before. The text of a block that waits for its layout stays new when a
    /// view of the app below it shows first.
    ///
    /// - Parameters:
    ///   - layout: The document that the view shows.
    ///   - area: The part of the document that the view draws.
    private func updateFades(of layout: DocumentLayout, in area: CGRect) {
        guard fadesNewContent else {
            return
        }
        let isReplaced =
            fadesVersion.resets != layout.resets || (fades?.shownEnd == 0 && layout.isComplete)
        if isReplaced {
            removeFades()
        }
        guard var schedule = fades else {
            fades = FadeSchedule(shownEnd: shownEnd(of: layout, in: area))
            sourceMappedTexts = [:]
            fadesVersion = (layout.revision, layout.resets)
            return
        }
        guard fadesVersion.revision != layout.revision else {
            return
        }
        fadesVersion = (layout.revision, layout.resets)
        let shownEnd = schedule.shownEnd
        let waitingStart = layout.firstWaitingOffset(in: area.minY..<area.maxY)
        var end = shownEnd
        var words: [Int] = []
        for fragment in layout.fragments(drawingIn: area) {
            guard let root = layout.shownFragment(fragment.id)?.element.records.first,
                root.end > shownEnd
            else {
                continue
            }
            guard fragment.layout.textLength <= FadeSchedule.longestText else {
                end = max(end, Int(root.end))
                continue
            }
            guard let text = sourceMappedText(of: fragment, in: layout) else {
                continue
            }
            let start = Int(root.start)
            end = max(end, text.sourceEnd ?? start + 1)
            if let card = fragment.card, cardViews[card] == nil,
                let cardStart = layout.sourceRange(ofBlock: card.block)?.lowerBound,
                cardStart >= shownEnd
            {
                words.append(cardStart)
            } else if start >= shownEnd {
                let isRow = fragment.layout is TableRowLayout
                words.append(start)
                words += isRow ? [] : text.wordStarts(from: shownEnd).dropFirst()
            } else {
                words += text.wordStarts(from: shownEnd)
            }
        }
        var wordsEnd = end
        for block in layout.customBlocks(in: area) where block.isShown {
            guard let source = layout.sourceRange(ofBlock: block.id) else {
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
        if waitingStart == nil, area.maxY < layout.height {
            end = max(end, layout.sourceEnd)
        }
        words.sort()
        let distinct = words.indices.filter { $0 == 0 || words[$0] != words[$0 - 1] }
        schedule.add(distinct.map { words[$0] }, through: wordsEnd, at: currentTime())
        schedule.show(through: end)
        fades = schedule
        removeEndedFades()
        waitForFadeEnd()
    }

    /// Returns the offset in the source up to which the view shows the document when it first shows
    /// it.
    ///
    /// Blocks that wait for their first layout count, because the document had them before the view
    /// showed it. Text at the end that the parser holds back does not.
    private func shownEnd(of layout: DocumentLayout, in area: CGRect) -> Int {
        guard !layout.isComplete, area.maxY >= layout.height,
            layout.firstWaitingOffset(in: area.minY..<area.maxY) == nil,
            let last = layout.lastFragment, last.layout.textLength <= FadeSchedule.longestText,
            let text = sourceMappedText(of: last, in: layout),
            let block = layout.sourceRange(ofBlock: last.id.block),
            block.upperBound == layout.sourceEnd
        else {
            return layout.sourceEnd
        }
        return text.sourceEnd ?? block.lowerBound
    }

    /// Returns the text of a fragment with its places in the source, or `nil` while a new style
    /// waits for the layout.
    private func sourceMappedText(of fragment: PlacedFragment, in layout: DocumentLayout)
        -> SourceMappedText?
    {
        if let known = sourceMappedTexts[fragment.id], known.layout === fragment.layout {
            return known.text
        }
        guard let (shown, ranges) = layout.locatedRecords(of: fragment),
            let root = shown.records.first
        else {
            return nil
        }
        let text = SourceMappedText(fragment.layout.text, of: shown, ranges: ranges)
        sourceMappedTexts[fragment.id] = LocatedText(
            layout: fragment.layout,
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
        sourceMappedTexts = sourceMappedTexts.filter { id, located in
            fades?.isFading(located.source, now: now) ?? false
                && layout?.fragment(id)?.layout === located.layout
        }
    }

    /// Shows everything that still fades in, and forgets what the view has shown.
    private func removeFades() {
        fades = nil
        sourceMappedTexts = [:]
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
    }

    /// Returns when the text at an offset in the source starts to fade in, or `nil` when it shows
    /// already.
    private func fadeStart(at offset: Int) -> CFTimeInterval? {
        fades?.start(at: offset, now: currentTime())
    }

    /// Returns when a block that the view starts to show fades in, or `nil` when it appears at
    /// once.
    private func fadeStart(ofBlock id: UInt64) -> CFTimeInterval? {
        guard fades?.end != nil, let start = layout?.sourceRange(ofBlock: id)?.lowerBound else {
            return nil
        }
        return fadeStart(at: start)
    }

    /// Returns the areas of a fragment that fade in, in the coordinates of the fragment.
    ///
    /// The areas cover the lines of every tile that reaches into the drawn part of the document.
    ///
    /// A fragment that is new fades in with its first word, except for the words that start later.
    /// What starts with the fragment's card fades in with the card, so it gives no area.
    ///
    /// - Returns: `nil` while a new style waits for the layout, which then shows what it showed
    ///   before.
    private func fadingAreas(
        of fragment: PlacedFragment,
        in layout: DocumentLayout,
        near area: CGRect
    ) -> [FadeArea]? {
        guard let fades, fragment.layout.textLength <= FadeSchedule.longestText,
            let root = layout.shownFragment(fragment.id)?.element.records.first,
            fades.isFading(Int(root.start)..<Int(max(root.start, root.end)), now: currentTime())
        else {
            return []
        }
        guard let text = sourceMappedText(of: fragment, in: layout) else {
            return nil
        }
        var ranges = fades.fadingRanges(in: text, now: currentTime())
        var elementStart = fadeStart(at: Int(root.start))
        if let card = fragment.card, let start = cardViews[card]?.fadeStart {
            ranges.removeAll { $0.start == start }
            elementStart = elementStart == start ? nil : elementStart
        }
        let heights = area.insetBy(dx: 0, dy: -DocumentLayout.maximumTileHeight)
        return FadeArea.areas(
            of: ranges,
            elementStart: elementStart,
            in: fragment.layout,
            lines: fragment.layout.lineIndices(
                drawingIn: heights.minY..<heights.maxY,
                placedAt: fragment.top
            ),
            text: text
        )
    }

    /// Returns the whole pixel on which tiles, backgrounds and cards place a height of a document.
    ///
    /// The method rounds ``DocumentLayout/pixelOrigin`` and the height's distance from it, each
    /// half up, and adds them. When the origin moves with the text, every height moves by the same
    /// number of pixels.
    ///
    /// - Parameters:
    ///   - height: The distance in points from the document's top.
    ///   - layout: The document whose origin the pixels follow.
    ///   - scale: The number of pixels in a point.
    /// - Returns: The distance in points from the document's top to that pixel.
    private static func pixelAligned(_ height: CGFloat, in layout: DocumentLayout, scale: CGFloat)
        -> CGFloat
    {
        let origin = (layout.pixelOrigin * scale + 0.5).rounded(.down)
        return (origin + ((height - layout.pixelOrigin) * scale + 0.5).rounded(.down)) / scale
    }

    /// Returns the part of the document within half a screen of the visible area.
    private func nearArea(of visible: CGRect, in layout: DocumentLayout) -> CGRect {
        visible.insetBy(dx: 0, dy: -visible.height / 2).intersection(
            CGRect(x: bounds.minX, y: 0, width: bounds.width, height: layout.height)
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
    /// closed blocks wait for the ``idleQueue``, which does one step of this work at a time. A
    /// closed block on screen that shows no built-in text and still has no view gets a placeholder.
    /// The pass records the heights that it measures together, so the blocks below them move once.
    ///
    /// - Returns: Whether the pass measured a view, which can move the blocks below it.
    private func updateCustomBlocks(
        in area: CGRect,
        visible: CGRect,
        of layout: DocumentLayout,
        scale: CGFloat
    ) -> Bool {
        let blocks = layout.customBlocks(in: area)
        guard !blocks.isEmpty || !customHosts.isEmpty || !placeholders.isEmpty else {
            return false
        }
        let measuringStart = idleQueue.timeInTurn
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
            let blockHost = preparedHost(for: block, in: layout)
            guard block.needsHeight else {
                continue
            }
            guard
                heights.isEmpty
                    || idleQueue.timeInTurn - measuringStart < Self.measurementBudget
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
            idleQueue.add(self)
        }
        layout.setHeights(heights)
        let measured = !heights.isEmpty
        var shownPlaceholders: Set<UInt64> = []
        UIView.performWithoutAnimation {
            for block in measured ? layout.customBlocks(in: area) : blocks {
                let top = Self.pixelAligned(block.frame.minY, in: layout, scale: scale)
                let frame = CGRect(
                    x: block.frame.minX,
                    y: top,
                    width: block.frame.width,
                    height: Self.pixelAligned(block.frame.maxY, in: layout, scale: scale) - top
                )
                guard let host = customHosts[block.id] else {
                    if block.isShown, Self.isOnScreen(block.frame, in: visible),
                        let card = layout.style.codeBlockBackground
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
    /// of the other images wait for the ``idleQueue``.
    private func updateImages(
        in area: CGRect,
        visible: CGRect,
        of layout: DocumentLayout,
        scale: CGFloat
    ) {
        let images = layout.images(in: area)
        guard !images.isEmpty || !imageHosts.isEmpty else {
            return
        }
        for id in Set(imageHosts.keys).subtracting(images.map(\.id)) {
            removeImageHost(of: id)
        }
        for image in images {
            guard let host = imageHosts[image.id] ?? makeImageHost(for: image, in: visible) else {
                hasWaitingImages = true
                idleQueue.add(self)
                continue
            }
            host.show(image)
            let frame = Self.frame(of: image, in: layout, scale: scale)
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
        in layout: DocumentLayout,
        scale: CGFloat
    ) -> CGRect {
        CGRect(
            x: round(image.frame.minX, scale: scale),
            y: pixelAligned(image.frame.minY, in: layout, scale: scale),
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
        if let start = fadeStart(at: SourceMappedText.imageStart(at: Int(image.id))) {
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
        guard let layout, window != nil else {
            return false
        }
        let visible = visibleRect()
        let area = nearArea(of: visible, in: layout)
        guard !area.isNull, !area.isEmpty,
            let image = layout.images(in: area).filter({ imageHosts[$0.id] == nil }).min(by: {
                Self.distance(of: $0.frame, from: visible)
                    < Self.distance(of: $1.frame, from: visible)
            })
        else {
            return false
        }
        let scale = max(1, traitCollection.displayScale)
        makeImageHost(for: image).layout(at: Self.frame(of: image, in: layout, scale: scale).size)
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
        let limit = block.isShown ? Self.viewsOnScreenLimit : IdleQueue.turnLimit
        guard idleQueue.timeInTurn < limit || !idleQueue.hasStepOnScreenInTurn else {
            return false
        }
        idleQueue.recordStepOnScreen()
        return true
    }

    /// Returns whether the document shows a block's view and the surface has the view.
    private func showsView(of block: PlacedCustomBlock) -> Bool {
        block.isShown && customHosts[block.id]?.serial == block.serial
    }

    /// Returns the first closed block in the order of ``order(of:visible:)`` whose view waits to be
    /// made or measured before it shows, and whether the block is on screen.
    private func nearestWaitingBlock() -> (block: PlacedCustomBlock, isOnScreen: Bool)? {
        guard let layout, window != nil else {
            return nil
        }
        let visible = visibleRect()
        let area = nearArea(of: visible, in: layout)
        guard !area.isNull, !area.isEmpty else {
            return nil
        }
        let first = layout.customBlocks(in: area).filter {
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
    private func preparedHost(for block: PlacedCustomBlock, in layout: DocumentLayout)
        -> CustomBlockHost
    {
        var blockHost = host(for: block)
        guard needsCode(blockHost, block) else {
            return blockHost
        }
        if !blockHost.appendCode(ofBlock: block.id, in: layout) {
            removeHost(of: block.id)
            blockHost = host(for: block)
            _ = blockHost.appendCode(ofBlock: block.id, in: layout)
        }
        blockHost.receivedRevision = block.revision
        return blockHost
    }

    /// Gives the SwiftUI views of renderers the environment of the view that shows the document.
    ///
    /// New views get it at once. The views that exist get it in the next layout pass that shows the
    /// document's latest layout, before that pass measures them. Until then, spare time neither
    /// makes nor measures a view.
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
        guard shownLink(at: point) == nil, reactingTaskBox(at: point) == nil else {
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

    /// Where the tiles of a part of a fragment go, and which columns of the part they draw.
    private struct TileHost {
        /// The layer that the tiles are sublayers of.
        var layer: CALayer

        /// The point in the view's coordinates at the origin of ``layer``.
        var origin: CGPoint

        /// The horizontal range in the fragment's coordinates that the reader sees, or `nil` when
        /// the part does not scroll sideways and draws its whole width.
        var visible: Range<CGFloat>?

        /// Returns the columns to draw, each with its index and its horizontal range in the
        /// fragment's coordinates.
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

    /// Returns the columns of a card's fragment that lie within half the card's width of the part
    /// that the reader sees.
    ///
    /// A fragment narrower than the content has no columns once the reader scrolls past its end.
    ///
    /// - Parameters:
    ///   - drawing: The area that the fragment draws, in the fragment's coordinates.
    ///   - visible: The horizontal range that the reader sees, in the fragment's coordinates.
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

    /// Returns the host of the tiles of a part of a fragment.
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
            layer.insertSublayer(tile, above: highlight.layer)
        } else {
            host.addSublayer(tile)
        }
    }

    private func placeCards(in area: CGRect, of layout: DocumentLayout, scale: CGFloat) {
        var needed: Set<CardID> = []
        var showedCard = false
        UIView.performWithoutAnimation {
            for placed in layout.cards(in: area) {
                needed.insert(placed.id)
                let top = Self.pixelAligned(placed.frame.minY, in: layout, scale: scale)
                let frame = CGRect(
                    x: placed.frame.minX,
                    y: top,
                    width: placed.frame.width,
                    height: Self.pixelAligned(placed.frame.maxY, in: layout, scale: scale) - top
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
                if !placed.lacksLines, offset != cardOffsets[placed.id] ?? 0 {
                    cardOffsets[placed.id] = offset
                }
            }
        }
        for (id, card) in cardViews where !needed.contains(id) {
            cardViews[id] = nil
            remove(card)
        }
        if !highlightedRects.isEmpty {
            drawHighlight()
        }
        if !needed.isEmpty, let window {
            CardPool.pool(for: window).buildSpareCards(
                in: self,
                queue: idleQueue,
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
        if let layout {
            let visible = visibleRect()
            let reach = CGRect(x: bounds.minX, y: 0, width: bounds.width, height: layout.height)
            let area = visible.insetBy(dx: 0, dy: -visible.height).intersection(reach)
            block = layout.cards(in: area, limit: 1).first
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

    /// Starts loading the copy button's symbols off the main actor if the document's code blocks
    /// have a row with the language, so that the first card that the view configures finds them.
    private func loadCopySymbols(for layout: DocumentLayout) {
        if let header = layout.style.codeHeader {
            CardView.loadSymbols(pointSize: header.symbolSize)
        }
    }

    /// Builds hidden cards, one at each frame from the next, for the cards within a screen of the
    /// visible area and of the scroll view's end, while a job lays out the first screen of a
    /// document.
    ///
    /// Building a card and loading the copy symbol for the first time take a few milliseconds,
    /// which the frame that shows the first screen has no room for. Each frame that starts while
    /// the job still runs builds one card, which keeps it short, and the cards wait in the
    /// window's ``CardPool``. The areas reach a screen beyond what the view shows, because the
    /// blocks still have estimated places. A job that ends before a frame starts leaves the cards
    /// that are still missing to the frame that installs its results.
    private func prepareCards(for layout: DocumentLayout) {
        loadCopySymbols(for: layout)
        guard !preparesCards else {
            return
        }
        preparesCards = true
        buildCardAtNextFrame(for: layout)
    }

    private func buildCardAtNextFrame(for layout: DocumentLayout) {
        layout.nextFrame { [weak self, weak layout] in
            guard let self else {
                return
            }
            guard let layout, layout === self.layout, window != nil, layout.waitsForFirstScreen,
                !layout.firstScreenIsReady, buildReusableCard(for: layout)
            else {
                preparesCards = false
                return
            }
            buildCardAtNextFrame(for: layout)
        }
    }

    /// Builds one hidden card for the blocks that ``prepareCards(for:)`` describes,
    /// unless the cards in the window's pool cover them.
    ///
    /// - Returns: Whether those blocks need another card.
    private func buildReusableCard(for layout: DocumentLayout) -> Bool {
        let limit = CardPool.limit
        guard let window else {
            return false
        }
        let pool = CardPool.pool(for: window)
        guard pool.cards.count < limit else {
            return false
        }
        var shown = [visibleRect()]
        if let end = layout.scrollEndArea {
            shown.append(
                CGRect(
                    x: bounds.minX,
                    y: end.lowerBound,
                    width: bounds.width,
                    height: end.upperBound - end.lowerBound
                )
            )
        }
        let reach = CGRect(x: bounds.minX, y: 0, width: bounds.width, height: layout.height)
        let areas = shown.map { $0.insetBy(dx: 0, dy: -$0.height).intersection(reach) }
        var ids: Set<CardID> = []
        let blocks = areas.flatMap { layout.cards(in: $0, limit: limit) }.filter {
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
        addGestures(of: card)
        cardViews[id] = card
        return card
    }

    /// Gives the gestures of a card to the view that gets the touches on the text, which takes them
    /// from the one that had them.
    private func addGestures(of card: CardView) {
        let view = touchView ?? self
        view.addGestureRecognizer(card.scrollView.panGestureRecognizer)
        view.addGestureRecognizer(card.touchRecognizer)
    }

    /// Draws the columns that a sideways scroll of a card brings near the visible area, and moves
    /// the selection with the content.
    private func cardDidScroll(_ id: CardID, to offset: CGFloat) {
        cardOffsets[id] = offset
        isUpdatingLayers = true
        updateTiles()
        isUpdatingLayers = false
        showLatestLayout()
        if selection != nil {
            updateSelectionDisplay()
        }
        onCardScroll?()
    }

    /// Copies the code of a block to the general pasteboard and shows a check mark on its copy
    /// button for ``CardView/copyConfirmation``.
    ///
    /// An empty block leaves the pasteboard as it is. So does every block while the view still
    /// shows the cards from before the document reset, because the id may then name another block.
    /// Otherwise the view first shows the document's latest layout, as ``showLatestLayoutNow()``
    /// does, so that it copies the code that the reader then sees.
    func copyCode(of id: UInt64) {
        guard let layout, layout.resets == cardResets else {
            return
        }
        showLatestLayoutNow()
        guard let code = layout.code(ofBlock: id), !code.isEmpty else {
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

    /// Shows the document's latest layout in a layout pass now.
    ///
    /// A copy and a selection gesture call it first, so that the text they find is the text on
    /// screen from this frame on.
    func showLatestLayoutNow() {
        layoutIfNeeded()
    }

    /// Drops the scroll offsets and check marks of cards, so that a block that reuses an id
    /// starts unscrolled and without a check mark.
    private func forgetCards() {
        cardResets = layout?.resets ?? 0
        cardOffsets = [:]
        for confirmation in copyConfirmations.values {
            confirmation.cancel()
        }
        copyConfirmations = [:]
        for card in cardViews.values {
            card.scrollToStart()
            card.showsCopied = false
        }
    }

    /// Returns whether a code block's copy button shows its check mark.
    func showsCopied(_ id: UInt64) -> Bool {
        copyConfirmations[id] != nil
    }

    private func updateBackgrounds(in area: CGRect, of layout: DocumentLayout, scale: CGFloat) {
        var needed: Set<PlacedBackground.ID> = []
        for placed in layout.backgrounds(in: area) {
            needed.insert(placed.id)
            let top = Self.pixelAligned(placed.frame.minY, in: layout, scale: scale)
            let frame = CGRect(
                x: placed.frame.minX,
                y: top,
                width: placed.frame.width,
                height: Self.pixelAligned(placed.frame.maxY, in: layout, scale: scale) - top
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
            isInTextInteraction = false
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
        let nextFrame = layout?.nextFrame ?? { NextFrame.main.schedule($0) }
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
    /// technology runs (iOS 27.2, 2026-12-22). VoiceOver then reads the whole document at once and
    /// reaches none of its headings, links or buttons.
    package override var isAccessibilityElement: Bool {
        get { false }
        set {}
    }

    /// The fragments as VoiceOver elements, each followed by the elements of its links, and a
    /// container for each table.
    ///
    /// Each heading and each item of a list in a fragment has an element, and so has each formula
    /// and each run of text between two of them. The elements stay while the document has the
    /// fragment, so that VoiceOver keeps its place while text streams in. The number of an item
    /// whose text turns into a table keeps the element of the item. An image that a renderer draws
    /// is part of the text around it, as its alternative text, and has an element of its own after
    /// the links of the fragment, so that VoiceOver reaches a button in the renderer's view.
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

    /// Lets go of the elements, because the view shows another document whose blocks can have the
    /// same ids.
    private func forgetElements() {
        accessibilityByFragment = [:]
        codeHeaders = [:]
        tableElements = [:]
        taskWords = nil
    }

    private func makeAccessibilityElements() -> [Any] {
        guard let layout else {
            return []
        }
        var elements: [Any] = []
        let whole = CGRect(x: 0, y: 0, width: bounds.width, height: layout.height)
        let cards = Dictionary(
            layout.cards(in: whole).map { ($0.id, $0) },
            uniquingKeysWith: { first, _ in first }
        )
        let customBlocks = layout.customBlocks(in: whole).filter(\.isShown)
        var nextCustomBlock = 0
        func appendCustomBlocks(above top: CGFloat) {
            while nextCustomBlock < customBlocks.count,
                customBlocks[nextCustomBlock].frame.minY < top
            {
                elements.append(customElement(for: customBlocks[nextCustomBlock], of: layout))
                nextCustomBlock += 1
            }
        }
        var lastCard: CardID?
        let fragments = layout.allFragments()
        var words = Self.openingWords(of: fragments)
        var knownFragments = self.accessibilityByFragment
        var accessibilityByFragment: [LayoutFragmentID: FragmentAccessibility] = [:]
        var tableElements: [CardID: TableAccessibilityElement] = [:]
        var hasTasks = false
        for (index, fragment) in fragments.enumerated() {
            let startsCard = fragment.card != lastCard
            lastCard = fragment.card
            if let id = fragment.card, fragment.layout is TableRowLayout {
                if startsCard {
                    appendCustomBlocks(above: fragment.top)
                    let end = fragments[index...].firstIndex { $0.card != id } ?? fragments.endIndex
                    let rows = fragments[index..<end]
                    let known = self.tableElements[id].flatMap { $0.holds(fragment) ? $0 : nil }
                    let table = known ?? TableAccessibilityElement(surface: self)
                    table.update(
                        rows: rows,
                        rowCount: layout.elementCount(ofBlock: id.block),
                        words: words
                    )
                    tableElements[id] = table
                    elements.append(table)
                }
                continue
            }
            appendCustomBlocks(above: fragment.top)
            if let id = fragment.card, startsCard, let card = cards[id] {
                elements.append(contentsOf: makeHeaderElements(of: card))
            }
            guard !fragment.isMarker || Self.isRead(marker: fragment.layout) else {
                continue
            }
            if fragment.isMarker, knownFragments[fragment.id] == nil, index > 0 {
                let above = fragments[index - 1].id
                knownFragments[fragment.id] =
                    knownFragments[above.next]
                    ?? accessibilityByFragment[above].map {
                        FragmentAccessibility(fragment, in: self, splitFrom: $0)
                    }
            }
            let accessibility =
                knownFragments[fragment.id] ?? FragmentAccessibility(fragment, in: self)
            accessibility.update(fragment, in: self)
            accessibilityByFragment[fragment.id] = accessibility
            if fragment.card == nil || accessibility.hasFormulas {
                words = accessibility.ownWords ?? words
                accessibility.words = words
            }
            hasTasks = hasTasks || accessibility.hasTasks
            elements += accessibility.elements(
                of: fragment,
                in: self,
                frame: accessibilityFrame(of: fragment)
            )
            elements += fragment.layout.images.compactMap { image in
                accessibility.isInLink(image)
                    ? nil : imageElement(for: PlacedImage(image, fragmentTop: fragment.top))
            }
        }
        self.accessibilityByFragment = accessibilityByFragment
        self.tableElements = tableElements
        taskWords =
            hasTasks
            ? Self.firstWords(of: fragments.lazy.filter { $0.card == nil })
                ?? Self.openingWords(of: fragments) : nil
        codeHeaders = codeHeaders.filter { cards[$0.key] != nil }
        appendCustomBlocks(above: .infinity)
        return elements
    }

    /// Returns the words that tell the language of a formula with no words above it, or `nil` for a
    /// document without words.
    ///
    /// They are the first words outside code and tables. In a document without such words, they are
    /// those of its first 32 table rows together, because one row often has too few of them to tell
    /// a language. The limit keeps an update of a long table of numbers fast.
    private static func openingWords(of fragments: [PlacedFragment]) -> FragmentAccessibility.Words?
    {
        let text = fragments.lazy.filter { $0.card == nil }.compactMap(words(of:)).first
        if let text {
            return text
        }
        return firstWords(of: fragments.lazy.filter { $0.layout is TableRowLayout })
    }

    /// Returns the words of the first 32 fragments together, or `nil` if they have no words.
    private static func firstWords(of elements: some Sequence<PlacedFragment>)
        -> FragmentAccessibility.Words?
    {
        let words = elements.prefix(32).compactMap(words(of:))
        guard !words.isEmpty else {
            return nil
        }
        return FragmentAccessibility.Words(
            serials: words.flatMap(\.serials),
            text: words.map(\.text).joined(separator: "\n")
        )
    }

    /// Returns what VoiceOver says after the text of a task.
    ///
    /// All the tasks of a document have one language, which its first words tell together, because
    /// a task of one word has too few of them.
    func state(ofTaskThatIsDone isDone: Bool) -> String {
        let language = taskLanguage ?? FormulaAccessibility.Language(of: taskWords?.text ?? "")
        taskLanguage = language
        return switch language {
        case .english: isDone ? "checked" : "not checked"
        case .russian: isDone ? "отмечено" : "не отмечено"
        }
    }

    /// Returns the words of a fragment beside its formulas, or `nil` for a fragment without words.
    private static func words(of fragment: PlacedFragment) -> FragmentAccessibility.Words? {
        let text = fragment.layout.textBesideFormulas
        return FragmentAccessibility.hasWords(text)
            ? FragmentAccessibility.Words(serials: [fragment.serial], text: text) : nil
    }

    /// Returns whether VoiceOver reads the markers beside a card, which it does for a number and
    /// for a task.
    ///
    /// A bullet alone would only stop the reader before the card.
    private static func isRead(marker: any LayoutFragment) -> Bool {
        !marker.tasks.isEmpty
            || marker.text.unicodeScalars.contains { $0.properties.numericType != nil }
    }

    private func accessibilityFrame(of fragment: PlacedFragment) -> CGRect {
        guard !fragment.isMarker else {
            let text = fragment.layout.frames(of: [0..<fragment.layout.textLength]).joined()
            return text.reduce(CGRect.null) { $0.union($1) }.offsetBy(dx: 0, dy: fragment.top)
        }
        let extent = fragment.verticalExtent
        return CGRect(
            x: 0,
            y: extent.lowerBound,
            width: bounds.width,
            height: extent.upperBound - extent.lowerBound
        )
    }

    /// Returns the card that a fragment lies on, or the cards of the wide formulas in it.
    func cards(of fragment: PlacedFragment) -> [CardID] {
        if let card = fragment.card {
            return [card]
        }
        return fragment.layout.formulaCards.map {
            CardID(block: fragment.id.block, formulaPiece: $0.id)
        }
    }

    /// Scrolls the content of a card sideways as ``CardView/scrollByPage(_:)`` does.
    ///
    /// - Returns: Whether the content scrolls, which it does not on a card far from the visible
    ///   area, because the card has no view there.
    func scrollCard(_ card: CardID, byPage direction: UIAccessibilityScrollDirection) -> Bool {
        cardViews[card]?.scrollByPage(direction) ?? false
    }

    /// Returns rectangles of a fragment in the view's coordinates, each with the card that it lies
    /// on.
    func areas(of rects: [CGRect], in fragment: PlacedFragment) -> [CardContentAccessibilityElement
        .Area]
    {
        rects.map { rect in
            let formulaCard = fragment.layout.formulaCard(at: rect.midY)
            return CardContentAccessibilityElement.Area(
                rect: rect.offsetBy(dx: 0, dy: fragment.top),
                card: layout?.card(of: fragment, formulaCard: formulaCard)
            )
        }
    }

    /// Returns the parts of areas that the reader sees.
    ///
    /// - Parameter areas: The areas, as they lie while no card is scrolled.
    /// - Returns: Where they show in the visible part of the view, without the areas that a card
    ///   hides beside itself.
    func visibleFrames(of areas: [CardContentAccessibilityElement.Area]) -> [CGRect] {
        let visibleRect = visibleRect()
        return areas.compactMap(cardFrame).map { $0.intersection(visibleRect) }
            .filter { !$0.isEmpty }
    }

    /// Returns the part of an area that its card shows, or `nil` if the card hides the area beside
    /// itself.
    private func cardFrame(of area: CardContentAccessibilityElement.Area) -> CGRect? {
        guard let card = area.card, let layout else {
            return area.rect
        }
        let visible = layout.visibleRect(area.rect, on: card, scrolledBy: cardOffsets)
        return visible.width > 0 ? visible : nil
    }

    /// Returns where an area shows in the view.
    ///
    /// - Parameter area: The area, as it lies while no card is scrolled.
    /// - Returns: The part of the area that its card shows. An area that the card hides beside
    ///   itself comes back whole, so that every element of a table has a place that VoiceOver can
    ///   move to.
    func shownFrame(of area: CardContentAccessibilityElement.Area) -> CGRect {
        if let visible = cardFrame(of: area) {
            return visible
        }
        let offset = area.card.flatMap { layout?.offset(of: $0.id, in: cardOffsets) } ?? 0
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
        guard let offset = layout?.offset(toShow: rect, on: card, scrolledBy: current),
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
    private func customElement(for block: PlacedCustomBlock, of layout: DocumentLayout) -> Any {
        if let host = customHosts[block.id] {
            return host.view
        }
        let element = UIAccessibilityElement(accessibilityContainer: self)
        element.accessibilityLabel = layout.code(ofBlock: block.id)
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
    ) -> (language: CardContentAccessibilityElement, button: CopyCodeAccessibilityElement) {
        let language = CardContentAccessibilityElement(accessibilityContainer: self)
        language.accessibilityTraits = .staticText
        let button = CopyCodeAccessibilityElement(accessibilityContainer: self)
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
private final class CopyCodeAccessibilityElement: CardContentAccessibilityElement {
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

/// A VoiceOver element for a part of the document, which can lie on cards that scroll sideways.
///
/// A swipe left or right with three fingers scrolls the element's card.
package class CardContentAccessibilityElement: UIAccessibilityElement {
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

    /// The text that the ``accessibilityCustomActions`` work on, or `nil` for an element without
    /// text of its own, such as a link inside a paragraph.
    var textRange: DocumentTextRange? {
        nil
    }

    /// The entries of the menu of selected text, for the element's text.
    package override var accessibilityCustomActions: [UIAccessibilityCustomAction]? {
        get {
            takeLatestText()
            return surface?.textActions(of: self)
        }
        set {}
    }

    /// Takes the text that arrived since VoiceOver last read the elements of the view.
    ///
    /// VoiceOver can ask an element that it holds without asking the view for its elements. The
    /// view makes them again only once after a change of the document.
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
    /// goes on to the scroll view that shows the document.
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

/// The reader's place in one scroll view, which the Markdown views that may scroll it share.
///
/// The section Keeping the reader's place in `docs/TextEngine.md` gives the rule that the views
/// follow with it.
@MainActor
private final class ScrollAnchor {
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

    /// Whether the host scrolls to the end of the content as documents grow, and the views do so only
    /// after a new width.
    var leavesEndToHost = false

    /// Whether the documents still take their heights for a new width, or UIKit still animates the scroll
    /// view to it.
    ///
    /// The documents take their exact heights for the width in several steps, and some of them only
    /// after UIKit has animated the turn. All of these steps belong to the turn.
    private(set) var isInTurn = false

    /// Whether the views keep a reader at the end there in a turn, although the host scrolls to the end
    /// otherwise.
    private var keepsEndAtNewWidth: Bool {
        isInTurn && leavesEndToHost
    }

    /// The frames after UIKit's animation in which the views still wait for heights.
    ///
    /// A very long document can take longer for all of its heights. The host has its end back after these
    /// frames then.
    private static let mostFramesAfterTurn = 30

    /// The frames that are left until the host has its end back.
    private var framesLeftInTurn = 0

    /// The largest height of the scroll view above its bottom inset since the latest frame of a turn, or 0
    /// if a reader who follows the end is above it.
    ///
    /// A keyboard can go away and come back between two frames.
    private var largestHeight: CGFloat = 0

    /// The end of the content when the reader was last at it or past it.
    ///
    /// The content can grow later, before a view has scrolled for it. A growth under a finger does
    /// not raise it, even if the scroll view is at the new end, because SwiftUI moves a `List` there
    /// for a moment before the finger moves it back (iOS 27.2 simulator, 2026-12-24).
    ///
    /// If the host scrolls to the end, a move of UIKit to a new end raises it only after a tenth of a
    /// second, because the host can undo the move and glide there itself.
    private var lastEnd: CGFloat = 0

    /// An offset at the end and the time at which the content changed there, if the host scrolls to the
    /// end and the scroll view has not been above it at a change since.
    private var earlierEnd: (offset: CGFloat, time: CFTimeInterval)?

    /// The largest offset since the reader last took hold of the scroll view.
    private var largestOffsetOfReader: CGFloat = 0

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

    /// The offset from which a scroll view last went back in that work, or `nil` if it undid no move.
    private var offsetOfUndoneMove: CGFloat?

    /// The number of rows when a collection view last undid a move in that work while UIKit animated a
    /// change of the rows, or `nil` if it undid none.
    private var rowCountAtUndoneMove: Int?

    /// The number of rows of a collection view when the reader or the app last scrolled or the main actor
    /// last finished work in which the views moved, or `nil` before that.
    private var earlierRowCount: Int?

    /// Whether the app has just scrolled a collection view to its end, and UIKit can still finish that
    /// scroll.
    ///
    /// UIKit stops a scroll to a later row at the end while it has only estimated the rows. As they
    /// take their heights, it can first go to the new end and then on to the row.
    private var isScrollToEndUnfinished = false

    /// How often the app has scrolled to the end.
    private var scrollToEndCount = 0

    /// The recognizer that tells when a finger lands on the scroll view and when the last one lifts.
    private weak var touchRecognizer: TouchDownRecognizer?

    /// Whether the next change of a document takes the place from the scroll view.
    ///
    /// A new place takes it so, and so does the change after a document starts over, because no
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
    private struct AnchorBeforeMove {
        var distance: CGFloat
        let offset: CGFloat
        let followsEnd: Bool
        let takesNextChange: Bool
        weak var viewWithText: MarkdownSurfaceView?
        let isTextBelowBar: Bool
        let anchor: CGFloat
        let rowCount: Int
        var followedRow: IndexPath?
        let placeInRow: PlaceInRow?

        /// Whether the latest move went past the end, and not by the growth of rows above the reader.
        var wentPastEnd: Bool
    }

    /// The place before the latest move of a collection view's offset, or `nil` if the reader made
    /// the move or the content has changed its size since.
    private var anchorBeforeMove: AnchorBeforeMove?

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

    /// Whether a list or a table view has taken a new width and the main actor has not finished
    /// that work.
    ///
    /// A reader at the end then follows every change of the content's height. A row can get another
    /// cell for the new width, and that cell can measure its document twice before it is on screen,
    /// first at an estimated height and then at the exact one (iOS 27.2 simulator, 2026-12-26). The
    /// content takes both heights, but no view on screen changes its own, so none would scroll.
    private(set) var isSettlingAtNewWidth = false

    /// Whether the views also scroll to the end when the app adds other content, such as a row of
    /// buttons below a finished document.
    ///
    /// They do so once a document has got more text or has ended, until the reader touches the
    /// scroll view. A section that opens under a tap and a feed that loads its next page therefore
    /// stay in place.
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
    private var isPerformingLayoutAfterScroll = false

    /// Whether a Markdown view scrolls the scroll view.
    private var isScrolling = false

    /// Whether UIKit itself started the animation that scrolls the scroll view, or `nil` if none runs
    /// or the views cannot tell yet.
    private var isAnimationOfUIKit: Bool?

    /// The width of the scroll view that the place belongs to, or `nil` for a new place.
    private var width: CGFloat?

    /// The height of the scroll view that the place belongs to.
    private var height: CGFloat = 0

    /// The height of the scroll view above its bottom inset that the place belongs to.
    private var heightAboveInset: CGFloat = 0

    /// Whether a list or a table view was at the end of its content when the place last saw it at
    /// ``width``, or `nil` if all of the content fits.
    private var wasAtEnd: Bool?

    /// The adjusted bottom inset of a list or a table view when the place last saw it at ``width``, or
    /// `nil` if all of the content fits.
    private var bottomInset: CGFloat?

    /// The value of ``bottomInset`` before the latest new width.
    private var bottomInsetAtEarlierWidth: CGFloat?

    /// The distance from the top of the scroll view down to the place before the latest new width.
    ///
    /// It is the height of the bar that covered the top of a collection view. It is also more than 0
    /// after an earlier new width that made the content below the place too short to scroll the
    /// place to the top.
    private(set) var distanceAtEarlierWidth: CGFloat = 0

    /// The Markdown view at the place before the latest new width, or the first one below it, or `nil`
    /// if there was none on screen, or if the reader or the app has scrolled since.
    private(set) weak var viewAtEarlierWidth: MarkdownSurfaceView?

    /// Whether the content of a list or a table view did not fit on the screen before the latest new
    /// width, so that its end was at the bottom for a reader there.
    var filledScreenAtEarlierWidth: Bool {
        bottomInsetAtEarlierWidth != nil
    }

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
    /// The place moves with the text until the reader or the app scrolls, the app adds or removes
    /// rows, UIKit gives the cell to another row as the views follow its row off the screen, or the
    /// document gets more text and does not end. That text arrives below the reader, and the cell
    /// centers the taller document until it takes the height. A place that still moved with the text
    /// would go up and back in every update. The update that ends the document does not count,
    /// because an app can add a row of buttons with it. The cell centers them too, and an offset
    /// taken then would be wrong once the cell has its height.
    private weak var viewWithText: MarkdownSurfaceView? {
        didSet {
            if viewWithText == nil {
                isTextBelowBar = false
            }
        }
    }

    /// Whether the text that the place moves with is the one at the lower edge of the bar that covers
    /// the top of a collection view, and not the one behind the bar.
    ///
    /// The reader sees no text behind a bar. At a new width, the bar can get another height too, as
    /// a status bar does when the phone turns.
    private var isTextBelowBar = false

    /// The height of the bar at the top of a collection view when the place last saw it at ``width``,
    /// or 0 for any other scroll view.
    private var barHeightAtWidth: CGFloat = 0

    /// The distance that the place has moved down with its text since a collection view got a new width
    /// that the place has not taken yet.
    ///
    /// Rows above can push the text off the screen by then, and the place follows it. The line starts
    /// the turn where it was before that.
    private var distanceMovedAtOtherWidth: CGFloat = 0

    /// The distance by which UIKit moved the offset up to the end of the content while a collection
    /// view takes a new width, or 0 if it did not.
    ///
    /// The visible area is taller then, but the rows still have their old heights. UIKit moves the
    /// offset back down by this distance once they have taller ones (iOS 26.5 and 27.2 simulators,
    /// 2026-12-27).
    private var distanceMovedToEarlyEnd: CGFloat = 0

    /// A move of UIKit from a place above the end to the new end of a collection view that got taller.
    private struct MoveToNewEnd {
        let distance: CGFloat
        let time: CFTimeInterval
    }

    /// The latest move to a new end, or `nil` if the reader or the app has scrolled since.
    ///
    /// The place is the new end then, and a reader there follows it. A keyboard that is about to turn with
    /// the phone also makes the collection view taller, up to a tenth of a second before the new width
    /// (iOS 27.2 simulator, 2026-12-29). The reader did not come to the end then.
    private var moveToNewEnd: MoveToNewEnd?

    /// The value of ``moveToNewEnd`` if a new width takes the move back.
    private var moveBeforeTurn: MoveToNewEnd? {
        moveToNewEnd.flatMap { CACurrentMediaTime() - $0.time < 1 ? $0 : nil }
    }

    /// Whether the reader followed the end of the content when the scroll view got its latest new
    /// width.
    private(set) var followedEndAtEarlierWidth = false

    /// Returns the height of the bar that covers the top of a collection view, or 0 for any other
    /// scroll view.
    private static func barHeight(of scrollView: UIScrollView) -> CGFloat {
        scrollView is UICollectionView ? scrollView.adjustedContentInset.top : 0
    }

    /// Returns the content offset at which the text that the place moves with is where it belongs.
    private func offset(
        ofTextIn view: MarkdownSurfaceView,
        in scrollView: UIScrollView
    ) -> CGFloat {
        let isBelowBar = viewWithText === view && isTextBelowBar
        return view.offsetOfScrollAnchor(in: scrollView)
            - (isBelowBar ? Self.barHeight(of: scrollView) : 0)
    }

    /// The number of rows in the collection view when the place started to move with its text.
    private var rowCount = 0

    /// The row with the text of the place if the views followed it off the screen in the current work of
    /// the main actor, or `nil` if they have not done so since the place started to move with the text.
    private var followedRow: IndexPath?

    /// A place in a row without a Markdown view.
    private struct PlaceInRow {
        /// The cell of the row, which UIKit can replace while the collection view takes a new width.
        weak var cell: UICollectionViewCell?

        var indexPath: IndexPath

        /// The number of rows in the collection view when the views last returned to the row.
        var rowCount: Int

        /// The part of the row's height that lies above the visible area.
        var partAbove: CGFloat

        /// The distance of the row from the top of the visible area, if it starts below it.
        var distanceFromTop: CGFloat

        /// The height of the bar that covered the top of the collection view at the earlier width.
        var earlierBarHeight: CGFloat

        /// The top of the row when the views last returned to it.
        var top: CGFloat

        /// The height of the row when the views last returned to it.
        var height: CGFloat

        /// The content offset when the views last returned to the row, which the end of the content can
        /// keep above the place.
        var offset: CGFloat

        /// The height of the content in the layout when the views last returned to the row.
        var contentHeight: CGFloat
    }

    /// The place in the row without a Markdown view that the reader saw first before the collection view
    /// took a new width.
    ///
    /// It is `nil` if a document was the first or the reader followed the end. It ends with the turn, or
    /// earlier if the reader or the app scrolls.
    private var placeInRow: PlaceInRow?

    /// Whether the place has looked for ``placeInRow`` since the collection view got its latest width.
    private var hasLookedForPlaceInRow = false

    /// The Markdown views that share the place.
    private let views = NSHashTable<MarkdownSurfaceView>.weakObjects()

    /// The bounds of the scroll view to which the anchors of the views that rest in hidden cells last
    /// moved.
    private var boundsOfRestingViews: CGRect?

    private static let anchors = NSMapTable<UIScrollView, ScrollAnchor>.weakToWeakObjects()

    /// Returns the place that the Markdown views in `scrollView` share.
    ///
    /// The views hold the place, so it lasts while one of them shows in the scroll view.
    static func shared(by scrollView: UIScrollView) -> ScrollAnchor {
        if let anchor = anchors.object(forKey: scrollView) {
            return anchor
        }
        let anchor = ScrollAnchor()
        anchors.setObject(anchor, forKey: scrollView)
        return anchor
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
    /// Once the last view stops, a table view that waits for ``layoutRows(of:)`` keeps its offset.
    /// A view that only leaves with its cell does not change that. If all other views rest in hidden
    /// cells, one of them watches the scroll view again.
    func remove(_ view: MarkdownSurfaceView) {
        views.remove(view)
        stopMovingWithText(of: view)
        if !isWatched(byOtherThan: view) {
            views.anyObject?.setNeedsLayout()
        }
        if !view.keepsVisibleContentInPlace || view.leavesEndToHost, views.allObjects.isEmpty {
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
        takeUnobservedScroll(in: scrollView)
        largestOffsetOfReader = scrollView.contentOffset.y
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
    /// following, although the document has not changed.
    private func readerLetGo(of scrollView: UIScrollView) {
        let end =
            leavesEndToHost && !keepsEndAtNewWidth
            ? scrollView.contentOffset.y : Self.end(of: scrollView, growth: 0)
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
    /// Every view does so, because a table view can hide the cell of the changed document before
    /// the content grows, and a view in a hidden cell may never take the height of its document.
    /// The content can also grow under a finger, and no later change has to come after the finger
    /// lifts.
    private func returnToEnd() {
        guard followsEnd else {
            return
        }
        for view in views.allObjects {
            view.returnToScrollAnchor()
        }
    }

    /// Returns whether a list or a table view has another width than the one the place belongs to.
    ///
    /// That is the case from a new width until ``takeNewWidth(of:)``. Meanwhile UIKit moves the
    /// offset back and forth as the rows take the width, so no move counts as a scroll.
    func isAtOtherWidth(than scrollView: UIScrollView) -> Bool {
        scrollView.isListOrTable && width.map { $0 != scrollView.bounds.width } ?? false
    }

    /// Moves the place with the document that it was in or above, after a list or a table view took
    /// a new width and moved its rows.
    ///
    /// The document is the first one that the reader saw, and it stays at its distance from the
    /// place. Its view scrolls there even if the document keeps its width, as one at its largest
    /// width does. If the place already moves with a document since an earlier new width, it stays
    /// with that one, although another row can reach the top of the screen at this width.
    ///
    /// If a row without a Markdown view comes first, the place is in that row. Without a document or such
    /// a row, the place becomes the offset that UIKit chose, and so does the place in a table view for a
    /// reader above the end. A reader who followed the end still does, and so does one who was there
    /// before any document changed. For them, any view scrolls to the end if the list has hidden every
    /// document, because all rows end above the visible area at their new heights. Under a finger, the
    /// list stays where UIKit put it.
    ///
    /// A new width can also take a reader above the end of a table view to its end, because the
    /// content gets shorter. At the next width, that reader is one at the end.
    func takeNewWidth(of scrollView: UIScrollView) {
        if width.map({ $0 != scrollView.bounds.width }) ?? false {
            startTurn(of: scrollView)
        }
        guard isAtOtherWidth(than: scrollView) else {
            noteSize(of: scrollView)
            noteWhetherAtEnd(of: scrollView)
            findPlaceInChangedRows(of: scrollView)
            _ = returnToPlaceInRow(of: scrollView)
            return
        }
        lookForPlaceInRow(of: scrollView)
        findPlaceInChangedRows(of: scrollView)
        bottomInsetAtEarlierWidth = bottomInset
        let earlierBarHeight = barHeightAtWidth
        let earlierOffset =
            scrollView.contentOffset.y
            + scrollView.layer.startOfNewMoves(of: "bounds.origin", \.cgPointValue.y)
        let earlierDistance = offset - distanceMovedAtOtherWidth - earlierOffset
        distanceAtEarlierWidth = (takesNextChange ? 0 : earlierDistance) + earlierBarHeight
        distanceMovedAtOtherWidth = 0
        if let wasAtEnd, takesNextChange || wasAtEnd && scrollView is UITableView {
            followsEnd = wasAtEnd
            takesNextChange = false
        }
        followedEndAtEarlierWidth = followsEnd
        let distances = views.allObjects.compactMap { view in
            view.distanceOfText(belowAnchor: distanceToText(of: view, from: earlierBarHeight))
                .map { (view: view, distance: $0) }
        }
        let keepsText = followsEnd || !(scrollView is UITableView)
        let known = distances.first { $0.view === viewWithText && isTextBelowBar }
        let nearest = keepsText ? known ?? distances.min { $0.distance < $1.distance } : nil
        viewAtEarlierWidth = nearest?.view
        if returnToPlaceInRow(of: scrollView) {
            viewAtEarlierWidth = nil
            takesNextChange = false
        } else if let nearest {
            nearest.view.moveAnchor(by: distanceToText(of: nearest.view, from: earlierBarHeight))
            offset =
                nearest.view.offsetOfScrollAnchor(in: scrollView) - Self.barHeight(of: scrollView)
            viewWithText = followsEnd ? nil : nearest.view
            isTextBelowBar = viewWithText != nil && scrollView is UICollectionView
            rowCount = Self.rowCount(of: scrollView)
            followedRow = nil
            nearest.view.returnToScrollAnchor()
        } else if followsEnd {
            offset = scrollView.contentOffset.y
            returnToEnd()
        } else {
            take(from: scrollView)
        }
        noteSize(of: scrollView)
        hasLookedForPlaceInRow = false
        anchorBeforeMove = nil
        observedOffset = scrollView.contentOffset.y
        isSettlingAtNewWidth = true
        Task { [weak self] in
            self?.isSettlingAtNewWidth = false
            self?.distanceMovedToEarlyEnd = 0
        }
    }

    /// Notes which part of a row without a Markdown view a reader above the end sees first, once the
    /// collection view has a new width and its rows still have their earlier heights.
    ///
    /// UIKit keeps the points above the visible area instead, which hold more of the text at a larger
    /// width (iOS 26.5 and 27.2 simulators, 2026-12-28). A long message in a view of the app would move by
    /// up to a screen. The place does not know the content of that view, so it takes the part of the
    /// height. If the text of a document starts higher on the screen, that text is the place.
    ///
    /// The collection view tells of its new size before it moves its cells, so they still have their
    /// earlier frames at the first call. They come from the subviews, because `visibleCells` can lay out
    /// the rows. An offset can be up to a pixel above the top of the row that the app scrolled to, so a
    /// point does not count. A row can also be empty, and no part of it is above the visible area then.
    private func lookForPlaceInRow(of scrollView: UIScrollView) {
        guard isAtOtherWidth(than: scrollView), !hasLookedForPlaceInRow,
            let list = scrollView as? UICollectionView
        else {
            return
        }
        hasLookedForPlaceInRow = true
        returnFromNewEnd()
        guard placeInRow == nil else {
            placeInRow?.earlierBarHeight = barHeightAtWidth
            return
        }
        guard !followsEnd, wasAtEnd != true || !takesNextChange,
            viewWithText == nil || !isTextBelowBar
        else {
            return
        }
        let top = (takesNextChange ? observedOffset ?? offset : offset) + barHeightAtWidth
        let views = views.allObjects
        let row = list.subviews.lazy
            .compactMap { $0 as? UICollectionViewCell }
            .filter { cell in
                !cell.isHidden && cell.frame.height > 0 && cell.frame.maxY > top + 1
                    && !views.contains { $0.enclosingCell === cell }
            }
            .min { $0.frame.minY < $1.frame.minY }
        let distanceOfText = views.compactMap { $0.distanceOfText(below: top, in: list) }.min()
        guard let row, let indexPath = list.indexPath(for: row),
            max(0, row.frame.minY - top) < distanceOfText ?? .infinity
        else {
            return
        }
        placeInRow = PlaceInRow(
            cell: row,
            indexPath: indexPath,
            rowCount: Self.rowCount(of: list),
            partAbove: max(0, top - row.frame.minY) / row.frame.height,
            distanceFromTop: max(0, row.frame.minY - top),
            earlierBarHeight: barHeightAtWidth,
            top: row.frame.minY,
            height: row.frame.height,
            offset: list.contentOffset.y,
            contentHeight: list.collectionViewLayout.collectionViewContentSize.height
        )
        startTurn(of: list)
    }

    /// Moves the place back down to where it was before a collection view that begins to turn got taller.
    private func returnFromNewEnd() {
        guard let move = moveBeforeTurn else {
            return
        }
        moveToNewEnd = nil
        followsEnd = false
        offset += move.distance
        for view in views.allObjects {
            view.moveAnchor(by: move.distance)
        }
    }

    /// Returns the row of a place in the layout that the collection view shows next, or `nil` until the
    /// place knows the rows that the app has added or removed.
    private func frameOfRow(of place: PlaceInRow, in list: UICollectionView) -> CGRect? {
        guard Self.rowCount(of: list) == place.rowCount, Self.hasRow(at: place.indexPath, in: list)
        else {
            return nil
        }
        return list.collectionViewLayout.layoutAttributesForItem(at: place.indexPath)?.frame
    }

    private static func hasRow(at indexPath: IndexPath, in list: UICollectionView) -> Bool {
        indexPath.section < list.numberOfSections
            && indexPath.item < list.numberOfItems(inSection: indexPath.section)
    }

    /// Returns whether the list has moved the content offset with the row of ``placeInRow`` or because rows
    /// took new heights.
    ///
    /// UIKit moves the offset by the growth of the rows above, of the row itself, or of both. A layout can
    /// move it for a row below too, by as much as the content grows. UIKit can also undo a move to the end
    /// that it made in the turn. Any other move is a scroll of the app.
    private func movedWithPlaceInRow(_ scrollView: UIScrollView) -> Bool {
        guard let placeInRow, let list = scrollView as? UICollectionView, !isTouched(list),
            !list.isDecelerating, let row = frameOfRow(of: placeInRow, in: list)
        else {
            return false
        }
        let distance = list.contentOffset.y - placeInRow.offset
        let shift = row.minY - placeInRow.top
        let growth = row.height - placeInRow.height
        let growthOfContent =
            list.collectionViewLayout.collectionViewContentSize.height - placeInRow.contentHeight
        return [shift, growth, shift + growth, growthOfContent]
            .contains { abs($0) > 0.5 && abs(distance - $0) < 1 }
            || movedBackFromEarlyEnd(by: list.contentOffset.y - (observedOffset ?? 0))
    }

    /// Finds ``placeInRow`` again if the app has added or removed rows in the turn.
    ///
    /// The row can have moved up or down with the rows above it. If it has gone, the place becomes the top
    /// of the row that follows it, so the reader sees the rows around the gap.
    ///
    /// Call this in the layout pass of a view, once the collection view has given its cells to the rows.
    private func findPlaceInChangedRows(of scrollView: UIScrollView) {
        guard var place = placeInRow, let list = scrollView as? UICollectionView else {
            return
        }
        let growth = Self.rowCount(of: list) - place.rowCount
        guard growth != 0 else {
            return
        }
        if let indexPath = indexPathOfCell(of: place, in: list, growth: growth) {
            place.indexPath = indexPath
        } else if growth < 0, let indexPath = Self.firstRow(from: place.indexPath, in: list) {
            place.indexPath = indexPath
            place.partAbove = 0
            place.distanceFromTop = 0
        } else {
            placeInRow = nil
            return
        }
        place.rowCount += growth
        placeInRow = place
    }

    /// Returns the index path that the cell of a place has after the app added or removed rows, or `nil` if
    /// the cell does not show the row any more.
    ///
    /// The collection view can use the cell again for another row in the same layout pass. That row is
    /// farther from the earlier index path than the rows that came or went can have moved it.
    private func indexPathOfCell(
        of place: PlaceInRow,
        in list: UICollectionView,
        growth: Int
    ) -> IndexPath? {
        guard let cell = place.cell, !cell.isHidden, let indexPath = list.indexPath(for: cell),
            indexPath.section == place.indexPath.section,
            !views.allObjects.contains(where: { $0.enclosingCell === cell })
        else {
            return nil
        }
        let shift = indexPath.item - place.indexPath.item
        return (min(0, growth)...max(0, growth)).contains(shift) ? indexPath : nil
    }

    /// Returns the first index path from another one on that has a row, or `nil` if no row follows.
    private static func firstRow(from indexPath: IndexPath, in list: UICollectionView) -> IndexPath?
    {
        if hasRow(at: indexPath, in: list) {
            return indexPath
        }
        let sections = (0..<list.numberOfSections).dropFirst(indexPath.section + 1)
        return sections.first { list.numberOfItems(inSection: $0) > 0 }
            .map { IndexPath(item: 0, section: $0) }
    }

    /// Scrolls to the same part of the row without a Markdown view that the reader saw at the earlier
    /// width.
    ///
    /// The rows take their new heights in several steps, so every step calls the method again. UIKit's
    /// animation of the turn then moves the text only sideways, as it does for a line of a document.
    ///
    /// - Returns: `false` if the place is not in such a row, or if the app or the reader has scrolled.
    private func returnToPlaceInRow(of scrollView: UIScrollView) -> Bool {
        takeUnobservedScroll(in: scrollView)
        guard let list = scrollView as? UICollectionView, var place = placeInRow,
            let row = frameOfRow(of: place, in: list)
        else {
            return false
        }
        let barHeight = Self.barHeight(of: list)
        offset = row.minY + place.partAbove * row.height - place.distanceFromTop - barHeight
        viewWithText = nil
        isScrolling = true
        defer { isScrolling = false }
        endReturnOfUIKit(in: list)
        let target = target(in: list, shift: 0, growth: 0, hasSelection: false)
        if abs(list.contentOffset.y - target) > 0.5 {
            list.contentOffset.y = target
        }
        observedOffset = list.contentOffset.y
        place.cell = list.cellForItem(at: place.indexPath) ?? place.cell
        place.top = row.minY
        place.height = row.height
        place.offset = list.contentOffset.y
        place.contentHeight = list.collectionViewLayout.collectionViewContentSize.height
        placeInRow = place
        if list.startsWidthAnimation {
            endVerticalMoves(in: list)
            list.slideContent(by: barHeight - place.earlierBarHeight)
        }
        return true
    }

    /// Scrolls to the place in a row that a move of the offset ended, if the list made the move because rows
    /// took new heights.
    ///
    /// A layout can move the offset before it has the new heights, so the move first looks like a scroll of
    /// the app, even to the end. The heights are there once the content has its new size.
    private func returnToPlaceInRow(
        of scrollView: UIScrollView,
        before move: AnchorBeforeMove?
    ) -> Bool {
        guard isInTurn, placeInRow == nil, let move, let place = move.placeInRow else {
            return false
        }
        placeInRow = place
        guard movedWithPlaceInRow(scrollView) else {
            placeInRow = nil
            return false
        }
        followsEnd = move.followsEnd
        takesNextChange = move.takesNextChange
        return returnToPlaceInRow(of: scrollView)
    }

    /// Starts a turn, which lasts until the documents have their heights for the new width and UIKit has
    /// finished its animation.
    private func startTurn(of scrollView: UIScrollView) {
        if leavesEndToHost, !scrollView.isListOrTable {
            returnToEnd()
        }
        framesLeftInTurn = Self.mostFramesAfterTurn
        guard !isInTurn else {
            return
        }
        isInTurn = true
        largestHeight = 0
        noteLargestHeight(of: scrollView)
        endTurn(of: scrollView)
    }

    /// Ends the turn once no document waits for a height, which gives the end back to the host.
    ///
    /// The turn also ends after ``mostFramesAfterTurn`` without UIKit's animation of it.
    ///
    /// The views compare the heights of their rows at the same frame, and the decision comes after that.
    /// Otherwise it would wait for one more frame, and new text could move the scroll view in it.
    private func endTurn(of scrollView: UIScrollView) {
        NextFrame.main.schedule { [weak self, weak scrollView] in
            Task {
                self?.endTurnOrWait(in: scrollView)
            }
        }
    }

    private func endTurnOrWait(in scrollView: UIScrollView?) {
        framesLeftInTurn -= 1
        if let scrollView {
            if Self.heightAboveInset(of: scrollView) < largestHeight {
                returnToPlaceBelowEnd(in: scrollView)
            }
            largestHeight = 0
            noteLargestHeight(of: scrollView)
        }
        if let scrollView, scrollView.animatesWidth {
            framesLeftInTurn = Self.mostFramesAfterTurn
            endTurn(of: scrollView)
        } else if let scrollView, framesLeftInTurn > 0,
            views.allObjects.contains(where: \.awaitsHeight)
        {
            endTurn(of: scrollView)
        } else {
            isInTurn = false
            if let scrollView, placeInRow != nil {
                placeInRow = nil
                offset = scrollView.contentOffset.y
            }
        }
    }

    /// Notes the height of the scroll view for ``largestHeight``.
    ///
    /// The app can add a row below a reader who follows the end. The views do not scroll to that row, and a
    /// smaller height does not change that.
    private func noteLargestHeight(of scrollView: UIScrollView) {
        if !followsEnd || scrollView.contentOffset.y >= Self.end(of: scrollView, growth: 0) - 1 {
            largestHeight = max(largestHeight, Self.heightAboveInset(of: scrollView))
        }
    }

    /// Scrolls down to the place in a turn if the end of the content held the scroll view above it and the
    /// scroll view has got shorter.
    ///
    /// A keyboard goes away for a moment in a turn. The scroll view is too tall then for a place near the
    /// end. It gets shorter again without a change of a document, so no view would scroll.
    private func returnToPlaceBelowEnd(in scrollView: UIScrollView) {
        let hasSelection = views.anyObject?.hasSelection(in: scrollView) ?? false
        let target = target(in: scrollView, shift: 0, growth: 0, hasSelection: hasSelection)
        if target > scrollView.contentOffset.y + 1 {
            scroll(scrollView, by: 0, hasSelection: hasSelection)
        }
    }

    /// Removes the vertical part of UIKit's new animations of the rows of a collection view and of the
    /// Markdown views in them.
    func endVerticalMoves(in list: UICollectionView) {
        for view in views.allObjects where view.window != nil {
            view.endVerticalMoves(in: list)
        }
        list.endVerticalMovesOfRows()
    }

    /// Slides the content of a collection view from the place where its end was at the bottom of the
    /// earlier visible area, if it is there after the turn too.
    ///
    /// The bottom inset can change in the turn, for example because a keyboard is lower in landscape.
    /// If all of the content fits on the screen after the turn, it ends above the bottom.
    func slideToEnd(of list: UICollectionView) {
        guard let bottomInsetAtEarlierWidth,
            abs(list.contentOffset.y - Self.end(of: list, growth: 0)) < 1
        else {
            return
        }
        let earlierHeight =
            list.bounds.height
            + list.layer.startOfNewMoves(of: "bounds.size", \.cgSizeValue.height)
        let earlierBottom = earlierHeight - bottomInsetAtEarlierWidth
        list.slideContent(by: list.contentSize.height - list.contentOffset.y - earlierBottom)
    }

    /// Keeps the last row of a table view on screen while UIKit animates it to a new width, if the
    /// reader follows the end and the table view is there.
    ///
    /// If all rows fit at the earlier width, the last row was not at the bottom, so UIKit's animation
    /// stays as it is.
    func keepEndOnScreen(in table: UITableView) {
        if followsEnd, let bottomInsetAtEarlierWidth,
            abs(table.contentOffset.y - Self.end(of: table, growth: 0)) < 1
        {
            table.animateOffsetWithLastRow(fromInset: bottomInsetAtEarlierWidth)
        }
    }

    /// Notes whether a list or a table view is at the end of its content and how large its bottom
    /// inset is, unless it is taking a new width.
    private func noteWhetherAtEnd(of scrollView: UIScrollView) {
        guard scrollView.isListOrTable, !isAtOtherWidth(than: scrollView) else {
            return
        }
        let end = Self.end(of: scrollView, growth: 0)
        let fits =
            end <= -scrollView.adjustedContentInset.top || Self.isTableViewAtTop(scrollView)
        wasAtEnd = fits ? nil : scrollView.contentOffset.y >= end - 1
        bottomInset = fits ? nil : scrollView.adjustedContentInset.bottom
        barHeightAtWidth = Self.barHeight(of: scrollView)
    }

    /// Returns the distance from the anchor of a view down to the lower edge of a bar with a height.
    private func distanceToText(of view: MarkdownSurfaceView, from barHeight: CGFloat) -> CGFloat {
        viewWithText === view && isTextBelowBar ? 0 : barHeight
    }

    /// Returns whether the place moves with the text of a view.
    func movesWithText(of view: MarkdownSurfaceView) -> Bool {
        viewWithText === view
    }

    /// Returns whether a view has to take a layout pass after a scroll, although it stays off screen.
    ///
    /// The place moves to a new width and returns to its row in the layout passes of the views. If all of
    /// them stay off screen, one of them does that. A long message in a view of the app can fill the
    /// screen, for example.
    func needsLayoutPass(of view: MarkdownSurfaceView) -> Bool {
        let views = views.allObjects.filter { !$0.isResting }
        return views.first === view && views.allSatisfy(\.staysOffScreen)
    }

    /// Moves the anchors of the views that rest in hidden cells with the scroll view, or makes the views
    /// watch it again if it has another size than the one the place belongs to.
    ///
    /// A list can show such a cell in the middle of its layout for a new width. The view would then
    /// take its layout pass at once, and the place would take the width before UIKit has made all of
    /// its moves of the offset for it. UIKit sets the offset for the new size before that layout, even
    /// if it stays the same. A view that asks for its layout pass at that time takes it after the
    /// moves.
    ///
    /// Every view that watches the scroll view calls this for the same move, and only the first call
    /// looks at the others. A move that UIKit makes while the content changes its size is not one of the
    /// reader, so the anchors take it only with the next move.
    func updateRestingViews(in scrollView: UIScrollView) {
        let hasOtherSize =
            width.map { $0 != scrollView.bounds.width || height != scrollView.bounds.height }
            ?? false
        guard hasOtherSize || !isResizing && boundsOfRestingViews != scrollView.bounds else {
            return
        }
        boundsOfRestingViews = scrollView.bounds
        for view in views.allObjects where view.isResting {
            if hasOtherSize {
                view.endRest()
                view.takeOffset()
            } else {
                view.followScrollAtRest()
            }
        }
    }

    /// Returns whether a view other than this one watches the scroll view.
    func isWatched(byOtherThan view: MarkdownSurfaceView) -> Bool {
        views.allObjects.contains { $0 !== view && !$0.isResting }
    }

    /// Returns whether the place moves with the text of another view than this one.
    ///
    /// This view can then show another document without an effect on the reader, as it does when its
    /// cell comes back on screen for another row.
    func movesWithTextOfOtherView(than view: MarkdownSurfaceView) -> Bool {
        viewWithText.map { $0 !== view && $0.ownsAnchor } ?? false
    }

    /// Makes the place move with the first text that the reader sees, unless they follow the end.
    ///
    /// Call this before a document changes its height a lot. The collection view then moves the
    /// offset too, so an offset alone would not tell the text at the place.
    func startMovingWithVisibleText(in scrollView: UIScrollView) {
        if !followsEnd, viewWithText == nil, let view = firstViewWithVisibleText(in: scrollView) {
            startMovingWithText(of: view, in: scrollView)
        }
    }

    private func startMovingWithText(of view: MarkdownSurfaceView, in scrollView: UIScrollView) {
        viewWithText = view
        isTextBelowBar = false
        rowCount = Self.rowCount(of: scrollView)
        followedRow = nil
        view.setAnchor(toOffset: offsetBeforeGrowth, in: scrollView)
    }

    /// Makes the place an offset again if it moved with the text of a view.
    func stopMovingWithText(of view: MarkdownSurfaceView) {
        if viewWithText === view {
            viewWithText = nil
        }
    }

    /// Notes where the Markdown views of a cell are before one of them grows, unless the cell has
    /// still to take a growth.
    func noteAnchorsBeforeGrowth(in cell: UIView) {
        guard !hasGrowth(in: cell) else {
            return
        }
        for view in views.allObjects where view.enclosingCell === cell {
            view.noteAnchorBeforeGrowth(in: cell)
        }
    }

    /// Returns whether a Markdown view in a cell has a new height that the cell has not taken yet.
    func hasGrowth(in cell: UIView) -> Bool {
        views.allObjects.contains { $0.growthBeforeCell != 0 && $0.enclosingCell === cell }
    }

    /// Whether a Markdown view has grown and its row has not taken the new height yet.
    private var hasGrowthBeforeRow: Bool {
        views.allObjects.contains { $0.growthBeforeCell != 0 && !$0.isInCellWithoutRow }
    }

    /// Returns whether a row on screen has another height in the layout than its cell.
    private func hasChangedRows(in scrollView: UIScrollView) -> Bool {
        (scrollView as? UICollectionView).map { !Self.changedRows(in: $0).isEmpty } ?? false
    }

    /// Returns whether the app has just added or removed rows and UIKit sets up their animation.
    ///
    /// An app can also scroll in an animation, for example to keep the text in place while a row opens.
    /// The number of rows then stays the same, and no row goes away.
    private func isAnimatingChangedRows(in scrollView: UIScrollView) -> Bool {
        guard UIView.inheritedAnimationDuration > 0, let list = scrollView as? UICollectionView,
            let earlierRowCount
        else {
            return false
        }
        return Self.rowCount(of: list) != earlierRowCount || Self.hasJustRemovedRow(from: list)
    }

    /// Returns whether the app has removed a row from a collection view in the same work.
    ///
    /// The number of rows does not tell that if another row takes its place. UIKit shows the cell of the
    /// removed row without an index path until its animation ends. The animation has no start time until
    /// Core Animation commits it, so one from earlier work has a time (iOS 26.5 and 27.2 simulators,
    /// 2026-12-30).
    private static func hasJustRemovedRow(from list: UICollectionView) -> Bool {
        list.subviews.contains {
            guard let cell = $0 as? UICollectionViewCell, !cell.isHidden,
                list.indexPath(for: cell) == nil
            else {
                return false
            }
            let animations = (cell.layer.animationKeys() ?? []).compactMap(cell.layer.animation)
            return animations.contains { $0.beginTime == 0 }
        }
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

    /// Makes the place an offset again if its view no longer tells where the text is.
    ///
    /// Another view that shows the same document can have set the anchor since. After the views followed
    /// a row off the screen, its cell can also show another row. UIKit gives the cell away in the same
    /// layout pass, and hosted content still shows the document of the earlier row then (iOS 26.5 and
    /// 27.2 simulators, 2026-12-29). If the place followed the view to the other row, UIKit would give the
    /// cell back to the earlier one, and the pass would never end. If the cell has another index path in a
    /// later pass, the app has moved the row, and the place moves with it.
    private func stopMovingWithTextOfOtherView(in scrollView: UIScrollView) {
        if let viewWithText,
            !viewWithText.ownsAnchor || hasLeftFollowedRow(viewWithText, in: scrollView)
        {
            self.viewWithText = nil
        }
    }

    /// Returns whether the views followed the row of a view off the screen and its cell shows another row
    /// now.
    private func hasLeftFollowedRow(
        _ view: MarkdownSurfaceView,
        in scrollView: UIScrollView
    ) -> Bool {
        guard let followedRow, let list = scrollView as? UICollectionView,
            let cell = view.enclosingCell as? UICollectionViewCell,
            let row = list.indexPath(for: cell)
        else {
            return false
        }
        return row != followedRow
    }

    /// Moves the place to where the text is after the view moved in its row, if the place moves
    /// with the text of the view.
    ///
    /// A cell with a hosting configuration centers the view until it takes the height of the view, and
    /// some cells never take it. The place therefore follows the text where it is now, not where it
    /// should end up.
    func moveWithText(of view: MarkdownSurfaceView, in scrollView: UIScrollView) {
        stopMovingWithTextOfOtherView(in: scrollView)
        guard viewWithText === view, !view.isInCellWithoutRow else {
            return
        }
        let newOffset = offset(ofTextIn: view, in: scrollView)
        guard abs(newOffset - offset) > 0.5 else {
            return
        }
        offset = newOffset
        view.returnToScrollAnchor()
    }

    /// Takes the place from the scroll view after the reader or the app scrolled it.
    ///
    /// A move that UIKit makes while the content size changes, while a collection view takes a new
    /// width or because a row takes a new height does not count, and neither does a scroll by a
    /// Markdown view.
    ///
    /// A move that puts the first visible row of a table view out of place can be the app's, but
    /// UIKit also makes one for a row above that gets shorter, before it moves the rows (iOS 26.5
    /// and 27.2 simulators, 2026-12-25). So the place notes the offset, and ``layoutRows(of:)``
    /// decides. An app that puts the offset back to where it was before the views scrolled puts the
    /// row back too, so the offset tells it here.
    func offsetDidMove(in scrollView: UIScrollView) {
        defer {
            observedOffset = scrollView.contentOffset.y
            noteWhetherAtEnd(of: scrollView)
        }
        noteLargestHeight(of: scrollView)
        lookForPlaceInRow(of: scrollView)
        noteMoveToEarlyEnd(in: scrollView)
        guard !isResizing, !isScrolling, !isAtOtherWidth(than: scrollView),
            !movedWithNewHeight(of: scrollView), !movedWithPlaceInRow(scrollView),
            !movedWithRowHeights(scrollView),
            !undidMove(scrollView, isReported: true)
        else {
            return
        }
        if scrollView.contentOffset.y == offsetBeforeMove {
            pendingLayout = nil
        }
        noteAnimation(of: scrollView)
        let earlier = anchorBeforeMove(in: scrollView)
        guard !(followsEnd || takesNextChange) || !isPastEnd(of: scrollView) else {
            offset = scrollView.contentOffset.y
            anchorBeforeMove = scrollView.isScrollAnimating ? nil : earlier
            return
        }
        let wasAboveEnd = (observedOffset ?? 0) < Self.end(of: scrollView, growth: 0) - 1
        let move = moveToNewEnd(of: scrollView)
        take(from: scrollView)
        moveToNewEnd = move
        if scrollView is UICollectionView, followsEnd, wasAboveEnd, !isTouched(scrollView),
            !scrollView.isDecelerating
        {
            waitForEndOfScroll()
        }
        endAnimationOfUIKit(in: scrollView)
        if !followsEnd, let table = scrollView as? UITableView, !isFirstRowInPlace(in: table) {
            pendingLayout?.offsetWithRowOutOfPlace = offset
        }
        anchorBeforeMove = earlier
        if followsEnd, isAboveEndAfterTouch, scrollView.isDecelerating {
            isAboveEndAfterTouch = false
            lastEnd = offset
            returnToEnd()
        }
    }

    /// Returns whether UIKit has moved the offset for a new height of a collection view in a turn, and
    /// returns to the place then.
    ///
    /// If the layout asks for another pass at a new size, UIKit moves the offset by half of the change, so
    /// the middle of the visible area stays, and rounds it to whole points. If the list gets taller at its
    /// end or gets a smaller bottom inset there, UIKit first moves the offset to the new end (iOS 26.5 and
    /// 27.2 simulators, 2026-12-29). A keyboard that goes away in a turn changes the height in every
    /// frame, also after the new width. A reader would lose the first line then, and a reader at the end
    /// would leave it.
    private func movedWithNewHeight(of scrollView: UIScrollView) -> Bool {
        let growth = scrollView.bounds.height - height
        let isTaller = Self.heightAboveInset(of: scrollView) > heightAboveInset
        guard isInTurn, growth != 0 || isTaller, !takesNextChange, let observedOffset,
            scrollView is UICollectionView, !isTouched(scrollView), !scrollView.isDecelerating
        else {
            return false
        }
        let end = Self.end(of: scrollView, growth: 0)
        let distance = scrollView.contentOffset.y - min(observedOffset, end)
        let isMoveToNewEnd = movedToNewEnd(scrollView)
        guard isMoveToNewEnd || distance * growth < 0 && abs(distance + growth / 2) < 1 else {
            return false
        }
        if !isMoveToNewEnd {
            height = scrollView.bounds.height
        }
        for view in views.allObjects {
            view.returnToScrollAnchor()
        }
        return true
    }

    /// Returns whether UIKit has moved the offset up to the new end of a collection view that got taller.
    private func movedToNewEnd(_ scrollView: UIScrollView) -> Bool {
        guard scrollView is UICollectionView, let observedOffset,
            Self.heightAboveInset(of: scrollView) > heightAboveInset
        else {
            return false
        }
        let end = Self.end(of: scrollView, growth: 0)
        return observedOffset > end && abs(scrollView.contentOffset.y - end) < 0.5
    }

    /// Returns the move of a reader above the end to a new end, or `nil` if UIKit made no such move.
    ///
    /// A collection view can get taller in several steps, so the distance and the time count from the first
    /// one.
    private func moveToNewEnd(of scrollView: UIScrollView) -> MoveToNewEnd? {
        guard !takesNextChange, !followsEnd || moveBeforeTurn != nil, !isTouched(scrollView),
            !scrollView.isDecelerating, movedToNewEnd(scrollView)
        else {
            return nil
        }
        return MoveToNewEnd(
            distance: (moveBeforeTurn?.distance ?? 0) + offset - scrollView.contentOffset.y,
            time: moveBeforeTurn?.time ?? CACurrentMediaTime()
        )
    }

    /// Notes the size of the scroll view that the place belongs to.
    ///
    /// UIKit has finished its moves for a new size once a view lays out.
    private func noteSize(of scrollView: UIScrollView) {
        width = scrollView.bounds.width
        height = scrollView.bounds.height
        heightAboveInset = Self.heightAboveInset(of: scrollView)
    }

    private static func heightAboveInset(of scrollView: UIScrollView) -> CGFloat {
        scrollView.bounds.height - scrollView.adjustedContentInset.bottom
    }

    /// Returns whether a collection view or a table view that the reader does not hold has its offset
    /// past the end of the content.
    ///
    /// Rows that take new heights leave the offset there in two cases. UIKit moves the offset
    /// before it changes the size of the content, and it scrolls back to the end with an animation
    /// after a row on screen got shorter. A reader who followed the end makes neither move.
    private func isPastEnd(of scrollView: UIScrollView) -> Bool {
        scrollView.isListOrTable
            && !scrollView.isTracking && !scrollView.isDecelerating
            && !Self.isTableViewAtTop(scrollView)
            && scrollView.contentOffset.y > Self.end(of: scrollView, growth: 0)
    }

    /// Returns whether a scroll view shows its whole content and rests at its top, which is its end
    /// too then.
    private static func showsWholeContent(_ scrollView: UIScrollView) -> Bool {
        let top = 1 - scrollView.adjustedContentInset.top
        return scrollView.contentOffset.y <= top && end(of: scrollView, growth: 0) <= top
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
        stopMovingWithTextOfOtherView(in: list)
        guard let view = viewWithText, let cell = view.enclosingCell as? UICollectionViewCell,
            !cell.isHidden, let indexPath = list.indexPath(for: cell),
            let row = list.collectionViewLayout.layoutAttributesForItem(at: indexPath)?.frame,
            !row.intersects(list.bounds)
        else {
            return
        }
        followedRow = indexPath
        Task { [weak self] in
            self?.followedRow = nil
            self?.anchorBeforeMove?.followedRow = nil
        }
        let earlierOffset = offset
        offset =
            offset(ofTextIn: view, in: list) + view.moveWithCellHeight + row.minY
            - cell.frame.minY
        if isAtOtherWidth(than: list) {
            distanceMovedAtOtherWidth += offset - earlierOffset
        }
        isScrolling = true
        defer { isScrolling = false }
        list.contentOffset.y = target(in: list, shift: 0, growth: 0, hasSelection: false)
        observedOffset = list.contentOffset.y
    }

    /// Returns the place before a move of the offset, or `nil` if the reader makes the move or the
    /// place is only an offset.
    ///
    /// A reader inside a document keeps that text as the place, because other content of its row,
    /// such as a row of buttons, can grow below them. UIKit then moves the offset as if it grew
    /// above them.
    ///
    /// Several moves without a change of the content size in between count as one. A scroll by the app
    /// that took the reader to the end does not count with the moves after it.
    private func anchorBeforeMove(in scrollView: UIScrollView) -> AnchorBeforeMove? {
        guard let list = scrollView as? UICollectionView, !list.isTracking, !list.isDecelerating,
            let observedOffset
        else {
            return nil
        }
        let distance = list.contentOffset.y - observedOffset
        let wentPastEnd =
            isScrollToEndUnfinished && isPastEnd(of: scrollView)
            && !Self.isGrowth(
                distance,
                ofRowsAbove: observedOffset + list.adjustedContentInset.top,
                among: Self.changedRows(in: list)
            )
        if var earlier = anchorBeforeMove, !followsEnd || earlier.followsEnd {
            earlier.distance += distance
            earlier.wentPastEnd = wentPastEnd
            return earlier
        }
        stopMovingWithTextOfOtherView(in: scrollView)
        let isAtEnd = followsEnd || wasAtEnd == true
        let view = viewWithText ?? (isAtEnd ? nil : viewInFirstVisibleRow(in: scrollView))
        guard followsEnd || takesNextChange || view != nil || placeInRow != nil else {
            return nil
        }
        return AnchorBeforeMove(
            distance: distance,
            offset: offset,
            followsEnd: followsEnd,
            takesNextChange: takesNextChange,
            viewWithText: view,
            isTextBelowBar: isTextBelowBar,
            anchor: view?.layout?.anchor ?? 0,
            rowCount: viewWithText == nil ? Self.rowCount(of: scrollView) : rowCount,
            followedRow: viewWithText == nil ? nil : followedRow,
            placeInRow: placeInRow,
            wentPastEnd: wentPastEnd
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
    /// visible area, or `nil` if the reader saw no document.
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

    /// Returns the rows on screen, from top to bottom, that have another height in the layout that the
    /// collection view shows next, and the points by which each of them grows.
    private static func changedRows(
        in list: UICollectionView
    ) -> [(cell: UICollectionViewCell, growth: CGFloat)] {
        list.visibleCells
            .compactMap { cell in
                list.indexPath(for: cell)
                    .flatMap { list.collectionViewLayout.layoutAttributesForItem(at: $0) }
                    .map { (cell, $0.size.height - cell.bounds.height) }
            }
            .filter { $0.growth != 0 }
            .sorted { $0.cell.frame.minY < $1.cell.frame.minY }
    }

    /// Notes a change of the scroll view's content size, and restores the place if the collection
    /// view moved its offset only because rows above the reader took new heights.
    ///
    /// UIKit moves the offset first, by the growth of the rows that begin at or above the top of
    /// the visible area. It then changes the size of the content by the growth of every row. A
    /// reader who followed the end before the move still does. A move from before a new width does not
    /// tell anything about the rows at that width, so it does not count there.
    ///
    /// UIKit also moves the offset first when it finishes a scroll by the app to a row below others
    /// that it has only estimated (iOS 26.5 simulator, 2026-12-28). Until then, that scroll stops at the
    /// end of the content, as if the reader followed it. If the offset is above the new end, the
    /// reader does not follow it. A reader who was at the end before does, because the app can add a
    /// row below them while one above grows.
    ///
    /// A table view moves its offset first too, when rows above the reader take new heights and when
    /// it scrolls to a row below others that it has only estimated. Whether the reader is at its end
    /// shows only at the new size, so the place looks again there. At a new width it waits for
    /// ``takeNewWidth(of:)`` instead, because the rows have still to take their heights.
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
        lookForPlaceInRow(of: scrollView)
        guard !isPrior else {
            if leavesEndToHost, followsEnd {
                noteEnd(of: scrollView)
            }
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
        guard !returnToPlaceInRow(of: scrollView) else {
            anchorBeforeMove = nil
            recognizedGrowth = 0
            return
        }
        if scrollView is UITableView, !followsEnd, !takesNextChange,
            scrollView.contentOffset.y == offset, !isAtOtherWidth(than: scrollView)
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
        let earlier = isAtOtherWidth(than: scrollView) ? nil : anchorBeforeMove
        anchorBeforeMove = nil
        guard !returnToPlaceInRow(of: scrollView, before: earlier) else {
            recognizedGrowth = 0
            return
        }
        if let earlier, let list = scrollView as? UICollectionView {
            let top =
                list.contentOffset.y - recognizedGrowth - earlier.distance
                + list.adjustedContentInset.top
            let growth = list.contentSize.height - heightBeforeResize - recognizedGrowth
            let growthBelow = Self.changedRows(in: list)
                .reduce(0) { $0 + ($1.cell.frame.minY > top ? $1.growth : 0) }
            let isAtEnd = list.contentOffset.y >= Self.end(of: list, growth: 0) - 1
            let isMoveForRows = abs(earlier.distance - growth + growthBelow) < 1
            let isScrollOfApp = earlier.takesNextChange && earlier.distance > 1 && !isMoveForRows
            if isMoveForRows
                || (earlier.followsEnd || earlier.takesNextChange) && isAtEnd && !isScrollOfApp
            {
                offset = earlier.offset + earlier.distance
                followsEnd = earlier.followsEnd
                takesNextChange = earlier.takesNextChange
                viewWithText = earlier.viewWithText
                isTextBelowBar = earlier.isTextBelowBar
                viewWithText?.layout?.anchor = earlier.anchor
                rowCount = earlier.rowCount
                followedRow = earlier.followedRow
            } else if isScrollOfApp && isAtEnd {
                if takesNextChange {
                    take(from: list)
                    followsEnd = followsEnd || isPastEnd(of: list)
                    waitForEndOfScroll()
                }
            } else if earlier.wentPastEnd, isScrollToEndUnfinished {
                take(from: list)
            }
        }
        recognizedGrowth = 0
        if leavesEndToHost, followsEnd {
            lastEnd = min(lastEnd, scrollView.contentOffset.y)
        }
        let growth = scrollView.contentSize.height - heightBeforeResize
        if growth != 0 {
            isScrollToEndUnfinished =
                isScrollToEndUnfinished && scrollView.contentOffset.y >= end - 1
            if scrollsAfterContentGrows || isSettlingAtNewWidth || keepsEndAtNewWidth {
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
    /// scroll to that end builds the row, the content shrinks at once, and the row leaves the
    /// screen again. The stack then goes back to its estimate, so it would never settle (iOS 27.2
    /// simulator, 2026-12-24). The views therefore leave content that shrinks right after they
    /// scrolled to its end alone until a document changes.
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
    /// The app can add a row in the same moment as the text of a document, and the views learn of
    /// the text only after the content has changed its height. So whether they follow the end is
    /// known only once the main actor has finished. UIKit also does not report every move of the
    /// offset, so the place takes the offset as seen once the row turns out to be in place.
    private func returnToEndAfterLayout(of table: UITableView) {
        guard pendingLayout == nil, followsEnd, !isTouched(table), !table.isDecelerating else {
            return
        }
        pendingLayout = PendingLayout(firstCells: [FirstCell(of: table)])
        Task { [weak table] in
            let isUnmoved = table.map { layoutRows(of: $0) } ?? false
            pendingLayout = nil
            guard let table, isUnmoved else {
                return
            }
            followsEnd = true
            observedOffset = table.contentOffset.y
            let hasSelection = views.allObjects.contains { $0.hasSelection(in: table) }
            scroll(table, by: 0, hasSelection: hasSelection)
            isPerformingLayoutAfterScroll = true
            table.layoutIfNeeded()
            isPerformingLayoutAfterScroll = false
        }
    }

    /// Lays out the rows of a table view whose content changed its height, and returns whether the
    /// views follow its end and neither the reader nor the app has scrolled it since.
    ///
    /// UIKit can undo a scroll by the app in this layout pass, which puts the first visible row back
    /// in its place. The offset has then changed since the row was out of place. If UIKit has moved
    /// the rows instead, the offset is still the same.
    ///
    /// The table view also lays out its rows if a document has started over meanwhile, because the
    /// next change of a document then takes the place from the offset that this pass leaves.
    private func layoutRows(of table: UITableView) -> Bool {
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
    /// if the change were above the reader. In a long document, the change can lie below them. The
    /// views know where it lies, so they return to the reader's place and scroll by the distance
    /// that the text there moved.
    ///
    /// A view can scroll for its new height before its row takes it. That can move a row off the
    /// screen or bring another one there, so UIKit does not always count every row that begins above
    /// the reader (iOS 26.5 simulator, 2026-12-25). Any of these rows that follow each other and whose
    /// growth adds up to the distance therefore count. The layout already has the new height of such a
    /// row. If it still has the old one, the app has scrolled.
    ///
    /// The app can change other content of a row in the same moment, such as a status line that goes
    /// away as the text grows. The growth of the documents then does not add up to the distance, but
    /// that of the rows does.
    ///
    /// The move can bring another row on screen, which then takes a new height too. The place
    /// therefore moves with the first text that the reader sees from here on. That text has not moved
    /// yet, although views above it can already have scrolled for their growth.
    ///
    /// The place stays an offset if only the row of that text got taller, as the row of a streaming
    /// document does. Its cell first centers the taller document. A place that moved with the text
    /// would go up by half of the growth and back, which can bring the row above on screen for a
    /// moment.
    ///
    /// Every view reports each move. After the first report the offset has not moved any more, so
    /// the other reports return `true` and change nothing.
    private func movedWithRowHeights(_ scrollView: UIScrollView) -> Bool {
        guard let list = scrollView as? UICollectionView, let observedOffset else {
            return false
        }
        let distance = scrollView.contentOffset.y - observedOffset
        guard distance != 0 else {
            return true
        }
        if viewWithText != nil, movedBackFromEarlyEnd(by: distance) {
            noteMove(from: observedOffset, in: scrollView)
            viewWithText?.returnToScrollAnchor()
            return true
        }
        let top = observedOffset + scrollView.adjustedContentInset.top
        lazy var resizedRows = Self.changedRows(in: list)
        let changed = views.allObjects
            .compactMap { view -> (view: MarkdownSurfaceView, rowTop: CGFloat)? in
                guard let cell = view.enclosingCell, cell.frame.minY <= top,
                    view.growthBeforeCell != 0, resizedRows.contains(where: { $0.cell === cell })
                else {
                    return nil
                }
                return (view, cell.frame.minY)
            }
            .sorted { $0.rowTop < $1.rowTop }
            .map(\.view)
        guard let resized = Self.views(in: changed, thatGrewBy: distance) else {
            return movedWithRows(resizedRows, from: top, by: distance, in: list)
        }
        let growth = resized.reduce(0) { $0 + $1.growthBeforeCell }
        awaitsContentSize = true
        recognizedGrowth += growth
        noteMove(from: observedOffset, in: scrollView)
        if !followsEnd, viewWithText == nil, let view = firstViewWithVisibleText(in: scrollView),
            distance < 0 || resized.contains(where: { $0.enclosingCell !== view.enclosingCell })
        {
            startMovingWithText(of: view, in: scrollView)
        }
        for view in resized {
            view.returnToScrollAnchor()
        }
        return true
    }

    /// Notes the distance if a collection view that takes a new width has moved its offset up to the
    /// end of the content.
    private func noteMoveToEarlyEnd(in scrollView: UIScrollView) {
        guard scrollView is UICollectionView, isAtOtherWidth(than: scrollView), let observedOffset,
            observedOffset > scrollView.contentOffset.y,
            abs(scrollView.contentOffset.y - Self.end(of: scrollView, growth: 0)) < 1
        else {
            return
        }
        distanceMovedToEarlyEnd = observedOffset - scrollView.contentOffset.y
    }

    /// Returns whether a move of the offset undoes the one of ``distanceMovedToEarlyEnd``.
    private func movedBackFromEarlyEnd(by distance: CGFloat) -> Bool {
        guard isSettlingAtNewWidth, distanceMovedToEarlyEnd > 0,
            abs(distance - distanceMovedToEarlyEnd) < 1
        else {
            return false
        }
        distanceMovedToEarlyEnd = 0
        return true
    }

    /// Returns whether a move of the offset is the growth of rows that begin above the reader.
    ///
    /// UIKit counts the rows from the first one on screen down to the offset at which it began its
    /// pass. A view can have moved the offset since, so the move can end at any row above the reader
    /// (iOS 27.2 simulator, 2026-12-27).
    private static func isGrowth(
        _ distance: CGFloat,
        ofRowsAbove top: CGFloat,
        among resizedRows: [(cell: UICollectionViewCell, growth: CGFloat)]
    ) -> Bool {
        var growth: CGFloat = 0
        return resizedRows.prefix { $0.cell.frame.minY <= top }.contains { row in
            growth += row.growth
            return abs(growth - distance) < 1
        }
    }

    /// Returns whether a collection view moved its offset by the growth of rows above the reader, and
    /// puts the text at the reader's place or the end back if so.
    ///
    /// The layout knows the new height of every row. The views know only the documents that they
    /// show, and at a new width a view can already show the document of another row. If the place does
    /// not move with a text yet, it does so from here on, because an offset does not tell how much of
    /// the growth lies above the reader. A ``placeInRow`` tells it by itself.
    ///
    /// The views return to the end only while they follow other content too. If the reader has opened
    /// a section with a tap, the list stays where UIKit leaves it.
    private func movedWithRows(
        _ resizedRows: [(cell: UICollectionViewCell, growth: CGFloat)],
        from top: CGFloat,
        by distance: CGFloat,
        in list: UICollectionView
    ) -> Bool {
        let canMoveWithText =
            placeInRow == nil && !takesNextChange && !isTouched(list) && !list.isDecelerating
        guard let observedOffset, viewWithText != nil || canMoveWithText,
            Self.isGrowth(distance, ofRowsAbove: top, among: resizedRows)
        else {
            return false
        }
        startMovingWithVisibleText(in: list)
        guard viewWithText != nil || followsEnd && followsOtherContent else {
            return false
        }
        awaitsContentSize = true
        recognizedGrowth += distance
        noteMove(from: observedOffset, in: list)
        if let viewWithText {
            viewWithText.returnToScrollAnchor()
            followRowOffScreen(in: list)
        } else {
            returnToEnd()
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
    private func noteMove(from offset: CGFloat, in scrollView: UIScrollView) {
        if offsetBeforeMove == nil {
            Task { [weak self, weak scrollView] in
                self?.earlierRowCount = scrollView.map(Self.rowCount)
                self?.offsetBeforeMove = nil
                self?.heightAtUndoneMove = nil
                self?.offsetOfUndoneMove = nil
                self?.rowCountAtUndoneMove = nil
            }
        }
        offsetBeforeMove = offset
    }

    /// Returns whether a list or a table view has put its offset back to where it was before the last
    /// move, although the reader follows the end and has no finger on it.
    ///
    /// If so, the views scroll to the end again. Both kinds do it while their rows take a new width, for
    /// example when the phone turns back (iOS 27.2 simulator, 2026-12-24).
    ///
    /// A SwiftUI `List` undoes its own move for the new height of a row before the cell takes that
    /// height, and UIKit reports it (iOS 26.5 and 27.2 simulators, 2026-12-26). An app that scrolls
    /// back by the growth of a document does so once the cell has its height, so that counts as a
    /// scroll. A second move back at the same height of the content counts as one too. If the app adds
    /// or removes rows with an animation, UIKit also takes a scroll of the views back once for each
    /// update while it sets the animation up, although the cells have their heights. It can also make
    /// its own move again there after it took it back (iOS 26.5 and 27.2 simulators, 2026-12-30). A list
    /// that holds its offset goes back more often than that, and its offset then stays.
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
            ? !isReported || isPerformingLayoutAfterScroll
            : isReported && scrollView is UICollectionView
        guard canMoveBack, followsEnd, !isTouched(scrollView), !scrollView.isDecelerating else {
            return false
        }
        let isAnimatingRows = isAnimatingChangedRows(in: scrollView)
        if isAnimatingRows, scrollView.contentOffset.y == offsetOfUndoneMove {
            offsetOfUndoneMove = nil
            returnToEnd()
            return true
        }
        let rowCount = Self.rowCount(of: scrollView)
        let isForRows = isAnimatingRows && rowCount != rowCountAtUndoneMove
        guard scrollView.contentOffset.y == offsetBeforeMove else {
            return false
        }
        guard
            scrollView is UITableView || hasGrowthBeforeRow || hasChangedRows(in: scrollView)
                || isForRows
        else {
            return false
        }
        if scrollView.contentSize.height != heightAtUndoneMove || isForRows {
            if isForRows {
                rowCountAtUndoneMove = rowCount
            }
            heightAtUndoneMove = scrollView.contentSize.height
            offsetOfUndoneMove = observedOffset
            returnToEnd()
        } else if isReported {
            return scrollView.contentOffset.y == observedOffset
        }
        if !isReported {
            scrollsAfterContentGrows = true
        }
        return true
    }

    /// Updates the place for a change of a document, before the host gives the views their new
    /// heights.
    ///
    /// While a table view takes a new width, it gives cells to other rows, and their views start
    /// over with the documents of those rows. That is no change to the conversation, so it leaves
    /// the place to ``takeNewWidth(of:)``.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - startsOver: Whether the document that holds the place starts over, which leaves the
    ///     reader no place in it. The scroll after this change starts from the current offset and
    ///     does not follow the end, and the next change takes the place from the scroll view.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    ///   - isUpdate: Whether the document got more text or ended, as ``DocumentLayout/updateCount``
    ///     counts it.
    ///   - waitsForRow: Whether a collection view still prepares the document's cell for a row. The list
    ///     has only estimated its rows then. If all of them seem to fit on the screen, a new place
    ///     therefore waits for a later change.
    func changeDidArrive(
        in scrollView: UIScrollView,
        startsOver: Bool,
        hasSelection: Bool,
        isUpdate: Bool,
        waitsForRow: Bool
    ) {
        let current = scrollView.contentOffset.y
        followsOtherContent = followsOtherContent || isUpdate
        if isSettlingAtNewWidth || isAtOtherWidth(than: scrollView) {
            takeUnobservedScroll(in: scrollView)
        } else if startsOver {
            offset = current
            followsEnd = false
            pendingLayout = nil
            anchorBeforeMove = nil
            takesNextChange = true
        } else if takesNextChange, waitsForRow, Self.showsWholeContent(scrollView) {
            offset = current
        } else if takesNextChange {
            take(from: scrollView)
            followsEnd = followsEnd || isPastEnd(of: scrollView)
        } else {
            takeUnobservedScroll(in: scrollView)
        }
        followsEnd = followsEnd && !hasSelection
        observedOffset = current
        if leavesEndToHost, followsEnd {
            noteEnd(of: scrollView)
        }
    }

    /// Raises ``lastEnd`` to an offset at the end where the host has left the scroll view for a tenth of a
    /// second.
    private func noteEnd(of scrollView: UIScrollView) {
        let end = Self.end(of: scrollView, growth: 0)
        let current = min(scrollView.contentOffset.y, end)
        guard current >= end - 1 else {
            earlierEnd = nil
            return
        }
        let now = CACurrentMediaTime()
        if let earlierEnd {
            guard now - earlierEnd.time > 0.1 else {
                return
            }
            lastEnd = max(lastEnd, min(earlierEnd.offset, current))
        }
        earlierEnd = (current, now)
    }

    /// Returns whether the Markdown views set the offset of the scroll view after their changes.
    ///
    /// A table view moves its own offset as the estimated heights of its rows become exact, so the
    /// views move it only for a reader who follows the end and has no finger on it. If the host scrolls
    /// to the end, that reader is the one for whom the views do not move a scroll view.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    /// - Returns: `true` for every scroll view that is not a table view, unless the host moves it.
    func movesOffset(of scrollView: UIScrollView, hasSelection: Bool) -> Bool {
        let movesToEnd = followsEnd && !hasSelection && !isTouched(scrollView)
        guard !(scrollView is UITableView) else {
            return movesToEnd
        }
        return !(leavesEndToHost && movesToEnd) || keepsEndAtNewWidth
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
    ///   place moved by `shift`, which stops at the top and at the end of the content and where the
    ///   row with the text of the place would leave the screen. It stops nowhere if the reader drags
    ///   the scroll view or it decelerates.
    func target(
        in scrollView: UIScrollView,
        shift: CGFloat,
        growth: CGFloat,
        hasSelection: Bool
    ) -> CGFloat {
        let end = Self.end(of: scrollView, growth: growth)
        if returnsToEnd(of: scrollView, hasSelection: hasSelection) {
            return scrollView.isDecelerating ? end + max(0, offset - lastEnd) : end
        }
        if scrollView.isTracking || scrollView.isDecelerating {
            return offset + shift
        }
        let offset = offsetWithRowOnScreen(in: scrollView, closestTo: offset + shift)
        return max(-scrollView.adjustedContentInset.top, min(offset, end))
    }

    /// Returns whether the content and the row with the text of the place are tall enough to show the place
    /// at the top after it moved by a distance.
    func reachesPlace(in scrollView: UIScrollView, shift: CGFloat) -> Bool {
        let place = offset + shift
        return place <= Self.end(of: scrollView, growth: 0)
            && offsetWithRowOnScreen(in: scrollView, closestTo: place) == place
    }

    /// Returns the content offset closest to another one at which the row with the text of the place is
    /// on screen, or every row on screen that still has to grow if the place is only an offset.
    ///
    /// A cell that has not taken its new height yet centers the taller view, so the text can be
    /// outside the row. If the views scrolled there, the collection view would hide the cell. The cell
    /// would then never take its height, and the views would scroll after it again and again. The rows
    /// below it would move up by the growth.
    private func offsetWithRowOnScreen(
        in scrollView: UIScrollView,
        closestTo offset: CGFloat
    ) -> CGFloat {
        guard let list = scrollView as? UICollectionView else {
            return offset
        }
        let movedViews =
            viewWithText.map { [$0] }
            ?? views.allObjects.filter {
                $0.growthBeforeCell != 0 && $0.enclosingCell?.frame.intersects(list.bounds) == true
            }
        var closest = offset
        for view in movedViews {
            guard let cell = view.enclosingCell as? UICollectionViewCell,
                let indexPath = list.indexPath(for: cell),
                let row = list.collectionViewLayout.layoutAttributesForItem(at: indexPath)?.frame
            else {
                continue
            }
            closest = max(row.minY - list.bounds.height + 1, min(closest, row.maxY - 1))
        }
        return closest
    }

    /// Returns whether the next scroll of the views goes to the end of the content.
    ///
    /// A reader who follows the end can be above it, because the content grew under their finger. The
    /// place then moves with the text until the scroll view is at rest.
    ///
    /// - Parameters:
    ///   - scrollView: The scroll view.
    ///   - hasSelection: Whether the reader has selected text, which ends following the end.
    /// - Returns: `false` while a finger is on the scroll view.
    func returnsToEnd(of scrollView: UIScrollView, hasSelection: Bool) -> Bool {
        followsEnd && !hasSelection && !isTouched(scrollView)
            && !(scrollView.isDecelerating && isAboveEndAfterTouch)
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
    /// UIKit rounds every offset to a pixel, so the method leaves an offset that is within half a pixel
    /// of its target. It allows a thousandth of a pixel more for the rounding error of the comparison.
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
        guard !returnToPlaceInRow(of: scrollView) else {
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
            largestOffsetOfReader += shift
        } else {
            offset = followsEnd ? target : offset + shift
            lastEnd = Self.end(of: scrollView, growth: 0)
            isAboveEndAfterTouch = false
        }
        isScrolling = true
        defer { isScrolling = false }
        endReturnOfUIKit(in: scrollView)
        let scale = max(1, scrollView.traitCollection.displayScale)
        guard abs(scrollView.contentOffset.y - target) * scale > 0.501,
            !followsEnd || !scrollView.isScrollAnimating || isAnimationOfUIKit == true
        else {
            return
        }
        noteMove(from: scrollView.contentOffset.y, in: scrollView)
        scrollView.contentOffset.y = target
        if let table = scrollView as? UITableView {
            pendingLayout?.firstCells.append(FirstCell(of: table))
        }
    }

    /// Stops the animation with which UIKit returns a list or a table view to its end, because UIKit adds
    /// the rest of it to every other move.
    private func endReturnOfUIKit(in scrollView: UIScrollView) {
        noteAnimation(of: scrollView)
        if scrollView.isListOrTable, isAnimationOfUIKit == true {
            scrollView.stopScrollingAndZooming()
            isAnimationOfUIKit = nil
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
    /// If the host scrolls to the end, it can be on its way there for many frames. A reader then
    /// leaves the end with any scroll up, and the host with one to above the last end.
    ///
    /// All checks allow for a point, because UIKit rounds the offset to whole pixels.
    private func take(from scrollView: UIScrollView) {
        offset = scrollView.contentOffset.y
        earlierRowCount = Self.rowCount(of: scrollView)
        viewAtEarlierWidth = nil
        placeInRow = nil
        let end = Self.end(of: scrollView, growth: 0)
        let isMovedByReader = isTouched(scrollView) || scrollView.isDecelerating
        largestOffsetOfReader = max(largestOffsetOfReader, offset)
        if offset >= end - 1, isMovedByReader || offset <= end + 1 {
            followsEnd = !Self.isTableViewAtTop(scrollView)
            lastEnd = end
            isAboveEndAfterTouch = false
        } else if isAboveEndAfterTouch {
            followsEnd =
                followsEnd && scrollView.isDecelerating && offset >= observedOffset ?? offset
        } else if leavesEndToHost {
            followsEnd =
                followsEnd && offset >= (isMovedByReader ? largestOffsetOfReader : lastEnd) - 1
        } else {
            followsEnd = followsEnd && isMovedByReader && offset >= lastEnd - 1
        }
        isScrollToEndUnfinished = false
        takesNextChange = false
        moveToNewEnd = nil
        viewWithText = nil
        anchorBeforeMove = nil
        offsetBeforeMove = nil
        noteSize(of: scrollView)
    }

    /// Notes that UIKit can still finish a scroll by the app, which it does in the next layout pass.
    ///
    /// That pass can run in the next frame, after its display links, so the note ends a frame later.
    private func waitForEndOfScroll() {
        isScrollToEndUnfinished = true
        scrollToEndCount += 1
        let count = scrollToEndCount
        NextFrame.main.schedule { [weak self] in
            NextFrame.main.schedule { [weak self] in
                guard let self, scrollToEndCount == count else {
                    return
                }
                isScrollToEndUnfinished = false
            }
        }
    }

    /// Takes the place from the scroll view if its offset moved without a notification, as it
    /// does when the app sets the bounds of the scroll view.
    ///
    /// Before the place has seen the scroll view, it only notes the offset, because the first
    /// change of a document sets the place.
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

extension MarkdownSurfaceView: IdleWork {
    var isWaiting: Bool {
        (hasWaitingBlocks || hasWaitingImages) && window != nil && layout != nil
    }

    /// Whether the nearest waiting block is on screen and no view on screen has taken a step in
    /// this turn.
    var isUrgent: Bool {
        guard isWaiting, !idleQueue.hasStepOnScreenInTurn else {
            return false
        }
        return nearestWaitingBlock()?.isOnScreen == true
    }

    /// Takes the next step for the view of the first waiting closed block in the order of
    /// ``order(of:visible:)``, or makes the view of the nearest waiting image when no block waits.
    ///
    /// A view takes one step in each turn. The queue makes the view, then measures it. If the
    /// document does not show the view yet, the queue next lays it out hidden at that height. The
    /// last step gives the document the height. A turn then pays for at most one of these costs of
    /// a new view, unless a layout pass in it also brings a view on screen up to date.
    ///
    /// The view takes no step while the views wait for the environment that
    /// ``setRendererEnvironment(_:)`` set last, so that no view is measured in the environment that it
    /// is about to lose.
    func doNextPiece() {
        guard !hasEnvironmentToShow else {
            return
        }
        guard let layout, let (block, isOnScreen) = nearestWaitingBlock() else {
            hasWaitingBlocks = false
            hasWaitingImages = makeNextImageHost()
            return
        }
        if isOnScreen, !showsView(of: block) {
            idleQueue.recordStepOnScreen()
        }
        guard let host = customHosts[block.id], host.serial == block.serial else {
            _ = self.host(for: block)
            if block.isShown {
                setNeedsLayout()
            }
            return
        }
        guard let height = block.heightAhead else {
            layout.setHeightAhead(host.height(at: block.frame.width), ofCustomBlock: block.id)
            return
        }
        let scale = max(1, traitCollection.displayScale)
        let size = CGSize(width: block.frame.width, height: Self.round(height, scale: scale))
        if !block.isShown, host.layoutSize != size {
            host.layoutIfNeeded(at: size)
            return
        }
        layout.setHeights([block.id: height])
    }
}

extension UIScrollView {
    /// Whether the scroll view is a collection view, as a SwiftUI `List` is, or a table view.
    fileprivate var isListOrTable: Bool {
        self is UICollectionView || self is UITableView
    }
}
