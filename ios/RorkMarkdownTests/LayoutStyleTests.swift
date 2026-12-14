import RorkMarkdown
import Testing
import UIKit

@Test("Every block font of the standard style turns heavier with Bold Text on")
func standardFontsFollowBoldText() {
    func fonts(_ weight: UILegibilityWeight) -> [UIFont] {
        let style = LayoutStyle.standard(for: UITraitCollection(legibilityWeight: weight))
        let header = [style.codeHeader?.font].compactMap(\.self)
        return style.headings.map(\.font) + [style.body.font, style.code.font] + header
    }
    let regular = fonts(.regular)
    let bold = fonts(.bold)
    #expect(regular.count == 9)
    for (normal, heavier) in zip(regular, bold) {
        #expect(normal.fontName != heavier.fontName, "\(normal.fontName) ignores Bold Text.")
    }
}
