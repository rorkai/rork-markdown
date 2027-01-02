public import UIKit

/// One Markdown text and its layout, which an app keeps for a ``MarkdownView``.
///
/// A document outlives the views that show it, so a row that scrolls away and back does not lay
/// the text out again. Keep one for each row next to your own data, and give it to the view of the
/// cell that shows the row.
///
/// ```swift
/// let document = MarkdownDocument("The answer is", isComplete: false)
/// markdownView.document = document
/// document.append(" **42**.")
/// document.finish()
/// ```
///
/// The view gives the document its width and its look. The text wraps at the width of the view, and
/// the fonts, colors and renderers are those of its configuration. A document has one of each, so
/// one view at a time shows it, as ``MarkdownView/document`` describes. A document that no view
/// has shown holds only its text. It has no height, and appending to it parses nothing. To lay it out
/// before a view needs it, call ``prepareForDisplay(width:configuration:compatibleWith:)``.
///
/// A list that sets the heights of its rows itself reads ``height`` and learns from
/// ``layoutChangeHandler`` when it changes.
@MainActor public final class MarkdownDocument {
    /// The parsed text and the layout that shows it, or `nil` until a view gives the document its
    /// look.
    package private(set) var storage: DocumentStorage?

    /// What the latest view gave the document, or `nil` before the first one.
    package private(set) var appearance: DocumentAppearance?

    /// A view that has the document.
    private struct View {
        weak var surface: MarkdownSurfaceView?
    }

    /// The views in windows that have the document, in the order in which they got it.
    private var views: [View] = []

    /// The view that shows the document, or one outside a window that prepares it for its first
    /// frame.
    private weak var shownView: MarkdownSurfaceView?

    /// The scroll view with an item for the document, which hears of each change of its layout.
    package weak var scrollView: (any DocumentScrollView)?

    /// The copy of the text that ``height(measuredAtWidth:in:)`` lays out, one at a time.
    private var measurement: Measurement?

    /// The heights that earlier copies found, until the text or the look changes.
    private var measuredHeights: [MeasuredHeight] = []

    /// Whether the views measure again once the copy in ``measurement`` has its layout.
    private var isWaitingForCopy = false

    /// The text until ``storage`` holds it.
    private var textBeforeLayout: String

    /// The value of ``isComplete``.
    private var hasEnded: Bool

    /// The width that the document starts with once it has a look.
    private var widthBeforeLayout: CGFloat = 0

    /// The TeX delimiters that the document reads as math.
    ///
    /// The parser keeps them for its whole life, so they stay as the initializer set them.
    package let mathDelimiters: MarkdownMathDelimiters

    /// Called in the run-loop turn that changes ``height``, before the next frame can draw the
    /// new layout.
    ///
    /// A change of the text, a new width or look from a view, and layout work that finishes off the
    /// main thread, all report here. The document does not call it for a change that leaves the
    /// height as it was. A list that resizes the row in that call never shows the row at a height
    /// other than its text's.
    ///
    /// ```swift
    /// document.layoutChangeHandler = { [weak collectionView] _ in
    ///     collectionView?.collectionViewLayout.invalidateLayout()
    /// }
    /// ```
    public var layoutChangeHandler: ((MarkdownLayoutChange) -> Void)? {
        didSet {
            observeHeight()
        }
    }

    /// Creates a document.
    ///
    /// - Parameters:
    ///   - text: The Markdown text so far.
    ///   - isComplete: Whether the text is final, as ``Markdown/init(_:isComplete:)`` takes it.
    ///   - mathDelimiters: The TeX delimiters that the document reads as math, where an empty set
    ///     turns math off.
    public init(
        _ text: String = "",
        isComplete: Bool = true,
        mathDelimiters: MarkdownMathDelimiters = .all
    ) {
        textBeforeLayout = text
        hasEnded = isComplete
        self.mathDelimiters = mathDelimiters
    }

