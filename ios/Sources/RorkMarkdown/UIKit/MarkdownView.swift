public import UIKit

/// A UIKit view that shows a Markdown document, whether it is finished or still being written.
///
/// Use it for the rows of a `UICollectionView` or a `UITableView`, or anywhere else in a UIKit
/// interface. It draws the same text as ``Markdown`` and hosts no SwiftUI view for it.
///
/// ```swift
/// let markdownView = MarkdownView()
/// markdownView.configuration.font = .preferredFont(forTextStyle: .callout)
/// markdownView.document = MarkdownDocument("# Shopping\n\n- [ ] Milk\n- [x] Bread")
/// markdownView.linkHandler = { view, url in
///     view.window?.windowScene?.open(url, options: nil)
/// }
/// ```
///
/// The app keeps the ``MarkdownDocument``, which holds the text and its layout, and changes the text
/// there. The view gives the document its width and the look from ``configuration``. The text size,
/// the Bold Text setting and the layout direction come from the traits of the view.
///
/// The view takes the width that you give it and needs the height of its text. ``sizeThatFits(_:)``
/// returns that height for a width. With Auto Layout, set ``preferredMaxLayoutWidth`` before UIKit
/// measures the view, as for a `UILabel` with several lines. If the text of the view grows, the
/// view tells Auto Layout and the cell around it to measure it again.
///
/// One view at a time shows a document. ``document`` describes what happens when another view gets
/// it. Everything else that ``Markdown`` says about the text applies here too, such as how text that
/// is not complete looks, how the reader selects it and how it keeps its place in a scroll view.
/// <doc:ShowingMarkdownInUIKit> shows the cell of a list.
public final class MarkdownView: UIView {
    /// The view that draws the document and handles its touches.
    let surface = MarkdownSurfaceView(frame: .zero)

    /// The document that the view shows, or `nil` for an empty view.
    ///
    /// Set it for each row, and set it to `nil` when a cell goes back to the list for another row.
    /// The document keeps its layout, so showing it again at the same width costs no layout.
    ///
    /// If several views in a window have the same document, the one that got it last shows it. The
    /// others keep their height and turn empty until that view leaves its window. A list can
    /// therefore show a new cell for a document before it lets go of the old one, and a row shows the
    /// document again when a page over it closes. The row is empty while the page slides in or the
    /// reader swipes it back. If your app shows both at once, give each view its own document with the
    /// same text.
    ///
    /// A view that is not in a window can measure a document that another view shows.
    public var document: MarkdownDocument? {
        didSet {
            guard document !== oldValue else {
                surface.takeDocument()
                return
            }
            surface.document = document
            updateTaskResponder()
            setNeedsLayout()
            invalidateIntrinsicContentSize()
        }
    }

    /// The fonts, colors, styles and renderers of the text.
    ///
    /// Give all views of a list the same value, so that their styles run only once. A new value lays
    /// out the document again, also if only a color differs.
    public var configuration = Configuration() {
        didSet {
            if !configuration.isSame(as: oldValue) {
                updateAppearance()
            }
        }
    }

    /// Whether the reader can select and copy the text.
    ///
    /// The default is `true`.
    public var isSelectable: Bool {
        get { surface.allowsTextSelection }
        set { surface.allowsTextSelection = newValue }
    }

    /// Whether the menu of a link shows a preview of the web page.
    ///
    /// The default is `false`, because a preview loads the page. The menu shows the address in both
    /// cases.
    public var showsLinkPreviews: Bool {
        get { surface.showsLinkPreviews }
        set { surface.showsLinkPreviews = newValue }
    }

    /// How the view shows the content that it gains while its text grows.
    ///
    /// The default is ``MarkdownContentTransition/identity``.
    public var contentTransition = MarkdownContentTransition.identity {
        didSet {
            surface.fadesNewContent = contentTransition.fadesNewContent
        }
    }

    /// Which moves of the scroll view around it the view makes.
    ///
    /// The default is ``MarkdownScrollAdjustment/automatic``. Give all Markdown views in a scroll view
    /// the same value.
    public var scrollAdjustment = MarkdownScrollAdjustment.automatic {
        didSet {
            updateScrollAdjustment()
        }
    }

