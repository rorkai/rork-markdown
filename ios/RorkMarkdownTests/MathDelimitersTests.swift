import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// Returns the first view of Markdown text in a view's hierarchy.
@MainActor
private func surface(in view: UIView) -> MarkdownSurfaceView? {
    if let surface = view as? MarkdownSurfaceView {
        return surface
    }
    return view.subviews.lazy.compactMap { surface(in: $0) }.first
}

/// Returns the number of formulas that a view of Markdown text typesets.
@MainActor
private func formulaCount(in view: UIView) throws -> Int {
    let unit = try #require(surface(in: view)?.reply?.allUnits().first)
    return try #require(unit.layout as? CoreBlockLayout).formulas.count
}

@MainActor
@Test("A Markdown view typesets math by default and follows a new set of delimiters")
func viewFollowsMathDelimiters() throws {
    let text = "Both $a$ and \\(b\\) hold."
    let window = try makeWindow()
    let host = UIHostingController(rootView: AnyView(Markdown(text)))
    window.rootViewController = host
    window.isHidden = false
    window.layoutIfNeeded()
    #expect(try formulaCount(in: host.view) == 2)

    host.rootView = AnyView(Markdown(text).markdownMathDelimiters(.parentheses))
    window.layoutIfNeeded()
    #expect(try formulaCount(in: host.view) == 1)

    host.rootView = AnyView(Markdown(text).markdownMathDelimiters([]))
    window.layoutIfNeeded()
    #expect(try formulaCount(in: host.view) == 0)
}

@MainActor
@Test("Math stays off in a reply that TextKit lays out")
func textKitKeepsMathOff() async {
    let reply = ReplyDocument(
        width: LayoutSample.width,
        style: TextSize.standard.style,
        laysOutTextWithCore: false
    )
    reply.update(text: "It holds that $a*b*c$ is even.", isComplete: true)
    await reply.layout.laidOut()
    let text = reply.layout.allUnits().map(\.layout.text).joined()
    #expect(text == "It holds that $abc$ is even.")
}