    /// The Markdown text so far.
    ///
    /// Setting it leaves ``isComplete`` as it is. If the document is not complete and the new text
    /// starts with the old one, the parser reads only what it adds. It reads any other text from the
    /// start.
    ///
    /// If the new text only checks or unchecks tasks of the old one, the blocks that it does not
    /// change keep their layouts.
    public var text: String {
        get { storage?.latestText ?? textBeforeLayout }
        set { update(text: newValue, isComplete: isComplete) }
    }

    /// Returns whether the text has the same bytes as another one.
    ///
    /// Swift also calls two texts equal that write a letter such as é with other code points.
    package func hasBytes(of other: String) -> Bool {
        DocumentStorage.hasSameBytes(text, other)
    }

    /// Whether the text is final.
    ///
    /// While it is `false`, the parser can hold back the end of the text, where later text may
    /// change what the syntax means. A complete document shows what a parse of the whole text gives.
    /// It keeps that end when it opens again, until more text arrives.
    public var isComplete: Bool {
        get { hasEnded }
        set {
            if newValue != hasEnded {
                update(text: text, isComplete: newValue)
            }
        }
    }

    /// Adds text to the end of the document, as a streamed one grows.
    ///
    /// The parser reads only the added text, so an append costs time that grows with the added
    /// text, not with the document. A complete document opens again, and the parser then reads its
    /// whole text once more.
    ///
    /// - Parameter text: The text to add.
    public func append(_ text: String) {
        guard !text.isEmpty else {
            return
        }
        hasEnded = false
        measuredHeights = []
        measurement = measurement?.waitingForText(isComplete: false)
        if let storage {
            storage.append(text)
        } else {
            textBeforeLayout += text
        }
    }

    /// Ends the text, which sets ``isComplete`` to `true`.
    public func finish() {
        isComplete = true
    }

    /// Shows new text, which can be final, in one step.
    ///
    /// - Parameters:
    ///   - text: The whole text so far.
    ///   - isComplete: Whether the text is final.
    package func update(text: String, isComplete: Bool) {
        hasEnded = isComplete
        measuredHeights = []
        measurement = measurement?.waitingForText(isComplete: isComplete)
        if let storage {
            storage.update(text: text, isComplete: isComplete)
        } else {
            textBeforeLayout = text
        }
    }

    /// Gives the document the look of the view that shows it, and parses its text if it has none
    /// yet.
    ///
    /// Another theme lays the whole text out again, a change of color included.
    ///
    /// - Parameter appearance: The look.
    /// - Returns: The parsed text and its layout.
    @discardableResult
    package func setAppearance(_ appearance: DocumentAppearance) -> DocumentStorage {
        setAppearance(appearance, parsesOffMainActor: false)
    }

    /// Gives the document a look, and chooses where to parse the text if it has not been parsed yet.
    ///
    /// - Parameters:
    ///   - appearance: The look.
    ///   - parsesOffMainActor: Whether a text of any length parses off the main actor. Otherwise only
    ///     a long one does.
    /// - Returns: The text and its layout.
    @discardableResult
    private func setAppearance(
        _ appearance: DocumentAppearance,
        parsesOffMainActor: Bool
    ) -> DocumentStorage {
        let previousStyle = self.appearance?.style
        self.appearance = appearance
        measuredHeights = []
        measurement = nil
        if let storage {
            if appearance.style !== previousStyle {
                storage.layout.setStyle(appearance.style.style)
            }
            apply(appearance, to: storage.layout)
            return storage
        }
        let storage = DocumentStorage(
            width: widthBeforeLayout,
            style: appearance.style.style,
            mathDelimiters: mathDelimiters
        )
        storage.layout.recentCodeColors = .shared
        storage.layout.recentBlockLayouts = .shared
        apply(appearance, to: storage.layout)
        self.storage = storage
        observeHeight()
        if parsesOffMainActor, !textBeforeLayout.isEmpty {
            storage.readOffMainActor(textBeforeLayout, isComplete: isComplete)
        } else {
            storage.update(text: textBeforeLayout, isComplete: isComplete)
        }
        textBeforeLayout = ""
        return storage
    }

