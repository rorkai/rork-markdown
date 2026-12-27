public import CoreGraphics

/// One Markdown text and its layout, which a host keeps for a row of its own scroll view.
///
/// A document outlives the views that show it, so a host can size its row from the document's
/// layout before the row appears, and a row that scrolls away and back does not lay the text out
/// again. A ``Markdown`` view created with ``Markdown/init(_:)`` shows the document.
///
/// Give the document the width that its row shows it at. The document lays out on the main actor
/// what ``layoutIfNeeded(for:)`` asks for and the rest off the main thread, and it calls
/// ``layoutChangeHandler`` in the run-loop turn that changes its height. A host that resizes the
/// row in that call never shows the row at a height other than its text's.
///
/// ```swift
/// let document = MarkdownDocument(theme: theme, width: rowWidth, text: message.text)
/// document.layoutChangeHandler = { [weak self] _ in
///     self?.resizeRow(of: message)
/// }
/// ```
@_spi(TextEngine) @MainActor public final class MarkdownDocument {
    /// The parsed text and the layout that shows it.
    package let storage: DocumentStorage

    /// The theme and the layout style that the document lays out with.
    private var sharedStyle: SharedLayoutStyle

    /// Whether ``finish()`` ended the text.
    public private(set) var isFinished = false

    /// Called in the run-loop turn that changes ``height``, before the next frame can draw the
    /// new layout.
    ///
    /// A change of the text, the theme or the width, and layout work that finishes off the main
    /// thread, all report here. The document does not call it for a change that leaves the height
    /// as it was.
    public var layoutChangeHandler: ((MarkdownLayoutChange) -> Void)? {
        didSet {
            observeHeight()
        }
    }

    /// Creates a document.
    ///
    /// The text stays open for ``append(_:)`` until you call ``finish()``.
    ///
    /// - Parameters:
    ///   - theme: The fonts, colors and spacing of the text.
    ///   - width: The width in points that the text wraps at.
    ///   - text: The Markdown text so far.
    ///   - mathDelimiters: The TeX delimiters that the document reads as math, where an empty set
    ///     turns math off.
    ///   - imageRenderer: The renderer that draws the images, or `nil` to show their alternative
    ///     text.
    public init(
        theme: MarkdownTheme,
        width: CGFloat,
        text: String = "",
        mathDelimiters: MarkdownMathDelimiters = .all,
        imageRenderer: (any MarkdownImageRenderer)? = nil
    ) {
        sharedStyle = SharedLayoutStyle.of(theme)
        storage = DocumentStorage(
            width: width,
            style: sharedStyle.style,
            mathDelimiters: mathDelimiters
        )
        self.imageRenderer = imageRenderer
        storage.layout.setImageRenderer(imageRenderer.map { ImageRenderer($0) })
        if !text.isEmpty {
            storage.update(text: text, isComplete: false)
        }
    }

    /// The Markdown text so far.
    ///
    /// Setting it starts a new document, which stays open until ``finish()``. If the old one was
    /// still open and the new text starts with it, the parser reads only what it adds. After
    /// ``finish()``, the parser reads the whole new text.
    ///
    /// If the new text only checks or unchecks tasks of the old one, the blocks that it does not
    /// change keep their layouts. A finished document then keeps the end that ``finish()`` gave it
    /// until more text arrives.
    public var text: String {
        get { storage.latestText }
        set {
            isFinished = false
            storage.update(text: newValue, isComplete: false)
        }
    }

    /// Adds text to the end of an open document, as a streamed one grows.
    ///
    /// The parser reads only the added text, so an append costs time that grows with the added
    /// text, not with the document.
    ///
    /// - Parameter text: The text to add. Calling this after ``finish()`` is a programming error.
    public func append(_ text: String) {
        precondition(!isFinished, "MarkdownDocument takes no text after finish().")
        storage.append(text)
    }

    /// Ends the text, so the document shows what a parse of the whole text gives.
    ///
    /// While the text is open, the parser can hold back its end, where later text may change what
    /// the syntax means.
    public func finish() {
        isFinished = true
        storage.update(text: storage.latestText, isComplete: true)
    }

    /// The fonts, colors and spacing of the text.
    ///
    /// Setting a theme equal to the current one does nothing. Any other theme lays the whole text
    /// out again, a change of color included.
    public var theme: MarkdownTheme {
        get { sharedStyle.theme }
        set {
            guard newValue != sharedStyle.theme else {
                return
            }
            sharedStyle = SharedLayoutStyle.of(newValue)
            storage.layout.setStyle(sharedStyle.style)
        }
    }

    /// The renderer that draws the images, or `nil` to show their alternative text.
    ///
    /// Its ``MarkdownImageRenderer/size(of:in:)`` is part of the layout, so a view that shows the
    /// document takes the renderer from here and not from its environment. Setting a renderer equal
    /// to the current one does nothing. Any other renderer lays the blocks with images out again.
    public var imageRenderer: (any MarkdownImageRenderer)? {
        didSet {
            storage.layout.setImageRenderer(imageRenderer.map { ImageRenderer($0) })
        }
    }

    /// The width in points that the text wraps at.
    ///
    /// A new width lays the whole text out again, and the height reports the new layout through
    /// ``layoutChangeHandler`` as it arrives.
    public var width: CGFloat {
        get { storage.layout.width }
        set { storage.layout.setWidth(newValue) }
    }

    /// The height of the laid-out text in points, with estimates for blocks that are not laid out.
    ///
    /// Round it up to whole pixels of the display before you give it to a row, as a ``Markdown``
    /// view rounds its own height.
    public var height: CGFloat {
        storage.layout.height
    }

    /// Whether ``height`` can still change without a change to the text, the theme or the width.
    ///
    /// The height is an estimate before the first layout and while blocks wait for layout work off
    /// the main thread. A long document that is parsed off the main thread also keeps an estimate
    /// until the parse ends. Text after a single `$` that can still be a formula or a price is
    /// hidden for at most 400 milliseconds, and the height leaves it out. Each change of the height
    /// reports through ``layoutChangeHandler``.
    public var isHeightEstimated: Bool {
        storage.isHeightEstimated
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
    public func layoutIfNeeded(for visibleRect: CGRect) {
        let visible = visibleRect.minY..<max(visibleRect.minY, visibleRect.maxY)
        if storage.layout.needsLayout(in: visible) {
            storage.layout.ensureLayout(in: visible)
        }
    }

    /// Connects the layout's height changes to ``layoutChangeHandler``.
    private func observeHeight() {
        guard layoutChangeHandler != nil else {
            storage.layout.onHeightChange = nil
            return
        }
        storage.layout.onHeightChange = { [weak self] oldHeight in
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
@_spi(TextEngine) public struct MarkdownLayoutChange: Sendable, Equatable {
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
