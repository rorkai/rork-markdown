import SwiftUI
package import UIKit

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
            rowHeightCheck = RowHeightCheck()
            shownResets = layout?.resets ?? 0
            shownUpdateCount = layout?.updateCount ?? 0
            touchedLink = nil
            touchedTask = nil
            showsNewDocument = true
            replacesDocumentInRow = oldValue != nil && isInRowOfList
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
    package var watchesScrollView = true

    /// The distance from the top edge of a scroll view that places the view itself to the text at the
    /// reader's place.
    package var placeInScrollView: CGFloat = 0

    /// How much the reader sees above the visible part of a scroll view that places the view itself,
    /// which is more than 0 while an animation moves the content.
    package var shownHeightAbove: CGFloat = 0 {
        didSet {
            if shownHeightAbove != oldValue {
                setNeedsLayout()
            }
        }
    }

    /// How much the reader sees below that part.
    package var shownHeightBelow: CGFloat = 0 {
        didSet {
            if shownHeightBelow != oldValue {
                setNeedsLayout()
            }
        }
    }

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
    var isUpdatingLayers = false

    /// Whether the row takes new heights without an animation, from a new width of a collection view
    /// until the row has the exact height for it.
    var takesHeightsAtOnce = false

    /// The layout that the layers show and the traits that resolved their colors, or `nil` before a
    /// layout pass shows the document.
    var presentation: Presentation?

    /// The height of the document after the latest layout pass, or `nil` before the first pass
    /// since the view came on screen or got another document.
    private(set) var heightAfterLatestPass: CGFloat?

    /// The check of the height of the view's row.
    var rowHeightCheck = RowHeightCheck()

    /// Whether the next frame runs ``checkRowHeight()``.
    var isRowHeightCheckScheduled = false

    /// The cell that a view measures to compare the height of its row or asks to measure itself, or
    /// `nil` at any other time.
    ///
    /// A cell can lay out its Markdown views meanwhile, for example at another width. The heights that
    /// the documents have in between start no check and no request. A view that keeps such a height
    /// starts a check in its next layout pass.
    static weak var measuredCell: UIView?

    /// The distance that the content at the anchor has moved since the view last called
    /// ``onAnchorShift``.
    private var unreportedAnchorShift: CGFloat = 0

    /// Whether the document changed since the view last reported its height, moved its selection
    /// and reported the distance that the content at the anchor moved.
    private var hasChangeToShow = false

    /// The layout that the layers of a view show.
    struct Presentation {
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

    /// The address of the link under the finger that touched the view last or close beside it, or
    /// `nil` when there was none.
    ///
    /// The text can move until the finger lifts, and another link can then lie under it.
    var touchedLink: String?

    /// Whether the finger that touched the view last landed beside the ``touchedLink``, not on it.
    var isBesideLink = false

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

    /// When the content that the document gained fades in.
    let fades = CoreFades()

    /// The changes and the resets of the document that ``fades`` knows, or `nil` before the view shows
    /// the document.
    ///
    /// The core counts the resets of its own document. A layout that starts over with another one
    /// counts that too.
    var fadesVersion: (revision: UInt64, resets: UInt64)?

    var fadeEndTimer: Timer?

    /// The selected text, from its start to its end.
    var selection: (start: DocumentTextPosition, end: DocumentTextPosition)? {
        didSet {
            holdSelectedTexts()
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
    package var isInTextInteraction = false

    /// Whether the view updates the handles of the selection at the next frame.
    var waitsToUpdateHandles = false

    /// What the core keeps for the selection, or `nil` without a selection and without a gesture that
    /// selects text.
    var selectedTexts: SelectedTexts?

    /// The part of the view that ``highlightedRects`` cover, or `.null` before there are any.
    ///
    /// The view highlights only the text near its visible part, so a long selection costs as much as
    /// that part each time the text grows. A scroll that shows more than this part has the view find
    /// the rectangles again.
    var selectionArea = CGRect.null

    /// The view whose text the reader has selected, if any.
    ///
    /// Only the first responder holds a selection, so there is at most one.
    static weak var selectingView: MarkdownSurfaceView?

    /// The object that UIKit tells when the selection changes.
    package weak var inputDelegate: (any UITextInputDelegate)?

    /// Finds words, sentences and paragraphs in the text for the selection gestures, which take a
    /// formula as one word.
    package private(set) lazy var tokenizer: any UITextInputTokenizer =
        SurfaceTokenizer(surface: self)

    var textInteraction: UITextInteraction?
    var textTouch: TextTouch?
    var waitsToAddTextInteraction = false

    /// The distance that the changes since the view last scrolled moved the text at the anchor,
    /// or `nil` if no change waits for a scroll.
    var pendingShift: CGFloat?

    /// The height of the scroll view's content before the latest change of the document, or `nil` if the
    /// view had no layout pass with its document before that change.
    ///
    /// The view of a new row takes its first height then, which is no growth of a document. A later change
    /// does not always replace ``anchorBeforeGrowth``, because the row can have its height before the view.
    var contentHeightBeforeChange: CGFloat?

    /// Where the view was before a document in its cell got a height that the cell has not taken
    /// yet, or `nil` before a document has changed in a cell.
    var anchorBeforeGrowth: AnchorBeforeGrowth?

    /// Where the view was when it last set the anchor of its document, or `nil` if it has not set it
    /// or is in no cell of a collection view.
    ///
    /// The view keeps it up to date while the place moves with its text, although the anchor then stays.
    var positionAtAnchor: PositionInCell?

    /// The reader's place in the enclosing scroll view, or `nil` while
    /// ``keepsVisibleContentInPlace`` is off.
    ///
    /// The views in one scroll view that have it on share the place. It ends with the last of
    /// them, so a view that turns it on again never scrolls to where the reader was before.
    var scrollAnchor: ScrollAnchor?

    /// The document's ``DocumentLayout/resets`` when the view last saw a change of it.
    private var shownResets: UInt64 = 0

    /// The document's ``DocumentLayout/updateCount`` when the view last saw a change of it.
    private var shownUpdateCount: UInt64 = 0

    /// Whether the views in the scroll view have not learned of the document yet, because it had no change
    /// there since the view got it.
    private var showsNewDocument = false

    /// Whether the view got its document in place of another one while its cell showed a row of a
    /// collection view.
    private var replacesDocumentInRow = false

    /// Opens links and runs the action of tasks.
    private let tap = UITapGestureRecognizer()

    /// The menu of links, or `nil` until a touch or a click lands on a link.
    private var linkMenu: LinkMenu?

    var tiles: [TileKey: TileLayer] = [:]
    var reusableTiles: [TileLayer] = []

    /// Holds the block backgrounds below every tile.
    let backgroundContainer = CALayer()

    /// The highlight of the selected text outside of cards.
    let highlight = SelectionHighlight()

    /// The color of the highlight that a scroll view gives the documents that it shows, or `nil` for the
    /// one that UIKit gives this view.
    package var selectionHighlightColor: UIColor?

    /// The rectangles of the selected text near the visible part of the view.
    var highlightedRects: [DocumentSelectionRect] = []

    /// Holds the cards, below the views that show the selection.
    let cardContainer = PassthroughView()

    /// The cards near the visible area, by their ids.
    ///
    /// ``CardPool`` gives the rule that decides who owns a card that the view no longer shows.
    var cardViews: [CardID: CardView] = [:]

    /// The hidden card that the view keeps for its next block, as ``CardPool`` describes.
    var spareCard: CardView?

    /// Whether the view builds cards at the next frame for the first screen that a job lays out.
    var preparesCards = false

    /// How far in points the reader scrolled each card sideways, as its
    /// ``CardView/contentOffset``, by the ids of the cards.
    ///
    /// A card keeps its offset while it leaves the visible area and comes back. The offsets of
    /// blocks and parts of formulas that no longer have a card stay until the view shows another
    /// document or the document resets. A card that ``PlacedCard/lacksLines`` leaves its offset as
    /// it is, because its content can be too narrow for it.
    package var cardOffsets: [CardID: CGFloat] = [:]

    /// The columns that each table had when the view last showed it, at its offset in
    /// ``cardOffsets``.
    var shownColumns: [CardID: ShownColumns] = [:]

    /// The waits that end the check marks of copy buttons, by the ids of their blocks.
    var copyConfirmations: [UInt64: Task<Void, Never>] = [:]

    /// The document's ``DocumentLayout/resets`` when the view last dropped the state of its cards.
    var cardResets: UInt64 = 0

    /// The views of the code blocks near the visible area that renderers of the app draw, by the
    /// ids of their blocks.
    var customHosts: [UInt64: CustomBlockHost] = [:]

    /// The views of the images near the visible area that a renderer of the app draws, by the
    /// ``PlacedImage/id`` of the images.
    var imageHosts: [UInt32: ImageHost] = [:]

    /// The environment that the SwiftUI views of renderers read.
    ///
    /// If it is `nil`, the views read only what their hosting controllers get from traits.
    var rendererEnvironment: EnvironmentValues?

    /// Whether ``rendererEnvironment`` changed since the views of renderers that exist got it.
    var hasEnvironmentToShow = false

    /// The queue that draws the tiles near the visible area and makes and measures the views of
    /// renderers there, in the main thread's spare time.
    package var idleQueue = IdleQueue.main

    /// Whether the view of a closed block near the visible area waits to be made or measured.
    ///
    /// Until it is measured, the document shows the built-in block, or the view keeps its height.
    var hasWaitingBlocks = false

    /// Whether the view of an image near the visible area waits to be made.
    var hasWaitingImages = false

    /// The images that the reader sees without a view since an earlier layout pass, by their
    /// ``PlacedImage/id``, whose views wait for the ``idleQueue``.
    var imagesPutOff: Set<UInt32> = []

    /// How many images the reader saw in the latest layout pass, with or without a view.
    var imagesInSight = 0

    /// Whether an image has no view because the other surfaces leave no room in the ``ImageViewLimit``.
    var waitsForImageRoom = false

    /// How long in seconds measuring live views may take in one layout pass once one of them is
    /// measured.
    ///
    /// The views that wait keep their height until a later pass.
    static let measurementBudget = 0.004

    /// How long a main run loop turn may have run for a layout pass to make another view of a
    /// closed block on screen that shows no built-in text.
    ///
    /// The time keeps the turn within a frame at 120 Hz. A view that does not fit shows a
    /// placeholder until a later turn.
    static let viewsOnScreenLimit = 0.005

    /// The boxes that stand in for views of blocks on screen that show no built-in text, until the
    /// views are made, by the ids of their blocks.
    var placeholders: [UInt64: BackgroundLayer] = [:]

    /// The clock that times how long a copy button shows its check mark.
    package var copyConfirmationClock: any Clock<Duration> = ContinuousClock()

    /// The background layers by the ids of their blocks.
    var backgrounds: [PlacedBackground.ID: BackgroundLayer] = [:]
    weak var scrollView: UIScrollView?
    var cachedElements: [Any]?

    /// What VoiceOver reads for the fragments outside tables.
    var accessibilityByFragment: [LayoutFragmentID: FragmentAccessibility] = [:]

    /// The first words of a document with tasks, or `nil` for a document without tasks.
    var taskWords: FragmentAccessibility.Words? {
        didSet {
            if taskWords?.serials != oldValue?.serials {
                taskLanguage = nil
            }
        }
    }

    /// The language of ``taskWords`` once VoiceOver has read a task.
    var taskLanguage: FormulaAccessibility.Language?

    /// The VoiceOver elements of the row at the top of each code block, by the cards of the blocks.
    var codeHeaders:
        [CardID: (language: CardContentAccessibilityElement, button: CopyCodeAccessibilityElement)] =
            [:]

    /// The VoiceOver containers of the tables, by the cards of the tables.
    var tableElements: [CardID: TableAccessibilityElement] = [:] {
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
    var offsetObservation: NSKeyValueObservation?

    /// Observes the enclosing scroll view's content size, so that the reader's place ignores the
    /// moves of the offset that UIKit makes while the content size changes.
    ///
    /// UIKit moves the offset inside the content size setter, between the notifications before
    /// and after the change (2026-12-20). UIKit changes a scroll view's content size only on the
    /// main thread, so the observer runs on the main actor.
    var contentSizeObservation: NSKeyValueObservation?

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
    var hiddenLayerObservation: NSKeyValueObservation?

    /// The top of the visible area, in the view's coordinates, that the document's anchor stands for
    /// while the view rests.
    var visibleTopAtRest: CGFloat = 0

    /// The visible part of the view in its latest layout pass, or `nil` before the first pass since
    /// the view changed windows.
    var latestPassArea: CGRect?

    /// The visible part of the view from before an animation that resizes the scroll view, or `nil`
    /// once a layout pass has run after the animation.
    var areaBeforeResize: CGRect?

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

    /// The height that the view asks its host for, which is ``heightForHost(_:scale:)`` of the document's.
    ///
    /// A document without a width counts as one without a height.
    package override var intrinsicContentSize: CGSize {
        let sizeOfLayout = layout.map { CGSize(width: $0.width, height: $0.height) }
        let size = sizeOfLayout ?? sizeWithoutDocument ?? .zero
        let height = heightForHost(
            size.width > 0 ? size.height : 0,
            scale: traitCollection.displayScale
        )
        return CGSize(width: UIView.noIntrinsicMetric, height: height)
    }

    /// Returns a height rounded up to whole pixels, and at least one pixel in a cell.
    ///
    /// UIKit takes the cell away from a row of a collection view that has no height, up to half a second
    /// later. No view would then tell the collection view the height of a text that comes after that, and the
    /// row would stay empty. A table view gives a cell that needs no height another one, such as the height
    /// that it had (iOS 27.2 simulator, 2026-12-31).
    func heightForHost(_ height: CGFloat, scale: CGFloat) -> CGFloat {
        let fewestPixels: CGFloat = enclosingCell == nil ? 0 : 1
        let scale = max(1, scale)
        return max(fewestPixels, (height * scale).rounded(.up)) / scale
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
            isInTextInteraction = false
            textTouch?.viewDidLeaveWindow()
            idleQueue.imageViewLimit.giveRoom()
        } else {
            takeDocument()
            setParentOfHostingControllers(pageController)
            heightAfterLatestPass = nil
            rowHeightCheck = RowHeightCheck()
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
        askForHeightInCell()
        setNeedsLayout()
        addTextInteractionAtNextFrame()
    }

    /// Tells the host about the pixel that ``heightForHost(_:scale:)`` adds in a cell to a document without a
    /// height.
    ///
    /// SwiftUI can measure the view before it is in the cell, and would then keep the height of 0.
    private func askForHeightInCell() {
        if window != nil, enclosingCell != nil, layout.map({ $0.height == 0 }) ?? true {
            invalidateIntrinsicContentSize()
        }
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
        layout?.takePictureSizes()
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
                rowHeightCheck.isPending = true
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
        if let scrollView {
            scrollAnchor?.noteRowsAtEndAgain(of: scrollView)
        }
        restIfHidden()
    }

    /// Returns whether a gesture can begin where it is.
    ///
    /// A tap begins only where the finger landed on a link or on the box of a task that reacts, so
    /// taps elsewhere reach the views below.
    ///
    /// UIKit also asks the view about the recognizers of its ancestors, such as the pan of an
    /// enclosing scroll view, and those begin as they would without the view.
    package override func gestureRecognizerShouldBegin(
        _ gestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        if gestureRecognizer === tap {
            return touchedTask != nil || touchedLink != nil
        }
        return super.gestureRecognizerShouldBegin(gestureRecognizer)
    }

    /// Returns whether the view takes a touch at a point, which can lie beside the view where the
    /// touch area of a task's box reaches past its edge.
    package override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        shows(point)
            && (super.point(inside: point, with: event)
                || (bounds.minY..<bounds.maxY).contains(point.y)
                    && reactingTaskBox(at: point) != nil)
    }

    /// Returns the view for a touch, adds the menu of links for the first touch or click that lands
    /// on one, and leaves a right click on a link to that menu.
    ///
    /// UIKit collects the gesture recognizers of a touch after it finds the view, so the menu
    /// already opens for that touch.
    package override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let view = super.hitTest(point, with: event)
        if linkMenu == nil, view != nil, link(at: point) != nil {
            linkMenu = LinkMenu(on: self)
        }
        if let linkMenu, event?.isSecondaryClick == true, view != nil, shownLink(at: point) != nil {
            linkMenu.takeClick()
        }
        if let view, view !== self, selection == nil, event?.type == .touches {
            keepTextInteractionOutOfTouch()
        }
        return view
    }

    /// The scroll view that gets the touches on the text in place of this one, or `nil` if this one
    /// does.
    ///
    /// The tap on links and boxes and the gestures that scroll the content of cards then belong to that
    /// view.
    package weak var touchView: (any DocumentScrollView)? {
        didSet {
            guard touchView !== oldValue else {
                return
            }
            (touchView ?? self).addGestureRecognizer(tap)
            for card in cardViews.values {
                addGestures(of: card)
            }
        }
    }

    /// Called after the content of a card scrolls sideways, which moves the selected text there.
    package var onCardScroll: (() -> Void)?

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
        let replacesText =
            resets != shownResets && layout?.anchorOwner === self
            && layout?.lastResetRemovedTextAtAnchor == true
        let startsOver = startsOver || replacesText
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
            let showsOpenDocument = showsNewDocument && layout?.isComplete == false
            scrollAnchor.changeDidArrive(
                in: scrollView,
                startsOver: startsOver && !scrollAnchor.movesWithTextOfOtherView(than: self),
                hasSelection: hasSelection(in: scrollView),
                document: layout,
                isUpdate: isUpdate,
                replacesText: replacesText,
                showsOpenDocument: showsOpenDocument,
                replacesDocumentInRow: replacesDocumentInRow
            )
            showsNewDocument = false
            if startsOver
                || isUpdate && layout?.isComplete == false
                    && !scrollAnchor.staysWithGrowingText(in: scrollView)
            {
                scrollAnchor.stopMovingWithText(of: self)
            }
            contentHeightBeforeChange =
                heightAfterLatestPass == nil ? nil : scrollView.contentSize.height
            if let cell = enclosingCell {
                scrollAnchor.noteAnchorsBeforeGrowth(in: cell)
            }
            let hasNewContent = isUpdate || startsOver || showsOpenDocument || !hasDocumentHeight
            if hasNewContent || anchorShift != 0 || scrollView.isListOrTable {
                pendingShift = (pendingShift ?? 0) + (isInCellWithoutRow ? 0 : anchorShift)
            }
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
    func latestVisibleRect(of layout: DocumentLayout) -> CGRect {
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

    /// The cards near the visible area.
    package var cards: [CardView] {
        Array(cardViews.values)
    }

    /// Reports what a change of the layout moved.
    ///
    /// That covers the height, the selection that UIKit draws and the distance that the content
    /// at the anchor moved.
    func showLatestLayout() {
        guard hasChangeToShow else {
            return
        }
        hasChangeToShow = false
        let shift = unreportedAnchorShift
        unreportedAnchorShift = 0
        giveRowItsHeightAtOnce()
        invalidateIntrinsicContentSize()
        if selection != nil {
            updateSelectionDisplay()
        }
        if shift != 0 {
            onAnchorShift?(shift)
        }
    }

    /// Returns the visible part of the view, or the whole view when no scroll view encloses it.
    func visibleRect() -> CGRect {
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
    func shownRect() -> CGRect {
        includingAreaBeforeResize(visibleRect())
    }

    /// Returns a visible part of the view with what the reader still sees around it, as
    /// ``shownRect()`` describes.
    func includingAreaBeforeResize(_ visible: CGRect) -> CGRect {
        guard watchesScrollView else {
            var shown = visible
            shown.origin.y -= shownHeightAbove
            shown.size.height += shownHeightAbove + shownHeightBelow
            return shown
        }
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

    /// The view controller that holds this view, or `nil` if none can be a parent.
    ///
    /// A navigation, tab bar or split view controller shows each child as a page, so a view that sits
    /// directly in one, such as a title in a navigation bar, has no parent to offer.
    var pageController: UIViewController? {
        let nearest = nearestController
        if nearest is UINavigationController || nearest is UITabBarController
            || nearest is UISplitViewController
        {
            return nil
        }
        return nearest
    }

    /// Whether the view can become the first responder, which it can while the reader can select
    /// its text.
    package override var canBecomeFirstResponder: Bool {
        allowsTextSelection
    }

    /// Whether the view is the first responder, or becomes it when the finger lifts that selects text.
    ///
    /// UIKit cancels the press on a view that refuses to be the first responder (iOS 26.5 and 27.2
    /// simulators, 2026-12-30).
    package override var isFirstResponder: Bool {
        super.isFirstResponder || textTouch?.waitsForFirstResponder == true
    }

    /// Stops being the first responder and ends the selection.
    package override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned {
            clearSelection()
        }
        return resigned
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
}