    private func apply(_ appearance: DocumentAppearance, to layout: DocumentLayout) {
        layout.codeHighlighter = appearance.codeHighlighter
        layout.codeBlockRenderers = appearance.codeBlockRenderers
        layout.setImageRenderer(appearance.imageRenderer)
    }

    /// Makes a view the one that shows the document, unless that is another one.
    ///
    /// In a window, only the view that got the document last can show it. Outside a window, a view can
    /// do so while no other view has the document, to prepare it for its first frame.
    ///
    /// - Returns: Whether the view shows the document.
    func startShowing(in view: MarkdownSurfaceView) -> Bool {
        let isFree = frontView == nil && (shownView == nil || shownView === view)
        guard view.window == nil ? isFree : frontView === view else {
            return false
        }
        shownView = view
        return true
    }

    /// The view in a window that got the document last.
    private var frontView: MarkdownSurfaceView? {
        views.last { $0.surface != nil }?.surface
    }

    /// Lets a view in a window show the document, and turns the view that showed it empty.
    func bringToFront(_ view: MarkdownSurfaceView) {
        views.removeAll { $0.surface == nil || $0.surface === view }
        views.append(View(surface: view))
        if let shownView, shownView !== view {
            shownView.letGoOfDocument()
        }
        shownView = view
    }

    /// Lets the view that had the document before show it again after a view has left its window.
    func viewDidLeaveWindow(_ view: MarkdownSurfaceView) {
        views.removeAll { $0.surface == nil || $0.surface === view }
        guard let frontView, shownView === view else {
            return
        }
        view.letGoOfDocument()
        shownView = frontView
        frontView.showDocument()
    }

    /// Forgets a view that got another document or none.
    func remove(_ view: MarkdownSurfaceView) {
        views.removeAll { $0.surface == nil || $0.surface === view }
        if shownView === view {
            shownView = frontView
            frontView?.showDocument()
        }
    }

    /// Parses the text and lays it out away from the main thread, before a view shows the document.
    ///
    /// Call it for the documents that come on screen next, such as for the first page of a list. The
    /// call returns once ``height`` is exact and code blocks have their colors. The view then draws the
    /// text in its first frame at that height. A code block of more than 16,384 UTF-16 code units
    /// gets its colors only after a view shows it.
    ///
    /// ```swift
    /// await document.prepareForDisplay(
    ///     width: collectionView.bounds.width,
    ///     configuration: configuration,
    ///     compatibleWith: collectionView.traitCollection
    /// )
    /// ```
    ///
    /// Pass the width, the configuration and the traits that the view will have. A view that
    /// differs lays the document out again. If a view in a window has already laid the document out,
    /// the document keeps the width and the look of that view.
    ///
    /// The layout stays in the document until the app lets go of the document or calls
    /// ``discardContentIfPossible()``. If the task is canceled, the call returns early, and the
    /// document goes on with the work that it has started.
    ///
    /// The call can also prepare a document whose text still grows. Text after a single `$` can then
    /// show a moment after the call returns, as ``isHeightEstimated`` describes. A code block that a
    /// renderer of the configuration draws keeps the height of the built-in block until a view
    /// measures it, and ``isHeightEstimated`` stays `true` until then.
    ///
    /// - Parameters:
    ///   - width: The width in points that the view will have.
    ///   - configuration: The configuration that the view will have.
    ///   - traitCollection: The traits that the view will have, which give the text size, the Bold
    ///     Text setting and the layout direction.
    public func prepareForDisplay(
        width: CGFloat,
        configuration: MarkdownView.Configuration,
        compatibleWith traitCollection: UITraitCollection
    ) async {
        if frontView == nil || storage == nil {
            self.width = width
            let appearance = configuration.appearance(compatibleWith: traitCollection)
            setAppearance(appearance, parsesOffMainActor: true)
            storage?.layout.restoreLines()
        }
        await storage?.layout.waitForLayout()
    }

