import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// Returns the number of formulas that a view of Markdown text typesets.
@MainActor
private func formulaCount(in view: UIView) throws -> Int {
    let fragment = try #require(markdownSurface(in: view)?.layout?.allFragments().first)
    return try #require(fragment.layout as? CoreBlockLayout).formulas.count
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
