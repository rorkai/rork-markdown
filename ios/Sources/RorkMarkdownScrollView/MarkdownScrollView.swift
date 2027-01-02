import OSLog
public import RorkMarkdown
package import SwiftUI
public import UIKit

/// A scroll view that shows documents and views of your app one below the other, with one selection over
/// all of them.
///
/// Use it where several documents belong together, such as the notes of a day or the steps of a guide.
/// People can select from the middle of one document to the middle of another and copy everything in
/// between, which a list with a view in each cell can't offer.
///
/// ```swift
/// let scrollView = MarkdownScrollView(frame: .zero)
/// scrollView.apply([
///     MarkdownScrollView.Section(id: "notes", items: [
///         .init(id: "milk", document: MarkdownDocument("- [ ] Milk")),
///         .init(id: "photo") { PhotoView() },
///     ])
/// ])
/// ```
///
/// Your app keeps each `MarkdownDocument` and changes the text there. The view follows the text by
/// itself, and ``apply(_:animatingDifferences:anchor:)`` tells it which items there are.
///
/// Someone who reads in the middle keeps their text while items above it come, go and grow. Someone at
/// the end sees what a text there gains until they scroll up or select text.
///
/// The view lays out only what is near the screen, also in a list of thousands of documents. It is a
/// `UIScrollView`, and its delegate, its insets, a refresh control and `keyboardDismissMode` work as in
/// any other. Don't add subviews for your content, because the view places only its items.
///
/// <doc:ShowingDocumentsInOneScrollView> has a complete example.
public final class MarkdownScrollView: UIScrollView {
    /// How many screens above and below the visible one documents keep their lines.
    private static let screensWithLines: CGFloat = 2

    /// The space between a text field with the focus and the edge that the view scrolls it to.
    private static let spaceBesideFocus: CGFloat = 8

    /// How many times a layout pass goes on to the item that the app scrolled to at most.
    ///
    /// Its place changes as the rows on the screen get their heights, and a pass can show only one more
    /// row if the rows are much higher than their estimates.
    private static let mostStepsToItem = 20

    /// The most views of the app that wait for another item.
    ///
    /// A view can refuse the configurations of all other items, and it would then wait for good.
    private static let maximumSpareContentViews = 16

    /// The fonts, colors, styles and renderers of the documents whose items have no configuration of
    /// their own.
    ///
    /// A new value lays these documents out again, also if only a color differs.
    public var configuration = MarkdownView.Configuration() {
        didSet {
            if !configuration.isSame(as: oldValue) {
                updateDocuments()
            }
        }
    }

    /// Whether the view starts at the end of its first items.
    ///
    /// Set it before the first call of ``apply(_:animatingDifferences:anchor:)``. The reader then follows
    /// the end. The default is `false`.
    public var opensAtEnd = false

    /// The queue that prepares the items near the screen, and what the documents do in idle time.
    package var idleQueue = IdleQueue.main

    /// Whether the reader can select and copy the text.
    ///
    /// One selection can go over several items. It includes a view of your app only if its item has a
    /// text. The default is `true`.
    public var isSelectable = true {
        didSet {
            guard isSelectable != oldValue else {
                return
            }
            for view in documentViews.values {
                view.touchView = isSelectable ? self : nil
            }
            if isSelectable {
                addTextInteraction()
            } else {
                removeTextInteraction()
            }
        }
    }

    /// Opens a link that the reader tapped, chose in the menu of the link or activated with VoiceOver.
    ///
    /// The closure gets the view, the address and the id of the item with the link. If it is `nil`, the
    /// window scene of the view opens the address in the app that the system chooses. The default is
    /// `nil`.
    public var linkHandler:
        ((_ view: MarkdownScrollView, _ url: URL, _ itemID: AnyHashable) -> Void)?

    /// Runs when the reader taps the box of a task, such as `- [ ] Milk`.
    ///
    /// The closure gets the view, the task and the id of the item with the task. If it is `nil`, a box
    /// only shows whether the task is done. The view does not change the box itself, so change the text
    /// of the document in the closure. The default is `nil`.
    ///
    /// ```swift
    /// scrollView.taskHandler = { [weak self] _, task, id in
    ///     if let note = self?.notes.first(where: { $0.id == id as? UUID }) {
    ///         task.toggle(in: &note.document.text)
    ///     }
    /// }
    /// ```
    public var taskHandler:
        ((_ view: MarkdownScrollView, _ task: MarkdownTask, _ itemID: AnyHashable) -> Void)?
    {
        didSet {
            for (number, view) in documentViews {
                updateTaskResponder(of: view, number)
            }
        }
    }

    /// Returns the menu for selected text, or `nil` for the menu of the system.
    ///
    /// The closure gets the view, the selection, the ids of the selected items from top to bottom and
    /// the entries that the system suggests. A selection over several items holds the text of all of
    /// them. The view writes that text only when your closure or an entry reads it.
    ///
    /// The view calls the closure each time the system is about to show the menu, and also for the
    /// actions that VoiceOver offers for a text. So only describe the menu there, and change your data in
    /// the actions of its entries. The default is `nil`.
    public var editMenuProvider:
        (
            (
                _ view: MarkdownScrollView, _ selection: MarkdownSelection,
                _ itemIDs: [AnyHashable], _ suggestedActions: [UIMenuElement]
            ) -> UIMenu?
        )?

    /// Whether the menu of a link shows a preview of the web page.
    ///
    /// The default is `false`, because a preview loads the page. The menu shows the address in both
    /// cases.
    public var showsLinkPreviews = false {
        didSet {
            for view in documentViews.values {
                view.showsLinkPreviews = showsLinkPreviews
            }
        }
    }

    /// How the view shows the content that a document gains while its text grows.
    ///
    /// The default is `MarkdownContentTransition.identity`, which shows it at once.
    public var contentTransition = MarkdownContentTransition.identity {
        didSet {
            for view in documentViews.values {
                view.fadesNewContent = contentTransition.fadesNewContent
            }
        }
    }

    /// Whether the view leaves out an item or a section whose id or document comes twice, and logs a
    /// warning, in place of stopping the app.
    package var leavesOutRepeats = false

    /// The ids that came twice in the latest sections, which a warning has named.
    private var reportedIDs: Set<AnyHashable> = []

    /// Called when the reader or the app scrolls, and not when the view moves the content by itself.
    package var onOtherScroll: (() -> Void)?

    /// The environment of the SwiftUI view around this one, or `nil` in an app that uses UIKit.
    private var environment: EnvironmentValues?

    /// The TeX delimiters that the texts of items read as math.
    private var mathDelimiters = MarkdownMathDelimiters.all

    /// The look that documents without a configuration take from ``environment``.
    private var environmentLook: DocumentAppearance?
    private lazy var environmentAppearance = EnvironmentAppearance()

    let layout = CoreCollectionLayout()

    /// The ids of the items from top to bottom, without those that close.
    private var itemIDs = NumberedIDs()

    /// The ids of the sections from top to bottom, without those that close.
    private var sectionIDs = NumberedIDs()
    private var latestNumber: UInt64 = 0

    /// How many times the view got sections, which tells whether the app gave it some while it made a
    /// view.
    private var updateCount = 0

    /// The sections as the core has them, without those that close.
    private var placedSections: [CoreCollectionLayout.Section] = []

    /// The items by their numbers.
    private(set) var items: [UInt64: Item] = [:]

    /// The numbers of the items from top to bottom.
    var order: [UInt64] {
        itemIDs.numbers
    }

    /// The configurations that gave the documents their looks, by the numbers of the items.
    private var configurations: [UInt64: MarkdownView.Configuration] = [:]

    /// The backgrounds of the sections that have one, by the numbers of the sections.
    private var backgrounds: [UInt64: UIBackgroundConfiguration] = [:]

    /// The colors of the highlight in the sections that have their own, by their numbers.
    private(set) var highlightColors: [UInt64: UIColor] = [:]

    /// The items of sections that are as wide as the widest line in them.
    private var huggedItems: Set<UInt64> = []

    /// The views of the documents on the screen.
    private(set) var documentViews: [UInt64: MarkdownSurfaceView] = [:]

    /// The items whose documents came since the view last gave its documents their widths.
    private var newDocuments: Set<UInt64> = []

    /// The items whose documents another list shows now.
    private var lostDocuments: Set<UInt64> = []

    /// The documents that gave up their lines while they were far from the screen.
    private var documentsWithoutLines: Set<UInt64> = []

    /// The views of the app near the screen.
    private(set) var contentViews: [UInt64: ContentItemView] = [:]

    /// The backgrounds on the screen, by the numbers of their sections.
    private var backgroundViews: [UInt64: SectionBackgroundView] = [:]

    /// The view behind all items that holds the backgrounds, or `nil` before the first one.
    private var backgroundContainer: UIView?

    /// Hidden views that wait for another document.
    private var spareDocumentViews: [MarkdownSurfaceView] = []

    /// Hidden views that wait for another configuration of the app.
    private var spareContentViews: [ContentItemView] = []

    /// Hidden views that wait for another background.
    private var spareBackgroundViews: [SectionBackgroundView] = []

    /// How far the text at the reader's place moved in the documents that changed while the view
    /// gives many of them a new width or look, or `nil` while it does not.
    private var collectedShifts: [UInt64: CGFloat]?

    private var viewport = CoreCollectionLayout.Viewport()

    /// The offset that the layout knows of.
    ///
    /// Any other one comes from a scroll.
    private var knownOffset: CGFloat = 0

    /// Whether the view gets another size at this moment.
    private var isChangingSize = false

    /// Whether the view moves the offset to the reader's place at this moment.
    private var isMovingOffset = false

    /// Whether items came, went or reached their places since VoiceOver last heard of it.
    private var hasOtherElements = false

    /// The item whose view VoiceOver read until it was gone, after those that were above it.
    ///
    /// It is empty if VoiceOver has not lost its place since it last heard of a change.
    private var lostPlace: [UInt64] = []

    /// Whether the next layout pass scrolls to the text field with the focus, which the reader saw
    /// before the change that needs the pass.
    private var keepsFocusVisible = false

    /// Whether the follower knows of a finger that holds the content or an end of the selection.
    private var isHeld = false

    /// Tells when a finger lands anywhere on the content, also on a button of the app, and when the last
    /// one lifts.
    private let touchRecognizer = TouchDownRecognizer()

    /// Whether the first items on the screen have their sizes.
    private var hasOpened = false

    /// Whether the follower knows that text is selected.
    private var hasSelection = false

    /// The selection that stays while the app takes the reader to the end, or `nil` once it changes.
    private var passedSelection: CoreCollectionLayout.Selection?

    /// Decides whether the reader goes to the end after the content changed.
    private lazy var follower = CoreEndFollower(pixel: 1 / pixelScale)

    /// The scroll to an item that the app asked for, until it arrives or a finger holds the content.
    private var itemScroll: ItemScroll?

    /// Where a scroll goes that the app animates, until it arrives or a finger holds the content.
    private var animatedScroll: AnimatedScroll?

    /// How many times each document had got more text or had ended when the follower last heard of it,
    /// and how many times its text had made way for another one.
    private var knownVersions: [UInt64: DocumentVersion] = [:]

    /// The items that are gone but still close.
    private(set) var closingItems: Set<UInt64> = []

    /// The numbers of those items by their ids, under which they open again.
    private var numbersOfClosingItems: [AnyHashable: UInt64] = [:]

    /// The numbers of the sections that are gone but still close, by their ids.
    private var closingSections: [AnyHashable: UInt64] = [:]

    /// The items on the screen that got other content, until their heights are known.
    ///
    /// A document learns its exact height only from its lines and a view of the app only when it is
    /// measured, and the items below then go on to it.
    private var itemsWithOtherContent: Set<UInt64> = []

    /// The items that stay where the reader sees them until the new texts of other items have their
    /// heights, by the numbers of those.
    private var textAnchors: [UInt64: Anchor] = [:]

    /// The new items whose views fade in, for a reader who turned animations off.
    private var fadingItems: Set<UInt64> = []

    /// The time of the frame with the latest step to the end.
    private var latestStep: CFTimeInterval?

    /// The time of the frame that asked for the next layout pass, or `nil` if something else did.
    private var frameTime: CFTimeInterval?

    private var waitsForFrame = false

    /// The time now.
    ///
    /// Tests replace it, and the next frame, to take the steps at known times.
    var currentTime: () -> CFTimeInterval = CACurrentMediaTime