    /// Gives the document the width and the theme that its view will have.
    ///
    /// A host that sizes a row before its view exists calls it, and the document then has a height.
    /// Call it again for every document when the rows change their width or the reader changes the
    /// text size. A call with the values that the document has does nothing.
    ///
    /// The call takes no renderers of code blocks. The document keeps those that a view gave it, and
    /// before the first view it has none. A block that a renderer draws has the height of the built-in
    /// block until a view measures it, so the height of the document can change when it first shows.
    /// ``prepareForDisplay(width:configuration:compatibleWith:)`` takes the renderers with the
    /// configuration, and ``isHeightEstimated`` then tells that the height can change.
    ///
    /// - Parameters:
    ///   - width: The width in points that the text wraps at.
    ///   - theme: The fonts, colors and spacing.
    ///   - imageRenderer: The renderer that draws the images, whose sizes are part of the layout, or
    ///     `nil` to show their alternative text.
    @_spi(TextEngine) public func prepareLayout(
        width: CGFloat,
        theme: MarkdownTheme,
        imageRenderer: (any MarkdownImageRenderer)? = nil
    ) {
        self.width = width
        setAppearance(
            DocumentAppearance(
                theme: theme,
                codeHighlighter: appearance?.codeHighlighter,
                codeBlockRenderers: appearance?.codeBlockRenderers ?? [],
                imageRenderer: imageRenderer.map { ImageRenderer($0) }
            )
        )
    }

    /// The width in points that the text wraps at, which is 0 until the document gets one.
    package var width: CGFloat {
        get { storage?.layout.width ?? widthBeforeLayout }
        set {
            if let storage {
                storage.layout.setWidth(newValue)
            } else {
                widthBeforeLayout = newValue
            }
        }
    }

    /// Returns the height that the text needs at a width in a look, and leaves the layout that a view
    /// shows as it is.
    ///
    /// A document has one width and one look, so the call lays out a copy of the text for others, for
    /// as long as the first layout of a document can take on the main actor. While the text grows, the
    /// copy reads only what is new. Text that needs more time counts with an estimated height at first.
    /// The copy then finishes its layout off the main actor, and the views invalidate their size if
    /// its height changes. A code block that a renderer draws always counts with an estimate.
    ///
    /// A view around this one can measure several widths in each layout pass. Only one copy lays out
    /// at a time, and it keeps its height once it is ready. The other widths get an estimate until
    /// then, and the views invalidate their size for the next one. Each copy therefore brings the
    /// passes closer to their end. If every width got a new copy at once, none would be ready before
    /// the next pass.
    ///
    /// - Parameters:
    ///   - width: The width in points.
    ///   - appearance: The look.
    /// - Returns: The height in points.
    func height(measuredAtWidth width: CGFloat, in appearance: DocumentAppearance) -> CGFloat {
        if let measurement, measurement.width == width, measurement.style === appearance.style {
            return height(of: measurement)
        }
        let known = measuredHeights.first { $0.width == width && $0.style === appearance.style }
        if let known {
            return known.height
        }
        if let measurement, !measurement.lacksText {
            guard measurement.isReady else {
                measureAgain(after: measurement)
                return storage?.layout.estimatedHeight(atWidth: width) ?? 0
            }
            measuredHeights.append(MeasuredHeight(measurement))
        }
        let copy = MarkdownDocument(text, isComplete: isComplete, mathDelimiters: mathDelimiters)
        copy.width = width
        copy.setAppearance(appearance)
        return height(of: Measurement(width: width, style: appearance.style, copy: copy))
    }

    /// Returns the height of a copy, which gets the text that it lacks first.
    private func height(of measurement: Measurement) -> CGFloat {
        let copy = measurement.copy
        copy.layoutChangeHandler = nil
        if measurement.lacksText {
            copy.update(text: text, isComplete: isComplete)
        }
        let height = copy.storage?.layout.height(forProposedWidth: measurement.width) ?? 0
        if isComplete, measurement.isReady {
            measuredHeights.append(MeasuredHeight(measurement))
            self.measurement = nil
        } else {
            self.measurement = measurement
            self.measurement?.lacksText = false
            copy.layoutChangeHandler = { [weak self] _ in
                self?.invalidateSizesOfViews()
            }
        }
        return height
    }

