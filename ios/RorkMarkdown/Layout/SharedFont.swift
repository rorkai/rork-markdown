import CoreText

/// A font as a dictionary key, which two fonts that are equal by `CFEqual` share.
///
/// Two such fonts can have different values of `CFHash`, and so of `UIFont`'s hash. Fonts from the
/// cascade list and from `CTFontCreateForStringWithLanguage` showed that for PingFang SC, Hiragino
/// Sans and Menlo on macOS 27.0.1 (2026-12-17), and for the emoji font on the iOS 26.5 simulator
/// (2026-12-22). A dictionary that holds two such keys stops the process, so any that holds fonts
/// which fallback picked takes this key. It hashes the font's size and number of glyphs, which
/// takes as long as `CFHash` does.
///
/// It is `@unchecked Sendable` because a `CTFont` never changes once it is created, and Core Text
/// lets several threads use one font at once, which the core relies on already when it reads
/// tables through `CTFontCopyTable` on any thread.
struct SharedFont: Hashable, @unchecked Sendable {
    let font: CTFont

    init(_ font: CTFont) {
        self.font = font
    }

    static func == (lhs: Self, rhs: Self) -> Bool {
        CFEqual(lhs.font, rhs.font)
    }

    func hash(into hasher: inout Hasher) {
        hasher.combine(CTFontGetGlyphCount(font))
        hasher.combine(CTFontGetSize(font))
    }
}