    /// Calls an action with the time of the next frame.
    var nextFrame: (@escaping @MainActor (CFTimeInterval) -> Void) -> Void = {
        NextFrame.main.schedule($0)
    }

    /// Whether the content goes to the end at once.
    var reducesMotion: () -> Bool = { UIAccessibility.isReduceMotionEnabled }

    var isVoiceOverRunning: () -> Bool = { UIAccessibility.isVoiceOverRunning }

    /// Returns the element that VoiceOver reads.
    var elementThatVoiceOverReads: () -> Any? = {
        UIAccessibility.focusedElement(using: .notificationVoiceOver)
    }

    /// Tells VoiceOver that elements came or went, and the view to go to if it read one that is gone.
    var postLayoutChange: (UIView?) -> Void = {
        UIAccessibility.post(notification: .layoutChanged, argument: $0)
    }

    package private(set) var textInteraction: UITextInteraction?
    private var handleDrag: HandleDrag?
    private(set) var textTouch: TextTouch?
    private(set) lazy var editMenu = UIEditMenuInteraction(delegate: self)

    /// Whether a gesture of UIKit selects text, which keeps the new range to itself until it ends.
    package var isInTextInteraction = false

    /// The object that UIKit tells when the selection changes.
    @_spi(UIKit) public weak var inputDelegate: (any UITextInputDelegate)?

    /// Finds words, sentences and paragraphs in the documents.
    @_spi(UIKit) public private(set) lazy var tokenizer: any UITextInputTokenizer =
        CollectionTokenizer(self)

    /// Whether the selected text moved or changed since the latest layout pass.
    var needsSelectionLayout = false

    /// The part of the view that the latest rectangles of the selection cover.
    var selectionArea = CGRect.null

    /// The latest rectangles of the selection near the screen, by the items that they lie in.
    var knownSelectionRects: [UInt64: KnownSelectionRects] = [:]

    /// The selection that the view drew last, with its rectangles near the screen.
    var shownSelection:
        (selection: CoreCollectionLayout.Selection, rects: [CollectionSelectionRect])?

    /// Whether UIKit draws ``shownSelection`` now.
    var isUpdatingSelectionDisplay = false

    /// Whether UIKit asks which entries the menu gets.
    var isCheckingMenu = false

    /// What the core keeps for the selection, or `nil` without a selection and without a gesture that
    /// selects text.
    var selectedTexts: SelectedTexts?

    /// The height of all items after text below the screen grew, until the scroll view needs it.
    private var laterContentHeight: CGFloat?

    /// The size of all items.
    ///
    /// Each new size costs UIKit a layout pass, so the scroll view learns of text that grows below the
    /// screen only when someone asks for the size or the reader touches the view.
    @_spi(UIKit) public override var contentSize: CGSize {
        get {
            showLaterContentHeight()
            return super.contentSize
        }
        set {
            laterContentHeight = nil
            super.contentSize = newValue
        }
    }

    @_spi(UIKit) public override var frame: CGRect {
        get { super.frame }
        set { resize { super.frame = newValue } }
    }

    /// The size and the offset of the view.
    ///
    /// UIKit moves the offset by itself when the view or its insets get another size, up to the end of
    /// the content as it was before (iOS 27.2, 2026-12-31). Nobody scrolled then, and the content has
    /// other heights at the new size. So the offset stays until the layout moves it to the reader's
    /// place.
    @_spi(UIKit) public override var bounds: CGRect {
        get { super.bounds }
        set {
            var bounds = newValue
            if !isMovingOffset, isChangingSize || !hasLatestInsets {
                if !isChangingSize {
                    noteScroll()
                    setNeedsLayout()
                }
                bounds.origin.y = super.bounds.minY
            }
            if bounds.size == super.bounds.size {
                super.bounds = bounds
            } else {
                resize { super.bounds = bounds }
            }
        }
    }

    /// Creates a scroll view without items.
    public override init(frame: CGRect) {
        super.init(frame: frame)
        setUp()
    }

    /// Creates a scroll view without items from a storyboard or a nib file.
    public required init?(coder: NSCoder) {
        super.init(coder: coder)
        setUp()
    }

