import Testing
import UIKit

@testable import RorkMarkdown

/// The edge of a line or a paragraph lies before the line feed.
///
/// A line that wraps ends where the next one starts.
@MainActor
@Test("A line and a paragraph end where the layout ends them, and at the edge of a cell")
func linesAndParagraphsEndWithTheLayout() async throws {
    let paragraph =
        String(repeating: "The train leaves at noon, and rain follows. ", count: 4) + "End"
    let table = "| City | Sky |\n| --- | --- |\n| Kyoto | Late rain |"
    let hosted = try await HostedSurface(text: "\(paragraph)\n\n```\nlet a\nlet b\n```\n\n\(table)")
    let surface = hosted.surface
    let first = try #require(surface.layout?.allFragments().first?.layout)
    try #require(first.lines.count > 2)
    let text = try #require(
        surface.textRange(from: surface.beginningOfDocument, to: surface.endOfDocument).flatMap(
            surface.text(in:)
        )
    )

    func edges(of unit: UITextGranularity, around word: String) throws -> [String] {
        let start = (text as NSString).range(of: word).location
        let place = try #require(
            surface.position(from: surface.beginningOfDocument, offset: start + 1)
        )
        return try [UITextStorageDirection.forward, .backward].flatMap { direction in
            let direction = UITextDirection.storage(direction)
            let tokenizer = surface.tokenizer
            let range = try #require(
                tokenizer.rangeEnclosingPosition(place, with: unit, inDirection: direction)
            )
            let edge = try #require(
                tokenizer.position(from: place, toBoundary: unit, inDirection: direction)
            )
            #expect(tokenizer.isPosition(edge, atBoundary: unit, inDirection: direction))
            #expect(!tokenizer.isPosition(place, atBoundary: unit, inDirection: direction))
            let isForward = direction == .storage(.forward)
            let way = try #require(
                surface.textRange(
                    from: isForward ? range.start : edge,
                    to: isForward ? edge : range.end
                )
            )
            return [surface.text(in: way) ?? ""]
        }
    }

    let end = first.start(ofLine: 1)
    let line = (paragraph as NSString).substring(to: end)
    #expect(try edges(of: .line, around: "The train") == [line, line])
    #expect(try edges(of: .paragraph, around: "The train") == [paragraph, paragraph])
    for unit in [UITextGranularity.line, .paragraph] {
        #expect(try edges(of: unit, around: "let b") == ["let b", "let b"])
        #expect(try edges(of: unit, around: "Late") == ["Late rain", "Late rain"])
    }
}
