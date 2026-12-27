@_spi(TextEngine) @testable import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// A look with a blue box, a red border of 4 points and room for the border on every side.
private struct BorderedBlockStyle: MarkdownHeadingStyle, MarkdownMathBlockStyle {
    var edges: Edge.Set?

    func makeBody(configuration: MarkdownHeadingStyleConfiguration) -> MarkdownBlock {
        bordered(configuration.content)
    }

    func makeBody(configuration: MarkdownMathBlockStyleConfiguration) -> MarkdownBlock {
        bordered(configuration.content)
    }

    private func bordered(_ content: MarkdownBlock) -> MarkdownBlock {
        let block =
            content
            .padding(10)
            .background(Color(uiColor: .blue), in: .rect(cornerRadius: 12))
        return edges.map { block.border(Color(uiColor: .lined), width: 4, edges: $0) } ?? block
    }
}

extension UIColor {
    /// Red in the light appearance and green in the dark one.
    fileprivate static let lined = UIColor { $0.userInterfaceStyle == .dark ? .green : .red }
}

/// Shows one block whose box fills the surface.
///
/// - Parameters:
///   - text: The Markdown of the block, a heading or a display formula.
///   - edges: The edges with a border, or `nil` for a style that sets no border.
///   - direction: The layout direction of the view.
/// - Returns: The surface.
/// - Throws: The error from `makeWindow()` if UIKit does not create a window.
@MainActor
private func hostedBlock(
    _ text: String,
    edges: Edge.Set?,
    direction: LayoutDirection = .leftToRight
) async throws -> HostedSurface {
    let style = BorderedBlockStyle(edges: edges)
    var environment = EnvironmentValues()
    environment.layoutDirection = direction
    environment.markdownHeadingStyle = MarkdownHeadingStyleBox(style)
    environment.markdownMathBlockStyle = MarkdownMathBlockStyleBox(style)
    return try await HostedSurface(
        text: text,
        style: MarkdownTheme(environment: environment).layoutStyle(),
        mathDelimiters: .all
    )
}

/// Returns the red, green, blue and alpha of the pixel at each point of a surface.
@MainActor
private func colors(at points: [CGPoint], in hosted: HostedSurface) -> [[UInt8]] {
    let pixels = hosted.renderedPixels()
    let scale = hosted.surface.traitCollection.displayScale
    let width = Int(hosted.surface.bounds.width * scale)
    return points.map { point in
        let start = (Int(point.y * scale) * width + Int(point.x * scale)) * 4
        return Array(pixels[start..<start + 4])
    }
}

private let heading = "# Title"
private let wideFormula = "$$\(String(repeating: "a_{0} x^{0} + ", count: 30))b$$"

@MainActor
@Test(
    "A border draws a line inside each of its edges and leaves the size of its block alone",
    arguments: [Edge.Set.bottom, .leading, [.top, .trailing], .all, []],
    [heading, wideFormula]
)
func borderDrawsLinesInsideItsEdges(edges: Edge.Set, text: String) async throws {
    let height = try await hostedBlock(text, edges: nil).document.layout.height
    for direction in [LayoutDirection.leftToRight, .rightToLeft] {
        let hosted = try await hostedBlock(text, edges: edges, direction: direction)
        #expect(hosted.document.layout.height == height)
        let bounds = hosted.surface.bounds
        let drawn = colors(
            at: [
                CGPoint(x: bounds.midX, y: 2),
                CGPoint(x: 2, y: bounds.midY),
                CGPoint(x: bounds.midX, y: bounds.maxY - 2),
                CGPoint(x: bounds.maxX - 2, y: bounds.midY),
            ],
            in: hosted
        )
        let isLeftToRight = direction == .leftToRight
        let sides: [Edge.Set] = [
            .top, isLeftToRight ? .leading : .trailing,
            .bottom, isLeftToRight ? .trailing : .leading,
        ]
        #expect(drawn.map { $0 == [255, 0, 0, 255] } == sides.map(edges.contains))

        let corners = [bounds.minX + 1, bounds.maxX - 1].flatMap { x in
            [bounds.minY + 1, bounds.maxY - 1].map { CGPoint(x: x, y: $0) }
        }
        #expect(colors(at: corners, in: hosted).allSatisfy { $0 == [0, 0, 0, 0] })
    }
}

@MainActor
@Test(
    "The lines of a border on one edge take their color from a new appearance",
    arguments: [heading, wideFormula]
)
func borderOnOneEdgeFollowsTheAppearance(text: String) async throws {
    let hosted = try await hostedBlock(text, edges: .bottom)
    let line = CGPoint(x: hosted.surface.bounds.midX, y: hosted.surface.bounds.maxY - 2)
    #expect(colors(at: [line], in: hosted) == [[255, 0, 0, 255]])
    hosted.window.overrideUserInterfaceStyle = .dark
    hosted.window.layoutIfNeeded()
    hosted.layoutSurface()
    #expect(colors(at: [line], in: hosted) == [[0, 255, 0, 255]])
}
