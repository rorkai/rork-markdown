import SafariServices
import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

/// Returns the menu that a touch on the first link of a view of Markdown text reaches.
@MainActor
private func linkMenu(in view: UIView) throws -> LinkMenu {
    let surface = try #require(markdownSurface(in: view))
    let link = try #require(surface.reply?.allUnits().first?.layout.links.first)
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

/// Returns the first view of Markdown text in a view's hierarchy.
@MainActor
private func markdownSurface(in view: UIView) -> MarkdownSurfaceView? {
    (view as? MarkdownSurfaceView) ?? view.subviews.lazy.compactMap(markdownSurface).first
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

/// A gesture recognizer of the text interaction that gets a right click.
private final class RightClickRecognizer: UIGestureRecognizer {
    var point = CGPoint.zero

    override var buttonMask: UIEvent.ButtonMask {
        .secondary
    }

    override func location(in view: UIView?) -> CGPoint {
        point
    }
}

@MainActor
@Test("A right click on a link goes to the link's menu and not to the text interaction")
func rightClickOnLinkOpensItsMenu() async throws {
    let document = ReplyDocument(width: LayoutSample.width, style: TextSize.standard.style)
    document.update(text: "[Example](https://example.com) and more", isComplete: true)
    await document.layout.laidOut()
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 100)
    )
    surface.reply = document.layout
    let recognizer = RightClickRecognizer()
    surface.addGestureRecognizer(recognizer)
    let link = try #require(document.layout.allUnits().first?.layout.links.first?.frames.first)
    recognizer.point = CGPoint(x: link.midX, y: link.midY)
    _ = surface.hitTest(recognizer.point, with: nil)
    #expect(!surface.gestureRecognizerShouldBegin(recognizer))
    recognizer.point.x = link.maxX + 20
    #expect(surface.gestureRecognizerShouldBegin(recognizer))
}

@MainActor
@Test("The menu of a link finds the classes of SafariServices, which the library does not link")
func linkMenuFindsSafariServices() throws {
    let url = try #require(URL(string: "http://127.0.0.1"))
    #expect(SafariServicesLoader.makeViewController(for: url) is SFSafariViewController)
    #expect(SafariServicesLoader.readingList() is SSReadingList)
}

@MainActor
@Test("The title of a link's menu cuts a long address after its host")
func linkMenuTitleShowsWholeHost() throws {
    let path = String(repeating: "a", count: 200)
    let host = String(repeating: "sub.", count: 40) + "example.com"
    let titles = [
        "https://example.com/a?b=c": "https://example.com/a?b=c",
        "https://example.com/\(path)": "https://example.com/\(path.prefix(40))…",
        "https://\(host)/\(path)": "https://\(host)…",
        "https://\(host)": "https://\(host)",
        "https://\(path):\(path)@example.com/a": "https://example.com/a",
        "mailto:\(path)": "mailto:\(path.prefix(53))…",
    ]
    for (address, title) in titles {
        let url = try #require(URL(string: address))
        #expect(LinkMenu.title(for: url) == title)
    }
}