    /// Invalidates the size of the views once a copy has its layout, for a width that waits for it.
    ///
    /// The copy stays until then, also if the document drops it for a new look. If it went away while
    /// its text is read off the main actor, its layout would wait for that text for good.
    private func measureAgain(after measurement: Measurement) {
        guard !isWaitingForCopy else {
            return
        }
        isWaitingForCopy = true
        Task { [weak self, copy = measurement.copy] in
            await copy.storage?.layout.waitForLayout()
            withExtendedLifetime(copy) {}
            self?.isWaitingForCopy = false
            self?.invalidateSizesOfViews()
        }
    }

    private func invalidateSizesOfViews() {
        for view in views {
            view.surface?.onSizeInvalidation?()
        }
    }

    /// Frees the laid-out lines of the document, unless a view in a window shows it.
    ///
    /// Call it for the rows of a long list that are some screens away. The document keeps its text and
    /// its ``height``, so the list does not move. A cell that just left the screen can still be in the
    /// window with its document, and the call then does nothing.
    ///
    /// A view that shows the document again lays out what is on the screen before it draws, on the
    /// main thread. Call ``prepareForDisplay(width:configuration:compatibleWith:)`` before the row
    /// comes back to do that work away from the main thread.
    ///
    /// A paragraph or a table too large to lay out in one frame keeps its lines, and so does the text
    /// that the reader selected. A document without a layout stays as it is.
    public func discardContentIfPossible() {
        guard frontView == nil else {
            return
        }
        storage?.layout.discardLines()
    }

    /// The height of the laid-out text in points, with estimates for blocks that are not laid out.
    ///
    /// It is 0 until a view shows or measures the document, or until
    /// ``prepareForDisplay(width:configuration:compatibleWith:)`` starts to lay it out. The empty
    /// document has the height 0 too.
    ///
    /// Round it up to whole pixels of the display before you give it to a row, as
    /// ``MarkdownView/sizeThatFits(_:)`` does.
    public var height: CGFloat {
        storage?.layout.height ?? 0
    }

    /// Whether ``height`` can still change without a change to the text, the width or the look.
    ///
    /// The height is an estimate before the first layout and while blocks wait for layout work off
    /// the main thread. A long document that is parsed off the main thread also keeps an estimate
    /// until the parse ends. Text after a single `$` that can still be a formula or a price is
    /// hidden for at most 400 milliseconds, and the height leaves it out. Each change of the height
    /// reports through ``layoutChangeHandler``.
    public var isHeightEstimated: Bool {
        storage?.isHeightEstimated ?? true
    }

    /// Lays out on the main actor the elements in a rectangle of the document that still need it.
    ///
    /// Call it before a row first shows the document, with the part of the document that the row
    /// shows, so the row's first frame has text and its height is exact there. The call lays out
    /// every element in the rectangle, so pass only the part that the row shows. The first call
    /// also lays out elements from the top of the document for up to 4 ms. The rest of the document
    /// lays out off the main thread. While a long text parses off the main thread, the call lays
    /// out nothing, and the row keeps the estimated height until the parse ends.
    ///
    /// An element is a whole block, except that a list lays out by item, a table by row, and code
    /// and HTML by runs of 32 lines. A quote of several paragraphs is one element. If the Markdown
    /// of an element is longer than 2,048 UTF-16 code units, the call stops at that element. The
    /// element and the rest of its block keep their estimated heights and show nothing until the
    /// layout off the main thread reaches them.
    ///
    /// A table is long if the rows that are not measured yet have more than 256 cells, more than
    /// 4,096 code units in all or more than 2,048 in one of them. For such a table, the call
    /// estimates the widths of the columns and lays out rows with at most 256 cells in total. It
    /// stops earlier at a row whose text does not fit into a very narrow column. The rest of the
    /// table keeps its estimated height, and the heights of the rows can change until the layout off
    /// the main thread has measured the whole table.
    ///
    /// A long table shows nothing before then if its header row alone has more than 2,048 code
    /// units or if it has more than 128 columns. If it already shows rows of an earlier text, the
    /// call adds none.
    ///
    /// Text that you append and a theme that you set after the row shows lay out off the main
    /// thread. The call does not wait for them, and ``layoutChangeHandler`` reports the heights
    /// that result.
    ///
    /// - Parameter visibleRect: The rectangle in the document's coordinates that a row shows.
    @_spi(TextEngine) public func layoutIfNeeded(for visibleRect: CGRect) {
        let visible = visibleRect.minY..<max(visibleRect.minY, visibleRect.maxY)
        if let layout = storage?.layout, layout.needsLayout(in: visible) {
            layout.ensureLayout(in: visible)
        }
    }

