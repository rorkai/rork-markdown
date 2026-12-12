import Foundation
import RorkMarkdown
import Testing
import UIKit

@Test(
    "A style run never starts inside a grapheme cluster, even when a segment ends inside one",
    arguments: [
        ("a", "\u{301} after"),
        ("e", "\u{323}\u{302}"),
        ("\u{1100}", "\u{1161}\u{11A8}"),
        ("\u{1F469}", "\u{200D}\u{1F4BB}"),
        ("\u{1F1EF}", "\u{1F1F5}"),
        ("\u{1F44B}", "\u{1F3FD}"),
        ("1", "\u{FE0F}\u{20E3}"),
        ("\u{645}\u{6CC}", "\u{200C}\u{62E}\u{648}\u{627}\u{647}\u{6CC}\u{645}"),
    ]
)
func styleRunsKeepClustersWhole(styled: String, rest: String) {
    let inlines: [TestInline] = [
        .link("https://example.com", [.text(styled)]),
        .strong([.text(styled)]),
        .code(styled),
    ]
    for inline in inlines {
        let document = TestDocument([.paragraph([inline, .text(rest)])])
        let text = BlockText(
            block: document.blocks[0],
            source: SourceSpan(document.source),
            style: TextSize.standard.style,
            width: LayoutSample.width
        )
        var boundaries: Set<Int> = []
        var offset = 0
        for character in text.string.string {
            boundaries.insert(offset)
            offset += character.utf16.count
        }
        var splits: [Int] = []
        text.string.enumerateAttributes(in: NSRange(location: 0, length: text.string.length)) {
            _,
            run,
            _ in
            if !boundaries.contains(run.location) {
                splits.append(run.location)
            }
        }
        #expect(splits.isEmpty, "\(inline) starts a style run inside a cluster at \(splits).")
    }
}
