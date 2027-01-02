import CRorkMarkdown
package import UIKit

/// The layout of one document, kept up to date as its blocks change.
///
/// The core splits each block into elements and stacks their layout fragments from top to bottom.
/// After a change, only the elements from the first changed one to the end of each changed block
/// lay out again, so the time that an update at the end of a block takes does not grow with the
/// block. The layout runs off the main actor, one job at a time. Each job takes the waiting blocks
/// near the visible area, and then the others nearest to it until their text reaches a budget, so
/// that a new width or style shows on screen before the rest of the document lays out. Changes that
/// arrive while a job runs wait for a later job, and an element keeps its earlier layout until its
/// new one is ready.
///
/// Until a document is first laid out, its blocks have heights estimated from the width of their
/// text, its paragraphs and its line breaks. A view that is about to show the document calls
/// ``ensureLayout(in:followsAnchor:)``, which lays out the fragments in the visible area on the
/// main actor, so the first frame already shows text. While ``synchronousBudget`` lasts, it lays
/// out more fragments from the top. Jobs lay out the rest, and each swaps in the exact heights of
/// its blocks at once. A view that takes its height from the document calls ``layoutFromTop()``
/// before it reports its size, so that a short document needs no estimate. A scroll can show blocks
/// with estimated heights before the job reaches them, and the view then lays out their visible
/// fragments the same way. If changes start a new generation, the document drops every layout and
/// starts over this way, so it never shows the lines of the text that a reset replaced.
///
/// Every change reports how far it moved the content at ``anchor``, so that a scroll view can keep
/// the content the reader is looking at where it is.
///
/// The core keeps the blocks and decides their places. This class starts its jobs, answers its
/// questions, and brings the views of the app and the code highlighter up to date.
@MainActor
package final class DocumentLayout {
    /// The largest height in points of a run of lines that draws as one tile.
    ///
    /// A tile draws in one piece on the main thread, so its height limits how long a frame can take
    /// for text that is not on screen yet.
    package nonisolated static let maximumTileHeight: CGFloat = 192

    /// How far a line's box may lie outside a tile for it to draw the line, in points, because a
    /// line's ink can reach past its box.
    nonisolated static let lineReach: CGFloat = 48

    /// The most in points that drawing can move the ink of a line down.
    ///
    /// Drawing puts a line on the next whole pixel, which lies up to half a point lower at 2 pixels
    /// per point.
    nonisolated static let drawingShift: CGFloat = 0.5

    /// The most UTF-16 code units of source in an element that a first layout lays out on the main
    /// actor.
    ///
    /// A longer element, such as a paragraph several screens long, waits for the next job, so that
    /// one element cannot stall a frame.
    package nonisolated static let largestSynchronousElement = 2_048

    /// The width in points that the text wraps at.
    package private(set) var width: CGFloat

    /// The fonts, colors and spacing that the document lays out text in.
    ///
    /// After ``setStyle(_:)``, a built-in block with laid-out text keeps the style of that layout
    /// until a layout job lays it out again. Its padding, background and code card keep that style
    /// too.
    package private(set) var style: LayoutStyle

    /// The height in points of the whole document, with estimated heights for blocks that are not
    /// laid out yet.
    package var height: CGFloat { state.height }

    /// Whether a new width gives every block an estimated height at once, also after a view has
    /// drawn the document.
    ///
    /// Turn it on for a document in a collection view or a table view. Both ask each row for its
    /// height as soon as the row's width changes, and place the reader by the answer. Without it,
    /// the document keeps its height and its layouts at the old width until a layout job has laid
    /// it out at the new one.
    package var estimatesNewWidths = false

    /// Whether the blocks outside the visible area keep their heights at a new width until
    /// ``updateHeightsOffScreen()``.
    package var keepsHeightsOffScreen: Bool { state.keeps_heights_off_screen }

    /// How long the first layout may run on the main actor beyond the visible fragments.
    ///
    /// Documents that first appear within a frame of each other share this time, so that a
    /// collection view showing several of them at once stalls for about one budget.
    package var synchronousBudget: Duration = .milliseconds(4)

    /// The distance in points from the top of the document to the content that should stay in
    /// place, such as the top of the visible area.
    ///
    /// Each change that moves this content also moves the anchor with it. Several changes before
    /// the view sets the anchor again then report the distance of the same content.
    package var anchor: CGFloat {
        get { core.anchor }
        set { core.anchor = newValue }
    }

    /// The first and the last fragment of the text that the reader selected, or `nil` without a
    /// selection.
    ///
    /// Their blocks and those in between keep their layouts at a new width until the new ones are
    /// ready, so the selection stays and a copy meanwhile has all of its text.
    package var selectedFragments: (first: LayoutFragmentID, last: LayoutFragmentID)? {
        get { core.selection }
        set { core.selection = newValue }
    }

    /// The height in points of the area that a view shows, from ``anchor`` down.
    ///
    /// Layout jobs lay out the blocks in this area and a screen above and below it ahead of the
    /// rest of the document. A document that no view has shown keeps 0, and a job then takes every
    /// block that waits.
    package var visibleHeight: CGFloat {
        get { core.visibleHeight }
        set { core.visibleHeight = newValue }
    }

    /// The heights in points from the top of the document that a view shows when its scroll view
    /// shows the end of its content, or `nil` when the view then shows none of the document.
    ///
    /// A scroll view that keeps its end in view, such as one anchored at the bottom, can move there
    /// in the frame that gives the document its exact height. Layout jobs lay out this area
    /// together with the visible one, so that the move does not show blocks that still have
    /// estimated heights or an earlier width.
    package var scrollEndArea: Range<CGFloat>? {
        get { core.scrollEndArea }
        set { core.scrollEndArea = newValue }
    }

    /// Called after the layout changes, with the distance in points that the content at
    /// ``anchor`` moved down.
    ///
    /// The document calls it before the handlers that ``addChangeObserver(_:handler:)`` added.
    package var onChange: ((_ anchorShift: CGFloat) -> Void)?

    /// The views that show the document, by the identities of their owners, and the handlers they
    /// added.
    private var changeObservers: [ObjectIdentifier: ChangeObserver] = [:]

    /// The owner of ``anchor``, which alone receives the distance that the content at the anchor
    /// moved.
    ///
    /// The view that sets ``anchor`` from its visible area sets this too. It is `nil` before a view
    /// sets the anchor and after that view stops showing the document. Until another view sets the
    /// anchor, every handler then receives zero.
    package weak var anchorOwner: AnyObject?

    /// Whether ``anchor`` is at the text that a collection view or a table view kept in place at its latest
    /// new width.
    ///
    /// It is so until a view sets the anchor again.
    package var isAnchorFromNewWidth = false

    /// Called after a change of ``height``, with the height before it.
    ///
    /// The call comes in the run-loop turn that commits the change, after ``onChange``, so a host
    /// that resizes its row here never shows the row at a height other than the one that the
    /// document's views show.
    package var onHeightChange: ((_ oldHeight: CGFloat) -> Void)?

    /// The height that ``onHeightChange`` last reported.
    private var reportedHeight: CGFloat = 0

    /// Counts the changes that the document reported to its views, so a view can tell whether it
    /// shows the latest layout.
    package private(set) var revision: UInt64 = 0

    /// The height that the views round the places of the content from, in points from the top of
    /// the document.
    ///
    /// The document moves it with the content at ``anchor``. A change above that content then moves
    /// everything below by the same number of whole pixels.
    package var pixelOrigin: CGFloat { state.pixel_origin }

    /// Called after the core failed and the document lost its text, so that the host shows it again
    /// in another way.
    var onFailure: (() -> Void)?

    /// Adds a handler that the document calls after each change of its layout, until the owner
    /// removes it or goes away.
    ///
    /// Each view that shows the document adds one, so every view updates after a change even when
    /// two views show the document at once. The handler of ``anchorOwner`` receives the distance
    /// that the content at ``anchor`` moved. The others receive zero, because the anchor follows
    /// another view's visible area.
    ///
    /// - Parameters:
    ///   - owner: The view that shows the document. The document keeps a weak reference to it, and
    ///     a second call for the same owner replaces its handler.
    ///   - handler: Called with the distance in points that the content at the anchor moved
    ///     down.
    package func addChangeObserver(
        _ owner: UIView,
        handler: @escaping (_ anchorShift: CGFloat) -> Void
    ) {
        changeObservers[ObjectIdentifier(owner)] = ChangeObserver(owner: owner, handler: handler)
    }

    /// Removes the handler that a view added with ``addChangeObserver(_:handler:)``.
    ///
    /// - Parameter owner: The view that stops showing the document.
    package func removeChangeObserver(_ owner: UIView) {
        changeObservers[ObjectIdentifier(owner)] = nil
        if anchorOwner === owner {
            anchorOwner = nil
        }
    }

    /// Whether more than one view in a window shows the document.
    ///
    /// A view outside a window draws nothing, such as a view that SwiftUI only measures.
    private var showsInSeveralViews: Bool {
        changeObservers.values.lazy.filter { $0.owner?.window != nil }.prefix(2).count > 1
    }

    /// Calls ``onChange`` and the handler of every view that shows the document.
    private func notifyChange(_ anchorShift: CGFloat) {
        revision += 1
        onChange?(anchorShift)
        for (id, observer) in changeObservers {
            guard let owner = observer.owner else {
                changeObservers[id] = nil
                continue
            }
            observer.handler(anchorOwner === owner ? anchorShift : 0)
        }
    }

    /// Whether ``height`` can still change without a new change to the document.
    ///
    /// The height holds estimates while the text waits for a parse off the main actor and while a
    /// block has fragments that are not laid out. A parse that ``waitForEdit()`` announced, layout
    /// work that waits or runs, and views that a renderer still builds for code blocks can change
    /// it as well. So can a renderer's view that has no measurement at the current width, or new
    /// lines that wait for the next frame to reach it.
    package var isHeightEstimated: Bool {
        customBlockViews.isBuilding || customBlockViews.hasChanges
            || firstScreenGeneration != nil
            || core.read(true) { rmd_document_layout_is_height_estimated($0, $1) }
    }

    /// Whether a block still has an estimated height, or one of an earlier width or style.
    ///
    /// The document then takes another height without new text. A layout job for new text does not
    /// count. Neither does a renderer's view that has no measurement yet, because one far from the
    /// visible area waits until the reader scrolls there.
    package var awaitsHeightsForWidth: Bool {
        core.read(true) { rmd_document_layout_awaits_heights_for_width($0, $1) }
    }

    /// From where to where the text reaches in ``width``, or `nil` if a part of the document takes all
    /// of it.
    ///
    /// Code blocks, tables, thematic breaks, blocks with a background and views of the app do. So
    /// does text that still has the layout of another width, and text without a layout that is
    /// estimated at more than a line.
    package var extent: ClosedRange<CGFloat>? {
        let empty = RmdDocumentExtent(left: 0, right: 0, fills_width: true)
        let extent = core.read(empty) { rmd_document_layout_extent($0, $1) }
        return extent.fills_width ? nil : extent.left...extent.right
    }

    /// The highlighter that colors code blocks, or `nil` to show code in the code style's color.
    ///
    /// The document calls the highlighter off the main actor each time a line of a code block ends,
    /// and once more for a block whose last line has no line break when ``isComplete`` turns
    /// `true`. Each block has at most one call at a time, and lines that end during a call wait for
    /// it to return, so a block gets one more call with its newest lines and not one for each line.
    /// After each call, the block waits as long as the call took before it calls again, so the
    /// calls for one block take at most half of one core however slow the highlighter is. A block
    /// lays out again from the first fragment whose colors changed. Another highlighter clears
    /// every block's colors and calls the new one. If a change gives a block another language or
    /// alters lines that a call received, the block clears its colors too, and a call that started
    /// before colors nothing.
    package var codeHighlighter: CodeHighlighter? {
        didSet {
            if codeHighlighter != oldValue {
                codeHighlighting.stopSharingColors()
                reloadCodeColors()
            }
        }
    }

    /// Drops the colors of every code block and calls the latest highlighter for it.
    private func reloadCodeColors() {
        guard !putsAside({ $0.reloadCodeColors() }) else {
            return
        }
        for block in codeBlocks {
            codeHighlighting.didDropColors(of: block)
            core.record { rmd_document_layout_set_highlighted_lines($0, block.id, false, 0) }
            if callbacks.codeColors.removeValue(forKey: block) != nil {
                colorsDidChange(of: block, fromLine: 0, hasColors: false)
            }
            codeHighlighting.highlightIfNeeded(block, in: self)
        }
        endChange()
    }

    /// Whether the highlighter also colors code that is too long for ``recentCodeColors``.
    ///
    /// A document that is laid out before a view shows it leaves such code alone, because the view
    /// would not find the colors and so not take the block.
    package var highlightsLongCode = true

    /// The colors of finished code that this document shares with other views, or `nil` to always
    /// call the highlighter.
    ///
    /// A finished block that gets its first colors takes them from here in the same turn of the
    /// main actor if another view had the same code. The colors of a block that is still
    /// streaming never go in.
    package var recentCodeColors: RecentCodeColors?

    /// The blocks that this document shares with the other views of a frame before it first shows,
    /// or `nil` to lay out every block itself.
    package var recentBlockLayouts: RecentBlockLayouts?

    /// The text of ``recentBlockLayouts`` that this document shows, or `nil` once it was on screen.
    ///
    /// The layouts of the text stay in the store alone, so that a document that never comes on
    /// screen does not keep them.
    var preparedText: (text: String, mathDelimiters: MarkdownMathDelimiters)?

    /// The renderers of the app that draw code blocks in place of the built-in block, the first one
    /// to try first.
    ///
    /// The first renderer that draws a block's language draws the block. A renderer of closed
    /// blocks takes a block once a later block starts or the document is complete, and the built-in
    /// block draws it until then. A streaming renderer takes a block when it appears. Other
    /// renderers drop every block's view and take the blocks again.
    package var codeBlockRenderers: [CodeBlockRenderer] = [] {
        didSet {
            if !codeBlockRenderers.elementsEqual(oldValue, by: { $0.isSame(as: $1) }) {
                reloadCustomBlocks()
            }
        }
    }

    /// Gives every code block the view that the latest renderers draw for it.
    private func reloadCustomBlocks() {
        guard !putsAside({ $0.reloadCustomBlocks() }) else {
            return
        }
        let hasViews = !codeBlockRenderers.isEmpty
        let change = core.change { rmd_document_layout_code_views_changed($0, hasViews, $1) }
        handleEvents()
        for block in codeHighlighter == nil ? [] : codeBlocks {
            codeHighlighting.highlightIfNeeded(block, in: self)
        }
        report(change)
        endChange()
    }

    /// The renderer of the app that draws images, or `nil` to show the alternative text of every
    /// image.
    package var imageRenderer: ImageRenderer? { callbacks.documentImageRenderer }

    /// Draws the images with another renderer.
    ///
    /// The blocks with images lay out again in a layout job from their first fragment with one.
    /// Until then they keep the boxes that they show. The parts of blocks that are not laid out get
    /// new estimated heights at once, and the document reports how far they moved the text at the
    /// anchor. A renderer of the same type that is equal to the current one changes nothing.
    package func setImageRenderer(_ renderer: ImageRenderer?) {
        guard !putsAside({ $0.setImageRenderer(renderer) }),
            !ImageRenderer.isSame(renderer, imageRenderer)
        else {
            return
        }
        callbacks.documentImageRenderer = renderer
        updateImages()
        endChange()
    }

    /// Lets the blocks with images wait for another layout.
    ///
    /// - Parameter source: The address in UTF-8 whose images changed, or `nil` for all images.
    private func updateImages(at source: [UInt8]? = nil) {
        let showsImages = imageRenderer != nil
        let length = source?.count ?? 0
        let change = core.change {
            rmd_document_layout_images_changed($0, showsImages, source, length, $1)
        }
        report(change)
    }

    /// The sizes that the views of the images told for their pictures.
    ///
    /// The images get boxes by the sizes in ``callbacks``, which are earlier ones until
    /// ``takePictureSizes()`` runs.
    private var pictureSizes = PictureSizes()

    /// Remembers the size that the view of an image told for its picture, until
    /// ``takePictureSizes()`` gives the images new boxes.
    ///
    /// It changes nothing in the layout, so a view can tell its size while the surface lays it out.
    /// The document also remembers the picture of an image that has a size from its renderer. Another
    /// renderer can leave the size to the picture later, and a view that goes on does not tell it
    /// again.
    func rememberPictureSize(_ size: CGSize, from host: ImageHost) {
        pictureSizes.take(size, of: host.image, repeats: &host.repeatsSizes)
    }

    /// Forgets the pictures that an earlier text had, once the blocks of the text that took its place
    /// are there.
    private func forgetEarlierPictures() {
        guard pictureSizes.resets != state.reset_count, !state.waits_for_text else {
            return
        }
        let boxesAreCurrent = pictureSizes.known === callbacks.documentImageSizes
        core.withPointer { pictureSizes.forgetEarlierText(of: $0) }
        pictureSizes.resets = state.reset_count
        if boxesAreCurrent {
            callbacks.documentImageSizes = pictureSizes.known
        }
    }

    /// Gives the images new boxes in a layout job if a view told a size that changes any.
    ///
    /// While the columns of a table stay, each picture lays out only the rows from the first to the
    /// last one that holds its address. Only the views near what the reader sees tell sizes, so a
    /// long or a wide table brings no more addresses at once than a small one. In a table of 1,000
    /// rows, 35 pictures that arrived together took a fifth of the instructions that one layout of all
    /// images took, and the main thread as long (iOS 27.2 simulator, 2027-01-02).
    package func takePictureSizes() {
        guard pictureSizes.known !== callbacks.documentImageSizes,
            !putsAside({ $0.takePictureSizes() })
        else {
            return
        }
        callbacks.documentImageSizes = pictureSizes.known
        for source in pictureSizes.takeChangedSources() {
            updateImages(at: source)
        }
        endChange()
    }

    /// Whether the text of the latest changes is final, so that the last line of each code block
    /// counts as ended even without a line break.
    package private(set) var isComplete = false

    /// How many times the document has got more text or has ended since its first text, as a
    /// document that streams does.
    ///
    /// A new layout of the same text does not count. Checked or unchecked task boxes, or text that
    /// replaces the text before it, as in a cell that a list uses again, count only if they end the
    /// document.
    package var updateCount: UInt64 { state.update_count }

    /// Names a block, unless another one has taken its id since.
    struct BlockVersion: Hashable {
        let id: UInt64
        let version: UInt64
    }

    /// The document in the core.
    private(set) var core: CoreDocumentLayout

    /// Returns what a call finds that needs the document in the core and changes nothing there.
    package func withCore<Result>(_ body: (OpaquePointer?) -> Result) -> Result {
        core.withPointer(body)
    }

    /// Calls an export that reads the document and can ask the app.
    func ask(_ export: (OpaquePointer?) -> RmdStatus) {
        core.ask(()) { document, _ in export(document) }
    }

    /// The answers to what the core asks on the main actor.
    private let callbacks: LayoutCallbacks

    /// What the document is like after the latest call of the core.
    private var state: RmdDocumentLayoutState { core.state }

    /// The changes that a renderer of the app asked for while the core worked on another one.
    private var waitingChanges: [@MainActor (DocumentLayout) -> Void] = []

    /// Whether the next change is the one that waited the longest, which goes ahead of the others.
    private var isMakingWaitingChange = false

    /// Whether the document makes the changes that waited now, one after the other.
    private var isApplyingWaitingChanges = false

    /// The views that ``codeBlockRenderers`` draw, by the ids of their blocks.
    private var customBlocks: [UInt64: CustomBlock] = [:]

    /// The renderers that the core asked about since the latest events, by the language of a block.
    private var askedRenderers: [[UInt8]?: CodeBlockRenderer] = [:]

    private var isPerformingLayout = false

    /// The task of the layout job that runs off the main actor, or `nil` while none runs.
    ///
    /// A new ``layoutGeneration`` cancels it, and the job then stops after the fragment that it
    /// lays out, because the document drops its results.
    private var job: Task<Void, Never>?

    /// The generation of the job that lays out the visible blocks ahead of the rest, or `nil` when
    /// no such job runs.
    private var firstScreenGeneration: UInt64?

    /// Whether a job lays out the visible blocks of a document that a parse off the main actor
    /// gave.
    ///
    /// A view draws nothing of the document until the job ends, because the blocks still have
    /// estimated heights and places.
    package var waitsForFirstScreen: Bool { state.waits_for_first_screen }

    /// Whether the job for the first screen has ended and its results wait for the next frame,
    /// which installs them.
    package var firstScreenIsReady: Bool {
        waitsForFirstScreen && readyFirstScreenGeneration == state.generation
    }

    /// The layout generation of the first screen whose job ended and whose results wait for the
    /// next frame, or `nil` when none wait.
    private var readyFirstScreenGeneration: UInt64?

    /// The generation and the number of resets of the document that ``job`` and the views of the
    /// app belong to.
    private var knownLayout: (generation: UInt64, resets: UInt64) = (0, 0)

    /// The number of resets that made a block id name a different block.
    ///
    /// A view that keeps state for a block by its id drops that state when the count changes.
    package var resets: UInt64 { earlierResets + state.reset_count }

    /// The number of resets before the document last started over after a failure of the core.
    private var earlierResets: UInt64 = 0

    /// Whether the document has started over since the host last changed its text, its style or its
    /// width.
    ///
    /// If the core fails again before the next change, the document stays empty. The core would only
    /// fail in the same way, and a view would lay the document out again without an end.
    private var hasStartedOver = false

    /// Whether the last reset removed the text at ``anchor``.
    ///
    /// It is `false` if the anchor lay above or below the document, because the reset then only
    /// moved the text at the anchor. It is also `false` if the document had no blocks, as while it
    /// waits for the blocks of a parse off the main actor.
    package var lastResetRemovedTextAtAnchor: Bool { state.last_reset_removed_anchor }

    /// The calls of ``waitForLayout()`` that wait, from the first to the last, with a number each.
    private var idleWaiters: [(number: Int, continuation: CheckedContinuation<Void, Never>)] = []
    private var idleWaiterCount = 0

    /// The end of the time that first layouts share, or `nil` before the first one.
    ///
    /// Tests set it to `nil` to give a layout all of its own time.
    static var sharedFirstLayoutDeadline: ContinuousClock.Instant?

    /// Starts each layout job on the main actor some time after the document asks for it.
    private let schedule: JobScheduler

    /// Waits after each highlighter call before its block may call the highlighter again.
    private let pause: HighlightPause

    /// The calls of ``codeHighlighter`` for the blocks.
    private var codeHighlighting: CodeHighlighting

    /// The views that ``codeBlockRenderers`` draw for the blocks.
    private var customBlockViews: CustomBlockViews

    /// Runs work at the start of the next frame, such as the update of the views that show
    /// blocks while they stream.
    ///
    /// A view that shows the document schedules its own work for the next frame here too, so that a
    /// test that chooses when a frame starts also chooses when that work runs.
    package let nextFrame: FrameScheduler

    /// A function that runs the start of a layout job on the main actor later, such as in a new
    /// task.
    package typealias JobScheduler =
        @MainActor (
            _ start: @escaping @MainActor @Sendable () -> Void
        ) -> Void

    /// A function that returns once a duration has passed, such as by sleeping.
    package typealias HighlightPause = @MainActor (_ duration: Duration) async -> Void

    /// A function that runs work on the main actor at the start of the next frame.
    package typealias FrameScheduler = @MainActor (_ work: @escaping @MainActor () -> Void) -> Void

    /// Creates an empty document.
    ///
    /// - Parameters:
    ///   - width: The width in points that the text wraps at. A negative width counts as 0.
    ///   - style: The fonts, colors and spacing of the document.
    ///   - schedule: Runs the start of each layout job later. A job takes the blocks that wait
    ///     for layout when it starts, so blocks that a first layout lays out before then stay out
    ///     of it. Tests pass their own function to choose that moment.
    ///   - pause: Waits as long as a highlighter call took before the block calls the highlighter
    ///     again. Tests pass their own function to see each wait without waiting.
    ///   - nextFrame: Runs work at the start of the next frame, when the views that show blocks
    ///     while they stream take the changes of their blocks. Tests pass their own function to
    ///     choose when a frame starts.
    package init(
        width: CGFloat,
        style: LayoutStyle,
        schedule: @escaping JobScheduler = { start in Task { start() } },
        pause: @escaping HighlightPause = { duration in try? await Task.sleep(for: duration) },
        nextFrame: @escaping FrameScheduler = { NextFrame.main.schedule($0) }
    ) {
        let width = max(0, width)
        self.width = width
        self.style = style
        callbacks = LayoutCallbacks()
        core = CoreDocumentLayout(
            width: width,
            style: CoreDocumentStyle(style),
            callbacks: callbacks
        )
        self.schedule = schedule
        self.pause = pause
        codeHighlighting = CodeHighlighting(schedule: schedule, pause: pause)
        customBlockViews = CustomBlockViews(schedule: schedule, nextFrame: nextFrame)
        self.nextFrame = nextFrame
        callbacks.shouldContinue = { false }
        callbacks.codeView = { [weak self] language in
            MainActor.assumeIsolated { self?.codeView(in: language) ?? RMD_CODE_VIEW_NONE }
        }
    }

    isolated deinit {
        job?.cancel()
    }

    /// Returns whether the core works on another change or an earlier one waits, and then puts a
    /// change aside until its turn comes.
    ///
    /// The core asks the renderers of the app, such as for the size of an image. An app can change
    /// the document from there. Until those changes are made, others that the app makes when it
    /// hears of a new height come after them, so that the latest change wins.
    private func putsAside(_ change: @escaping @MainActor (DocumentLayout) -> Void) -> Bool {
        if isMakingWaitingChange {
            isMakingWaitingChange = false
            return false
        }
        guard core.isBusy || !waitingChanges.isEmpty else {
            return false
        }
        waitingChanges.append(change)
        return true
    }

    /// Starts a job if any block waits, and then applies the changes that were put aside.
    private func endChange() {
        startJob()
        applyWaitingChanges()
    }

    /// Makes the changes that were put aside, unless the core still works on the one that they came
    /// from.
    private func applyWaitingChanges() {
        guard !isApplyingWaitingChanges else {
            return
        }
        isApplyingWaitingChanges = true
        defer { isApplyingWaitingChanges = false }
        while !core.isBusy, !waitingChanges.isEmpty {
            let change = waitingChanges.removeFirst()
            isMakingWaitingChange = true
            change(self)
            isMakingWaitingChange = false
        }
    }

    /// Applies what changed in the parts of the document.
    ///
    /// - Parameters:
    ///   - change: The change that the core's layout made to its parts after the last change that
    ///     this document applied.
    ///   - startsOver: Whether the change comes from a new layout of the core, whose every part is
    ///     new. The document then drops the blocks that it has.
    ///   - isComplete: Whether the text after the change is final.
    package func apply(_ change: DocumentContentChange, startsOver: Bool, isComplete: Bool = false)
    {
        guard
            !putsAside({ $0.apply(change, startsOver: startsOver, isComplete: isComplete) })
        else {
            return
        }
        hasStartedOver = false
        let completes = isComplete && !self.isComplete
        self.isComplete = isComplete
        let lastBlock = codeHighlighter == nil ? nil : core.lastBlock?.blockVersion
        if !change.removedParts.isEmpty {
            let removed = Set(change.removedParts)
            codeHighlighting.forget(blocksWithIDs: removed)
            callbacks.codeColors = callbacks.codeColors.filter { !removed.contains($0.key.id) }
        }
        report(core.apply(change, startsOver: startsOver, isComplete: isComplete))
        if codeHighlighter != nil {
            highlight(change, after: lastBlock, all: startsOver || completes)
        }
        startFirstScreenJob()
        endChange()
        resumeIdleWaiters()
    }

    /// Calls the code highlighter for the blocks that a change can have closed or altered.
    ///
    /// - Parameters:
    ///   - change: The change.
    ///   - lastBlock: The last block before the change, which the change can have closed.
    ///   - all: Whether every block can have closed or changed.
    private func highlight(
        _ change: DocumentContentChange,
        after lastBlock: BlockVersion?,
        all: Bool
    ) {
        guard !all else {
            for block in codeBlocks {
                codeHighlighting.highlightIfNeeded(block, in: self)
                codeHighlighting.shareColorsIfFinished(block, in: self)
            }
            return
        }
        for id in change.changedParts where !PartID.isPlainText(id) {
            if let block = core.block(id) {
                codeHighlighting.highlightIfNeeded(block.blockVersion, in: self)
            }
        }
        if let lastBlock {
            codeHighlighting.shareColorsIfFinished(lastBlock, in: self)
        }
    }

    /// The code blocks of the document from top to bottom.
    private var codeBlocks: [BlockVersion] {
        core.allBlocks().filter { $0.recordKind == .code && !$0.isPlainText }.map(\.blockVersion)
    }

    /// Drops every block, and keeps a height estimated from the new text until its blocks arrive.
    ///
    /// A parse off the main actor calls this when it starts, so that a view keeps a place for the
    /// document while it parses and shows none of the text that it replaces. The next
    /// ``apply(_:startsOver:isComplete:)`` gives the blocks estimated heights that add up to the
    /// same height, so that the content around the document stays where it is when they arrive.
    /// ``waitForLayout()`` waits for the blocks too.
    ///
    /// - Parameter text: The text whose blocks the document waits for.
    package func waitForBlocks(of text: String) {
        guard !putsAside({ $0.waitForBlocks(of: text) }) else {
            return
        }
        var text = text
        var counts = RmdTextCounts()
        _ = text.withUTF8 { rmd_text_counts($0.baseAddress, $0.count, &counts) }
        report(core.change { rmd_document_layout_wait_for_blocks($0, counts, $1) })
        endChange()
    }

    /// Announces that the next change comes from checked or unchecked task boxes and not from more
    /// text at the end.
    ///
    /// The document keeps its blocks until ``apply(_:startsOver:isComplete:)`` changes the ones
    /// with those boxes, and counts the change in ``updateCount`` only if it ends the document.
    /// ``waitForLayout()`` waits for the change too, and the height counts as estimated until then.
    package func waitForEdit() {
        guard !putsAside({ $0.waitForEdit() }) else {
            return
        }
        core.record(rmd_document_layout_wait_for_edit)
    }

    /// Announces that the next change comes from more text at the end, which is parsed again
    /// together with all of the text before it.
    ///
    /// The document keeps its blocks until ``apply(_:startsOver:isComplete:)`` brings that text.
    /// ``waitForLayout()`` waits for the change too, and the height counts as estimated until then.
    package func waitForGrowth() {
        guard !putsAside({ $0.waitForGrowth() }) else {
            return
        }
        core.record(rmd_document_layout_wait_for_growth)
    }

    /// Returns once every change applied so far is laid out, with the colors of every
    /// highlighter call that started before then, or once the task is canceled.
    ///
    /// It checks again after each wait, because a document can be idle for a moment between two
    /// changes that one call on the main actor applies.
    package func waitForLayout() async {
        while !isIdle, !Task.isCancelled {
            idleWaiterCount += 1
            let number = idleWaiterCount
            await withTaskCancellationHandler {
                await withCheckedContinuation { idleWaiters.append((number, $0)) }
            } onCancel: {
                Task { @MainActor [weak self] in
                    self?.resumeIdleWaiter(number)
                }
            }
        }
    }

    private func resumeIdleWaiter(_ number: Int) {
        if let index = idleWaiters.firstIndex(where: { $0.number == number }) {
            idleWaiters.remove(at: index).continuation.resume()
        }
    }

    /// Returns the laid-out blocks for a view that shows the same text.
    ///
    /// Call it once ``waitForLayout()`` has returned. A block with colors that have no runs goes
    /// without colors, as the view has none when it asks for the block.
    func finishedBlocks() -> RecentBlockLayouts.Blocks {
        RecentBlockLayouts.Blocks(under: layoutConditions) { core.share(with: $0) }
    }

    /// Tells ``recentBlockLayouts`` that the document is on screen, so that a layout made ahead
    /// need not wait any longer.
    package func viewDidShow() {
        if let preparedText {
            self.preparedText = nil
            recentBlockLayouts?.viewDidShow(
                preparedText.text,
                mathDelimiters: preparedText.mathDelimiters,
                under: layoutConditions
            )
        }
    }

    private var layoutConditions: RecentBlockLayouts.Conditions {
        RecentBlockLayouts.Conditions(
            width: width,
            style: style,
            imageRenderer: imageRenderer,
            imageSizes: callbacks.documentImageSizes
        )
    }

    /// Whether a block waits for the next layout job.
    ///
    /// The document reports another change once the block has its lines. A job that a new text, width or
    /// style replaces reports nothing, and the block then waits for the job after it.
    var awaitsJob: Bool { state.needs_job }

    /// Whether no layout job, highlighter call or build for a renderer runs or waits.
    var isIdle: Bool {
        !isPerformingLayout && !state.has_waiting_blocks && codeHighlighting.isIdle
            && !customBlockViews.isBuilding && !state.waits_for_text
            && firstScreenGeneration == nil
    }

    func resumeIdleWaiters() {
        guard isIdle else {
            return
        }
        let waiters = idleWaiters
        idleWaiters.removeAll()
        for waiter in waiters {
            waiter.continuation.resume()
        }
    }

    /// Lays out the whole document again at a new width.
    ///
    /// Until a view has drawn the document, the call also drops the layouts at the old width and
    /// estimates each block's height at the new one. A view that measures the document at several
    /// widths before it shows it, as a SwiftUI stack does, then gets the first layout at the width
    /// it shows. If ``estimatesNewWidths`` is on, the call does so for a document that a view has
    /// drawn too, with the heights that ``height(forProposedWidth:)`` gave for the width. Only a
    /// closed code block whose view has no height then takes an estimated one, which that height
    /// left out. The call reports how far the new heights moved the text at the anchor. A negative
    /// width counts as 0.
    package func setWidth(_ width: CGFloat) {
        let width = max(0, width)
        guard !putsAside({ $0.setWidth(width) }), width != self.width else {
            return
        }
        self.width = width
        hasStartedOver = false
        report(core.setWidth(width, keeping: keptFragments))
        endChange()
    }

    /// Which elements keep their earlier layout at a new width of a document that a view has drawn.
    private var keptFragments: RmdKeptFragments {
        estimatesNewWidths ? RMD_KEPT_FRAGMENTS_SELECTED_OR_LONG : RMD_KEPT_FRAGMENTS_ALL
    }

    /// Returns the document's height at a width that a view's parent proposes.
    ///
    /// Until a view draws the document, it takes the proposed width and lays out what it can with
    /// ``layoutFromTop()``, so that the first frame has exact heights. After that, a proposal of
    /// another width keeps the layout, because a parent can measure a view at several widths before
    /// it chooses one. It returns the height at the current width, or an estimate for the proposed
    /// one if ``estimatesNewWidths`` is on. The view then sets the width it is drawn at with
    /// ``setWidth(_:)``.
    package func height(forProposedWidth proposedWidth: CGFloat) -> CGFloat {
        if !hasBeenDrawn || proposedWidth == width {
            setWidth(proposedWidth)
            layoutFromTop()
        } else if estimatesNewWidths {
            return estimatedHeight(atWidth: proposedWidth)
        }
        return height
    }

    /// Returns an estimate of the height at another width, and leaves the layout as it is.
    ///
    /// The document would have that height right after ``setWidth(_:)`` if it is in a list.
    ///
    /// - Parameter width: The width in points.
    /// - Returns: The height in points.
    func estimatedHeight(atWidth width: CGFloat) -> CGFloat {
        let height = core.ask(height) {
            rmd_document_layout_height_at_width(
                $0,
                width,
                RMD_KEPT_FRAGMENTS_SELECTED_OR_LONG,
                $1
            )
        }
        applyWaitingChanges()
        return height
    }

    /// Whether a view has drawn the document, after which a new width keeps the old layouts on
    /// screen until the new ones are ready.
    private var hasBeenDrawn = false

    /// Makes the blocks outside the visible area keep their heights at a new width until
    /// ``updateHeightsOffScreen()``.
    ///
    /// The blocks in the visible area, and those that come into it, still take their new heights at
    /// once. The others wait for layout until then. Text that the visible area gets meanwhile and new
    /// blocks do not wait.
    package func keepHeightsOffScreen() {
        guard !putsAside({ $0.keepHeightsOffScreen() }) else {
            return
        }
        core.record(rmd_document_layout_keep_heights_off_screen)
    }

    /// Gives the blocks that kept the height of an earlier width an estimate for the current one,
    /// and lays them out in layout jobs.
    package func updateHeightsOffScreen() {
        guard !putsAside({ $0.updateHeightsOffScreen() }), keepsHeightsOffScreen else {
            return
        }
        report(core.change { rmd_document_layout_update_heights_off_screen($0, $1) })
        endChange()
    }

    /// Lets go of the lines of the text to free their memory while no view shows the document.
    ///
    /// Every height and every place stays. The next ``ensureLayout(in:followsAnchor:)`` brings back
    /// the lines that it needs, and ``restoreLines()`` all of them. The lines of selected text, of
    /// text that a frame has no time for and of text that waits for a layout job stay.
    package func discardLines() {
        guard !putsAside({ $0.discardLines() }) else {
            return
        }
        core.record(rmd_document_layout_discard_lines)
        core.releaseDroppedLayouts()
        endChange()
    }

    /// Lays out the lines that ``discardLines()`` let go of in a layout job, before a view shows the
    /// document.
    package func restoreLines() {
        guard !putsAside({ $0.restoreLines() }) else {
            return
        }
        core.record(rmd_document_layout_restore_lines)
        endChange()
    }

    /// Records that a view drew the document.
    ///
    /// From then on, a new width keeps the layouts on screen until the new ones are ready.
    package func didDraw() {
        guard !hasBeenDrawn, !putsAside({ $0.didDraw() }) else {
            return
        }
        hasBeenDrawn = true
        core.record(rmd_document_layout_did_draw)
    }

    /// Lays out the whole document again with new fonts, colors or spacing.
    ///
    /// A built-in block with laid-out text keeps that layout and its style until a layout job lays
    /// it out again. Until then, the block keeps the places of its text, and a view that shows more
    /// of the block lays out the new part in that style. A block without laid-out text takes the
    /// new padding and spacing at once, so the document places the blocks again from the first such
    /// block and reports how far the text at the anchor moved. The blocks above it keep their
    /// places, so a document whose blocks all show laid-out text places none of them again. The
    /// views that renderers of the app draw for code blocks do not wait for the layout job. They
    /// need a new measurement, and the lines of a streaming block are built again in the new code
    /// style.
    package func setStyle(_ style: LayoutStyle) {
        guard !putsAside({ $0.setStyle(style) }) else {
            return
        }
        self.style = style
        hasStartedOver = false
        let change = core.setWidth(
            width,
            style: CoreDocumentStyle(style),
            keeping: RMD_KEPT_FRAGMENTS_ALL
        )
        for id in customBlocks.keys {
            customBlocks[id]?.heightsAhead = [:]
        }
        for block in customBlocks.values {
            customBlockViews.markLinesStale(of: block.serial, from: 0, in: self)
        }
        report(change)
        endChange()
    }

    /// Finds the laid-out fragments that overlap an area of the document.
    ///
    /// - Parameter rect: The area to look in, in points from the top of the document.
    /// - Returns: The fragments from top to bottom. Blocks that wait for their first layout have
    ///   none.
    package func fragments(in rect: CGRect) -> [PlacedFragment] {
        core.fragments(in: rect.minY...rect.maxY)
    }

    /// Finds the fragments whose drawing overlaps an area of the document.
    ///
    /// These are the fragments that ``fragments(in:)`` finds and those whose ink reaches into the
    /// area from above or below it, as marks stacked on a letter can.
    ///
    /// - Parameter rect: The area to look in, in points from the top of the document.
    /// - Returns: The fragments from top to bottom.
    package func fragments(drawingIn rect: CGRect) -> [PlacedFragment] {
        core.fragments(in: rect.minY...rect.maxY, draws: true)
    }

    /// Returns the images whose boxes overlap the heights of an area of the document, from top to
    /// bottom.
    ///
    /// An image that shows its alternative text has no box.
    ///
    /// - Parameters:
    ///   - rect: The area to look in, in points from the top of the document.
    ///   - content: Returns the horizontal range to look in on the card of a table, in points from the
    ///     left edge of the document before the card scrolls. Without it, the images of all columns
    ///     count.
    /// - Returns: The images.
    /// - Note: A text can have thousands of images on a screen. The method uses loops, because Swift
    ///   checks the main actor in each call of a closure here. Without them, a frame with 10,000
    ///   images took twice the instructions (iOS 27.2 simulator, 2027-01-02).
    package func images(
        in rect: CGRect,
        onCards content: (CardID) -> Range<CGFloat> = { _ in -.infinity ..< .infinity }
    ) -> [PlacedImage] {
        var placed: [PlacedImage] = []
        for fragment in fragments(in: rect) {
            let columns = fragment.card.map(content) ?? -.infinity ..< .infinity
            for image in fragment.layout.images {
                let frame = image.frame.offsetBy(dx: 0, dy: fragment.top)
                if frame.maxY > rect.minY, frame.minY < rect.maxY,
                    frame.maxX > columns.lowerBound, frame.minX < columns.upperBound
                {
                    placed.append(
                        PlacedImage(image, fragmentTop: fragment.top, card: fragment.card)
                    )
                }
            }
        }
        return placed
    }

    /// Finds the block backgrounds that overlap an area of the document.
    ///
    /// A background fills the block's text and its padding across the whole width. A block that
    /// waits for its first layout fills its estimated height. Code blocks, tables and wide display
    /// formulas at the root draw their own card, so ``cards(in:limit:)`` finds them instead. Beside
    /// a card inside a quote, the rule of the quote is a background, because the fragments of the
    /// card do not draw it.
    ///
    /// - Parameter rect: The area to look in, in points from the top of the document.
    /// - Returns: The backgrounds from top to bottom.
    package func backgrounds(in rect: CGRect) -> [PlacedBackground] {
        var placed: [PlacedBackground] = []
        let blocks = core.blocks(in: rect.minY...rect.maxY, neighbors: Self.neighborsOfRules)
        for (index, block) in blocks.enumerated() {
            placed += quoteRules(besideCardAt: index, in: blocks).filter {
                $0.frame.minY < rect.maxY && $0.frame.maxY > rect.minY
            }
            guard block.paddedBottom > rect.minY, block.paddedTop < rect.maxY, block.height > 0,
                !block.isPlainText, block.recordKind != .code, block.card == RMD_CARD_NONE,
                let background = block.coreStyle?.blockBackground.value(
                    kind: block.recordKind,
                    headingLevel: Int(block.heading_level)
                )
            else {
                continue
            }
            let frame = CGRect(x: 0, y: block.paddedTop, width: width, height: block.paddedHeight)
            placed.append(
                PlacedBackground(
                    id: PlacedBackground.ID(block: block.id),
                    frame: frame,
                    background: background.limitingCornerRadius(to: frame.size)
                )
            )
        }
        return placed
    }

    /// The number of blocks above and below an area that a rule in the area can need, which are a
    /// card and the text beside it with the markers between the two.
    private static let neighborsOfRules = 3

    /// Returns the rules of the quotes that hold a card, beside the card.
    ///
    /// The text above and below the card draws the rules beside itself. A rule beside the card
    /// therefore starts at the bottom of the block above when that belongs to the quote too, and
    /// goes on to the text below. A card below draws the space between the two. Without such a
    /// block above, the rule starts at the markers beside the card if they are inside the quote and
    /// start higher than the card.
    private func quoteRules(
        besideCardAt index: Int,
        in blocks: [RmdPlacedBlock]
    ) -> [PlacedBackground] {
        let block = blocks[index]
        guard block.height > 0, block.content == RMD_PART_CARD, let style = block.coreStyle else {
            return []
        }
        let ruleWidth = style.text.style.quoteRuleWidth
        let (place, rules) = core.cardPlace(ofBlock: block.id)
        guard ruleWidth > 0, !rules.isEmpty, let card = core.element(0, ofBlock: block.id) else {
            return []
        }
        let documentWidth = block.fragments_width.isNaN ? width : block.fragments_width
        let hasMarker = index > 0 && blocks[index - 1].isMarker
        let above = blocks[safe: index - (hasMarker ? 2 : 1)]
        let recordEnd = above.flatMap { above -> Int? in
            guard PartID.areInSameBlock(above.id, block.id) else {
                return nil
            }
            let last = core.element(above.element_count - 1, ofBlock: above.id)
            return last.map { $0.firstRecord + $0.ownRecordCount }
        }
        let below = blocks[(index + 1)...].first { !$0.isMarker }
        let textBelow = below.flatMap { below -> TextElement? in
            guard PartID.areInSameBlock(below.id, block.id), below.content == RMD_PART_TEXT else {
                return nil
            }
            return core.element(0, ofBlock: below.id)
        }
        return rules.map { rule in
            var top = block.paddedTop
            if let above, let recordEnd, rule.record < recordEnd {
                top = above.paddedBottom
            } else if hasMarker, card.holdsItem(inQuote: rule.record) {
                top = min(top, blocks[index - 1].top)
            }
            var bottom = block.paddedBottom
            if let below, let textBelow,
                textBelow.containers.contains(where: { $0.record == rule.record })
            {
                bottom = max(bottom, below.top)
            }
            return PlacedBackground(
                id: PlacedBackground.ID(block: block.id, quote: Int(rule.record)),
                frame: CGRect(
                    x: place.is_right_to_left
                        ? documentWidth - rule.distance - ruleWidth : rule.distance,
                    y: top,
                    width: ruleWidth,
                    height: bottom - top
                ),
                background: BlockBackground(
                    color: style.text.style.quoteRuleColor,
                    cornerRadius: 0
                )
            )
        }
    }

    /// Finds the cards that overlap an area of the document.
    ///
    /// A code block that waits for its first layout fills its estimated height, and a table or a
    /// formula has no card until then. A block whose view a renderer of the app shows in place of
    /// the built-in block has none.
    ///
    /// - Parameters:
    ///   - rect: The area to look in, in points from the top of the document.
    ///   - limit: The largest number of cards to return.
    /// - Returns: The cards from top to bottom, the topmost `limit` of them.
    package func cards(in rect: CGRect, limit: Int = .max) -> [PlacedCard] {
        var placed: [PlacedCard] = []
        let blocks = core.blocks(in: rect.minY...rect.maxY)
        let fragments = blocks.contains { $0.card == RMD_CARD_NONE } ? fragments(in: rect) : []
        var next = fragments.startIndex
        for block in blocks where placed.count < limit {
            let own = fragments[next...].prefix { $0.id.block == block.id }
            next = own.endIndex
            guard block.height > 0, let kind = CardKind(block.card), let style = block.coreStyle
            else {
                placed += formulaCards(of: block, on: own, in: rect).prefix(limit - placed.count)
                continue
            }
            let card = card(of: block)
            placed.append(
                PlacedCard(
                    id: CardID(block: block.id),
                    kind: kind,
                    frame: CGRect(
                        x: card.extent.lowerBound,
                        y: block.paddedTop,
                        width: card.extent.upperBound - card.extent.lowerBound,
                        height: block.paddedHeight
                    ),
                    content: card.content,
                    tableColumns: card.tableColumns,
                    language: card.language,
                    hasCode: card.hasCode,
                    lacksLines: card.lacksLines,
                    style: style.text.style
                )
            )
        }
        return placed
    }

    /// Finds the cards of the wide parts of formulas in a block that overlap an area of the
    /// document.
    private func formulaCards(
        of block: RmdPlacedBlock,
        on fragments: ArraySlice<PlacedFragment>,
        in rect: CGRect
    ) -> [PlacedCard] {
        guard let style = block.coreStyle else {
            return []
        }
        return fragments.flatMap { fragment in
            fragment.layout.formulaCards.lazy.filter { card in
                fragment.top + card.frame.maxY > rect.minY
                    && fragment.top + card.frame.minY < rect.maxY
            }
            .map { card in
                PlacedCard(
                    id: CardID(block: block.id, formulaPiece: card.id),
                    kind: .formulaPiece,
                    frame: card.frame.offsetBy(dx: 0, dy: fragment.top),
                    content: card.content,
                    tableColumns: nil,
                    language: nil,
                    hasCode: false,
                    lacksLines: false,
                    style: style.text.style
                )
            }
        }
    }

    /// What the card of a block holds, which changes only with the layout.
    private struct Card {
        /// Where the content lies before the reader scrolls it, in points from the left edge of the
        /// document.
        let content: Range<CGFloat>

        /// Where the card lies, in points from the left edge of the document.
        let extent: Range<CGFloat>

        /// The columns of a table.
        let tableColumns: TableColumns?

        /// The language of a code block.
        let language: String?

        /// Whether the card shows the first line of a code block.
        let hasCode: Bool

        /// Whether the card lacks lines that ``content`` depends on.
        let lacksLines: Bool
    }

    /// The cards that a view asked for since the document last changed, by the ids of their blocks.
    ///
    /// A view reads the cards on the screen in every frame of a scroll. The widest line of a code
    /// block can be in any of its fragments, while each row of a table has the columns of all rows.
    private var knownCards: [UInt64: Card] = [:]

    private func card(of block: RmdPlacedBlock) -> Card {
        if let card = knownCards[block.id] {
            return card
        }
        let card = makeCard(of: block)
        knownCards[block.id] = card
        return card
    }

    private func makeCard(of block: RmdPlacedBlock) -> Card {
        let columns = cardColumns(of: block)
        let table = tableColumns(of: block)
        let fragments = table == nil ? core.fragments(ofBlock: block.id) : []
        let isFormula = block.card == RMD_CARD_FORMULA
        let formula = isFormula ? fragments.first?.layout as? CoreBlockLayout : nil
        let left = formula?.drawingBounds.minX ?? columns.lowerBound
        let content =
            table?.extent
            ?? left..<fragments.reduce(columns.upperBound) { max($0, $1.layout.contentWidth) }
        let showsInkBesideDocument =
            formula != nil && block.coreStyle?.text.style.mathBlockBackground == nil
        let edge = showsInkBesideDocument ? content.lowerBound : columns.lowerBound
        let isCode = block.card == RMD_CARD_CODE
        return Card(
            content: content,
            extent: content.clamped(to: edge..<columns.upperBound),
            tableColumns: table,
            language: isCode ? core.elements(of: block)?.codeLanguage : nil,
            hasCode: isCode && (shownFirstElement(of: block)?.records.count ?? 0) > 1,
            lacksLines: table == nil && fragments.count < block.fragment_count
        )
    }

    /// Returns the first element of a block, or `nil` before it has a place in the document.
    private func shownFirstElement(of block: RmdPlacedBlock) -> TextElement? {
        guard block.first_fragment == 0, block.fragment_count > 0 else {
            return nil
        }
        let id = LayoutFragmentID(block: block.id, version: block.version, index: 0)
        return core.laidOutElement(id)?.element ?? core.element(0, ofBlock: block.id)
    }

    /// Returns the columns of a table, or `nil` for another block and for a table that has no row
    /// with its lines.
    private func tableColumns(of block: RmdPlacedBlock) -> TableColumns? {
        guard block.card == RMD_CARD_TABLE else {
            return nil
        }
        let first = LayoutFragmentID(
            block: block.id,
            version: block.version,
            index: block.first_fragment
        )
        let row =
            core.laidOutElement(first)?.layout ?? core.fragments(ofBlock: block.id).first?.layout
        return (row as? TableRowLayout)?.columns
    }

    /// Returns the part of the document's width that the card of a block can take, in points from
    /// the left edge of the document.
    ///
    /// It is the whole width at the root of the document. Inside lists and quotes, it goes from
    /// where their text starts to the opposite edge of the document.
    private func cardColumns(of block: RmdPlacedBlock) -> Range<CGFloat> {
        let place = core.cardPlace(ofBlock: block.id).place
        return place.left..<max(place.left, place.right)
    }

    /// Finds the code blocks that a renderer of the app draws and that overlap an area of the
    /// document.
    ///
    /// A closed block is one of them once the renderer has made its view, also while the document
    /// still shows the built-in block until the view has a height.
    ///
    /// - Parameter rect: The area to look in, in points from the top of the document.
    /// - Returns: The blocks from top to bottom.
    package func customBlocks(in rect: CGRect) -> [PlacedCustomBlock] {
        guard !customBlocks.isEmpty else {
            return []
        }
        return core.blocks(in: rect.minY...rect.maxY).compactMap(customBlock)
    }

    /// Returns a block with the frame of its view, or `nil` if no renderer of the app draws it.
    private func customBlock(of block: RmdPlacedBlock) -> PlacedCustomBlock? {
        guard let custom = customBlocks[block.id],
            let content = customBlockViews.content(of: custom.serial)
        else {
            return nil
        }
        let place = core.cardPlace(ofBlock: block.id).place
        let width = place.right - place.left
        return PlacedCustomBlock(
            id: block.id,
            serial: custom.serial,
            frame: CGRect(
                x: place.left,
                y: block.paddedTop,
                width: width,
                height: block.paddedHeight
            ),
            content: content,
            needsHeight: place.needs_height,
            isShown: block.is_in_view,
            isLive: custom.isLive,
            revision: customBlockViews.revision(of: custom.serial),
            heightAhead: custom.heightsAhead[width]
        )
    }

    /// Records the height that a renderer's view asks for at the width of its block, and shows the
    /// view in place of the built-in block from then on.
    ///
    /// The block keeps the height at this width until its code changes, the style changes or
    /// another renderer takes it.
    ///
    /// - Parameters:
    ///   - height: The height in points.
    ///   - id: The id of the block.
    package func setHeight(_ height: CGFloat, ofCustomBlock id: UInt64) {
        setHeights([id: height])
    }

    /// Records the height that a renderer's view asks for at the width of its block, without
    /// showing the view or moving any block.
    ///
    /// A later ``setHeights(_:)`` call applies the height. Until then, ``customBlocks(in:)`` passes
    /// it on as ``PlacedCustomBlock/heightAhead``, so the view is not measured again at this width.
    ///
    /// - Parameters:
    ///   - height: The height in points.
    ///   - id: The id of the block.
    package func setHeightAhead(_ height: CGFloat, ofCustomBlock id: UInt64) {
        guard !putsAside({ $0.setHeightAhead(height, ofCustomBlock: id) }),
            customBlocks[id] != nil
        else {
            return
        }
        let place = core.cardPlace(ofBlock: id).place
        customBlocks[id]?.heightsAhead[place.right - place.left] =
            height.isFinite ? max(0, height) : 0
    }

    /// Records the heights that renderers' views ask for at the width of their blocks, and shows
    /// each view in place of its built-in block from then on.
    ///
    /// The blocks below the views move once for all of them. The time this takes therefore grows
    /// with the number of blocks in the document plus the number of heights, not with their
    /// product.
    ///
    /// - Parameter heights: The heights in points, by the ids of their blocks.
    package func setHeights(_ heights: [UInt64: CGFloat]) {
        guard !heights.isEmpty, !putsAside({ $0.setHeights(heights) }) else {
            return
        }
        let heights = heights.map { RmdViewHeight(block: $0.key, height: $0.value) }
        report(
            heights.withUnsafeBufferPointer { heights in
                core.change {
                    rmd_document_layout_set_view_heights(
                        $0,
                        heights.baseAddress,
                        heights.count,
                        $1
                    )
                }
            }
        )
        endChange()
    }

    /// Returns the code of a code block after a place in it, as a renderer's view receives it.
    ///
    /// The time this takes grows with the code it returns, not with the block.
    ///
    /// - Parameters:
    ///   - id: The id of the block.
    ///   - location: The end of the code that the view already has, or ``CodeLocation/start``.
    /// - Returns: The code after the place with its line endings as the source writes them, and the
    ///   place where it ends. Returns `nil` if the document has no code block with the id, or if
    ///   the code before the place changed.
    package func code(ofBlock id: UInt64, after location: CodeLocation) -> (
        text: String, end: CodeLocation
    )? {
        codeElements(ofBlock: id)?.code(after: location)
    }

    /// Returns the code of a code block as a reader copies it, with its lines joined by line
    /// feeds.
    ///
    /// The time this takes grows with the length of the block.
    ///
    /// - Parameter id: The id of the block.
    /// - Returns: Every line of the block that has arrived, or `nil` if the document has no code
    ///   block with the id.
    package func code(ofBlock id: UInt64) -> String? {
        core.code(ofBlock: id)
    }

    /// Returns the elements of a code block, or `nil` for another block and without one.
    private func codeElements(ofBlock id: UInt64) -> TextElements? {
        core.block(id).flatMap { $0.recordKind == .code ? core.elements(of: $0) : nil }
    }

    /// Returns every laid-out fragment from top to bottom.
    package func allFragments() -> [PlacedFragment] {
        core.fragments(in: -.infinity ... .infinity)
    }

    /// The first laid-out fragment of the document.
    package var firstFragment: PlacedFragment? {
        core.fragment(after: nil)
    }

    /// The last laid-out fragment of the document.
    package var lastFragment: PlacedFragment? {
        core.fragment(before: nil)
    }

    /// Returns a laid-out fragment by its id.
    ///
    /// - Parameter id: The fragment's id.
    /// - Returns: The fragment's latest layout, or `nil` if the document removed or replaced its
    ///   block or the fragment is not laid out.
    package func fragment(_ id: LayoutFragmentID) -> PlacedFragment? {
        core.fragment { rmd_document_layout_fragment($0, RmdFragmentId(id), $1) }
    }

    /// Returns the text that the reader sees as one with a paragraph, which is the paragraph itself or
    /// the whole block of code, math or HTML that holds it.
    ///
    /// A long block of these kinds is laid out in several fragments.
    ///
    /// - Parameters:
    ///   - paragraph: The UTF-16 offsets of the paragraph in the text of the fragment.
    ///   - id: The fragment.
    /// - Returns: The text, or `nil` when the block is gone and while a block of code, math or HTML is
    ///   not laid out from its start to its end.
    func wholeText(around paragraph: Range<Int>, in id: LayoutFragmentID) -> DocumentTextRange? {
        guard let block = core.block(of: id) else {
            return nil
        }
        guard let kind = block.recordKind, [.code, .math, .html].contains(kind) else {
            return (
                DocumentTextPosition(fragment: id, offset: paragraph.lowerBound),
                DocumentTextPosition(fragment: id, offset: paragraph.upperBound)
            )
        }
        let last = LayoutFragmentID(
            block: block.id,
            version: block.version,
            index: block.fragment_count - 1
        )
        guard block.first_fragment == 0, block.fragment_count >= block.element_count,
            let end = fragment(last)
        else {
            return nil
        }
        return (
            DocumentTextPosition(
                fragment: LayoutFragmentID(block: block.id, version: block.version, index: 0),
                offset: 0
            ),
            DocumentTextPosition(fragment: last, offset: end.layout.textLength)
        )
    }

    /// The UTF-16 offset in the source where the last block ends.
    var sourceEnd: Int {
        core.lastBlock.map { sourceRange(of: $0).upperBound } ?? 0
    }

    /// Returns where the first block starts in the source whose latest text waits for its layout.
    ///
    /// A code block that a renderer of the app draws can show its latest text before the blocks
    /// above it do.
    ///
    /// - Parameter visible: The heights to look at, in points from the top of the document.
    /// - Returns: A UTF-16 offset in the source, or `nil` when every block shows its latest text.
    func firstWaitingOffset(in visible: Range<CGFloat>) -> Int? {
        let blocks = core.blocks(in: visible.lowerBound...visible.upperBound)
        let first = blocks.first { block in
            !block.shows_latest_text && block.top < visible.upperBound
                && block.top + block.height > visible.lowerBound
        }
        return first.map { sourceRange(of: $0).lowerBound }
    }

    /// Returns the part of the source that a block covers.
    ///
    /// - Parameter id: The id of a block that a view of the app draws, or that lies on a card or on
    ///   a background.
    /// - Returns: UTF-16 offsets in the source, or `nil` if the document has no such block.
    func sourceRange(ofBlock id: UInt64) -> Range<Int>? {
        core.block(id).map(sourceRange)
    }

    private func sourceRange(of block: RmdPlacedBlock) -> Range<Int> {
        guard let first = core.element(0, ofBlock: block.id)?.records.first,
            let last = core.element(block.element_count - 1, ofBlock: block.id)?.records.first
        else {
            return 0..<0
        }
        return Int(first.start)..<Int(max(first.start, last.end))
    }

    /// Returns the laid-out fragment that comes after a fragment in the text.
    ///
    /// - Parameter id: The fragment's id.
    /// - Returns: The next laid-out fragment, which can be in a later block, or `nil` if there is
    ///   none or the document removed or replaced the fragment's block.
    package func fragment(after id: LayoutFragmentID) -> PlacedFragment? {
        core.fragment(after: id)
    }

    /// Returns the laid-out fragment that comes before a fragment in the text.
    ///
    /// - Parameter id: The fragment's id.
    /// - Returns: The previous laid-out fragment, which can be in an earlier block, or `nil` if
    ///   there is none or the document removed or replaced the fragment's block.
    package func fragment(before id: LayoutFragmentID) -> PlacedFragment? {
        core.fragment(before: id)
    }

    /// Returns the order of two fragments in the text.
    ///
    /// - Returns: The order, or `nil` if the document removed or replaced the block of either
    ///   fragment.
    package func compare(_ first: LayoutFragmentID, _ second: LayoutFragmentID) -> ComparisonResult?
    {
        guard let firstBlock = core.block(of: first), let secondBlock = core.block(of: second)
        else {
            return nil
        }
        let order = (firstBlock.index, first.index)
        let otherOrder = (secondBlock.index, second.index)
        if order < otherOrder {
            return .orderedAscending
        }
        return order > otherOrder ? .orderedDescending : .orderedSame
    }

    /// Finds the link at a point, or else the closest one beside it.
    ///
    /// The core decides which link this is, as `rmd_document_layout_link_at` describes. A link that
    /// a card hides outside its border does not count. At a point on a card or on the view of a
    /// renderer, no link beside it does either.
    ///
    /// - Parameters:
    ///   - point: The point in points from the top-left corner of the document.
    ///   - reach: How close in points the text of a link beside the point has to be, or 0 for only
    ///     the link at the point.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id. A missing card has an offset of 0.
    /// - Returns: The link and its fragment, or `nil` when there is none.
    package func link(
        at point: CGPoint,
        within reach: CGFloat = 0,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> PlacedLink? {
        let cards = touchCards(from: point.y - reach, to: point.y + reach, scrolledBy: offsets)
        return core.link(at: point, within: reach, cards: cards)
    }

    /// Finds the task box that a touch at a point means.
    ///
    /// The core decides which box this is, as `rmd_document_layout_task_box_at` describes. A point
    /// on text, a card or the view of a renderer belongs to no box, because the reader sees
    /// something else there.
    ///
    /// - Parameters:
    ///   - point: The point in points from the top-left corner of the document. It can lie left or
    ///     right of the document, as far as ``PlacedTaskBox/reachPastEdge``.
    ///   - offsets: How far each card is scrolled, as ``link(at:scrolledBy:)`` takes it.
    /// - Returns: The box, or `nil` when the touch means none.
    package func taskBox(
        at point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> PlacedTaskBox? {
        let cards = touchCards(from: point.y, to: point.y, scrolledBy: offsets)
        return core.taskBox(at: point, cards: cards)
    }

    /// Returns whether a block has a link to an address.
    ///
    /// The blocks that the reader still sees count until those of a longer text arrive.
    ///
    /// - Parameter destination: The address, as ``PlacedLink/destination`` gives it.
    /// - Returns: `true` if the document has such a link, even if it is not laid out yet.
    func hasLink(to destination: String) -> Bool {
        core.hasLink(to: destination)
    }

    /// Returns the cards and the views of renderers between two heights, as the core takes them for a
    /// touch there.
    ///
    /// The core tells from the line whether a part of a formula lies at the height, so a paragraph
    /// there gives the cards of all its lines. The area is a little higher than the heights, because an
    /// area without a height misses what starts exactly there.
    func touchCards(
        from top: CGFloat,
        to bottom: CGFloat,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> [RmdTouchCard] {
        placedTouchCards(from: top, to: bottom, scrolledBy: offsets).map(\.card)
    }

    /// Returns what ``touchCards(from:to:scrolledBy:)`` returns, with the name of each card and the edges
    /// of its content.
    ///
    /// The views of renderers have no name.
    func placedTouchCards(
        from top: CGFloat,
        to bottom: CGFloat,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> [(id: CardID?, content: Range<CGFloat>, card: RmdTouchCard)] {
        let place = CGRect(x: 0, y: top, width: 0, height: bottom.nextUp - top)
        let blocks = cards(in: place).filter { $0.kind != .formulaPiece }.map { card in
            let touched = RmdTouchCard(
                block: card.id.block,
                frame: card.frame,
                columns: card.kind.columns(
                    of: card.frame.minX..<card.frame.maxX,
                    in: card.style
                ),
                offset: offset(of: card.id, in: offsets)
            )
            return (id: CardID?(card.id), content: card.content, card: touched)
        }
        let formulas = fragments(drawingIn: place).flatMap { fragment in
            fragment.layout.formulaCards.map { formula in
                let id = CardID(block: fragment.id.block, formulaPiece: formula.id)
                let touched = RmdTouchCard(
                    formula,
                    in: fragment,
                    offset: offset(of: id, in: offsets)
                )
                return (id: CardID?(id), content: formula.content, card: touched)
            }
        }
        let views = customBlocks(in: place).map { block in
            let columns = block.frame.minX..<block.frame.maxX
            let touched = RmdTouchCard(
                block: block.id,
                frame: block.frame,
                columns: columns,
                offset: 0
            )
            return (id: CardID?.none, content: columns, card: touched)
        }
        return blocks + formulas + views
    }

    /// Returns whether the source has a task whose marker starts at an offset.
    ///
    /// - Parameter markerStart: The offset in UTF-16 code units.
    /// - Returns: `true` if the parser found the task in the latest text, even if the task is not
    ///   laid out yet.
    func hasTask(markedAt markerStart: Int) -> Bool {
        core.allBlocks().contains { block in
            sourceRange(of: block).contains(markerStart)
                && core.elements(of: block)?.elements(from: 0).contains { element in
                    element.records.contains { $0.taskMarkerStart == markerStart }
                } == true
        }
    }

    /// Returns the card that a part of a fragment lies on.
    ///
    /// - Parameters:
    ///   - fragment: The fragment.
    ///   - formulaCard: The card in the fragment's ``LayoutFragment/formulaCards`` that holds the
    ///     part, or `nil` for any other part.
    /// - Returns: The card of the fragment's block, or that of the formula, or `nil` for a part
    ///   without a card.
    func card(of fragment: PlacedFragment, formulaCard: FormulaCard?) -> CardInterior? {
        if let formulaCard {
            return CardInterior(
                id: CardID(block: fragment.id.block, formulaPiece: formulaCard.id),
                columns: formulaCard.columns
            )
        }
        guard let id = fragment.card, let block = core.block(id.block),
            let kind = CardKind(block.card), let style = block.coreStyle
        else {
            return nil
        }
        return CardInterior(
            id: id,
            columns: kind.columns(of: card(of: block).extent, in: style.text.style)
        )
    }

    /// Counts the elements of a block.
    ///
    /// - Parameter id: The id of the block.
    /// - Returns: The number of elements with those that are not laid out yet, or 0 if the document
    ///   has no block with the id.
    func elementCount(ofBlock id: UInt64) -> Int {
        core.block(id)?.element_count ?? 0
    }

    /// Returns what VoiceOver reads for a cell in the first row of a table, which may not be laid
    /// out.
    ///
    /// - Parameters:
    ///   - column: The index of the cell's column.
    ///   - id: The id of any row of the table.
    /// - Returns: The text of the cell, or `nil` if the row has no such cell or the document
    ///   removed or replaced the table.
    func headerText(ofColumn column: Int, inTableWithRow id: LayoutFragmentID) -> AccessibilityText?
    {
        guard let block = core.block(of: id), let style = block.coreStyle,
            let header = core.element(0, ofBlock: block.id)
        else {
            return nil
        }
        return AccessibilityText(ofColumn: column, in: header, style: style.text)
    }

    /// Finds out how far the card of a code block or a table scrolls to show a rectangle of its
    /// content.
    ///
    /// The card scrolls as little as possible. It shows the start of a rectangle that is wider than
    /// the card.
    ///
    /// - Parameters:
    ///   - rect: The rectangle in points from the top-left corner of the unscrolled document.
    ///   - card: The card that the rectangle lies on.
    ///   - offset: How far in points the card is scrolled now.
    /// - Returns: How far in points the card is then scrolled to the right, or to the left when the
    ///   distance is negative.
    func offset(
        toShow rect: CGRect,
        on card: CardInterior,
        scrolledBy offset: CGFloat
    ) -> CGFloat {
        guard let block = core.block(card.id.block) else {
            return offset
        }
        let toLeftEdge = rect.minX - card.columns.lowerBound
        let toRightEdge = rect.maxX - card.columns.upperBound
        let shown = self.card(of: block)
        let (content, extent) = (shown.content, shown.extent)
        let fits = toRightEdge <= toLeftEdge
        let isRightToLeft = content.lowerBound < extent.lowerBound
        let nearest =
            fits
            ? min(max(offset, toRightEdge), toLeftEdge)
            : isRightToLeft ? toRightEdge : toLeftEdge
        let first = min(0, content.lowerBound - extent.lowerBound)
        let last = max(0, content.upperBound - extent.upperBound)
        return min(max(nearest, first), last)
    }

    /// Whether the document has blocks that a view should lay out before it first draws them.
    ///
    /// This is `true` until a view first lays out the document, while nothing of it is laid out or
    /// ``layoutFromTop()`` left blocks with estimated heights.
    package var needsFirstLayout: Bool {
        state.needs_first_layout
    }

    /// Returns whether a view should lay out the visible area before it draws it.
    ///
    /// The visible area needs a layout while ``needsFirstLayout`` is `true`, and while it shows a
    /// part of a block that has only an estimated height. A scroll can show such a part before the
    /// job after a first layout reaches it, as when a scroll view keeps showing its end while the
    /// document grows.
    ///
    /// While a job lays out the visible blocks of a document that a parse off the main actor gave,
    /// the visible area needs no layout and stays blank where those blocks are.
    ///
    /// - Parameter visible: The visible heights, in points from the top of the document.
    /// - Returns: `true` if the view should call ``ensureLayout(in:followsAnchor:)`` before it
    ///   draws.
    package func needsLayout(in visible: Range<CGFloat>) -> Bool {
        core.read(false) {
            rmd_document_layout_needs_layout($0, visible.lowerBound, visible.upperBound, $1)
        } || core.hasFailed && !hasStartedOver
    }

    /// Returns whether every built-in block in an area shows fragments of its current revision in
    /// the current style.
    ///
    /// After a new width or style, a block keeps showing its earlier fragments until a layout job
    /// lays it out again. The benchmark calls this to measure how long the visible blocks take.
    ///
    /// - Parameter visible: The heights to check, in points from the top of the document.
    /// - Returns: `false` if a block in the area shows earlier fragments, fragments in an earlier
    ///   style, or an estimated height.
    package func hasCurrentLayout(in visible: Range<CGFloat>) -> Bool {
        core.read(false) {
            rmd_document_layout_has_current_layout($0, visible.lowerBound, visible.upperBound, $1)
        }
    }

    /// Lays out blocks from the top on the main actor while ``synchronousBudget`` lasts, before a
    /// view first shows the document.
    ///
    /// A view whose height is the document's height calls this before it reports its size, so a
    /// document that fits in the budget has its exact height in the first frame. If the budget ends
    /// first, the rest of the document keeps its estimated height, and the view's first draw still
    /// lays out the visible area with ``ensureLayout(in:followsAnchor:)``. A block that the budget
    /// ends inside keeps its estimated height as well, so that the first draw can lay out the part
    /// of it that is visible. A block from ``recentBlockLayouts`` takes none of the budget.
    ///
    /// After the first layout, this does nothing, and neither does it for blocks that came from a
    /// parse off the main actor, whose estimated heights add up to the height that the document
    /// kept while it waited for them.
    package func layoutFromTop() {
        guard !putsAside({ $0.layoutFromTop() }), needsFirstLayout, state.goes_on_from_top else {
            return
        }
        let recentBlocks = recentBlockLayouts?.blocks(under: layoutConditions)
        let earlierBytes = callbacks.byteCount
        let change = whileTimeLasts(until: firstLayoutDeadline(from: ContinuousClock().now)) {
            core.change { rmd_document_layout_layout_from_top($0, recentBlocks?.pointer, $1) }
        }
        recentBlocks?.didAdd(callbacks.byteCount - earlierBytes)
        report(change)
        endChange()
    }

    /// Calls the core, which goes on with more blocks than the visible ones until a deadline.
    private func whileTimeLasts<Result>(
        until deadline: ContinuousClock.Instant,
        _ body: () -> Result
    ) -> Result {
        let clock = ContinuousClock()
        callbacks.shouldContinue = { clock.now < deadline }
        defer { callbacks.shouldContinue = { false } }
        return body()
    }

    /// Lays out the fragments in the visible area on the main actor.
    ///
    /// The first time, it then lays out more fragments from the top while ``synchronousBudget``
    /// lasts. A view calls this before it first draws the document, so that its first frame shows
    /// text. Beyond the visible fragments, it lays out only blocks that no running job lays out
    /// already. The rest of the document keeps its estimated height until a job lays it out. If a
    /// scroll shows a block with an estimated height before then, the view calls this again for the
    /// new area. Each later call calls ``onChange`` only if it lays out new fragments.
    ///
    /// If the visible area follows the anchor, fragments above the laid-out text at the anchor go
    /// in from the bottom up, so that text stays in place. The visible area then moves with it, and
    /// blocks above that it reaches are laid out from their bottom up too. If estimated space stays
    /// above those fragments in the visible area and they come out shorter than their estimates,
    /// that space takes the difference instead. The text in view then stays where it was, so the
    /// anchor cannot cross the estimated space to text above it before a job lays it out.
    ///
    /// If the visible area reaches the end of the document and the text there comes out shorter than
    /// its estimate, the end moves up. The same call then also lays out the text above, as far as a
    /// view at the new end shows it.
    ///
    /// While no frame has shown the first screen that a job laid out for the blocks of a parse off
    /// the main actor, this lays out the visible blocks in another such job instead, and the view
    /// draws nothing of the document until it ends. It still lays out here when no job laid out the
    /// first screen, and when the area meets only blocks deep inside, which a job does not take.
    ///
    /// - Parameters:
    ///   - visible: The visible heights, in points from the top of the document.
    ///   - followsAnchor: Whether the visible area moves with the text at ``anchor``, which lies
    ///     at the top of the area or below it. Pass `true` only from a view that scrolls by the
    ///     distance that ``onChange`` reports. A fixed area keeps the default, `false`.
    package func ensureLayout(in visible: Range<CGFloat>, followsAnchor: Bool = false) {
        guard !putsAside({ $0.ensureLayout(in: visible, followsAnchor: followsAnchor) }) else {
            return
        }
        var options = RmdVisibleAreaOptions(
            longest_element: Self.largestSynchronousElement,
            follows_anchor: followsAnchor,
            is_shared: showsInSeveralViews
        )
        let now = ContinuousClock().now
        let deadline = state.goes_on_from_top ? firstLayoutDeadline(from: now) : now
        report(
            whileTimeLasts(until: deadline) {
                core.change {
                    rmd_document_layout_layout_visible(
                        $0,
                        visible.lowerBound,
                        visible.upperBound,
                        &options,
                        $1
                    )
                }
            }
        )
        startFirstScreenJob()
        endChange()
    }

    /// Starts the job that lays out the visible blocks ahead of the job for the rest of the
    /// document, if the document has one.
    ///
    /// The blocks of a parse off the main actor arrive with this job, because laying out a screen
    /// of text on the main actor and drawing it would take more than a frame together with their
    /// arrival. A view draws nothing of the document until the job ends, and the job's results wait
    /// for the next frame, so that the frame the blocks arrive in draws nothing.
    private func startFirstScreenJob() {
        guard let job = takeJob(isFirstScreen: true) else {
            return
        }
        let core = core
        firstScreenGeneration = job.generation
        schedule { [weak self] in
            Task {
                await BackgroundRelease.shared.pausing { await job.run() }
                if self?.core === core, self?.state.generation == job.generation {
                    self?.readyFirstScreenGeneration = job.generation
                }
                self?.nextFrame { [weak self] in
                    self?.finishFirstScreen(job, of: core)
                }
            }
        }
    }

    private func finishFirstScreen(_ job: CoreLayoutJob, of core: CoreDocumentLayout) {
        guard core === self.core else {
            return
        }
        if firstScreenGeneration == job.generation {
            firstScreenGeneration = nil
        }
        if readyFirstScreenGeneration == job.generation {
            readyFirstScreenGeneration = nil
        }
        install(job)
        nextFrame { [weak self] in
            guard let self, core === self.core else {
                return
            }
            core.record { rmd_document_layout_did_show_first_screen($0, job.generation) }
        }
        endChange()
        resumeIdleWaiters()
    }

    private func firstLayoutDeadline(from now: ContinuousClock.Instant) -> ContinuousClock.Instant {
        let own = now + synchronousBudget
        if let shared = Self.sharedFirstLayoutDeadline, now < shared + .milliseconds(16) {
            return min(own, shared)
        }
        Self.sharedFirstLayoutDeadline = own
        return own
    }

    /// Starts a layout job if a block waits for one, unless a job runs.
    func startJob() {
        guard !isPerformingLayout, state.needs_job else {
            return
        }
        isPerformingLayout = true
        let core = core
        schedule { [weak self] in
            self?.runJob(of: core)
        }
    }

    /// Takes the next blocks that wait for layout and lays them out off the main actor.
    ///
    /// If other calls have laid them all out since ``startJob()``, this reports a change without a
    /// shift. A view takes the reader's place with the first change after it shows the document.
    private func runJob(of core: CoreDocumentLayout) {
        guard core === self.core else {
            return
        }
        guard let layoutJob = takeJob(isFirstScreen: false) else {
            if core === self.core {
                isPerformingLayout = false
                notifyChange(0)
                resumeIdleWaiters()
            }
            return
        }
        job = Task { [weak self] in
            await BackgroundRelease.shared.pausing { await layoutJob.run() }
            self?.finish(layoutJob, of: core)
        }
    }

    /// Takes the next job, or starts over if the core failed to give one.
    private func takeJob(isFirstScreen: Bool) -> CoreLayoutJob? {
        let job = core.takeJob(isFirstScreen: isFirstScreen)
        guard !core.hasFailed else {
            replaceCore()
            return nil
        }
        return job
    }

    private func finish(_ layoutJob: CoreLayoutJob, of core: CoreDocumentLayout) {
        guard core === self.core else {
            return
        }
        job = nil
        isPerformingLayout = false
        install(layoutJob)
        endChange()
        resumeIdleWaiters()
    }

    /// Puts the results of a job in place, unless the blocks changed generation since it started.
    private func install(_ job: CoreLayoutJob) {
        guard !job.hasFailed else {
            if job.generation == state.generation {
                replaceCore()
            }
            return
        }
        report(core.install(job))
    }

    /// Brings the views of the app and the highlighter up to date after a call of the core, and
    /// reports what changed.
    private func report(_ change: CoreDocumentLayout.Change) {
        guard !core.hasFailed else {
            replaceCore()
            return
        }
        knownCards = [:]
        handleEvents()
        core.releaseDroppedLayouts()
        if knownLayout.generation != state.generation {
            knownLayout.generation = state.generation
            job?.cancel()
        }
        if let shift = change.anchorShift {
            notifyChange(shift)
        }
        reportHeightChange()
    }

    /// Calls ``onHeightChange`` if ``height`` differs from the height it last reported.
    private func reportHeightChange() {
        let height = height
        guard height != reportedHeight else {
            return
        }
        let oldHeight = reportedHeight
        reportedHeight = height
        onHeightChange?(oldHeight)
    }

    /// Shows an empty document after the core failed to read its text.
    func startOver() {
        guard !putsAside({ $0.startOver() }) else {
            return
        }
        hasStartedOver = false
        replaceCore()
        endChange()
    }

    /// Shows an empty document after the core failed, and asks the host for the text again.
    ///
    /// The core can have half of a change then, so nothing of its document goes on. The new one
    /// numbers its blocks and views from the start, so work that ran for the earlier ones goes to
    /// objects that nothing uses. Between two changes of the host, only the first failure does this.
    private func replaceCore() {
        guard !hasStartedOver else {
            return
        }
        hasStartedOver = true
        job?.cancel()
        job = nil
        isPerformingLayout = false
        firstScreenGeneration = nil
        readyFirstScreenGeneration = nil
        waitingChanges = []
        forgetBlocks()
        codeHighlighting = CodeHighlighting(schedule: schedule, pause: pause)
        customBlockViews = CustomBlockViews(schedule: schedule, nextFrame: nextFrame)
        earlierResets = resets + 1
        core = CoreDocumentLayout(
            width: width,
            style: CoreDocumentStyle(style),
            callbacks: callbacks
        )
        knownLayout = (0, 0)
        if hasBeenDrawn {
            core.record(rmd_document_layout_did_draw)
        }
        let hasViews = !codeBlockRenderers.isEmpty
        core.change { rmd_document_layout_code_views_changed($0, hasViews, $1) }
        if imageRenderer != nil {
            core.change { rmd_document_layout_images_changed($0, true, nil, 0, $1) }
        }
        notifyChange(0)
        reportHeightChange()
        onFailure?()
        resumeIdleWaiters()
    }

    /// Forgets what the views of the app and the highlighter have for the blocks of the document.
    private func forgetBlocks() {
        customBlocks = [:]
        customBlockViews.removeAllViews()
        codeHighlighting.forgetAll()
        callbacks.codeColors = [:]
        knownCards = [:]
    }
}

extension DocumentLayout {
    /// Returns a code block for the code highlighter, or `nil` if the document has another block or
    /// none in its place.
    func codeBlock(_ block: BlockVersion) -> CodeHighlighting.Block? {
        guard let placed = core.block(block.id), placed.version == block.version,
            placed.recordKind == .code, let elements = core.elements(of: placed)
        else {
            return nil
        }
        return CodeHighlighting.Block(
            elements: elements,
            colors: callbacks.codeColors[block] ?? CodeColors(),
            showsColors: !placed.is_in_view || customBlocks[block.id]?.takesColors != false,
            isFinished: placed.is_finished
        )
    }

    /// Records how many lines of a code block the latest call of the highlighter received, so that
    /// the block loses its colors when one of them changes.
    func setHighlightedLineCount(_ count: Int, of block: BlockVersion) {
        core.record { rmd_document_layout_set_highlighted_lines($0, block.id, true, count) }
    }

    /// Gives a code block other colors, and shows them from the first line that they change.
    ///
    /// - Parameters:
    ///   - colors: The colors of all lines of the block.
    ///   - block: The block.
    ///   - line: The first line whose colors change, or `nil` if none does.
    func setCodeColors(_ colors: CodeColors, of block: BlockVersion, changedFrom line: Int?) {
        guard core.block(block.id)?.version == block.version else {
            return
        }
        callbacks.codeColors[block] = colors.hasRuns ? colors : nil
        if let line {
            colorsDidChange(of: block, fromLine: line, hasColors: colors.hasRuns)
        }
    }

    /// Shows other colors of a block from one of its lines.
    private func colorsDidChange(of block: BlockVersion, fromLine line: Int, hasColors: Bool) {
        markLinesStale(ofBlock: block.id, from: line)
        core.record {
            rmd_document_layout_code_colors_changed($0, block.id, line, hasColors)
        }
    }

    /// Builds the lines of a block again if a view of the app shows it.
    private func markLinesStale(ofBlock id: UInt64, from line: Int) {
        if let custom = customBlocks[id], core.block(id)?.is_in_view == true {
            customBlockViews.markLinesStale(of: custom.serial, from: line, in: self)
        }
    }

    /// Returns when a renderer of the app shows the code blocks in a language, for the core.
    private func codeView(in language: String?) -> RmdCodeViewKind {
        guard let renderer = codeBlockRenderers.first(where: { $0.drawsBlocks(in: language) })
        else {
            return RMD_CODE_VIEW_NONE
        }
        askedRenderers[Self.bytes(of: language)] = renderer
        return renderer.kind == .closed ? RMD_CODE_VIEW_WHEN_CLOSED : RMD_CODE_VIEW_LIVE
    }

    /// Returns the UTF-8 code units of a language, because Swift counts texts of different
    /// characters that look the same as equal.
    private static func bytes(of language: String?) -> [UInt8]? {
        language.map { Array($0.utf8) }
    }

    /// Gives the views of the app and the highlighter what the latest call of the core meant for
    /// them.
    private func handleEvents() {
        if knownLayout.resets != state.reset_count {
            knownLayout.resets = state.reset_count
            forgetBlocks()
        }
        forgetEarlierPictures()
        let events = core.takeEvents()
        for (index, event) in events.enumerated() {
            switch event.kind {
            case RMD_CODE_EVENT_VIEW_ADDED:
                let next = events[safe: index + 1]
                addView(
                    event,
                    isClosed: event.view == RMD_CODE_VIEW_WHEN_CLOSED
                        || next?.kind == RMD_CODE_EVENT_CLOSED && next?.block == event.block
                )
            case RMD_CODE_EVENT_VIEW_REMOVED:
                removeView(event)
            case RMD_CODE_EVENT_CODE_CHANGED:
                if let custom = customBlocks[event.block] {
                    customBlockViews.codeDidChange(
                        of: custom.serial,
                        fromLine: event.line,
                        in: self
                    )
                }
            case RMD_CODE_EVENT_CLOSED:
                let previous = events[safe: index - 1]
                let isNew =
                    previous?.kind == RMD_CODE_EVENT_VIEW_ADDED && previous?.block == event.block
                if let custom = customBlocks[event.block], !isNew {
                    customBlockViews.blockDidClose(custom.serial, in: self)
                }
            default:
                dropColors(ofBlock: event.block)
            }
        }
        askedRenderers = [:]
    }

    /// Makes the view of a renderer for a code block.
    private func addView(_ event: RmdCodeEvent, isClosed: Bool) {
        guard let block = core.block(event.block), let elements = core.elements(of: block) else {
            return
        }
        let language = elements.codeLanguage
        guard let renderer = askedRenderers[Self.bytes(of: language)] else {
            return
        }
        customBlocks[event.block] = CustomBlock(serial: event.serial, kind: renderer.kind)
        customBlockViews.addView(
            event.serial,
            from: renderer,
            language: language,
            isClosed: isClosed,
            for: block.blockVersion,
            in: self
        )
    }

    /// Lets go of the view of a code block.
    private func removeView(_ event: RmdCodeEvent) {
        if customBlocks[event.block]?.serial == event.serial {
            customBlocks[event.block] = nil
        }
        if core.block(event.block) == nil {
            customBlockViews.removeViewOfRemovedBlock(event.serial)
        } else {
            customBlockViews.removeView(event.serial)
        }
    }

    /// Drops the colors of a block whose code changed, so that the next highlighter call receives
    /// every line again.
    private func dropColors(ofBlock id: UInt64) {
        guard let block = core.block(id)?.blockVersion else {
            return
        }
        codeHighlighting.didDropColors(of: block)
        if callbacks.codeColors.removeValue(forKey: block) != nil {
            markLinesStale(ofBlock: id, from: 0)
        }
    }

    /// Takes note that the view of a closed block is there, so that a view of the document measures
    /// it.
    func customBlockViewIsReady(for block: BlockVersion) {
        guard let custom = customBlocks[block.id], core.block(block.id)?.version == block.version
        else {
            return
        }
        report(
            core.change {
                rmd_document_layout_view_is_ready($0, block.id, custom.serial, $1)
            }
        )
        endChange()
    }

    /// Asks for the measurement of views that show blocks while they stream, after their code
    /// changed.
    func customBlockViewsDidChange(for blocks: [BlockVersion]) {
        let ids = blocks.filter { core.block($0.id)?.version == $0.version }.map(\.id)
        for id in ids {
            customBlocks[id]?.heightsAhead = [:]
        }
        let change = core.change {
            rmd_document_layout_measure_views_again($0, ids, ids.count, $1)
        }
        report(change)
        if change.anchorShift == nil {
            notifyChange(0)
        }
        endChange()
    }
}

/// A handler that a view added to follow the changes of a document.
private struct ChangeObserver {
    /// The view that shows the document.
    weak var owner: UIView?

    /// Called with the distance in points that the content at the document's anchor moved down.
    let handler: (_ anchorShift: CGFloat) -> Void
}