    /// Connects the layout's height changes to ``layoutChangeHandler``.
    private func observeHeight() {
        guard layoutChangeHandler != nil else {
            storage?.layout.onHeightChange = nil
            return
        }
        storage?.layout.onHeightChange = { [weak self] oldHeight in
            guard let self else {
                return
            }
            layoutChangeHandler?(MarkdownLayoutChange(oldHeight: oldHeight, newHeight: height))
        }
    }
}

/// The height of a document before and after a change of its layout.
///
/// ``MarkdownDocument/layoutChangeHandler`` receives one for each change of the height.
///
/// ```swift
/// document.layoutChangeHandler = { change in
///     scrollView.contentSize.height += change.newHeight - change.oldHeight
/// }
/// ```
public struct MarkdownLayoutChange: Sendable, Equatable {
    /// The height in points before the change.
    public var oldHeight: CGFloat

    /// The height in points after the change, which ``MarkdownDocument/height`` returns.
    public var newHeight: CGFloat

    /// Creates a change of a document's height, for example to test a change handler.
    ///
    /// - Parameters:
    ///   - oldHeight: The height in points before the change.
    ///   - newHeight: The height in points after the change.
    public init(oldHeight: CGFloat, newHeight: CGFloat) {
        self.oldHeight = oldHeight
        self.newHeight = newHeight
    }
}

/// A copy of a document's text, at a width or in a look that the document does not have.
@MainActor
private struct Measurement {
    /// The width in points.
    let width: CGFloat

    /// The fonts, colors and spacing.
    let style: SharedLayoutStyle

    /// The document that has the width and the look.
    let copy: MarkdownDocument

    /// Whether the text has changed since the copy got it.
    var lacksText = false

    /// Whether the height of the copy stays as it is until the text changes.
    ///
    /// A code block that a renderer draws has an estimated height for good, because no view measures
    /// it for a copy.
    var isReady: Bool {
        !copy.isHeightEstimated || copy.storage?.layout.isIdle == true
    }

    /// Returns the copy for a document whose text has changed since.
    ///
    /// The copy gets the new text only when a view asks for a height again. If no view has asked for
    /// one since an earlier change and the text ends, the copy is of no more use.
    ///
    /// - Parameter isComplete: Whether the new text is final.
    /// - Returns: The copy, or `nil` if the next measurement starts over.
    func waitingForText(isComplete: Bool) -> Measurement? {
        guard !(lacksText && isComplete) else {
            return nil
        }
        var measurement = self
        measurement.lacksText = true
        return measurement
    }
}

/// The height of a document's text at a width or in a look that the document does not have.
private struct MeasuredHeight {
    /// The width in points.
    let width: CGFloat

    /// The fonts, colors and spacing.
    let style: SharedLayoutStyle

    /// The height in points.
    let height: CGFloat

    /// Takes the height of a copy that has its layout.
    @MainActor
    init(_ measurement: Measurement) {
        width = measurement.width
        style = measurement.style
        height = measurement.copy.height
    }
}
