@_spi(TextEngine) @testable import RorkMarkdown
import SwiftUI
import Testing
import UIKit

@MainActor
private func laidOutReply(
    _ text: String,
    width: CGFloat = LayoutSample.width,
    style: LayoutStyle = TextSize.standard.style,
    engine: TextEngine
) async -> ReplyDocument {
    let document = ReplyDocument(
        width: width,
        style: style,
        laysOutTextWithCore: engine.laysOutTextWithCore
    )
    document.update(text: text, isComplete: true)
    await document.layout.laidOut()
    return document
}

@MainActor
@Test(
    "A thematic break draws a rule across the width that its text would have",
    arguments: TextEngine.allCases
)
func thematicBreakDrawsARule(engine: TextEngine) async throws {
    let style = TextSize.standard.style
    let reply = await laidOutReply("Above\n\n---\n\n> Quoted\n>\n> ***\n\n- ___", engine: engine)
        .layout
    let layouts = reply.allUnits().map(\.layout)
    try #require(layouts.count == 4)
    #expect(layouts.allSatisfy { ($0 is CoreBlockLayout) == engine.laysOutTextWithCore })
    #expect(layouts.map(\.text) == ["Above", "\u{200B}", "Quoted\n\u{200B}", "•\t"])

    for (layout, inset) in zip(layouts.dropFirst(), [0, style.quoteIndent, style.listIndent]) {
        let line = try #require(layout.lines.last).bounds
        let rule = try #require(
            layout.rectangles(lines: layout.lines.indices, scale: 2)
                .first { $0.frame.height == style.thematicBreakHeight }
        )
        #expect(rule.kind == .rule)
        #expect(rule.color == style.thematicBreakColor)
        #expect(rule.frame.minX == inset)
        #expect(rule.frame.maxX == LayoutSample.width)
        #expect(abs(rule.frame.midY - line.midY) <= 1)
    }
}

private struct WideThematicBreakStyle: MarkdownThematicBreakStyle {
    func makeBody(configuration: Configuration) -> MarkdownBlock {
        configuration.content
            .foregroundStyle(.red)
            .contentMargins(.vertical, 16)
            .contentMargins(.leading, 12)
            .contentMargins(.trailing, 20)
            .blockSpacing(17)
    }
}

@MainActor
@Test(
    "A thematic break is as tall as its rule, and its style sets all the space around the rule",
    arguments: TextEngine.allCases
)
func thematicBreakStyleSetsTheSpaceAroundTheRule(engine: TextEngine) async throws {
    var environment = EnvironmentValues()
    environment.markdownThematicBreakStyle = MarkdownThematicBreakStyleBox(WideThematicBreakStyle())
    environment.markdownBlockSpacing = 10
    let style = MarkdownTheme(environment: environment).layoutStyle()
    let units = await laidOutReply("Above\n\n---\n\nBelow\n\n> ---", style: style, engine: engine)
        .layout.allUnits()
    try #require(units.count == 4)
    #expect(units[1].layout.height == 1)
    let above = units[1].top - units[0].top - units[0].layout.height
    let below = units[2].top - units[1].top - units[1].layout.height
    #expect(abs(above - (10 + 16)) < 0.001)
    #expect(abs(below - (16 + 17)) < 0.001)
    let rules = [units[1], units[3]].map { unit in
        unit.layout.rectangles(lines: unit.layout.lines.indices, scale: 2)
            .first { $0.color == UIColor(.red) }
    }
    #expect(rules[0]?.frame == CGRect(x: 12, y: 0, width: LayoutSample.width - 32, height: 1))
    #expect(rules[1]?.frame.minX == style.quoteIndent)
}

/// Returns the layout of the only unit of a reply, and the rule of its only thematic break.
@MainActor
private func layoutAndRule(
    _ text: String,
    width: CGFloat = LayoutSample.width,
    engine: TextEngine
) async throws -> (layout: any UnitLayout, rule: CGRect) {
    let units = await laidOutReply(text, width: width, engine: engine).layout.allUnits()
    try #require(units.count == 1)
    let layout = units[0].layout
    #expect((layout is CoreBlockLayout) == engine.laysOutTextWithCore)
    let rules = layout.rectangles(lines: layout.lines.indices, scale: 2)
        .filter { $0.frame.height == TextSize.standard.style.thematicBreakHeight }
    try #require(rules.count == 1)
    return (layout, rules[0].frame)
}

@MainActor
@Test(
    "A thematic break draws its rule after a marker that is wider than the list's indent",
    arguments: TextEngine.allCases
)
func thematicBreakStartsAfterAWideMarker(engine: TextEngine) async throws {
    let (layout, rule) = try await layoutAndRule("123456789. ___", width: 160, engine: engine)
    #expect(abs(rule.minX - layout.caretRect(at: layout.textLength).minX) <= 0.01)
    #expect(rule.minX > 80 && rule.maxX == 160)
}

