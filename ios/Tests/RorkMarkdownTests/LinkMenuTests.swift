import SafariServices
import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

/// Returns the menu that a touch on the first link of a view of Markdown text reaches.
@MainActor
private func linkMenu(in view: UIView) throws -> LinkMenu {
    let surface = try #require(markdownSurface(in: view))
    let link = try #require(surface.layout?.allFragments().first?.layout.links.first)
    let line = try #require(link.frames.first)
    let point = CGPoint(x: line.midX, y: line.midY)
    _ = surface.hitTest(point, with: nil)
    let interactions = surface.interactions.compactMap { $0 as? UIContextMenuInteraction }
    let interaction = try #require(interactions.first { $0.delegate is LinkMenu })
    let menu = try #require(interaction.delegate as? LinkMenu)
    let configuration = menu.contextMenuInteraction(
        interaction,
        configurationForMenuAtLocation: point
    )
    #expect(configuration != nil)
    return menu
}

@MainActor
@Test("The menu of a link loads a web page only if the app turns previews on")
func linkMenuLoadsPagesOnlyWithPreviews() throws {
    let webPage = try #require(URL(string: "https://example.com"))
    let mail = try #require(URL(string: "mailto:hello@example.com"))
    let markdown = Markdown("[Example](https://example.com)")
    let window = try makeWindow()
    let host = UIHostingController(rootView: AnyView(markdown))
    window.rootViewController = host
    window.isHidden = false
    window.layoutIfNeeded()
    #expect(try linkMenu(in: host.view).previewProvider(for: webPage) == nil)

    host.rootView = AnyView(markdown.markdownLinkPreviews(.enabled))
    window.layoutIfNeeded()
    let menu = try linkMenu(in: host.view)
    #expect(menu.previewProvider(for: webPage) != nil)
    #expect(menu.previewProvider(for: mail) == nil)
}

/// The event that starts a click.
private final class Click: UIEvent {
    private let button: ButtonMask
    private let keys: UIKeyModifierFlags

    init(_ button: ButtonMask, keys: UIKeyModifierFlags) {
        self.button = button
        self.keys = keys
        super.init()
    }

    override var type: EventType {
        .touches
    }

    override var buttonMask: ButtonMask {
        button
    }

    override var modifierFlags: UIKeyModifierFlags {
        keys
    }
}

@MainActor
@Test(
    "A right click on a link goes to the link's menu and to no other gesture of the view",
    arguments: [(UIEvent.ButtonMask.secondary, UIKeyModifierFlags()), (.primary, .control)]
)
func rightClickOnLinkOpensItsMenu(
    button: UIEvent.ButtonMask,
    keys: UIKeyModifierFlags
) async throws {
    let document = DocumentStorage(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "[Example](https://example.com) and more", isComplete: true)
    await document.layout.waitForLayout()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 100)
    )
    surface.layout = document.layout
    let recognizer = UITapGestureRecognizer()
    surface.addGestureRecognizer(recognizer)
    let link = try #require(document.layout.allFragments().first?.layout.links.first?.frames.first)

    _ = surface.hitTest(CGPoint(x: link.midX, y: link.midY), with: Click(.primary, keys: []))
    #expect(recognizer.isEnabled)

    let click = Click(button, keys: keys)
    _ = surface.hitTest(CGPoint(x: link.maxX + 20, y: link.midY), with: click)
    #expect(recognizer.isEnabled)

    _ = surface.hitTest(CGPoint(x: link.midX, y: link.midY), with: click)
    #expect(!recognizer.isEnabled)
    let menus = surface.interactions.compactMap {
        ($0 as? UIContextMenuInteraction)?.delegate as? LinkMenu
    }
    let menu = try #require(menus.first)
    #expect(!menu.gestureRecognizers.isEmpty)
    #expect(menu.gestureRecognizers.allSatisfy { $0.isEnabled })

    await withCheckedContinuation { continuation in
        DispatchQueue.main.async {
            continuation.resume()
        }
    }
    #expect(recognizer.isEnabled)
}

@MainActor
@Test("The menu of a link finds the classes of SafariServices, which the library does not link")
func linkMenuFindsSafariServices() throws {
    let url = try #require(URL(string: "http://127.0.0.1"))
    #expect(SafariServicesLoader.makeViewController(for: url) is SFSafariViewController)
    #expect(SafariServicesLoader.readingList() is SSReadingList)
}

@MainActor
@Test("The title of a link's menu shows the server that opens, as on every platform")
func linkMenuTitleShowsServer() throws {
    let repository = (0..<4).reduce(URL(filePath: #filePath)) { path, _ in
        path.deletingLastPathComponent()
    }
    let fixture = repository.appending(path: "fixtures/link-addresses/shown.tsv")
    let rows = try String(contentsOf: fixture, encoding: .utf8).split(separator: "\n").dropFirst()
    try #require(!rows.isEmpty)
    for row in rows {
        let columns = row.split(separator: "\t").map(String.init)
        let url = try #require(URL(string: columns[0]))
        #expect(LinkMenu.title(for: url) == "\u{2066}\(columns[2])\u{2069}")
    }
}