    /// The width in points at which ``intrinsicContentSize`` measures the text, or 0 for the current
    /// width of the view.
    ///
    /// Auto Layout asks a new view for its height before the view has a width. Set the width that the
    /// view will have, and the first answer is right. Set it again when that width changes.
    public var preferredMaxLayoutWidth: CGFloat = 0 {
        didSet {
            if preferredMaxLayoutWidth != oldValue {
                invalidateIntrinsicContentSize()
            }
        }
    }

    /// Opens a link that the reader tapped, chose in the menu of the link or activated with
    /// VoiceOver.
    ///
    /// The closure gets the view and the address. If it is `nil`, the window scene of the view opens
    /// the address in the app that the system chooses.
    public var linkHandler: ((_ view: MarkdownView, _ url: URL) -> Void)?

    /// Runs when the reader taps the box of a task, such as `- [ ] Milk`.
    ///
    /// If it is `nil`, a box only shows whether the task is done. The view does not change the box
    /// itself, so change the text in the closure. ``SwiftUICore/View/markdownTaskAction(_:)``
    /// describes which taps count.
    ///
    /// ```swift
    /// markdownView.taskHandler = { view, task in
    ///     if let document = view.document {
    ///         task.toggle(in: &document.text)
    ///     }
    /// }
    /// ```
    public var taskHandler: ((_ view: MarkdownView, _ task: MarkdownTask) -> Void)? {
        didSet {
            updateTaskResponder()
        }
    }

    /// Returns the menu for selected text, or `nil` for the menu of the system.
    ///
    /// The closure gets the view, the selection and the entries that the system suggests. The view
    /// calls it each time the system is about to show the menu, and also for the actions that
    /// VoiceOver offers. ``SwiftUICore/View/markdownEditMenu(_:)`` describes both.
    public var editMenuProvider:
        (
            (
                _ view: MarkdownView, _ selection: MarkdownSelection,
                _ suggestedActions: [UIMenuElement]
            ) -> UIMenu?
        )?
    {
        didSet {
            surface.editMenu = editMenuProvider.map { provider in
                MarkdownEditMenu { [weak self] selection, suggestedActions in
                    self.flatMap { provider($0, selection, suggestedActions) }
                }
            }
        }
    }

    /// Creates an empty view.
    public override init(frame: CGRect) {
        super.init(frame: frame)
        setUp()
    }

    /// Creates an empty view from a storyboard or a nib file.
    public required init?(coder: NSCoder) {
        super.init(coder: coder)
        setUp()
    }

    /// Adds the inner view and connects it.
    ///
    /// The inner view follows the size of this one through its autoresizing mask. If a row grows while
    /// its text streams, a frame that `layoutSubviews` sets costs about 0.7 million instructions more
    /// for each update (iOS 27.2 simulator, 2026-12-29).
    private func setUp() {
        surface.allowsTextSelection = true
        surface.onOpenLink = { [weak self] destination in
            self?.open(destination)
        }
        surface.onSizeInvalidation = { [weak self] in
            self?.invalidateIntrinsicContentSize()
        }
        updateScrollAdjustment()
        surface.frame = bounds
        surface.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        addSubview(surface)
        registerForTraitChanges(
            [
                UITraitPreferredContentSizeCategory.self,
                UITraitLegibilityWeight.self,
                UITraitLayoutDirection.self,
            ]
        ) { (view: Self, _: UITraitCollection) in
            view.updateAppearance()
        }
    }

    /// The direction that the view lays its content out in.
    ///
    /// It decides the side of list markers, table columns and the padding of blocks. Each paragraph
    /// takes its own direction from its text.
    public override var semanticContentAttribute: UISemanticContentAttribute {
        didSet {
            if semanticContentAttribute != oldValue {
                updateAppearance()
            }
        }
    }

    /// The height of the text at ``preferredMaxLayoutWidth``, or at the current width of the view if
    /// that is 0.
    ///
    /// The view has no width of its own. The height is an estimate as long as
    /// ``MarkdownDocument/isHeightEstimated`` is `true`, and the view invalidates it when it changes.
    /// It is 0 for a text that has had no width yet. In a cell, it is at least one pixel, because UIKit takes
    /// the cell away from a row without a height.
    public override var intrinsicContentSize: CGSize {
        let width = preferredMaxLayoutWidth > 0 ? preferredMaxLayoutWidth : bounds.width
        return CGSize(width: UIView.noIntrinsicMetric, height: height(forWidth: width))
    }