    private func setUp() {
        alwaysBounceVertical = true
        touchRecognizer.onTouchDown = { [weak self] _ in self?.noteTouch() }
        touchRecognizer.onTouchUp = { [weak self] in
            self?.noteTouch()
            self?.setNeedsLayout()
        }
        addGestureRecognizer(touchRecognizer)
        registerForTraitChanges(
            [
                UITraitPreferredContentSizeCategory.self,
                UITraitLegibilityWeight.self,
                UITraitLayoutDirection.self,
            ]
        ) { (view: Self, _: UITraitCollection) in
            view.updateDocuments()
            view.setNeedsLayout()
        }
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(setNeedsLayout),
            name: UIAccessibility.voiceOverStatusDidChangeNotification,
            object: nil
        )
        registerForTraitChanges(UITraitCollection.systemTraitsAffectingColorAppearance) {
            (view: Self, _: UITraitCollection) in
            view.shownSelection = nil
            view.setNeedsSelectionLayout()
        }
        addTextInteraction()
    }

    private func addTextInteraction() {
        let interaction = UITextInteraction(for: .nonEditable)
        interaction.textInput = self
        interaction.delegate = self
        addInteraction(interaction)
        addInteraction(editMenu)
        textInteraction = interaction
        handleDrag = HandleDrag(self)
        let textTouch = TextTouch(self)
        addGestureRecognizer(textTouch)
        self.textTouch = textTouch
    }

    private func removeTextInteraction() {
        _ = resignFirstResponder()
        layout.endSelection()
        selectionDidChange()
        show([], of: nil)
        textInteraction.map(removeInteraction)
        textInteraction = nil
        isInTextInteraction = false
        removeInteraction(editMenu)
        handleDrag?.remove()
        handleDrag = nil
        textTouch.map(removeGestureRecognizer)
        textTouch = nil
    }

    @_spi(UIKit) public override var semanticContentAttribute: UISemanticContentAttribute {
        didSet {
            if semanticContentAttribute != oldValue {
                updateDocuments()
                setNeedsLayout()
            }
        }
    }

    /// Shows items in their order in one section without a background.
    package func apply(_ items: [Item]) {
        apply([Section(id: 0, items: items)], animatingDifferences: false)
    }

    /// Shows sections in their order, in place of the ones that the view showed before.
    ///
    /// Call it when items or sections come, go or move, and when the view or the look of an item
    /// changes. Don't call it for new text, because the view follows its documents by itself.
    ///
    /// An item that the view showed before keeps its height, its view and its part of the selection.
    /// Without an anchor, a reader at the end stays there, and any other one keeps the text that they
    /// see.
    ///
    /// To let a row open and close, give it a section with a title and apply that section with a second
    /// item for the body. Pass the id of the title as the anchor, so that the title stays under the
    /// finger.
    ///
    /// ```swift
    /// openSteps.formSymmetricDifference([step.id])
    /// scrollView.apply(steps.map(section), anchor: step.id)
    /// ```
    ///
    /// You can call it at any time, also in a handler of the view or while the view of an item is made.
    /// The time that it takes grows with the number of items.
    ///
    /// - Parameters:
    ///   - sections: The sections from top to bottom. Each section and each item needs an id of its own,
    ///     and each item a document of its own. Otherwise the app stops with a message that names the
    ///     ids.
    ///   - animatingDifferences: Whether new items open, items that are gone close and all others move to
    ///     their new places. What stays off the screen is there at once, and so are the first items. If
    ///     the reader turned on Reduce Motion, new items fade in, and nothing moves. The default is
    ///     `true`.
    ///   - anchor: The id of an item that stays where the reader sees it in this update, such as the
    ///     title of a row that they open. An item off the screen has no effect. The default is `nil`.
    public func apply(
        _ sections: [Section],
        animatingDifferences: Bool = true,
        anchor: AnyHashable? = nil
    ) {
        let sections = leavesOutRepeats ? withoutRepeats(sections) : sections
        updateCount += 1
        let updateCount = updateCount
        updateViewport()
        noteScroll()
        let earlierEnd = layout.distanceToEnd(from: contentOffset.y).height
        let earlierLast = order.last
        let earlierElements = itemsWithElements
        let read = itemThatVoiceOverReads
        let wasEmpty = items.isEmpty
        if wasEmpty {
            hasOpened = false
        }
        let hadSelection = layout.selection != nil
        let update = takeSections(sections)
        let anchor = anchor.flatMap { itemIDs[$0] }.flatMap(visibleAnchor)
        let last = follower.followsEnd && order.last == earlierLast ? earlierLast : nil
        let isAnimated = animatingDifferences && window != nil && !wasEmpty
        let opensItems = isAnimated && !reducesMotion()
        if opensItems, !layout.isAnimating {
            _ = secondsSinceLastFrame()
        }
        let change = layout.setSections(
            placedSections,
            anchor: anchor?.item ?? last,
            followsEnd: follower.followsEnd,
            isAnimated: opensItems
        )
        letGoOfItems(after: update)
        keepClosingSections(update.goneSections)
        fadingItems = isAnimated && !opensItems ? update.newItems : []
        takeDocuments(of: update)
        if !update.keepsItems, !closingItems.contains(where: { items[$0] != nil }) {
            follower.handle(.documentReplaced)
        }
        follow(change)
        showNewConfigurations(isAnimated: opensItems)
        estimateHeights(ofViewsInPlaceOf: update.changedItems, isAnimated: opensItems)
        updateDocuments(
            among: update.itemsToUpdate,
            measuring: update.newHuggedItems,
            animating: opensItems ? { !update.newItems.contains($0) } : { _ in false }
        )
        forgetItemsWithKnownHeights()
        noteVersions()
        noteElements(after: earlierElements, read: read)
        if let anchor {
            measureViews(keeping: anchor, among: update.newItems)
            keepInPlace(anchor)
        }
        if hadSelection {
            inputDelegate?.selectionWillChange(self)
            selectionDidChange()
            inputDelegate?.selectionDidChange(self)
        }
        guard updateCount == self.updateCount else {
            return
        }
        if anchor != nil {
            let end = layout.distanceToEnd(from: contentOffset.y).height
            if end > max(1, earlierEnd + 1) {
                follower.handle(.rowOpened)
            }
        }
        if let anchor {
            textAnchors = textAnchors.mapValues { _ in anchor }
        }
        for text in update.texts {
            textAnchors[text.item] = text.document.isComplete ? anchor : nil
        }
        for text in update.texts {
            text.document.update(text: text.text, isComplete: text.isComplete)
            guard updateCount == self.updateCount else {
                return
            }
        }
    }

    /// Shows the sections of a SwiftUI view in its environment.
    ///
    /// - Parameters:
    ///   - sections: The sections from top to bottom.
    ///   - areNew: Whether the SwiftUI view made them since the latest call. If not, only the environment
    ///     can have changed.
    ///   - environment: The environment of the SwiftUI view.
    ///   - isAnimated: Whether new items open and items that are gone close.
    ///   - anchor: The id of an item that stays where the reader sees it, or `nil`.
    package func show(
        _ sections: [Section],
        areNew: Bool,
        in environment: EnvironmentValues,
        isAnimated: Bool,
        anchor: AnyHashable?
    ) {
        let hasOtherMath = mathDelimiters != environment.markdownMathDelimiters
        mathDelimiters = environment.markdownMathDelimiters
        let environmentOfViews = environment.forViewsOfTheApp
        self.environment = environmentOfViews
        let look = environmentAppearance.taken(from: environment)
        if environmentLook?.isSame(as: look) != true {
            environmentLook = look
            updateDocuments()
        }
        for view in documentViews.values {
            view.setRendererEnvironment(environmentOfViews)
        }
        if areNew || hasOtherMath {
            apply(sections, animatingDifferences: isAnimated, anchor: anchor)
        } else {
            showNewConfigurations(isAnimated: false)
        }
    }

    /// Returns sections without those that come twice by their ids, and without the items that do so by
    /// their ids or their documents.
    ///
    /// Ids that are the same as before come only once, and to compare them takes less time than to look
    /// for each one.
    private func withoutRepeats(_ sections: [Section]) -> [Section] {
        let ids = sections.lazy.flatMap { $0.items.lazy.map(\.id) }
        let documents = sections.lazy.flatMap { $0.items.lazy.compactMap(\.content.document) }
        if sections.lazy.map(\.id).elementsEqual(sectionIDs.ids), ids.elementsEqual(itemIDs.ids),
            documents.isEmpty
        {
            reportedIDs = []
            return sections
        }
        var repeatedIDs: Set<AnyHashable> = []
        defer { reportedIDs = repeatedIDs }
        func report(_ id: AnyHashable, _ problem: String) {
            if repeatedIDs.insert(id).inserted, !reportedIDs.contains(id) {
                logRepeat(of: id, problem)
            }
        }
        var knownSections: Set<AnyHashable> = []
        var knownItems: Set<AnyHashable> = []
        var knownDocuments: Set<ObjectIdentifier> = []
        return sections.compactMap { section in
            guard knownSections.insert(section.id).inserted else {
                report(section.id, "Sections have the same id")
                return nil
            }
            var section = section
            section.items.removeAll { item in
                guard knownItems.insert(item.id).inserted else {
                    report(item.id, "Items have the same id")
                    return true
                }
                if let document = item.content.document,
                    !knownDocuments.insert(ObjectIdentifier(document)).inserted
                {
                    report(item.id, "An item has the document of another one")
                    return true
                }
                return false
            }
            return section
        }
    }

    /// Logs a warning about an id.
    ///
    /// An id can hold data of a person, so only a debugger shows it.
    private func logRepeat(of id: AnyHashable, _ problem: String) {
        let name = String(reflecting: id.base)
        Logger(subsystem: "RorkMarkdown", category: "MarkdownScroll")
            .warning("\(problem, privacy: .public): \(name). Only the first one shows.")
    }

    /// The items in their order with their views, or none while VoiceOver does not run.
    private var itemsWithElements: [(number: UInt64, view: UIView?)] {
        isVoiceOverRunning() ? order.map { ($0, view(of: $0)) } : []
    }

    /// Has the next layout pass tell VoiceOver that items came or went, or that one has another view.
    ///
    /// - Parameters:
    ///   - earlier: The items with their views before the change.
    ///   - read: The item that VoiceOver read before the change.
    private func noteElements(
        after earlier: [(number: UInt64, view: UIView?)],
        read: UInt64?
    ) {
        guard isVoiceOverRunning() else {
            return
        }
        let hasOtherViews = earlier.contains { $0.view != nil && $0.view !== view(of: $0.number) }
        guard hasOtherViews || order != earlier.map(\.number) else {
            return
        }
        hasOtherElements = true
        if let kept = itemThatVoiceOverReads, !closingItems.contains(kept) {
            lostPlace = []
        } else if let last = earlier.firstIndex(where: { $0.number == read }) {
            lostPlace = earlier[...last].map(\.number)
        }
        setNeedsLayout()
    }

    /// The item that VoiceOver goes to because the view that it read is gone, or `nil` if it need not.
    ///
    /// That is the same item if the list still shows it, and otherwise the closest one above it, such as
    /// the title of a row whose body closed.
    private var nextItemForVoiceOver: UInt64? {
        lostPlace.last { number in
            items[number] != nil && !closingItems.contains(number)
                && (view(of: number) != nil || needsView(number))
        }
    }

    /// Tells VoiceOver that items came, went or reached their places, once their views are there.
    private func postElementChange() {
        let isRunning = isVoiceOverRunning()
        guard hasOtherElements, !isRunning || window != nil && viewport.width > 0 else {
            return
        }
        let next = nextItemForVoiceOver.flatMap(view(of:))
        hasOtherElements = false
        lostPlace = []
        if isRunning {
            postLayoutChange(next)
        }
    }

    /// Lets go of the documents and the views that an update took from their items, and keeps the
    /// items that are gone but still close.
    ///
    /// One whose document another item shows now closes without it.
    private func letGoOfItems(after update: Update) {
        for (number, earlier) in update.changedItems {
            if let document = earlier.content.document {
                if document !== items[number]?.content.document {
                    knownVersions[number] = nil
                    endSelection(in: number)
                    letGo(of: document, number)
                }
            } else if items[number]?.content.document != nil {
                putAwayContentView(of: number)
            }
        }
        huggedItems.subtract(update.goneItems.values)
        numbersOfClosingItems.merge(update.goneItems) { $1 }
        closingItems.formUnion(update.goneItems.values)
        closingItems.subtract(update.reopenedItems)
        guard !numbersOfClosingItems.isEmpty else {
            return
        }
        let shown = update.newItems.union(update.changedItems.keys)
            .compactMap { items[$0]?.content.document }
        let shownDocuments = Set(shown.map(ObjectIdentifier.init))
        for number in closingItems {
            let content = items[number]?.content
            let document = content?.document
            let closes = layout.place(of: number) != nil
            if closes, document.map({ shownDocuments.contains(ObjectIdentifier($0)) }) != true {
                continue
            }
            items[number] = nil
            knownVersions[number] = nil
            if let document {
                letGo(of: document, number)
            } else {
                putAwayContentView(of: number)
            }
            if !closes {
                closingItems.remove(number)
            }
        }
        numbersOfClosingItems = numbersOfClosingItems.filter { closingItems.contains($0.value) }
    }

    /// Keeps the backgrounds of the sections that are gone but still close.
    private func keepClosingSections(_ gone: [AnyHashable: UInt64]) {
        for number in gone.values {
            highlightColors[number] = nil
        }
        closingSections = closingSections.filter { sectionIDs[$0.key] == nil }
            .merging(gone) { $1 }
        guard !closingSections.isEmpty else {
            return
        }
        let places = layout.isAnimating ? layout.sections(in: -.infinity ..< .infinity) : []
        let left = Set(places.map(\.id))
        for (id, number) in closingSections where !left.contains(number) {
            closingSections[id] = nil
            backgrounds[number] = nil
        }
    }

    /// Opens and closes at once what still moves in a view that nobody sees.
    private func finishMotion() {
        while layout.isAnimating {
            advanceAnimation(by: 1, asksForPass: true)
        }
    }

    /// Returns the place of an item in ``order``, which leaves out the items that close.
    func index(of number: UInt64) -> Int? {
        guard !closingItems.contains(number), let index = layout.place(of: number)?.index else {
            return nil
        }
        let above = closingItems.filter { layout.place(of: $0).map { $0.index < index } ?? false }
        return index - above.count
    }

    /// Forgets items that have closed, and their sections once nothing moves anymore.
    private func removeClosedItems(_ numbers: [UInt64]) {
        if !closingSections.isEmpty, !layout.isAnimating {
            for number in closingSections.values {
                backgrounds[number] = nil
            }
            closingSections = [:]
        }
        guard !numbers.isEmpty else {
            return
        }
        closingItems.subtract(numbers)
        numbersOfClosingItems = numbersOfClosingItems.filter { closingItems.contains($0.value) }
        for number in numbers {
            if let document = items[number]?.content.document {
                letGo(of: document, number)
            } else {
                putAwayContentView(of: number)
            }
            items[number] = nil
            knownVersions[number] = nil
        }
    }

    /// Gives the views of the app near the screen the configurations that their items have now.
    private func showNewConfigurations(isAnimated: Bool) {
        for (number, view) in contentViews {
            guard !closingItems.contains(number),
                case .view(let configuration, _, _) = items[number]?.content
            else {
                continue
            }
            if !view.show(configuration(number, environment)) {
                putAwayContentView(of: number)
                if isAnimated, showsOrWillShow(number) {
                    itemsWithOtherContent.insert(number)
                }
            }
        }
    }

    /// Returns an item with its place on the screen, or `nil` if the reader does not see it.
    private func visibleAnchor(_ number: UInt64) -> Anchor? {
        guard let frame = layout.place(of: number)?.shownFrame, isVisible(frame) else {
            return nil
        }
        return Anchor(item: number, top: frame.minY - contentOffset.y)
    }

    /// Scrolls an item back to its place on the screen, as far as the ends of the content allow it.
    ///
    /// The content can be shorter for a moment while one row closes and another one opens.
    private func keepInPlace(_ anchor: Anchor) {
        guard let frame = layout.place(of: anchor.item)?.shownFrame else {
            return
        }
        let distance = frame.minY - contentOffset.y - anchor.top
        guard abs(distance) > 0.5 / pixelScale else {
            return
        }
        let above = max(0, contentOffset.y + viewport.topInset)
        let below = max(0, layout.distanceToEnd(from: contentOffset.y).height)
        moveContent(by: max(-above, min(distance, below)))
    }

    /// Gives the views of the app their new heights at once, and makes the new views from the top of the
    /// screen up to a screen below the anchor.
    ///
    /// The anchor stays where the reader sees it, also below a row that gets lower. Only the real heights
    /// tell whether the end stays on the screen.
    private func measureViews(keeping anchor: Anchor, among newItems: Set<UInt64>) {
        let top = contentOffset.y + viewport.topInset
        let shown = layout.items(in: top..<max(top, bounds.maxY)).lazy
        guard viewport.width > 0, let first = shown.compactMap({ self.index(of: $0.id) }).first
        else {
            return
        }
        var sizes: [(id: UInt64, size: CoreCollectionLayout.Size)] = []
        for (number, view) in contentViews where !closingItems.contains(number) {
            if let place = layout.place(of: number) {
                let height = inPixels(view.measure(at: place.frame.width))
                if height != place.frame.height {
                    sizes.append((number, .init(height: height, change: .moved(0))))
                }
            }
        }
        if !layout.isAnimating {
            _ = secondsSinceLastFrame()
        }
        setSizes(sizes, anchor: anchor.item, animating: Set(sizes.map(\.id).filter(movesHeight)))
        forgetItemsWithKnownHeights()
        for number in order[first...] {
            let end = layout.place(of: anchor.item)?.frame.maxY ?? 0
            guard let place = layout.place(of: number), place.frame.minY < end + bounds.height
            else {
                return
            }
            if newItems.contains(number), case .view = items[number]?.content, needsView(number) {
                showView(of: number)
            }
        }
    }

    /// Takes the documents of new items, also from another list that has them.
    ///
    /// A document that another list took in the meantime stays there. An item that still has it keeps
    /// its height and shows nothing.
    private func takeDocuments(of update: Update) {
        let numbers = update.newItems.union(update.changedItems.keys).union(lostDocuments)
        for number in numbers {
            let earlier = update.changedItems[number] ?? items[number]
            guard let document = items[number]?.content.document else {
                continue
            }
            let isOther =
                update.newItems.contains(number) || document !== earlier?.content.document
            guard document.scrollView !== self else {
                if isOther {
                    checkItems(with: document)
                }
                continue
            }
            guard document.scrollView == nil || isOther else {
                continue
            }
            document.scrollView?.giveUp(document)
            document.scrollView = self
            newDocuments.insert(number)
            lostDocuments.remove(number)
        }
    }

    /// Stops the app if several items have the same document, which shows in one place only.
    private func checkItems(with document: MarkdownDocument) {
        let ids = order.compactMap { items[$0] }
            .filter { $0.content.document === document }
            .map { String(reflecting: $0.id.base) }
        guard ids.count > 1 else {
            return
        }
        fatalError(
            """
            Items have the same document: \(ids.joined(separator: ", ")). Give each item a document \
            of its own.
            """
        )
    }

    package func giveUp(_ document: MarkdownDocument) {
        let earlierElements = itemsWithElements
        let read = itemThatVoiceOverReads
        for (number, item) in items where item.content.document === document {
            endSelection(in: number)
            letGo(of: document, number)
            lostDocuments.insert(number)
            selectionDidChange()
        }
        noteElements(after: earlierElements, read: read)
    }

    /// Forgets a document whose item is gone or shows another one.
    private func letGo(of document: MarkdownDocument, _ number: UInt64) {
        putAwayDocumentView(of: number)
        documentsWithoutLines.remove(number)
        lostDocuments.remove(number)
        textAnchors[number] = nil
        knownSelectionRects[number] = nil
        layout.setNeedsLayout(false, of: number)
        newDocuments.remove(number)
        configurations[number] = nil
        if document.scrollView === self {
            document.scrollView = nil
            document.storage?.layout.onChange = nil
            document.storage?.layout.estimatesNewWidths = false
            document.storage?.layout.selectedFragments = nil
        }
    }

    /// What an update of the sections changed.
    private struct Update {
        /// Whether one of the items was there before.
        var keepsItems = false

        /// The items that were not there before.
        var newItems: Set<UInt64> = []

        /// The items that show something else now, as they were before.
        var changedItems: [UInt64: Item] = [:]

        /// The items that closed and are there again.
        var reopenedItems: Set<UInt64> = []

        /// The items that came to a section as wide as the widest line in it.
        var newHuggedItems: Set<UInt64> = []

        /// The items whose widths or contents can be others now.
        var itemsToUpdate: Set<UInt64> = []

        /// The numbers of the items that are gone.
        var goneItems: [AnyHashable: UInt64] = [:]

        /// The numbers of the sections that are gone.
        var goneSections: [AnyHashable: UInt64] = [:]

        /// The documents whose items have another text now.
        var texts: [NewText] = []
    }

    /// Another text of an item that keeps its document.
    private struct NewText {
        let item: UInt64
        let document: MarkdownDocument
        let text: String
        let isComplete: Bool
    }

    /// Takes the sections with their items and tells what changed.
    private func takeSections(_ sections: [Section]) -> Update {
        var update = Update()
        let sectionChange: NumberedIDs.Change
        let itemChange: NumberedIDs.Change
        do {
            sectionChange = try sectionIDs.update(to: sections.map(\.id)) { id in
                closingSections[id] ?? nextNumber()
            }
        } catch {
            fatalError("Sections have the same id: \(error). Give each section an id of its own.")
        }
        do {
            itemChange = try itemIDs.update(to: sections.flatMap { $0.items.map(\.id) }) { id in
                guard let number = numbersOfClosingItems[id] else {
                    return nextNumber()
                }
                update.reopenedItems.insert(number)
                return number
            }
        } catch {
            fatalError("Items have the same id: \(error). Give each item an id of its own.")
        }
        let isKept = itemChange.earlierPlaces.contains { $0 != nil }
        update.keepsItems = isKept || !update.reopenedItems.isEmpty
        update.goneItems = itemChange.gone
        update.goneSections = sectionChange.gone
        let scale = pixelScale
        var placedSections: [CoreCollectionLayout.Section] = []
        placedSections.reserveCapacity(sections.count)
        var place = 0
        for (index, section) in sections.enumerated() {
            let sectionNumber = sectionIDs.numbers[index]
            backgrounds[sectionNumber] = section.background
            highlightColors[sectionNumber] = section.selectionHighlightColor
            var placed = CoreCollectionLayout.Section(
                id: sectionNumber,
                margins: section.margins.inPixels(scale),
                maximumWidth: section.maximumWidth,
                alignment: section.coreAlignment,
                hugsContent: section.hugsContent,
                items: []
            )
            placed.items.reserveCapacity(section.items.count)
            for item in section.items {
                let number = itemIDs.numbers[place]
                place += 1
                take(withDocument(item, number, &update), number, &update)
                var height: CGFloat = 0
                if case .view(_, let estimatedHeight, _) = item.content {
                    height = estimatedHeight.inPixels(scale)
                }
                let margins = item.margins.inPixels(scale)
                placed.items.append(.init(id: number, margins: margins, estimatedHeight: height))
            }
            let earlier = sectionChange.earlierPlaces[index].map { self.placedSections[$0] }
            if earlier != placed {
                let numbers = placed.items.map(\.id)
                update.itemsToUpdate.formUnion(numbers)
                if section.hugsContent {
                    update.newHuggedItems.formUnion(numbers.filter { !huggedItems.contains($0) })
                    huggedItems.formUnion(numbers)
                } else if !huggedItems.isEmpty {
                    huggedItems.subtract(numbers)
                }
            }
            placedSections.append(placed)
        }
        self.placedSections = placedSections
        update.itemsToUpdate.formUnion(update.changedItems.keys)
        return update
    }

    /// Returns an item with a document in place of its text.
    ///
    /// The document stays the same while the item has a text, so that the text can grow in it.
    private func withDocument(_ item: Item, _ number: UInt64, _ update: inout Update) -> Item {
        guard case .text(let text, let isComplete, let configuration) = item.content else {
            return item
        }
        var item = item
        if case .document(let document, _, isOfText: true) = items[number]?.content,
            document.mathDelimiters == mathDelimiters
        {
            if document.isComplete != isComplete || !document.hasBytes(of: text) {
                update.texts.append(
                    NewText(item: number, document: document, text: text, isComplete: isComplete)
                )
            }
            item.content = .document(document, configuration, isOfText: true)
        } else {
            let document = MarkdownDocument(
                text,
                isComplete: isComplete,
                mathDelimiters: mathDelimiters
            )
            item.content = .document(document, configuration, isOfText: true)
        }
        return item
    }

    /// Takes an item, and notes what it showed before if that was something else.
    private func take(_ item: Item, _ number: UInt64, _ update: inout Update) {
        guard let earlier = items[number] else {
            items[number] = item
            update.newItems.insert(number)
            return
        }
        switch (earlier.content, item.content) {
        case (
            .document(let earlierDocument, let earlierConfiguration, _),
            .document(let document, let configuration, _)
        ):
            let hasSameLook =
                if let configuration, let earlierConfiguration {
                    configuration.isSame(as: earlierConfiguration)
                } else {
                    configuration == nil && earlierConfiguration == nil
                }
            guard document !== earlierDocument || !hasSameLook else {
                return
            }
        case (.view, .view):
            items[number] = item
            return
        default:
            break
        }
        items[number] = item
        update.changedItems[number] = earlier
    }

    private func nextNumber() -> UInt64 {
        latestNumber += 1
        return latestNumber
    }

    /// Gives each document the width and the look that its item has now, and the layout the sizes
    /// that follow from them.
    ///
    /// The layout asks for another layout of each item whose width changed. A document does that work
    /// itself, and the call measures the views of the app that the scroll view has already.
    ///
    /// - Parameters:
    ///   - candidates: The items whose widths or looks can be others now, or `nil` for all. Those that
    ///     close and those with a document that the view has just taken always count.
    ///   - numbers: The items whose sizes the layout needs also if nothing changed them.
    ///   - isSeen: Whether the reader knows an item already. The items below it move to their new places
    ///     over some frames.
    private func updateDocuments(
        among candidates: Set<UInt64>? = nil,
        measuring numbers: Set<UInt64> = [],
        animating isSeen: (UInt64) -> Bool = { _ in false }
    ) {
        guard viewport.width > 0, !items.isEmpty else {
            return
        }
        let traits = lookTraits
        let readerPlace = layout.placeInView.text
        let offset = layout.offset
        var changes: [UInt64: CoreCollectionLayout.ContentChange] = [:]
        var sizes: [(id: UInt64, size: CoreCollectionLayout.Size)] = []
        for number in numbers {
            changes[number] = .moved(0)
        }
        collectedShifts = [:]
        let places =
            candidates?.union(newDocuments).union(closingItems).compactMap { layout.place(of: $0) }
            ?? layout.items(in: -.infinity ..< .infinity)
        for place in places {
            let number = place.id
            guard case .document(let document, let configuration, _) = items[number]?.content else {
                if let view = contentViews[number] {
                    layout.setNeedsLayout(false, of: number)
                    if view.measuredWidth != place.frame.width {
                        let height = inPixels(view.measure(at: place.frame.width))
                        sizes.append((number, .init(height: height, change: .scaled)))
                    }
                }
                continue
            }
            guard document.scrollView === self else {
                layout.setNeedsLayout(false, of: number)
                continue
            }
            if let layout = document.storage?.layout {
                layout.estimatesNewWidths = true
                layout.selectedFragments = fragmentsWithEndsOfSelection(in: number)
                if let readerPlace, readerPlace.item == number {
                    layout.anchor = offset + readerPlace.top - place.frame.minY
                }
            }
            document.width = place.contentFrame.width
            updateLook(of: document, number, to: configuration, in: traits)
            if newDocuments.remove(number) != nil {
                document.storage?.layout.onChange = { [weak self, unowned document] shift in
                    self?.documentDidChange(document, number, movedBy: shift)
                }
                changes[number] = .scaled
            }
            layout.setNeedsLayout(documentsWithoutLines.contains(number), of: number)
        }
        for (number, shift) in collectedShifts ?? [:] {
            if case .scaled = changes[number] {
                continue
            }
            changes[number] = .moved(shift)
        }
        collectedShifts = nil
        for (number, change) in changes {
            if let document = items[number]?.content.document {
                sizes.append((number, size(of: document, number, after: change)))
            }
        }
        noteScroll()
        setSizes(sizes, animating: Set(sizes.map(\.id).filter(isSeen)))
        if layout.selection != nil {
            setNeedsSelectionLayout()
        }
        if opensAtEnd, !hasOpened {
            hasOpened = true
            if itemScroll == nil {
                follower.returnToEnd()
            }
        }
    }

    /// Returns the first and the last fragment that hold an end of the selection in the document of an
    /// item, or `nil` if neither end lies there.
    ///
    /// The selection needs the lines at its ends also until a document has its lines at a new width.
    private func fragmentsWithEndsOfSelection(
        in number: UInt64
    ) -> (first: LayoutFragmentID, last: LayoutFragmentID)? {
        let part = layout.selection(in: number)
        guard let first = part?.start ?? part?.end, let last = part?.end ?? part?.start else {
            return nil
        }
        return (first.fragment, last.fragment)
    }

    /// Gives a document and its view the look of its configuration, or the one that all documents
    /// without a configuration have, unless they have it.
    private func updateLook(
        of document: MarkdownDocument,
        _ number: UInt64,
        to configuration: MarkdownView.Configuration?,
        in traits: UITraitCollection
    ) {
        let appearance: DocumentAppearance
        if configuration == nil, let environmentLook {
            guard document.appearance?.isSame(as: environmentLook) != true else {
                return
            }
            appearance = environmentLook
            configurations[number] = nil
        } else {
            let configuration = configuration ?? self.configuration
            appearance = configuration.appearance(compatibleWith: traits)
            let hasConfiguration = configurations[number]?.isSame(as: configuration) == true
            guard !hasConfiguration || document.appearance?.style !== appearance.style else {
                return
            }
            configurations[number] = configuration
        }
        document.setAppearance(appearance)
        if let view = documentViews[number] {
            view.appearance = appearance
            view.showDocument()
        }
    }

    /// Scrolls to the end of the content.
    ///
    /// The reader follows the end from then on, so they see what a text there gains until they scroll up
    /// or select text. Call it after ``apply(_:animatingDifferences:anchor:)`` to show an item that comes
    /// in at the end.
    ///
    /// ``scrollToItem(_:at:animated:)`` with the last item stops above the margins below it.
    ///
    /// - Parameter animated: Whether the content glides there. From far away, it glides over the last two
    ///   screens only. If the reader turned on Reduce Motion, it is there at once.
    public func scrollToEnd(animated: Bool) {
        prepareScroll()
        follower.handle(.sentToEnd)
        hasSelection = false
        passedSelection = layout.selection
        let isAnimated = animated && isShown
        if isAnimated {
            animatedScroll = .toEnd
        } else {
            follower.returnToEnd()
        }
        show(scrollAtOnce: !isAnimated)
    }

    /// Scrolls until an item is at a position in the part of the view that no bar covers.
    ///
    /// The view goes as far as the ends of its content allow it. Nothing happens if it has no item with
    /// this id. A touch stops the content.
    ///
    /// - Parameters:
    ///   - id: The id of the item.
    ///   - position: One of the vertical positions. Without one, the content goes the shortest way until
    ///     all of the item shows. A horizontal position counts as none.
    ///   - animated: Whether the content glides there. From far away, it glides over the last two screens
    ///     only. If the reader turned on Reduce Motion, it is there at once.
    public func scrollToItem(
        _ id: AnyHashable,
        at position: UICollectionView.ScrollPosition,
        animated: Bool
    ) {
        guard let number = itemIDs[id] else {
            return
        }
        prepareScroll()
        let isAnimated = animated && isShown
        follower.handle(.rowOpened)
        itemScroll = ItemScroll(item: number, position: position, isGliding: isAnimated)
        animatedScroll = isAnimated ? .toItem : nil
        show(scrollAtOnce: !isAnimated)
    }

    /// Whether somebody can see the items, so that a scroll is worth an animation.
    private var isShown: Bool {
        window != nil && hasOpened
    }

    /// Ends all other scrolls, and makes the next step take only the time since this moment.
    private func prepareScroll() {
        updateViewport()
        noteScroll()
        endAppScroll()
        textAnchors = [:]
        if isDecelerating || isScrollAnimating {
            super.setContentOffset(contentOffset, animated: false)
        }
        if !layout.isAnimating {
            _ = secondsSinceLastFrame()
        }
    }

    private func show(scrollAtOnce: Bool) {
        setNeedsLayout()
        if scrollAtOnce {
            layoutIfNeeded()
        }
    }

    /// The ids of the items on the screen from top to bottom, also of those that a bar covers.
    ///
    /// Read it in `scrollViewDidScroll(_:)` to load older items before the reader gets to the first one.
    public var visibleItemIDs: [AnyHashable] {
        visibleItems.map(\.id)
    }

    /// The ids and the frames of the items on the screen from top to bottom, without margins.
    package var visibleItems: [(id: AnyHashable, frame: CGRect)] {
        layout.items(in: bounds.minY..<bounds.maxY).compactMap { place in
            items[place.id].map { ($0.id, place.frame) }
        }
    }

    /// Returns the frame of an item without its margins, in the coordinates of the content.
    ///
    /// The height is an estimate until the item comes near the screen.
    ///
    /// - Parameter id: The id of the item.
    /// - Returns: The frame, or `nil` if the view has no item with this id.
    public func frame(ofItem id: AnyHashable) -> CGRect? {
        itemIDs[id].flatMap { layout.place(of: $0)?.frame }
    }

    /// Takes the size of a document that changed.
    private func documentDidChange(
        _ document: MarkdownDocument,
        _ number: UInt64,
        movedBy shift: CGFloat
    ) {
        keepSelection(afterChangeOf: number)
        if !closingItems.contains(number) {
            noteVersion(of: document, number)
        }
        if collectedShifts != nil {
            collectedShifts?[number, default: 0] += shift
            return
        }
        if !textAnchors.isEmpty {
            noteScroll()
        }
        let anchor = textAnchors[number]
        let hasOtherContent = itemsWithOtherContent.contains(number)
        setSize(
            size(of: document, number, after: .moved(shift)),
            of: number,
            anchor: anchor?.item,
            isAnimated: hasOtherContent
        )
        if let anchor {
            keepInPlace(anchor)
            follower.handle(.rowOpened)
        }
        if !document.isHeightEstimated {
            textAnchors[number] = nil
        }
        forgetItemsWithKnownHeights()
        if documentViews[number] == nil && document.isComplete || follower.needsFrame {
            setNeedsLayout()
        }
    }

    /// Returns the size of a document in whole pixels, so that the next item and the edges of a
    /// background start at one.
    private func size(
        of document: MarkdownDocument,
        _ number: UInt64,
        after change: CoreCollectionLayout.ContentChange
    ) -> CoreCollectionLayout.Size {
        var extent: ClosedRange<CGFloat>?
        if huggedItems.contains(number), let lines = document.storage?.layout.extent {
            extent = -inPixels(-lines.lowerBound)...inPixels(lines.upperBound)
        }
        return .init(
            height: inPixels(document.height),
            extent: extent,
            change: change,
            isEstimated: document.storage?.layout.awaitsHeightsForWidth == true
        )
    }

    /// Gives items their sizes, some of them over some frames if they are on the screen.
    private func setSizes(
        _ sizes: [(id: UInt64, size: CoreCollectionLayout.Size)],
        anchor: UInt64? = nil,
        animating numbers: Set<UInt64>
    ) {
        let moving = Set(
            sizes.map(\.id).filter {
                numbers.contains($0) && showsOrWillShow($0)
            }
        )
        follow(layout.setSizes(sizes.filter { !moving.contains($0.id) }, anchor: anchor))
        if !moving.isEmpty {
            let movingSizes = sizes.filter { moving.contains($0.id) }
            follow(layout.setSizes(movingSizes, anchor: anchor, isAnimated: true))
            itemsWithOtherContent.formUnion(moving)
        }
    }

    /// Forgets the items with other content once they have their heights.
    private func forgetItemsWithKnownHeights() {
        itemsWithOtherContent = itemsWithOtherContent.filter { number in
            guard let document = items[number]?.content.document else {
                return needsView(number)
            }
            return document.isHeightEstimated
        }
    }

    /// Gives the items that were documents and are views of the app now their estimated heights.
    private func estimateHeights(ofViewsInPlaceOf earlier: [UInt64: Item], isAnimated: Bool) {
        var sizes: [(id: UInt64, size: CoreCollectionLayout.Size)] = []
        for (number, item) in earlier where item.content.document != nil {
            if case .view(_, let height, _) = items[number]?.content {
                let size = CoreCollectionLayout.Size(
                    height: inPixels(height),
                    change: .scaled,
                    isEstimated: true
                )
                sizes.append((number, size))
            }
        }
        guard !sizes.isEmpty else {
            return
        }
        setSizes(sizes, animating: isAnimated ? Set(sizes.map(\.id)) : [])
        for (number, _) in sizes {
            layout.setNeedsLayout(true, of: number)
        }
    }

    /// Takes the new size of an item.
    ///
    /// The views need no layout pass when only text below the screen grew. That text can still make the
    /// background around the text on the screen wider.
    private func setSize(
        _ size: CoreCollectionLayout.Size,
        of number: UInt64,
        anchor: UInt64? = nil,
        isAnimated: Bool = false
    ) {
        var movesText = false
        if case .moved(let distance) = size.change {
            movesText = distance != 0
        }
        guard let place = layout.place(of: number),
            size.height != place.frame.height || movesText || huggedItems.contains(number)
                || size.isEstimated != place.isEstimated
        else {
            return
        }
        noteScroll()
        let change = layout.setSizes([(number, size)], anchor: anchor, isAnimated: isAnimated)
        let growsBelow = place.frame.minY >= bounds.maxY && size.height > place.frame.height
        let isMoving = change.offsetShift != 0 || isTracking || isDecelerating
        if growsBelow, !huggedItems.contains(number), !isMoving {
            laterContentHeight = change.height ?? laterContentHeight
            placeViews()
        } else {
            follow(change)
        }
        if let end = layout.selection?.end.item, let last = layout.place(of: end)?.index,
            place.index <= last || huggedItems.contains(number)
        {
            setNeedsSelectionLayout()
        }
    }

    private var pixelScale: CGFloat {
        max(1, traitCollection.displayScale)
    }

    /// Returns a length in whole pixels that holds another one.
    private func inPixels(_ length: CGFloat) -> CGFloat {
        length.inPixels(pixelScale)
    }

    /// Returns a frame whose left edge lies at a pixel, which the middle of the view need not do.
    func atPixels(_ frame: CGRect) -> CGRect {
        var frame = frame
        frame.origin.x = (frame.origin.x * pixelScale).rounded() / pixelScale
        return frame
    }

    /// Moves the content with a change of the layout.
    ///
    /// The offset of the scroll view is in whole pixels, and the one of the layout is exact. In a
    /// bounce past an end, the scroll view keeps its distance from the one of the layout. The end can
    /// then have moved past the content on the screen, so the layout learns where the reader is.
    ///
    /// The views on the screen move first, because each finds the reader's place in its text from its
    /// own place at the new offset.
    ///
    /// - Parameters:
    ///   - change: What the layout changed.
    ///   - asksForPass: Whether the view lays out again, which it does already in a layout pass.
    private func follow(_ change: CoreCollectionLayout.Change, asksForPass: Bool = true) {
        let earlierOffset = change.offset - change.offsetShift
        let isInBounce =
            (isTracking || isDecelerating) && abs(contentOffset.y - earlierOffset) > 1
        let offset = isInBounce ? contentOffset.y + change.offsetShift : change.offset
        if let height = change.height {
            contentSize = CGSize(width: viewport.width, height: height)
        }
        placeViews()
        if contentOffset.y != offset, change.offsetShift != 0 || change.height != nil {
            moveOffset(to: offset)
        } else {
            knownOffset = contentOffset.y
        }
        if isInBounce {
            layout.scroll(to: knownOffset)
        }
        if asksForPass {
            setNeedsLayout()
        }
    }

    /// Scrolls for the layout or the follower, which UIKit tells the app during the call.
    ///
    /// The app can scroll elsewhere in that moment, which then counts as a scroll of its own. UIKit
    /// rounds an offset to whole pixels.
    private func moveOffset(to offset: CGFloat) {
        knownOffset = offset
        setOffset(offset)
        if abs(contentOffset.y - knownOffset) < 1 {
            knownOffset = contentOffset.y
        }
    }

    /// Scrolls also while the view gets another size.
    private func setOffset(_ offset: CGFloat) {
        let isMoving = isMovingOffset
        isMovingOffset = true
        contentOffset.y = offset
        isMovingOffset = isMoving
    }

    private func showLaterContentHeight() {
        if let height = laterContentHeight {
            contentSize = CGSize(width: viewport.width, height: height)
        }
    }

    /// Tells the follower whether a finger holds the content.
    ///
    /// UIKit ends the tracking of a finger that starts a selection. A trackpad scrolls without a touch.
    private func noteTouch() {
        let isHeldNow =
            isTracking || touchRecognizer.isTouched || isInTextInteraction
            || handleDrag?.isActive == true
        if isHeld != isHeldNow {
            isHeld = isHeldNow
            if isHeld {
                endAppScroll()
            }
            follower.handle(isHeld ? .touched : .letGo)
        }
    }

    /// Tells the layout and the follower where a scroll went since the last call.
    private func noteScroll() {
        noteTouch()
        let distance = contentOffset.y - knownOffset
        guard distance != 0, !isMovingOffset || abs(distance) >= 1 else {
            return
        }
        keepsFocusVisible = false
        textAnchors = [:]
        endAppScroll()
        onOtherScroll?()
        let goesOnByItself = isDecelerating || isScrollAnimating
        follower.handle(goesOnByItself ? .flung(distance) : .scrolled(distance))
        showLaterContentHeight()
        knownOffset = contentOffset.y
        layout.scroll(to: knownOffset)
        let end = contentSize.height + viewport.bottomInset - viewport.height
        if distance > 0, knownOffset > end - 1, !layout.distanceToEnd(from: knownOffset).isExact {
            follower.returnToEnd()
        }
    }

    /// Tells the follower whether text is selected, which keeps the text where it is.
    func noteSelection() {
        if layout.selection != passedSelection {
            passedSelection = nil
        }
        let hasSelectionNow = layout.selection != nil && passedSelection == nil
        if hasSelection != hasSelectionNow {
            hasSelection = hasSelectionNow
            follower.handle(hasSelection ? .textSelected : .selectionEnded)
        }
    }

    /// Tells the follower which documents are new or have changed.
    private func noteVersions() {
        for (number, item) in items where !closingItems.contains(number) {
            if let document = item.content.document {
                noteVersion(of: document, number)
            }
        }
    }

    /// The item with the topmost document on the screen, which is the one that the reader reads.
    private var topmostDocument: UInt64? {
        let top = contentOffset.y + viewport.topInset
        let shown = layout.items(in: top..<max(top, bounds.maxY))
        return shown.first { items[$0.id]?.content.document != nil }?.id
    }

    /// Tells the follower what happened to the text of a document.
    private func noteVersion(of document: MarkdownDocument, _ number: UInt64) {
        let version = DocumentVersion(
            document: ObjectIdentifier(document),
            updates: document.storage?.layout.updateCount ?? 0,
            replacements: document.storage?.replacementCount ?? 0,
            isComplete: document.isComplete,
            isEmpty: document.height == 0
        )
        let latest = knownVersions[number]
        guard latest != version else {
            return
        }
        knownVersions[number] = version
        guard let known = latest,
            known.document == version.document
        else {
            if !document.isComplete {
                follower.handle(.textGrew)
            }
            return
        }
        let hasOtherText = version.replacements > known.replacements
        let isRead = hasOtherText && topmostDocument == number
        if isRead {
            follower.handle(.documentReplaced)
        }
        let hasFirstText = !known.isComplete && known.isEmpty && !version.isEmpty
        let endsOrOpensAgain = known.isComplete != version.isComplete
        let hasUpdate = version.updates > known.updates || hasFirstText || endsOrOpensAgain
        if hasUpdate || hasOtherText && !isRead {
            follower.handle(document.isComplete ? .textFinished : .textGrew)
        }
    }

    /// Returns the time between the frame of the latest call and this one.
    ///
    /// The content moves by the times of the frames. A layout pass between two of them, as for new text,
    /// shows in the same frame as the one before it, so it takes no time.
    private func secondsSinceLastFrame() -> CFTimeInterval {
        let timeBetweenFrames = waitsForFrame ? latestStep : nil
        let now = max(frameTime ?? timeBetweenFrames ?? currentTime(), latestStep ?? 0)
        frameTime = nil
        defer { latestStep = now }
        return now - (latestStep ?? now)
    }

    /// Moves on the items that open or close.
    private func advanceAnimation(by seconds: CFTimeInterval, asksForPass: Bool) {
        guard layout.isAnimating else {
            return
        }
        follow(layout.advanceAnimation(by: seconds), asksForPass: asksForPass)
        removeClosedItems(layout.closedItems)
        if !layout.isAnimating, isVoiceOverRunning() {
            hasOtherElements = true
        }
        if layout.selection != nil {
            needsSelectionLayout = true
        }
    }

    /// Moves on everything that moves by itself, up to the time of this frame.
    private func moveOn(asksForPass: Bool) {
        let seconds = secondsSinceLastFrame()
        follower.glides = !reducesMotion()
        advanceAnimation(by: seconds, asksForPass: asksForPass)
        moveToItem(by: seconds)
        followEnd(by: seconds)
    }

    /// Moves the content to the item that the app scrolls to, or a part of the way in this frame.
    private func moveToItem(by seconds: CFTimeInterval) {
        guard let scroll = itemScroll, viewport.width > 0, !(scroll.isGliding && isHeld) else {
            return
        }
        guard let offset = layout.offset(ofItem: scroll.item, at: scroll.position) else {
            itemScroll = nil
            return
        }
        let distance = (offset * pixelScale).rounded() / pixelScale - contentOffset.y
        var step = distance
        if scroll.isGliding {
            step = follower.step(
                toItemAt: distance,
                height: viewport.height - viewport.topInset - viewport.bottomInset,
                seconds: seconds
            )
            itemScroll?.isGliding = abs(distance - step) > 0.5 * follower.pixel
        } else {
            follower.handle(.scrolled(step))
        }
        if step != 0 {
            moveContent(by: step)
        }
    }

    /// Goes on to the item that the app scrolled to if the rows on the screen took other heights.
    ///
    /// - Returns: Whether the content moved.
    private func stayAtItem() -> Bool {
        guard itemScroll?.isGliding == false else {
            return false
        }
        let offset = contentOffset.y
        moveToItem(by: 0)
        return contentOffset.y != offset
    }

    /// Forgets where the app scrolled to, because something else scrolls now.
    private func endAppScroll() {
        itemScroll = nil
        animatedScroll = nil
    }

    /// Tells the app that a scroll it animates is over, as UIKit does.
    private func postEndOfAnimatedScroll() {
        let isOver =
            switch animatedScroll {
            case .toItem: itemScroll?.isGliding != true
            case .toEnd: !isHeld && !follower.needsFrame
            case nil: false
            }
        if isOver {
            animatedScroll = nil
            delegate?.scrollViewDidEndScrollingAnimation?(self)
        }
    }

    /// Moves a reader who follows the end there, or a part of the way in this frame.
    private func followEnd(by seconds: CFTimeInterval) {
        let end = layout.distanceToEnd(from: contentOffset.y)
        let distance = follower.step(
            to: end,
            height: max(0, viewport.height - viewport.topInset - viewport.bottomInset),
            seconds: seconds
        )
        let moved = min(distance, end.height)
        if moved > 0 || end.height == 0 && follower.followsEnd {
            moveContent(by: moved)
        }
        let isMoving =
            moved < end.height && follower.needsFrame || layout.isAnimating
            || itemScroll?.isGliding == true && viewport.width > 0 && !isHeld
        if isMoving, !waitsForFrame, window != nil {
            waitsForFrame = true
            nextFrame { [weak self] time in
                self?.waitsForFrame = false
                self?.frameTime = time
                self?.setNeedsLayout()
            }
        }
    }

    /// Goes on to the end if the rows on the screen took other heights and the reader stays there.
    ///
    /// - Returns: Whether the content moved.
    private func stayAtEnd() -> Bool {
        guard follower.staysAtEnd else {
            return false
        }
        let distance = layout.distanceToEnd(from: contentOffset.y).reachableHeight
        moveContent(by: distance)
        return distance > 0
    }

    /// Scrolls down, or up by a negative distance, and takes the text at the top of the screen as the
    /// reader's place.
    private func moveContent(by distance: CGFloat) {
        if distance != 0 {
            showLaterContentHeight()
            let offset = contentOffset.y + distance
            layout.scroll(to: offset)
            moveOffset(to: offset)
        }
        layout.scroll(to: knownOffset)
    }

    /// The size of the view and its insets now, which the layout learns in the next pass.
    private var latestViewport: CoreCollectionLayout.Viewport {
        let insets = adjustedContentInset
        return .init(
            width: max(0, bounds.width - insets.left - insets.right),
            height: bounds.height,
            topInset: insets.top,
            bottomInset: insets.bottom,
            isRightToLeft: effectiveUserInterfaceLayoutDirection == .rightToLeft
        )
    }

    /// Whether the layout knows the parts of the view that bars or the keyboard cover now.
    private var hasLatestInsets: Bool {
        let insets = adjustedContentInset
        return insets.top == viewport.topInset && insets.bottom == viewport.bottomInset
    }

    /// Whether the end of the content moves with the lower edge of the view in the next pass, because
    /// the reader is there again at another size.
    private var movesWithEnd: Bool {
        follower.followsEnd && latestViewport != viewport
    }

    /// Gives the view another size without a move of the offset.
    ///
    /// UIKit moves the offset in every change of the frame, also if the bounds have got the size before.
    private func resize(_ change: () -> Void) {
        guard !isChangingSize else {
            change()
            return
        }
        noteScroll()
        isChangingSize = true
        change()
        isChangingSize = false
        if isAnimated, window != nil, latestViewport != viewport {
            layoutIfNeeded()
        }
    }

    /// Takes the size of the view and its insets.
    ///
    /// The app can scroll at the new size before the view lays out. The reader is then where the app
    /// scrolled to.
    private func updateViewport() {
        let latest = latestViewport
        guard latest != viewport else {
            return
        }
        let hasNewWidth = latest.width != viewport.width
        keepsFocusVisible = keepsFocusVisible || isVisible(focus?.frame)
        viewport = latest
        follower.handle(.resized)
        let change = layout.setViewport(latest)
        if contentOffset.y == knownOffset {
            follow(change)
        } else {
            noteScroll()
        }
        if hasNewWidth {
            contentSize.width = latest.width
            updateDocuments(measuring: huggedItems)
        }
    }

    /// Keeps the reader's place when a bar or the keyboard covers another part of the view.
    @_spi(UIKit) public override func adjustedContentInsetDidChange() {
        super.adjustedContentInsetDidChange()
        moveContentAsOnePiece(withEnd: movesWithEnd) { [self] in
            updateViewport()
            moveOn(asksForPass: true)
        }
    }

    @_spi(UIKit) public override func layoutSubviews() {
        super.layoutSubviews()
        let movesWithEnd = movesWithEnd
        moveContentAsOnePiece(withEnd: movesWithEnd) { [self] in
            updateViewport()
            noteScroll()
            moveOn(asksForPass: false)
        }
        showItemsAsOnePiece(withEnd: movesWithEnd)
        if keepsFocusVisible {
            keepsFocusVisible = false
            if let offset = offsetThatShowsFocus() {
                moveContentAsOnePiece(by: contentOffset.y - offset) { [self] in
                    setOffset(offset)
                    noteScroll()
                }
                showItemsAsOnePiece()
            }
        }
        postElementChange()
        postEndOfAnimatedScroll()
    }

    /// Shows the items on the screen, also after they took other heights there than expected.
    private func showItemsAsOnePiece(withEnd movesWithEnd: Bool = false) {
        let isAnimated = isAnimated
        moveContentAsOnePiece(withEnd: movesWithEnd) { [self] in
            showItems(laysOut: isAnimated)
            if stayAtEnd() {
                showItems(laysOut: isAnimated)
            }
            var steps = 0
            while steps < Self.mostStepsToItem, stayAtItem() {
                showItems(laysOut: isAnimated)
                steps += 1
            }
        }
        if itemScroll?.isGliding == false, viewport.width > 0, !layout.isAnimating {
            itemScroll = nil
        }
        fadingItems = []
    }

    /// The view of the app with the text field that has the focus, and the frame of the part of that
    /// field in the content that has to stay on the screen.
    private var focus: (item: ContentItemView, frame: CGRect)? {
        let space = viewport.height - viewport.topInset - viewport.bottomInset
        let height = space - 2 * Self.spaceBesideFocus
        for view in contentViews.values {
            if let frame = view.frameOfFocusedField(in: self, fitting: height) {
                return (view, frame)
            }
        }
        return nil
    }

    /// The heights of the content that no bar and no keyboard covers, as far as the layout knows.
    private var visibleHeights: Range<CGFloat> {
        let start = knownOffset + viewport.topInset
        return start..<max(start, knownOffset + viewport.height - viewport.bottomInset)
    }

    /// Returns whether a part of a frame shows.
    private func isVisible(_ frame: CGRect?) -> Bool {
        guard let frame else {
            return false
        }
        return visibleHeights.overlaps(frame.minY..<max(frame.maxY, frame.minY + 1))
    }

    /// Returns whether an item is on the screen or moves there.
    private func showsOrWillShow(_ number: UInt64) -> Bool {
        let place = layout.place(of: number)
        return isVisible(place?.shownFrame) || isVisible(place?.frame)
    }

    /// Returns the closest offset that shows the text field with the focus, or `nil` if the field shows
    /// or if the reader holds the content.
    ///
    /// UIKit scrolls there too, but only when the field gets the focus, and only after the keyboard has
    /// moved (iOS 27.2, 2026-12-31).
    private func offsetThatShowsFocus() -> CGFloat? {
        focus?.item.layoutIfNeeded()
        let visible = visibleHeights
        guard !isHeld, !isDecelerating, let frame = focus?.frame,
            frame.minY < visible.lowerBound || frame.maxY > visible.upperBound
        else {
            return nil
        }
        let below = frame.maxY + Self.spaceBesideFocus - visible.upperBound
        let above = min(0, frame.minY - Self.spaceBesideFocus - visible.lowerBound)
        let start = -viewport.topInset
        let height = laterContentHeight ?? contentSize.height
        let end = max(start, height - viewport.height + viewport.bottomInset)
        let offset = min(max(start, contentOffset.y + (below > 0 ? below : above)), end)
        return offset == contentOffset.y ? nil : offset
    }

    /// Lays out the documents on the screen, and the views of the app that some items did not have
    /// before.
    ///
    /// UIKit would do so after this layout pass and animate what changes in the views, also the text of
    /// a view that has just come on the screen.
    private func layoutViews(except earlierViews: [UInt64: ContentItemView]) {
        for view in documentViews.values {
            view.layoutIfNeeded()
        }
        for (number, view) in contentViews where earlierViews[number] !== view {
            view.layoutIfNeeded()
        }
    }

    /// Whether UIKit animates what the current call changes.
    private var isAnimated: Bool {
        UIView.areAnimationsEnabled && UIView.inheritedAnimationDuration > 0
    }

    /// Runs a change of the content, which then moves as one piece if the call is in an animation.
    ///
    /// UIKit would animate the offset and every view on its own. When the text above the screen gets
    /// another height, the text on the screen would then start far from where the reader saw it. So
    /// everything gets its new place at once, and the content slides there from its earlier place in
    /// the view. A view that also moves to the side starts at its earlier left edge.
    ///
    /// In the animation of a turn, UIKit lays a view out as soon as it gets another frame (iOS 27.2,
    /// 2026-12-31). A document would then look for the reader's place before the offset is there, so
    /// the change runs without the options of that animation.
    ///
    /// - Parameters:
    ///   - distance: How far the content moves down on the screen, or `nil` for the distance that keeps
    ///     the reader's place.
    ///   - movesWithEnd: Whether the end of the content moves with the lower edge of the view.
    ///   - change: Gives everything its new place.
    private func moveContentAsOnePiece(
        by distance: CGFloat? = nil,
        withEnd movesWithEnd: Bool = false,
        _ change: @escaping () -> Void
    ) {
        guard isAnimated else {
            change()
            return
        }
        let isAtKnownOffset = contentOffset.y == knownOffset
        let place = layout.placeInView
        let earlierViews = shownViews
        let earlierOffset = contentOffset.y
        let otherViews = viewsOfUIKit.map { ($0, $0.frame.offsetBy(dx: 0, dy: -earlierOffset)) }
        UIView.performWithoutAnimation {
            UIView.animate(
                withDuration: 0,
                delay: 0,
                options: .overrideInheritedOptions,
                animations: change
            )
        }
        for (number, shown) in shownViews {
            if let earlier = earlierViews[number], earlier.view === shown.view {
                moveToTheSide(shown.view, from: earlier.frame, to: shown.frame)
            }
        }
        let distance =
            distance
            ?? (isAtKnownOffset ? layout.distanceMoved(since: place, withEnd: movesWithEnd) : 0)
        guard distance != 0 else {
            return
        }
        UIView.performWithoutAnimation {
            layer.bounds.origin.y += distance
        }
        layer.bounds.origin.y -= distance
        for (view, earlier) in otherViews {
            let moved = view.frame.minY - contentOffset.y - earlier.minY
            if abs(moved) < abs(moved - distance) {
                move(view, from: earlier.offsetBy(dx: 0, dy: contentOffset.y + distance))
            }
        }
    }

    /// The views beside the items and their backgrounds.
    ///
    /// Some of them stay in place while the content scrolls, such as the blur below a bar. UIKit gives
    /// them a new place in the content for each offset, so they would slide with it.
    private var viewsOfUIKit: [UIView] {
        subviews.filter {
            !($0 is MarkdownSurfaceView || $0 is ContentItemView || $0 === backgroundContainer)
        }
    }

    /// Animates a view, which has its new place already, from an earlier frame.
    private func move(_ view: UIView, from earlier: CGRect) {
        let frame = view.frame
        UIView.performWithoutAnimation {
            view.frame = earlier
            view.layoutIfNeeded()
        }
        view.frame = frame
        view.layoutIfNeeded()
    }

    /// Animates a view, which has its new place already, from its earlier place at the side.
    ///
    /// A document starts at the leading edge of its text. The background of a section also starts at
    /// its earlier width.
    private func moveToTheSide(_ view: UIView, from earlier: CGRect, to frame: CGRect) {
        if view is SectionBackgroundView {
            guard earlier.minX != frame.minX || earlier.width != frame.width else {
                return
            }
            var start = frame
            start.origin.x = earlier.minX
            start.size.width = earlier.width
            move(view, from: start)
            return
        }
        let startsAtRight = viewport.isRightToLeft && view is MarkdownSurfaceView
        let shift = startsAtRight ? earlier.maxX - frame.maxX : earlier.minX - frame.minX
        if shift != 0 {
            UIView.performWithoutAnimation {
                view.center.x += shift
            }
            view.center.x -= shift
        }
    }

    /// The views that are shown now with the frames of their items and sections, by the numbers of
    /// those.
    private var shownViews: [UInt64: (view: UIView, frame: CGRect)] {
        var shown: [UInt64: (view: UIView, frame: CGRect)] = [:]
        for (number, view) in documentViews {
            shown[number] = (view, layout.place(of: number)?.frame ?? view.frame)
        }
        for (number, view) in contentViews {
            shown[number] = (view, view.frame)
        }
        for (number, view) in backgroundViews {
            shown[number] = (view, view.frame)
        }
        return shown
    }

    /// The heights of the content on the screen, also what an animation has not covered yet.
    ///
    /// The view has its final size and its final offset as soon as an animation starts. The reader
    /// sees the content where it was before, until the animation has moved it there. Animations that
    /// overlap can move in opposite directions, each at its own speed, so they do not make up for each
    /// other here.
    ///
    /// Heights far away do not count, as in a long scroll that the app animates. The view would have to
    /// show everything on the way.
    private var shownHeights: Range<CGFloat> {
        var (above, below, growth) = (CGFloat(0), CGFloat(0), CGFloat(0))
        for animation in layer.additiveAnimations(of: "bounds.origin") {
            let shift = (animation.fromValue as? NSValue)?.cgPointValue.y ?? 0
            above -= min(0, shift)
            below += max(0, shift)
        }
        for animation in layer.additiveAnimations(of: "bounds.size") {
            growth += max(0, (animation.fromValue as? NSValue)?.cgSizeValue.height ?? 0)
        }
        guard max(above, below) <= 2 * (bounds.height + growth) else {
            return bounds.minY..<bounds.maxY
        }
        return bounds.minY - above..<bounds.maxY + below + growth
    }

    /// Finds the items that have views.
    ///
    /// VoiceOver goes on to an element only once its view is there. So the items up to a screen beside
    /// those on the screen have views while it runs, as in a collection view (iOS 27.2, 2026-12-31). So do
    /// the one that it reads, which a growing text can move off the screen, and those beside that one.
    ///
    /// - Parameter read: The item that VoiceOver reads, or the one that it goes to.
    /// - Returns: The items, some of them twice while VoiceOver runs.
    private func itemsWithViews(read: UInt64?) -> [CoreCollectionLayout.Place] {
        let heights = shownHeights
        let shown = layout.items(in: heights)
        guard isVoiceOverRunning() else {
            return shown
        }
        let atTheirPlaces = shown.filter {
            $0.translation == .zero || heights.overlaps($0.frame.minY..<$0.frame.maxY)
        }
        let place = read.flatMap(layout.place(of:))
        return shown + items(beside: atTheirPlaces) + items(beside: place.map { [$0] } ?? [])
    }

    /// Returns items that lie below each other with those up to a screen above and below them.
    private func items(
        beside places: [CoreCollectionLayout.Place]
    ) -> [CoreCollectionLayout.Place] {
        guard let first = places.first, let last = places.last else {
            return []
        }
        let top = first.frame.minY - bounds.height
        let bottom = last.frame.maxY + bounds.height
        return layout.items(in: top..<max(top, bottom))
    }

    /// The item with the element that VoiceOver reads, or `nil` if it reads nothing in the view.
    private var itemThatVoiceOverReads: UInt64? {
        guard isVoiceOverRunning() else {
            return nil
        }
        var element = elementThatVoiceOverReads() as AnyObject?
        while let current = element, current !== self {
            if let view = current as? UIView, view.superview === self {
                return documentViews.first { $0.value === view }?.key
                    ?? contentViews.first { $0.value === view }?.key
            }
            element =
                (current as? UIView)?.superview ?? current.accessibilityContainer as AnyObject?
        }
        return nil
    }

    /// Shows the items on the screen in views and puts the others away.
    ///
    /// - Parameter laysOut: Whether the views lay out in this call, as in an animation.
    private func showItems(laysOut: Bool) {
        let earlierViews = contentViews
        let read = nextItemForVoiceOver ?? itemThatVoiceOverReads
        var places = itemsWithViews(read: read)
        for number in documentViews.keys where !places.contains(where: { $0.id == number }) {
            putAwayDocumentView(of: number)
        }
        for place in layout.farItems(beyond: bounds.height)
        where !places.contains(where: { $0.id == place.id }) {
            if let document = items[place.id]?.content.document {
                discardLines(of: document, at: place)
            } else if contentViews[place.id]?.hasFocus != true {
                putAwayContentView(of: place.id)
            }
        }
        while let place = places.first(where: { needsView($0.id) }) {
            showView(of: place.id)
            places = itemsWithViews(read: read)
        }
        if !hasOpened, !places.isEmpty, viewport.width > 0 {
            hasOpened = true
        }
        showBackgrounds()
        if isWaiting {
            idleQueue.add(self)
        }
        let place = layout.placeInView.text?.top ?? viewport.topInset
        let shown = shownHeights
        for view in documentViews.values {
            view.placeInScrollView = place
            view.shownHeightAbove = bounds.minY - shown.lowerBound
            view.shownHeightBelow = shown.upperBound - bounds.maxY
            view.updateAfterMove()
        }
        updateSelectionDisplay()
        if laysOut {
            layoutViews(except: earlierViews)
        }
    }

    /// Has the next layout pass put the highlights and the handles where the selected text is then.
    func setNeedsSelectionLayout() {
        needsSelectionLayout = true
        setNeedsLayout()
    }

    @_spi(UIKit) public override func tintColorDidChange() {
        super.tintColorDidChange()
        shownSelection = nil
        setNeedsSelectionLayout()
    }

    /// Leaves a finger on a handle to the gesture that moves the end of the selection.
    @_spi(UIKit) public override func gestureRecognizerShouldBegin(
        _ gestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        if handleDrag?.keepsTouch(from: gestureRecognizer) == true {
            return false
        }
        return super.gestureRecognizerShouldBegin(gestureRecognizer)
    }

    /// Returns the view for a touch, which is this one over text that the reader can select and at a
    /// handle of the selection.
    ///
    /// UIKit starts a selection only for a touch on the view of the text interaction, and not on a view
    /// inside it (iOS 27.2, 2026-12-29). Touches on links, boxes of tasks, buttons and views of the app
    /// go to those. A touch can also scroll the view, which gets its latest height first.
    @_spi(UIKit) public override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        showLaterContentHeight()
        let view = super.hitTest(point, with: event)
        guard let view, view !== self, isSelectable else {
            return view
        }
        if let document = view as? MarkdownSurfaceView, documentViews.values.contains(document),
            !document.reactsToTouch(at: convert(point, to: document))
        {
            if event?.isSecondaryClick == true {
                selectWord(atClick: point)
            }
            return self
        }
        if isAtHandle(point) {
            return self
        }
        if layout.selection == nil, event?.type == .touches {
            keepTextInteractionOutOfTouch()
        }
        return view
    }

    /// Whether the view can become the first responder, which it can while the reader can select
    /// its text.
    @_spi(UIKit) public override var canBecomeFirstResponder: Bool {
        isSelectable
    }

    /// Whether the view is the first responder, or becomes it when the finger lifts that selects text.
    ///
    /// UIKit cancels the press on a view that refuses to be the first responder (iOS 26.5 and 27.2
    /// simulators, 2026-12-30).
    @_spi(UIKit) public override var isFirstResponder: Bool {
        super.isFirstResponder || textTouch?.waitsForFirstResponder == true
    }

    /// Always `false`, so that VoiceOver reads the elements of the items one by one.
    ///
    /// A view that adopts `UITextInput` counts as one element as soon as an assistive technology runs
    /// (iOS 27.2, 2026-12-31).
    @_spi(UIKit) public override var isAccessibilityElement: Bool {
        get { false }
        set {}
    }

    /// The views of the items in their order, without those that close, and the scroll bar after them.
    ///
    /// Without this order, UIKit sorts the views by their places. It keeps the order from the moment in
    /// which a row begins to open, when its body lies where the next title is, and VoiceOver then leaves
    /// out the body (iOS 27.2, 2027-01-01).
    @_spi(UIKit) public override var accessibilityElements: [Any]? {
        get {
            let views = order.compactMap(view(of:))
            return views + viewsOfUIKit.filter { !$0.isHidden && $0.isAccessibilityElement }
        }
        set {}
    }

    /// Forgets a gesture that selected text when the view left its window.
    @_spi(UIKit) public override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            isInTextInteraction = false
            textTouch?.viewDidLeaveWindow()
            finishMotion()
        }
    }

    /// Stops being the first responder and ends the selection.
    @_spi(UIKit) public override func resignFirstResponder() -> Bool {
        let resigned = super.resignFirstResponder()
        if resigned, layout.selection != nil {
            inputDelegate?.selectionWillChange(self)
            layout.endSelection()
            selectionDidChange()
            inputDelegate?.selectionDidChange(self)
        }
        return resigned
    }

    /// Shows the backgrounds of the sections on the screen behind all other views.
    private func showBackgrounds() {
        guard !backgrounds.isEmpty || !backgroundViews.isEmpty else {
            return
        }
        let places = layout.sections(in: shownHeights)
            .filter { backgrounds[$0.id] != nil }
        for number in backgroundViews.keys where !places.contains(where: { $0.id == number }) {
            if let view = backgroundViews.removeValue(forKey: number) {
                view.isHidden = true
                spareBackgroundViews.append(view)
            }
        }
        for place in places {
            guard let background = backgrounds[place.id] else {
                continue
            }
            let view =
                backgroundViews[place.id] ?? spareBackgroundViews.popLast()
                ?? SectionBackgroundView(frame: .zero)
            backgroundViews[place.id] = view
            view.show(background)
            view.isHidden = false
            let frame = atPixels(place.frame)
            if view.frame != frame {
                view.frame = frame
            }
            view.alpha = place.opacity
            if view.superview == nil {
                containerOfBackgrounds().addSubview(view)
            }
        }
    }

    private func containerOfBackgrounds() -> UIView {
        if let backgroundContainer {
            return backgroundContainer
        }
        let container = UIView()
        container.isUserInteractionEnabled = false
        insertSubview(container, at: 0)
        backgroundContainer = container
        return container
    }

    /// Returns the view of an item, or `nil` for one without a view.
    private func view(of number: UInt64) -> UIView? {
        documentViews[number] ?? contentViews[number]
    }

    private func needsView(_ number: UInt64) -> Bool {
        switch items[number]?.content {
        case .document(let document, _, _):
            documentViews[number] == nil && document.scrollView === self
        case .view: contentViews[number] == nil
        case .text, nil: false
        }
    }

    private func showView(of number: UInt64) {
        defer { fadeIn(number) }
        switch items[number]?.content {
        case .document(let document, _, _): showDocument(document, of: number)
        case .view(let configuration, _, _): showView(configuration, of: number)
        case .text, nil: break
        }
    }

    /// Fades in the view of a new item if it does not open in an animation.
    private func fadeIn(_ number: UInt64) {
        guard let view = view(of: number),
            fadingItems.remove(number) != nil
        else {
            return
        }
        view.alpha = 0
        UIView.animate(withDuration: 0.2) {
            view.alpha = 1
        }
    }

    private func placeViews() {
        for (number, view) in documentViews {
            place(view, of: number)
        }
        for (number, view) in contentViews {
            place(view, of: number)
        }
    }

    /// Gives a view the frame of its item.
    ///
    /// A document is as wide as its layout, also in a narrower section, whose edges its lines do not
    /// reach.
    private func place(_ view: UIView, of number: UInt64) {
        guard let place = layout.place(of: number) else {
            return
        }
        let isContent = view is ContentItemView
        let frame = atPixels(isContent ? place.currentFrame : place.contentFrame)
        if view.frame != frame {
            view.frame = frame
        }
        if view.alpha != place.opacity {
            view.alpha = place.opacity
        }
        view.showTop(place.shownHeight == place.frame.height ? nil : place.shownHeight)
    }

    /// Adds a view above the backgrounds.
    private func add(_ view: UIView) {
        view.isHidden = false
        guard view.superview == nil else {
            return
        }
        if let backgroundContainer {
            insertSubview(view, aboveSubview: backgroundContainer)
        } else {
            insertSubview(view, at: 0)
        }
    }

    private func showDocument(_ document: MarkdownDocument, of number: UInt64) {
        let view = spareDocumentViews.popLast() ?? MarkdownSurfaceView(frame: .zero)
        view.watchesScrollView = false
        view.idleQueue = idleQueue
        view.appearance = document.appearance
        view.touchView = isSelectable ? self : nil
        view.onOpenLink = { [weak self] in self?.openLink($0, of: number) }
        view.showsLinkPreviews = showsLinkPreviews
        view.fadesNewContent = contentTransition.fadesNewContent
        if let environment {
            view.setRendererEnvironment(environment)
        }
        view.editMenu = MarkdownEditMenu { [weak self] in self?.menu($0, of: number, $1) }
        updateTaskResponder(of: view, number)
        view.onCardScroll = { [weak self] in
            if let self, layout.selection != nil {
                setNeedsSelectionLayout()
            }
        }
        place(view, of: number)
        add(view)
        view.document = document
        documentViews[number] = view
        if layout.selection != nil {
            knownSelectionRects[number] = nil
            needsSelectionLayout = true
        }
        restoreLines(of: document, number)
    }

    /// Opens a link in the document of an item.
    private func openLink(_ destination: String, of number: UInt64) {
        guard let url = URL(string: destination), let item = items[number] else {
            return
        }
        if let linkHandler {
            linkHandler(self, url, item.id)
        } else {
            window?.windowScene?.open(url, options: nil)
        }
    }

    /// Makes the boxes of the tasks in the view of an item react if the app handles them.
    private func updateTaskResponder(of view: MarkdownSurfaceView, _ number: UInt64) {
        guard taskHandler != nil, let storage = items[number]?.content.document?.storage else {
            view.taskResponder = nil
            return
        }
        let action = MarkdownTaskAction { [weak self] task in
            if let self, let item = items[number] {
                taskHandler?(self, task, item.id)
            }
        }
        view.taskResponder = TaskResponder(document: storage, taskAction: action)
    }

    /// Returns the app's menu for text in one item, whose actions VoiceOver offers, or `nil` for the
    /// menu of the system.
    private func menu(
        _ selection: MarkdownSelection,
        of number: UInt64,
        _ suggestedActions: [UIMenuElement]
    ) -> UIMenu? {
        guard let item = items[number] else {
            return nil
        }
        return editMenuProvider?(self, selection, [item.id], suggestedActions)
    }

    private func putAwayDocumentView(of number: UInt64) {
        guard let view = documentViews.removeValue(forKey: number) else {
            return
        }
        view.isHidden = true
        view.showHighlight([])
        view.onOpenLink = nil
        view.taskResponder = nil
        view.editMenu = nil
        view.document = nil
        spareDocumentViews.append(view)
    }

    /// Frees the lines of a document that is some screens away, which keeps its size and its text.
    ///
    /// One that still grows keeps them, because it would need them again for its next text. So does one
    /// with an end of the selection, which lies in one of the lines.
    private func discardLines(of document: MarkdownDocument, at place: CoreCollectionLayout.Place) {
        let near = bounds.insetBy(dx: 0, dy: -Self.screensWithLines * bounds.height)
        let isFar = place.frame.minY > near.maxY || place.frame.maxY < near.minY
        let ends = [layout.selection?.start.item, layout.selection?.end.item]
        guard isFar, document.isComplete, !document.isHeightEstimated, !ends.contains(place.id)
        else {
            return
        }
        documentsWithoutLines.insert(place.id)
        layout.setNeedsLayout(true, of: place.id)
        document.discardContentIfPossible()
    }

    /// Lays the lines of a document out again away from the main thread.
    private func restoreLines(of document: MarkdownDocument, _ number: UInt64) {
        guard documentsWithoutLines.remove(number) != nil else {
            return
        }
        layout.setNeedsLayout(false, of: number)
        document.storage?.layout.restoreLines()
    }

    /// Makes the view of the app for an item and gives the item its height.
    ///
    /// The code of the app can apply other sections meanwhile. The item can then be gone, have a view or
    /// show something else. A view for its latest configuration comes only once more, because an app that
    /// applies sections for each configuration would never let this end.
    private func showView(_ configuration: Item.ViewConfiguration, of number: UInt64) {
        let earlierUpdates = updateCount
        var view = newContentView(for: configuration(number, environment))
        if updateCount != earlierUpdates, case .view(let latest, _, _) = items[number]?.content {
            keepForOtherItems(view)
            view = newContentView(for: latest(number, environment))
        }
        guard contentViews[number] == nil, case .view = items[number]?.content else {
            keepForOtherItems(view)
            return
        }
        view.onHeightChange = { [weak self] height, isSeen in
            self?.setHeight(ofViewIn: number, to: height, isSeen: isSeen)
        }
        contentViews[number] = view
        layout.setNeedsLayout(false, of: number)
        add(view)
        if layout.selection != nil {
            setNeedsSelectionLayout()
        }
        let height = view.measure(at: layout.place(of: number)?.frame.width ?? 0)
        guard contentViews[number] === view else {
            return
        }
        place(view, of: number)
        setHeight(ofViewIn: number, to: height)
    }

    /// Whether the items below a view of the app follow it over some frames when it changes its height.
    ///
    /// SwiftUI does not tell whether it animates that change, so they follow it in any case, as the
    /// cells of a collection view do (iOS 27.2, 2026-12-31). A person who types into the view sees
    /// their text at once.
    private func movesHeight(ofViewIn number: UInt64) -> Bool {
        window != nil && UIView.areAnimationsEnabled && !reducesMotion()
            && contentViews[number]?.hasFocus != true
            && showsOrWillShow(number)
    }

    /// Gives the item of a view another height.
    ///
    /// If people have seen the view at its earlier height, what they see of it stays where it is, also
    /// below a finger that tapped a button in it.
    private func setHeight(ofViewIn number: UInt64, to height: CGFloat, isSeen: Bool = false) {
        if isVisible(contentViews[number]?.frameOfFocusedField(in: self, fitting: .infinity)) {
            keepsFocusVisible = true
        }
        let isMoving = layout.place(of: number).map { $0.translation != .zero } ?? false
        let changes = isSeen || isMoving || itemsWithOtherContent.contains(number)
        let takesTime = changes && !isAnimated && movesHeight(ofViewIn: number)
        if takesTime, !layout.isAnimating {
            _ = secondsSinceLastFrame()
        }
        let height = inPixels(height)
        let size = CoreCollectionLayout.Size(height: height, change: isSeen ? .moved(0) : .scaled)
        let anchor = isSeen ? itemThatStays(below: number, ofHeight: height) : nil
        setSize(size, of: number, anchor: anchor, isAnimated: takesTime)
        forgetItemsWithKnownHeights()
    }

    /// Returns the item that stays where it is when a view gets another height, or `nil` if the text at
    /// the top of the screen does, below the view or once the view is above it.
    ///
    /// A reader at the end stays there while a text grows. A person who taps a button at the lower end of
    /// a view, which then gets lower, sees the button and what follows stay, and the rest comes down.
    /// Otherwise the view itself stays with its upper edge.
    private func itemThatStays(below number: UInt64, ofHeight height: CGFloat) -> UInt64? {
        if follower.followsOtherContent, order.last != number {
            return order.last
        }
        guard let place = layout.place(of: number), isVisible(place.shownFrame) else {
            return nil
        }
        guard height < place.frame.height, place.frame.minY < bounds.minY + viewport.topInset,
            let next = index(of: number).map({ $0 + 1 }), next < order.count
        else {
            return number
        }
        return isVisible(layout.place(of: order[next])?.frame) ? order[next] : nil
    }

    private func putAwayContentView(of number: UInt64) {
        guard let view = contentViews.removeValue(forKey: number) else {
            return
        }
        keepForOtherItems(view)
        layout.setNeedsLayout(true, of: number)
    }

    /// Returns a view that shows a configuration, and uses one again that no item needs.
    private func newContentView(for configuration: any UIContentConfiguration) -> ContentItemView {
        guard let index = spareContentViews.lastIndex(where: { $0.supports(configuration) }) else {
            return ContentItemView(configuration)
        }
        let view = spareContentViews.remove(at: index)
        view.reuse(for: configuration)
        return view
    }

    /// Hides a view of the app until another item needs one, or removes it if no other item can use it.
    private func keepForOtherItems(_ view: ContentItemView) {
        guard view.fitsOtherItems else {
            view.onHeightChange = nil
            view.removeFromSuperview()
            return
        }
        view.putAway()
        spareContentViews.append(view)
        if spareContentViews.count > Self.maximumSpareContentViews {
            spareContentViews.removeFirst().removeFromSuperview()
        }
    }
}