@MainActor
@Test(
    "A task that starts with a thematic break draws its box and the rule",
    arguments: TextEngine.allCases
)
func taskDrawsItsBoxAndAThematicBreak(engine: TextEngine) async throws {
    let style = TextSize.standard.style
    let (layout, rule) = try await layoutAndRule("- [x]\n  ***", engine: engine)
    let drawn = layout.rectangles(lines: layout.lines.indices, scale: 2)
    #expect(drawn.contains { $0.kind == .checkMark })
    #expect(rule.minX >= style.listIndent && rule.maxX == LayoutSample.width)
}

@MainActor
@Test(
    "A thematic break draws its rule beside right-to-left text where the text starts",
    arguments: ["- שלום\n\n  ***\n\n  עולם", "> ***\n>\n> שלום", "- 1\n\n  ***\n\n  שלום"],
    TextEngine.allCases
)
func thematicBreakFollowsRightToLeftText(text: String, engine: TextEngine) async throws {
    let style = TextSize.standard.style
    let (_, rule) = try await layoutAndRule(text, engine: engine)
    let indent = text.hasPrefix(">") ? style.quoteIndent : style.listIndent
    #expect(rule.minX == 0 && rule.maxX == LayoutSample.width - indent)
}

@MainActor
@Test(
    "A right-to-left name in an isolate leaves a thematic break beside left-to-right text",
    arguments: TextEngine.allCases
)
func isolatedNameLeavesThematicBreakInPlace(engine: TextEngine) async throws {
    let name = "\u{2068}שלום\u{2069}"
    let (_, rule) = try await layoutAndRule("> \(name) wrote\n>\n> ***", engine: engine)
    #expect(rule.minX == TextSize.standard.style.quoteIndent && rule.maxX == LayoutSample.width)
}

@MainActor
@Test("The ink of other lines stays clear of a thematic break", arguments: TextEngine.allCases)
func inkStaysClearOfAThematicBreak(engine: TextEngine) async throws {
    let marginAroundInk: CGFloat = 2
    let above = String(repeating: "\u{301}", count: 6)
    let below = String(repeating: "\u{316}", count: 6)
    let first = try await layoutAndRule("> ***\n>\n> A\(above)", engine: engine)
    #expect(first.layout.top(ofLines: 1..<2) + marginAroundInk >= first.rule.maxY)
    let last = try await layoutAndRule("> g\(below)\n>\n> ***", engine: engine)
    #expect(last.layout.bottom(ofLines: 0..<1) - marginAroundInk <= last.rule.minY)
}

@MainActor
@Test(
    "A copy leaves out thematic breaks",
    arguments: [
        ("Above\n\n---\n\nBelow\n\n***", "Above\n\nBelow"),
        ("Above\n\n> ***\n> ***\n\nBelow", "Above\n\nBelow"),
        ("> One\n>\n> ***\n>\n> Two\n>\n> ***\n\nBelow", "One\nTwo\n\nBelow"),
        ("```\na\n\nb\n```", "a\n\nb"),
    ],
    TextEngine.allCases
)
func copyLeavesOutThematicBreaks(
    sample: (source: String, copy: String),
    engine: TextEngine
) async throws {
    let reply = await laidOutReply(sample.source, engine: engine).layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    #expect(reply.copiedText(from: start, to: end) == sample.copy)
}

@MainActor
@Test("A selection on a thematic break copies only the text below it")
func copyStartsBelowAThematicBreak() async throws {
    let reply = await laidOutReply("> ***\n>\n> Two", engine: .textKit).layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    let onBreak = ReplyTextPosition(unit: start.unit, offset: start.offset + 1)
    #expect(reply.copiedText(from: onBreak, to: end) == "Two")
    #expect(reply.hasTextToCopy(from: onBreak, to: end))
    #expect(!reply.hasTextToCopy(from: start, to: onBreak))
}

@MainActor
@Test(
    "The menu offers Copy for a selection with text but not for thematic breaks alone",
    arguments: [("---\n\n***", false), ("> ---\n> ***", false), ("---\n\nBelow", true)]
)
func menuOffersCopyForText(sample: (source: String, hasText: Bool)) async throws {
    let reply = await laidOutReply(sample.source, engine: .textKit).layout
    let start = try #require(reply.textStart)
    let end = try #require(reply.textEnd)
    #expect(reply.hasTextToCopy(from: start, to: end) == sample.hasText)
    #expect(reply.copiedText(from: start, to: end).isEmpty != sample.hasText)
}

@MainActor
@Test("VoiceOver passes over a thematic break")
func voiceOverPassesOverAThematicBreak() async {
    let document = await laidOutReply("Above\n\n---\n\nBelow", engine: .textKit)
    let surface = MarkdownSurfaceView(
        frame: CGRect(x: 0, y: 0, width: LayoutSample.width, height: 800)
    )
    surface.reply = document.layout
    let labels = (surface.accessibilityElements ?? []).map {
        ($0 as? UIAccessibilityElement)?.accessibilityLabel ?? "?"
    }
    #expect(labels == ["Above", "Below"])
}
