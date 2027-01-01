import UIKit

/// The text between two positions of a document.
typealias DocumentTextRange = (start: DocumentTextPosition, end: DocumentTextPosition)

/// What the menu of selected text offers, as actions of the VoiceOver elements.
///
/// VoiceOver cannot select text in the view, so it never opens that menu. Without the actions a
/// reader who uses it could not copy a paragraph.
extension MarkdownSurfaceView {
    /// Returns the entries of the menu for the text of an element, or `nil` if the reader cannot
    /// select or copy it.
    ///
    /// The app's menu gets the text that the element reads now, with Copy as the only suggested
    /// action. The entries are in the category of edit actions. VoiceOver lists those in its Edit
    /// rotor, as Apple advises for actions that go with selected text (WWDC 2026).
    func textActions(of element: CardContentAccessibilityElement) -> [UIAccessibilityCustomAction]?
    {
        guard allowsTextSelection || touchView != nil, let range = element.textRange,
            let selection = layout?.markdownSelection(from: range.start, to: range.end)
        else {
            return nil
        }
        let copy = UIAction(
            title: String(localized: "Copy", bundle: #bundle),
            image: UIImage(systemName: "document.on.document")
        ) { [weak self, weak element] _ in
            self?.copyText(of: element, thatRead: selection.text)
        }
        let menu = editMenu?.provider(selection, [copy])
        return Self.accessibilityActions(for: menu?.children ?? [copy])
    }

    /// Copies the latest text of an element and tells VoiceOver so.
    ///
    /// The document can go on growing after VoiceOver asked for the actions. The paragraph can then
    /// be longer, and in rare cases the element reads another one or is gone. The reader heard the
    /// first text, so that text is copied, without its formatting, if the latest one does not go on
    /// from it.
    ///
    /// - Parameters:
    ///   - element: The element that VoiceOver asked, or `nil` when it is gone.
    ///   - text: The text of the element when VoiceOver asked for the actions.
    private func copyText(of element: CardContentAccessibilityElement?, thatRead text: String) {
        element?.takeLatestText()
        if let range = element?.textRange,
            let latest = layout?.copiedText(from: range.start, to: range.end),
            latest.utf8.starts(with: text.utf8)
        {
            copyText(from: range.start, to: range.end)
        } else {
            UIPasteboard.general.string = text
        }
        let copied = NSAttributedString(
            string: String(localized: "Copied", bundle: #bundle),
            attributes: [.accessibilitySpeechAnnouncementPriority: UIAccessibilityPriority.high]
        )
        UIAccessibility.post(notification: .announcement, argument: copied)
    }

    /// Returns the actions in a menu and its submenus that the reader could run there.
    ///
    /// A command needs a responder that carries it out, and a deferred element gives its entries
    /// only to a menu on the screen, so neither comes along.
    private static func accessibilityActions(
        for elements: [UIMenuElement]
    ) -> [UIAccessibilityCustomAction] {
        elements.flatMap { element -> [UIAccessibilityCustomAction] in
            if let menu = element as? UIMenu {
                return accessibilityActions(for: menu.children)
            }
            guard let action = element as? UIAction, !action.title.isEmpty,
                action.attributes.isDisjoint(with: [.disabled, .hidden])
            else {
                return []
            }
            let accessibilityAction = UIAccessibilityCustomAction(
                name: action.title,
                image: action.image
            ) { _ in
                action.performWithSender(nil, target: nil)
                return true
            }
            accessibilityAction.category = UIAccessibilityCustomAction.editCategory
            return [accessibilityAction]
        }
    }
}
