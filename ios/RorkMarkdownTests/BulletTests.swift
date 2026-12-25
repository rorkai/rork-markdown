import Testing
import UIKit

@testable import RorkMarkdown

/// Returns how much ink a drawing of 40 by 40 points holds, in square points.
private func inkArea(draw: (CGContext) -> Void) -> CGFloat {
    let scale: CGFloat = 8
    let canvas = InkCanvas(width: 40, height: 40, scale: scale, draw: draw)
    let alphas = stride(from: 3, to: canvas.pixels.count, by: 4)
    return alphas.reduce(0) { $0 + CGFloat(canvas.pixels[$1]) } / 255 / (scale * scale)
}

@Test(
    "Every level of a list has a bullet as heavy as the one that its font draws, right before the text",
    arguments: TextSize.allCases,
    [false, true]
)
func bulletsAreAsHeavyAsTheFontsOwn(size: TextSize, isRightToLeft: Bool) throws {
    let item = TestBlock.paragraph([.text(isRightToLeft ? "פריט" : "Item")])
    let nested = (1...3).reduce(TestBlock.list(TestList(items: [(nil, [item])]))) { list, _ in
        .list(TestList(items: [(nil, [item, list])]))
    }
    let document = TestDocument([nested])
    let block = document.blocks[0]
    let source = SourceSpan(document.source)
    let style = size.style
    let list = style.lists[level: 1, isOrdered: false]
    let font = style.body.font
    let disc = Bullet.discBounds(in: font)
    let listIndent = style.listIndent
    let line = CTLineCreateWithAttributedString(
        NSAttributedString(string: "\u{2022}", attributes: [.font: font])
    )
    let ownArea = inkArea { context in
        context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        context.textPosition = CGPoint(x: 10, y: 30)
        CTLineDraw(line, context)
    }
    let core = try CoreBlockLayout(
        block: block,
        source: source,
        style: style,
        width: 1_000,
        fonts: CoreFontState()
    )
    let layouts: [any UnitLayout] = [
        BlockLayout(block: block, source: source, style: style, width: 1_000),
        try #require(core),
    ]
    for layout in layouts {
        let bullets = layout.rectangles(lines: layout.lines.indices, scale: 3)
        let kinds: [TextRectangle.Kind] = [
            .bullet(.disc), .bullet(.circle), .bullet(.square), .bullet(.disc),
        ]
        #expect(bullets.map(\.kind) == kinds)
        #expect(bullets.allSatisfy { $0.color == list.markerColor })
        for (index, bullet) in bullets.enumerated() {
            let area = inkArea { context in
                bullet.kind.drawMarker(
                    in: CGRect(origin: CGPoint(x: 10, y: 10), size: bullet.frame.size),
                    color: UIColor.black.cgColor,
                    context: context
                )
            }
            #expect(abs(area / ownArea - 1) < 0.05, "\(bullet.kind) covers \(area) of \(ownArea)")
            let end = isRightToLeft ? 1_000 - bullet.frame.minX : bullet.frame.maxX
            let space = CGFloat(index + 1) * listIndent - end
            #expect(abs(space - list.markerSpacing) < 0.01, "\(bullet.kind) at \(bullet.frame)")
            let baseline = layout.lines[index].baseline
            #expect(abs(baseline - bullet.frame.midY - disc.midY) < 0.01)
        }
    }
}