    /// Returns the width that you pass and the height that the text needs at it.
    ///
    /// The call lays out the start of a document that has no layout for the width yet, for up to 4 ms
    /// in a frame. Text beyond that counts with an estimated height. The view on the screen stays as it
    /// is until you give it the width.
    ///
    /// In a list, a document that has been on the screen at another width counts with an estimated
    /// height at once, so that all rows of the list can take a new width together.
    ///
    /// - Parameter size: The width in points, where a width that is infinite or not positive stands
    ///   for the current width of the view. The height has no effect.
    /// - Returns: The size, with a height in whole pixels and at least one pixel in a cell.
    public override func sizeThatFits(_ size: CGSize) -> CGSize {
        let isWidth = size.width > 0 && size.width < .greatestFiniteMagnitude
        let width = isWidth ? size.width : bounds.width
        return CGSize(width: width, height: height(forWidth: width))
    }

    /// Returns the size of the view for the width of a target size, as ``sizeThatFits(_:)`` does.
    ///
    /// A table view calls this for a view that is the header or the footer of a section and sizes
    /// itself. The priorities have no effect.
    public override func systemLayoutSizeFitting(
        _ targetSize: CGSize,
        withHorizontalFittingPriority horizontalFittingPriority: UILayoutPriority,
        verticalFittingPriority: UILayoutPriority
    ) -> CGSize {
        sizeThatFits(targetSize)
    }

    /// Gives the document its look and the width of the view, and draws the part of it on the screen.
    public override func layoutSubviews() {
        super.layoutSubviews()
        showDocument()
    }

    /// Returns whether a touch at a point belongs to the view.
    ///
    /// The area of a task's box can reach a few points past the edge of the view.
    public override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        super.point(inside: point, with: event)
            || surface.point(inside: convert(point, to: surface), with: event)
    }

    /// Returns the height of the text in whole pixels at a width.
    private func height(forWidth width: CGFloat) -> CGFloat {
        showDocument()
        surface.keepHeightsOffScreenDuringWidthAnimation()
        guard width > 0,
            let height = surface.height(forProposedWidth: width, measuresCopy: true)
        else {
            return surface.intrinsicContentSize.height
        }
        return surface.heightForHost(height, scale: traitCollection.displayScale)
    }

    /// Shows the document in the look of this view, unless another view shows it.
    ///
    /// The view resolves its look only here, when UIKit measures it or lays it out. A new cell can
    /// have other traits than its row before that.
    private func showDocument() {
        guard document != nil else {
            return
        }
        if surface.appearance == nil {
            surface.appearance = configuration.appearance(compatibleWith: lookTraits)
        }
        surface.showDocument()
        if (surface.taskResponder == nil) != (taskHandler == nil) {
            updateTaskResponder()
        }
    }

    /// Gives the document the latest look of the view in the next layout pass.
    private func updateAppearance() {
        surface.appearance = nil
        setNeedsLayout()
        invalidateIntrinsicContentSize()
    }

    private func updateScrollAdjustment() {
        surface.leavesEndToHost = scrollAdjustment.leavesEndToHost
        surface.keepsVisibleContentInPlace = scrollAdjustment.keepsScrollPosition
    }

    /// Makes the boxes of the document's tasks react if the app handles them.
    private func updateTaskResponder() {
        guard let taskHandler, let storage = document?.storage else {
            surface.taskResponder = nil
            return
        }
        let action = MarkdownTaskAction { [weak self] task in
            if let self {
                taskHandler(self, task)
            }
        }
        surface.taskResponder = TaskResponder(document: storage, taskAction: action)
    }

    private func open(_ destination: String) {
        guard let url = URL(string: destination) else {
            return
        }
        if let linkHandler {
            linkHandler(self, url)
        } else {
            window?.windowScene?.open(url, options: nil)
        }
    }
}

extension UIView {
    /// The traits of the view, with the direction that `semanticContentAttribute` gives it.
    package var lookTraits: UITraitCollection {
        let isRightToLeft = effectiveUserInterfaceLayoutDirection == .rightToLeft
        let direction: UITraitEnvironmentLayoutDirection =
            isRightToLeft ? .rightToLeft : .leftToRight
        guard traitCollection.layoutDirection != direction else {
            return traitCollection
        }
        return traitCollection.modifyingTraits { $0.layoutDirection = direction }
    }
}
