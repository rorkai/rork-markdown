import CRorkMarkdown
import LinkPresentation
import UIKit

/// The menu that a long press or a right click on a link of a ``MarkdownSurfaceView`` opens.
///
/// It has the entries that UIKit gives the same link in a text view, in the same order (iOS 27.2,
/// 2026-12-23). Only a phone number differs. It gets the entries of any other address, without the
/// ones that call the number or add it to the contacts.
///
/// A web page has a preview if the view's ``MarkdownSurfaceView/showsLinkPreviews`` is on. Every
/// other menu has the address as its title, and so does the compact menu of a right click, where
/// UIKit shows no preview.
///
/// The menu keeps nothing about a link once it closes. The link travels as the identifier of the
/// menu's configuration instead.
@MainActor
final class LinkMenu: NSObject, UIContextMenuInteractionDelegate {
    /// The gesture recognizers that UIKit adds to the view for the menu.
    private(set) var gestureRecognizers: Set<UIGestureRecognizer> = []

    private weak var surface: MarkdownSurfaceView?

    /// Adds the menu to a view.
    init(on surface: MarkdownSurfaceView) {
        self.surface = surface
        super.init()
        let others = surface.gestureRecognizers ?? []
        surface.addInteraction(UIContextMenuInteraction(delegate: self))
        gestureRecognizers = Set(surface.gestureRecognizers ?? []).subtracting(others)
    }