/// An item that stays where the reader sees it.
private struct Anchor {
    let item: UInt64

    /// The distance of the item from the top of the screen.
    let top: CGFloat
}

/// A scroll to an item that the app asked for.
///
/// Items on the way get their heights only as they come near the screen, so the view looks for the item
/// again in each frame.
private struct ItemScroll {
    let item: UInt64
    let position: UICollectionView.ScrollPosition

    /// Whether the content is still on its way in an animation.
    ///
    /// Otherwise it goes to the item at once, also while the item opens or the rows on the screen take
    /// other heights.
    var isGliding: Bool
}

/// Where the app scrolls to with an animation.
private enum AnimatedScroll {
    case toItem, toEnd
}

/// How far the text of a document has come.
private struct DocumentVersion: Equatable {
    let document: ObjectIdentifier

    /// How many times it got more text or ended, without the first text, the end of an empty document
    /// and the text that opens a finished one again.
    let updates: UInt64

    /// How many times another text took its place.
    let replacements: UInt64

    let isComplete: Bool
    let isEmpty: Bool
}

extension CGFloat {
    /// Returns a length in whole pixels that holds another one.
    fileprivate func inPixels(_ scale: CGFloat) -> CGFloat {
        (self * scale).rounded(.up) / scale
    }
}

extension NSDirectionalEdgeInsets {
    fileprivate func inPixels(_ scale: CGFloat) -> NSDirectionalEdgeInsets {
        NSDirectionalEdgeInsets(
            top: top.inPixels(scale),
            leading: leading.inPixels(scale),
            bottom: bottom.inPixels(scale),
            trailing: trailing.inPixels(scale)
        )
    }
}

extension MarkdownScrollView.Section {
    fileprivate var coreAlignment: CoreCollectionLayout.HorizontalAlignment {
        switch alignment {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }
}

extension MarkdownScrollView: IdleWork {
    /// Whether an item near the screen waits for its view or its lines.
    package var isWaiting: Bool {
        window != nil && viewport.width > 0 && layout.nextItem(within: bounds.height) != nil
    }

    package func doNextPiece() {
        guard let place = layout.nextItem(within: bounds.height) else {
            return
        }
        if let document = items[place.id]?.content.document {
            restoreLines(of: document, place.id)
        } else {
            noteScroll()
            showView(of: place.id)
        }
    }
}