    /// Keeps the click that UIKit is about to deliver from every other gesture recognizer of the view.
    ///
    /// The text interaction would otherwise select the word and open the edit menu over this menu.
    /// The view cannot refuse its recognizers in `gestureRecognizerShouldBegin(_:)`, because UIKit
    /// asks about them only for the first click (iPadOS 27.2, 2027-01-01).
    ///
    /// A disabled recognizer gets no new touches. UIKit delivers the click before the main queue
    /// runs its next block, which enables the recognizers again. A recognizer whose gesture has
    /// begun stays enabled, because disabling it would cancel the gesture.
    func takeClick() {
        let others = (surface?.gestureRecognizers ?? []).filter {
            $0.isEnabled && $0.state == .possible && !gestureRecognizers.contains($0)
        }
        for recognizer in others {
            recognizer.isEnabled = false
        }
        DispatchQueue.main.async {
            for recognizer in others {
                recognizer.isEnabled = true
            }
        }
    }

    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        configurationForMenuAtLocation location: CGPoint
    ) -> UIContextMenuConfiguration? {
        guard let link = surface?.shownLink(at: location) else {
            return nil
        }
        let isCompact = interaction.menuAppearance == .compact
        let previewProvider = isCompact ? nil : previewProvider(for: link.url)
        return UIContextMenuConfiguration(
            identifier: link,
            previewProvider: previewProvider
        ) { [weak self] _ in
            self?.makeMenu(for: link, showsPage: previewProvider != nil)
        }
    }

    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        configuration: UIContextMenuConfiguration,
        highlightPreviewForItemWithIdentifier identifier: any NSCopying
    ) -> UITargetedPreview? {
        (identifier as? VisibleLink).flatMap(makePreview)
    }

    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        configuration: UIContextMenuConfiguration,
        dismissalPreviewForItemWithIdentifier identifier: any NSCopying
    ) -> UITargetedPreview? {
        guard let link = identifier as? VisibleLink, let line = link.frames.first,
            let current = surface?.shownLink(at: CGPoint(x: line.midX, y: line.midY)),
            current.destination == link.destination, current.frames == link.frames
        else {
            return nil
        }
        return makePreview(of: link)
    }

    func contextMenuInteraction(
        _ interaction: UIContextMenuInteraction,
        willPerformPreviewActionForMenuWith configuration: UIContextMenuConfiguration,
        animator: any UIContextMenuInteractionCommitAnimating
    ) {
        guard let link = configuration.identifier as? VisibleLink else {
            return
        }
        animator.addCompletion {
            link.open()
        }
    }

    /// Returns what makes the preview of a web page, or `nil` for a menu without a preview.
    ///
    /// The page loads as soon as the preview exists, so there is none unless the app asks for it.
    func previewProvider(for url: URL) -> UIContextMenuContentPreviewProvider? {
        guard let surface, surface.showsLinkPreviews, Self.isWebPage(url) else {
            return nil
        }
        return { SafariServicesLoader.makeViewController(for: url) }
    }

    private static func isWebPage(_ url: URL) -> Bool {
        ["http", "https"].contains(url.scheme?.lowercased())
    }

    /// Returns the text that shows where a link goes, as `rmd_shown_address` describes it.
    ///
    /// The core gets the address that the menu opens and not the destination in the document, because
    /// a destination does not name the same server for `URL` as for a browser in every case.
    ///
    /// - Returns: The text, which is empty if the core fails.
    static func title(for url: URL) -> String {
        var address = url.absoluteString
        var buffer: OpaquePointer?
        defer {
            _ = rmd_buffer_free(&buffer)
        }
        let status = address.withUTF8 { rmd_shown_address($0.baseAddress, $0.count, &buffer) }
        var bytes: UnsafePointer<UInt8>?
        var count = 0
        guard status == RMD_OK, rmd_buffer_bytes(buffer, &bytes, &count) == RMD_OK else {
            return ""
        }
        return String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
    }

    /// Returns the menu of a link, whose title is the address unless the menu shows the page.
    ///
    /// The share sheet of a menu without the page loads nothing either. Given a plain `URL`, it
    /// would load the page for its title and its icon before the reader picks where to send it.
    private func makeMenu(for link: VisibleLink, showsPage: Bool) -> UIMenu {
        let url = link.url
        let title = Self.title(for: url)
        let isWebPage = Self.isWebPage(url)
        let open = UIAction(
            title: isWebPage
                ? String(localized: "Open Link", bundle: #bundle)
                : String(localized: "Open", bundle: #bundle),
            image: UIImage(systemName: "safari")
        ) { _ in
            link.open()
        }
        let read = UIAction(
            title: String(localized: "Add to Reading List", bundle: #bundle),
            image: UIImage(systemName: "eyeglasses")
        ) { _ in
            let list = SafariServicesLoader.readingList()
            try? list?.addItem(with: url, title: nil, previewText: nil)
        }
        let copy = UIAction(
            title: isWebPage
                ? String(localized: "Copy Link", bundle: #bundle)
                : String(localized: "Copy", bundle: #bundle),
            image: UIImage(systemName: "link")
        ) { _ in
            UIPasteboard.general.url = url
        }
        let share = UIAction(
            title: String(localized: "Share…", bundle: #bundle),
            image: UIImage(systemName: "square.and.arrow.up")
        ) { [weak self] _ in
            self?.share(showsPage ? url : SharedAddress(url, title: title), from: link)
        }
        return UIMenu(
            title: showsPage ? "" : title,
            children: isWebPage ? [open, read, copy, share] : [open, copy, share]
        )
    }

    private func share(_ item: Any, from link: VisibleLink) {
        guard let surface else {
            return
        }
        let controller = UIActivityViewController(activityItems: [item], applicationActivities: nil)
        controller.popoverPresentationController?.sourceView = surface
        controller.popoverPresentationController?.sourceRect = link.bounds
        surface.nearestController?.present(controller, animated: true)
    }

    /// Returns a copy of the link's lines as they show on the screen, which UIKit lifts above the
    /// text while the menu is open.
    ///
    /// Each line is a copy of its own, so that the words beside the link stay behind.
    private func makePreview(of link: VisibleLink) -> UITargetedPreview? {
        guard let surface, surface.window != nil else {
            return nil
        }
        let bounds = link.bounds
        let copy = UIView(frame: CGRect(origin: .zero, size: bounds.size))
        let frames = link.frames.map { $0.offsetBy(dx: -bounds.minX, dy: -bounds.minY) }
        for (line, frame) in zip(link.frames, frames) {
            guard
                let view = surface.resizableSnapshotView(
                    from: line,
                    afterScreenUpdates: false,
                    withCapInsets: .zero
                )
            else {
                return nil
            }
            view.frame = frame
            copy.addSubview(view)
        }
        return UITargetedPreview(
            view: copy,
            parameters: UIPreviewParameters(textLineRects: frames.map { NSValue(cgRect: $0) }),
            target: UIPreviewTarget(
                container: surface,
                center: CGPoint(x: bounds.midX, y: bounds.midY)
            )
        )
    }
}

/// A link that can have a menu, where the reader sees it.
final class VisibleLink: NSObject, NSCopying {
    /// The destination, as the document spells it.
    let destination: String

    /// The address that the destination names.
    let url: URL

    /// The rectangles that the link's text covers in the visible part of the view, without the
    /// parts that a card hides beside itself.
    let frames: [CGRect]

    /// The rectangle that holds the ``frames``.
    var bounds: CGRect {
        frames.reduce(.null) { $0.union($1) }
    }

    /// What opened links in the view when the menu was made.
    ///
    /// While the menu is open, the view can get another document, whose links open in another way.
    private let onOpen: ((String) -> Void)?

    /// Creates a link from the rectangles that the reader sees.
    ///
    /// The result is `nil` if the destination is not an address, which a tap does not open either,
    /// or if the reader sees none of the link.
    init?(destination: String, frames: [CGRect], onOpen: ((String) -> Void)?) {
        guard let url = URL(string: destination), !frames.isEmpty else {
            return nil
        }
        self.destination = destination
        self.url = url
        self.frames = frames
        self.onOpen = onOpen
    }

    func open() {
        onOpen?(destination)
    }

    func copy(with zone: NSZone? = nil) -> Any {
        self
    }
}

/// An address that shows itself in the share sheet, so that the sheet loads nothing.
private final class SharedAddress: NSObject, UIActivityItemSource {
    private let url: URL
    private let title: String

    /// The address as other apps receive it.
    ///
    /// The address of a file is text, because a share sheet would attach the file.
    private var item: Any {
        url.isFileURL ? url.absoluteString : url
    }

    init(_ url: URL, title: String) {
        self.url = url
        self.title = title
    }

    func activityViewControllerPlaceholderItem(_ controller: UIActivityViewController) -> Any {
        item
    }

    func activityViewController(
        _ controller: UIActivityViewController,
        itemForActivityType activityType: UIActivity.ActivityType?
    ) -> Any? {
        item
    }

    func activityViewControllerLinkMetadata(
        _ controller: UIActivityViewController
    ) -> LPLinkMetadata? {
        let metadata = LPLinkMetadata()
        metadata.originalURL = item as? URL
        metadata.url = item as? URL
        metadata.title = title
        return metadata
    }
}

extension UIEvent {
    /// Whether the event is a click or a touch that opens a context menu at once.
    ///
    /// UIKit opens one for the secondary button of a pointer, and for every click and touch while the
    /// Control key is down (iPadOS 27.2, 2027-01-01).
    package var isSecondaryClick: Bool {
        type == .touches && (buttonMask.contains(.secondary) || modifierFlags.contains(.control))
    }
}
