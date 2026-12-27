import CRorkMarkdown
package import CoreText
import Synchronization
package import UIKit

/// The font instances that the core lays out paragraphs with, called through its C ABI.
///
/// The core reads a font's tables through `CTFontCopyTable` the first time a layout needs one,
/// which can be on any thread, and it keeps each table until the state is freed. Every method may
/// run on any thread at the same time as the others.
///
/// The state is the core's fallback provider. For a grapheme cluster that the font of its run
/// cannot show, the core asks for the font that `CTFontCreateForStringWithLanguage` picks, and
/// for the fonts of the run font's cascade list. That list holds the fonts of the run font's
/// `kCTFontCascadeListAttribute`, then those of `CTFontCopyDefaultCascadeListForLanguages`. The
/// state adds each font that it gives the core, unless it holds an equal font already.
package final class CoreFontState: Sendable {
    /// A call that the core refused or that failed inside the core.
    package enum Failure: Error, Equatable {
        /// The core returned a status other than `RMD_OK`.
        case status(UInt32)
    }

    /// A stretch of a paragraph's text that takes one font instance and one text style.
    package struct StyleRun: Equatable, Sendable {
        /// The run's range in the paragraph's UTF-8 text, which starts and ends between two
        /// grapheme clusters.
        package var range: Range<Int>

        /// The index that ``CoreFontState/add(_:)`` gave the run's font.
        package var fontInstance: UInt16

        /// The index of the run's text style in the theme, which the display list keeps.
        package var textStyle: UInt16

        /// Creates a run.
        package init(range: Range<Int>, fontInstance: UInt16, textStyle: UInt16) {
            self.range = range
            self.fontInstance = fontInstance
            self.textStyle = textStyle
        }
    }

    /// A tab stop, as `NSTextTab` sets one.
    package struct TabStop: Equatable, Sendable {
        /// The stop's location in points.
        ///
        /// The stop lies at this location less the distance from the left edge of the width to the
        /// left edge of the line's box, measured from the start of the line in the paragraph's
        /// direction. In a left-to-right paragraph it so lies at its location from the left edge of
        /// the width. In a right-to-left paragraph whose box starts 20 points from the left edge of
        /// the width, a stop at 30 lies 10 points from the start of the line, which is its right
        /// edge.
        package var location: CGFloat

        /// How the text after a tab lines up at the stop, `.left` or `.natural`.
        package var alignment: NSTextAlignment

        /// The tab stops of a default `NSParagraphStyle`, which align left and lie every 28 points
        /// from 28 to 336.
        package static let defaultStops = (1...12).map {
            TabStop(location: CGFloat($0 * 28), alignment: .left)
        }

        /// Creates a tab stop that aligns naturally unless `alignment` says otherwise, unlike
        /// ``defaultStops``, which align left.
        package init(location: CGFloat, alignment: NSTextAlignment = .natural) {
            self.location = location
            self.alignment = alignment
        }
    }

    /// How the lines of a paragraph fill its width and stack, as `NSParagraphStyle` names them.
    package struct ParagraphStyle: Equatable, Sendable {
        /// The width in points that lines break to fit, or infinity for none.
        ///
        /// Lines then wrap only where a positive tail indent ends their box, and otherwise end only
        /// where a line must end or before a tab that the line cannot place, such as one past the
        /// last tab stop. A width past `Float.greatestFiniteMagnitude`, such as
        /// `CGFloat.greatestFiniteMagnitude`, lays out as infinity, because the display list
        /// cannot place a line that reaches it.
        package var width: CGFloat

        /// The direction of the paragraph.
        package var baseWritingDirection: NSWritingDirection

        /// The distance in points from the start edge of the width to the start of the first line
        /// of each paragraph, where a negative distance counts as 0.
        ///
        /// The start edge is the right edge when ``baseWritingDirection`` is `.rightToLeft` and the
        /// left edge otherwise, also for a paragraph whose text runs right to left. A paragraph
        /// starts the text and follows each line feed, carriage return and U+2029.
        package var firstLineHeadIndent: CGFloat

        /// The distance in points from the start edge of the width to the start of every line
        /// other than the first of a paragraph, where a negative distance counts as 0.
        package var headIndent: CGFloat

        /// Where each line ends, in points.
        ///
        /// A positive value is the distance from the start edge of the width, and any other value
        /// is the distance back from the opposite edge, so -10 ends each line 10 points before it.
        /// Lines break to fit before that edge. When the indents leave no room, a line ends at the
        /// far edge of the width. When the head indent also reaches past the width, the line
        /// instead spans the width that follows it, unless ``baseWritingDirection`` is
        /// `.rightToLeft`. A tab can move text past the edge too.
        package var tailIndent: CGFloat

        /// The tab stops.
        ///
        /// A tab moves to the first of them in this order that lies past the text before it by at
        /// least a thousandth of a point, and the core does not sort them. When
        /// ``defaultTabInterval`` is more than 0, the last of them only has to lie past the text by
        /// more than `Float.ulpOfOne` points. A line places at most 256 tabs and breaks before the
        /// next.
        package var tabStops: [TabStop]

        /// The distance in points between the tab stops that follow the last of ``tabStops``,
        /// which align as `.natural` does, or 0 for no more stops.
        ///
        /// When it is more than 0, a tab takes these stops, and the last of ``tabStops`` too, when
        /// they lie past the text before it by more than `Float.ulpOfOne` points.
        package var defaultTabInterval: CGFloat

        /// The least height of a line box, in points.
        ///
        /// The empty line after a last paragraph that holds nothing but a line end of one Unicode
        /// scalar, which a carriage return and line feed pair is not, ignores it.
        package var minimumLineHeight: CGFloat

        /// The space in points between the bottom of one line box and the top of the next.
        ///
        /// The line box of a paragraph that holds nothing but a line end of one Unicode scalar,
        /// which a carriage return and line feed pair is not, holds the space before it at its
        /// bottom instead, and the empty line after such a last paragraph ignores it and can
        /// overlap the line before it.
        package var lineSpacing: CGFloat

        /// The space in points above the first line, which a ``CoreLayoutFragment`` adds between
        /// two paragraphs and a display list does not.
        package var paragraphSpacingBefore: CGFloat

        /// The space in points below the last line, which a ``CoreLayoutFragment`` adds between two
        /// paragraphs and a display list does not.
        package var paragraphSpacing: CGFloat

        /// The paragraph's language as a BCP 47 tag, such as `ja`, which fallback picks fonts
        /// for, or nil when it is not known.
        package var language: String?

        /// Creates a style.
        package init(
            width: CGFloat,
            baseWritingDirection: NSWritingDirection = .natural,
            firstLineHeadIndent: CGFloat = 0,
            headIndent: CGFloat = 0,
            tailIndent: CGFloat = 0,
            tabStops: [TabStop] = TabStop.defaultStops,
            defaultTabInterval: CGFloat = 0,
            minimumLineHeight: CGFloat = 0,
            lineSpacing: CGFloat = 0,
            paragraphSpacingBefore: CGFloat = 0,
            paragraphSpacing: CGFloat = 0,
            language: String? = nil
        ) {
            self.width = width
            self.baseWritingDirection = baseWritingDirection
            self.firstLineHeadIndent = firstLineHeadIndent
            self.headIndent = headIndent
            self.tailIndent = tailIndent
            self.tabStops = tabStops
            self.defaultTabInterval = defaultTabInterval
            self.minimumLineHeight = minimumLineHeight
            self.lineSpacing = lineSpacing
            self.paragraphSpacingBefore = paragraphSpacingBefore
            self.paragraphSpacing = paragraphSpacing
            self.language = language
        }
    }

    /// A formula of a paragraph, which the core reads from the paragraph's text and typesets.
    package struct Formula: Equatable, Sendable {
        /// The formula's range in the paragraph's UTF-8 text.
        ///
        /// An inline formula lies in the text as U+2066, its content and, once it closes,
        /// U+2069, so its range starts at its U+2066 and ends after its U+2069. So does a display
        /// formula after other text, and one that starts the text is all of it. The range of an
        /// open formula and that of a display formula which is all of the text end before the
        /// separator that ends the paragraph.
        package var range: Range<Int>

        /// The offset of the formula's opening delimiter in the source text, in UTF-16 code units,
        /// which the formula's inline boxes in the display list keep.
        package var identity: UInt32

        /// Whether the formula's closing delimiter has arrived.
        package var isClosed: Bool

        /// Whether the formula is a display formula rather than an inline one.
        package var isDisplay: Bool

        /// Whether the formula lays out as its text without the core reading it.
        ///
        /// A host sets it for an open formula that ``CoreDisplayList/formulasShownAsSource()``
        /// named earlier in its parser's generation, so the formula never turns from its source
        /// into its box.
        package var showsSource: Bool

        /// Creates a formula.
        package init(
            range: Range<Int>,
            identity: UInt32,
            isClosed: Bool,
            isDisplay: Bool,
            showsSource: Bool = false
        ) {
            self.range = range
            self.identity = identity
            self.isClosed = isClosed
            self.isDisplay = isDisplay
            self.showsSource = showsSource
        }
    }

    /// The fonts that set the text of a paragraph's formulas, such as that of `\text`, by the
    /// indices that ``CoreFontState/add(_:)`` gave them.
    ///
    /// Each one is an instance at the paragraph's point size. A character that the math font
    /// lacks sets in ``regular``.
    package struct FormulaTextFonts: Equatable, Sendable {
        /// The font of upright text, which `\text`, `\textrm` and `\mbox` take.
        package var regular: UInt16

        /// The font of `\textbf`.
        package var bold: UInt16

        /// The font of `\textit` and `\emph`.
        package var italic: UInt16

        /// The font of `\textbf` inside `\textit`, and of `\textit` inside `\textbf`.
        package var boldItalic: UInt16

        /// The font of `\textsf`.
        package var sansSerif: UInt16

        /// The font of `\texttt`.
        package var monospace: UInt16

        /// Creates the set of fonts.
        package init(
            regular: UInt16,
            bold: UInt16,
            italic: UInt16,
            boldItalic: UInt16,
            sansSerif: UInt16,
            monospace: UInt16
        ) {
            self.regular = regular
            self.bold = bold
            self.italic = italic
            self.boldItalic = boldItalic
            self.sansSerif = sansSerif
            self.monospace = monospace
        }
    }

    /// The formulas of a paragraph and what they typeset with.
    package struct Formulas: Equatable, Sendable {
        /// The formulas, in the order of the text.
        package var formulas: [Formula]

        /// The index of the math font, a font with a `MATH` table, at the point size of display
        /// and text style.
        ///
        /// The state gives the core the same font at the other sizes that a formula needs, such
        /// as that of a script, as `CTFontCreateCopyWithAttributes` makes them.
        package var mathFont: UInt16

        /// The fonts that set the text of the formulas.
        package var textFonts: FormulaTextFonts

        /// The index of the `math` text style in the theme, which the formulas' glyphs take.
        package var textStyle: UInt16

        /// The index of the `mathError` text style, which the glyphs that show source that could
        /// not be typeset take.
        package var errorTextStyle: UInt16

        /// The index of the color role of the formulas' rules in the theme.
        package var ruleColorRole: UInt16

        /// Creates the formulas of a paragraph.
        package init(
            formulas: [Formula],
            mathFont: UInt16,
            textFonts: FormulaTextFonts,
            textStyle: UInt16,
            errorTextStyle: UInt16,
            ruleColorRole: UInt16
        ) {
            self.formulas = formulas
            self.mathFont = mathFont
            self.textFonts = textFonts
            self.textStyle = textStyle
            self.errorTextStyle = errorTextStyle
            self.ruleColorRole = ruleColorRole
        }
    }

    /// An attachment of a paragraph, a box that takes the place of a U+FFFC in the paragraph's
    /// text, as an `NSTextAttachment` does in an attributed string.
    ///
    /// The box sits on the baseline. One wider than its line takes a line of its own and reaches
    /// past the end of that line.
    package struct Attachment: Equatable, Sendable {
        /// The offset of the attachment's U+FFFC in the paragraph's UTF-8 text.
        package var offset: Int

        /// The attachment's identity, which its inline box in the display list keeps.
        package var identity: UInt32

        /// The width of the box in points, at least 0.
        package var width: CGFloat

        /// The height of the box above the baseline in points.
        package var height: CGFloat

        /// The depth of the box below the baseline in points, which can be negative but not below
        /// the negative of the height.
        package var depth: CGFloat

        /// Creates an attachment.
        package init(
            offset: Int,
            identity: UInt32,
            width: CGFloat,
            height: CGFloat,
            depth: CGFloat = 0
        ) {
            self.offset = offset
            self.identity = identity
            self.width = width
            self.height = height
            self.depth = depth
        }
    }

    /// The fonts that the core holds, in the order of their indices, and the index of each font
    /// that fallback can give again.
    private struct Fonts {
        var fonts: [Instance] = []
        var indices: [Instance: UInt16] = [:]
    }

    /// A font with whether Core Text picked it for text that another font lacks.
    ///
    /// Core Text shapes such text in the reader's languages, also with a font that it shapes in
    /// none when an app picks it by its name. With Romanian first, the ţ in Times New Roman Italic
    /// has another form below Charter than in text that is set in Times New Roman Italic (iOS 27.2
    /// simulator, 2026-12-27). So the core gets such a font twice.
    private struct Instance: Hashable {
        let font: SharedFont
        let isFallback: Bool

        /// Creates the instance of a font that Core Text picked.
        ///
        /// Core Text always shapes the system font in the reader's languages, so that font counts
        /// as one that the text names, and the core gets it once.
        init(picked font: CTFont) {
            self.font = SharedFont(font)
            isFallback = !CoreFontState.isSystemFont(font)
        }

        /// Creates the instance of a font that the text names.
        init(_ font: CTFont) {
            self.font = SharedFont(font)
            isFallback = false
        }

        private init(font: SharedFont, isFallback: Bool) {
            self.font = font
            self.isFallback = isFallback
        }

        /// Returns the same font at another point size.
        func sized(_ pointSize: CGFloat) -> Instance {
            let sized = CTFontCreateCopyWithAttributes(font.font, pointSize, nil, nil)
            return Instance(font: SharedFont(sized), isFallback: isFallback)
        }
    }

    /// The cascade list of one font for one language, and the index of each font of the list that
    /// the state has given the core.
    ///
    /// It is `@unchecked Sendable` because a `CTFontDescriptor` never changes once it is created,
    /// and Core Text lets several threads use one descriptor at once.
    private struct Cascade: @unchecked Sendable {
        let descriptors: [CTFontDescriptor]
        var indices: [Int: UInt16] = [:]
    }

    /// A font and a language that a cascade list belongs to.
    private struct CascadeKey: Hashable {
        let base: UInt16
        let language: String?
    }

    nonisolated(unsafe) let state: OpaquePointer

    /// The reader's languages as BCP 47 tags with commas between them, in the order of preference.
    private let languages: String

    /// The fonts that the core holds.
    ///
    /// Its lock is held across each call that adds a font to the core, so a font's index in the
    /// array is the index that the core gave it.
    private let fonts = Mutex(Fonts())

    /// The cascade list of each font and language that fallback asked about, kept for as long as
    /// the state lives.
    ///
    /// Building a list and creating a font for a position takes far longer than the lookup, and
    /// the core walks the list from its start for each grapheme cluster that it looks up.
    private let cascades = Mutex([CascadeKey: Cascade]())

    /// The state that a document lays out its next element with, or `nil` when the core was built
    /// for another version of the C ABI or cannot create a state.
    ///
    /// Read it once for each layout, because a new state can take its place, as
    /// ``SharedFontStates/stateForLayout()`` describes. Any thread can lay out with it and add
    /// fonts to it, also while layouts on other threads use it.
    package static var shared: CoreFontState? { sharedStates.stateForLayout() }

    /// Calls a closure with the shared state, and again for a simpler text while the core refuses the
    /// text or one of its fonts.
    ///
    /// The text first takes system fonts and then becomes plain, as
    /// ``CoreBlockLayout/Simplification`` describes. Each of these calls has a state of its own,
    /// because the shared one can hold what the core refuses.
    ///
    /// - Parameter body: Builds or lays out the text.
    /// - Returns: The first result, or `nil` if every call throws.
    static func simplifyingOnFailure<Result>(
        _ body: (CoreFontState, CoreBlockLayout.Simplification) throws -> Result
    ) -> Result? {
        if let fonts = shared, let result = try? body(fonts, .none) {
            return result
        }
        for simplification in [CoreBlockLayout.Simplification.systemFonts, .plainText] {
            if let fonts = try? CoreFontState(), let result = try? body(fonts, simplification) {
                return result
            }
        }
        return nil
    }

    /// The shared state can make way for a new one once it holds more than 256 fonts.
    ///
    /// The layout samples of the tests, with text in more than ten scripts, take 49 fonts at one
    /// text size. A font took 30 to 60 KB on the iOS 27.2 simulator (2026-12-22), so 256 fonts take
    /// about 15 MB at most.
    private static let sharedStates = SharedFontStates(fontLimit: 256)

    /// Creates a state without fonts.
    ///
    /// - Parameter languages: The reader's languages as BCP 47 tags, in the order of preference.
    ///   The system font and the fonts that Core Text falls back to take the letter forms of the
    ///   first one that is written in the script of the text, as Core Text does.
    /// - Throws: ``Failure/status(_:)`` if the core was built for another version of the C ABI or
    ///   cannot create a state.
    package init(languages: [String] = Locale.preferredLanguages) throws(Failure) {
        self.languages = languages.joined(separator: ",")
        guard rmd_abi_version() == RMD_ABI_VERSION else {
            throw .status(RMD_UNSUPPORTED)
        }
        var state: OpaquePointer?
        let status = rmd_font_state_create(&state)
        guard status == RMD_OK, let state else {
            throw .status(status)
        }
        self.state = state
        var provider = RmdFallbackProvider(
            context: Unmanaged.passUnretained(self).toOpaque(),
            fallback_font: { context, base, language, languageLength, cluster, clusterLength, out in
                guard let context, let cluster, let out else {
                    return false
                }
                let state = Unmanaged<CoreFontState>.fromOpaque(context).takeUnretainedValue()
                let text = String(
                    decoding: UnsafeBufferPointer(start: cluster, count: clusterLength),
                    as: UTF8.self
                )
                let language = CoreFontState.language(language, languageLength)
                guard let index = state.fallbackFont(for: text, base: base, language: language)
                else {
                    return false
                }
                out.pointee = index
                return true
            },
            cascade_font: { context, base, language, languageLength, position, out in
                guard let context, let out else {
                    return false
                }
                let state = Unmanaged<CoreFontState>.fromOpaque(context).takeUnretainedValue()
                let language = CoreFontState.language(language, languageLength)
                guard let index = state.cascadeFont(at: position, base: base, language: language)
                else {
                    return false
                }
                out.pointee = index
                return true
            },
            release_context: nil
        )
        let providerStatus = rmd_font_state_set_fallback_provider(state, &provider)
        guard providerStatus == RMD_OK else {
            throw .status(providerStatus)
        }
        var iterator = RmdBreakIterator(
            context: nil,
            line_breaks: { _, text, length, starts in
                guard let text, let starts else {
                    return
                }
                CoreFontState.markLineBreaks(
                    in: UnsafeBufferPointer(start: text, count: length),
                    starts: UnsafeMutableBufferPointer(start: starts, count: length)
                )
            },
            release_context: nil
        )
        let iteratorStatus = rmd_font_state_set_break_iterator(state, &iterator)
        guard iteratorStatus == RMD_OK else {
            throw .status(iteratorStatus)
        }
    }

    deinit {
        var state: OpaquePointer? = state
        _ = rmd_font_state_free(&state)
    }

    /// Adds a font instance and returns the index that style runs and display lists name it by.
    ///
    /// The instance takes the font's point size, the values of the variation axes that
    /// ``variations(of:)`` reads, the feature settings that ``features(of:)`` reads and the a, b, c
    /// and d of the font's `CTFontGetMatrix`. The state retains the font until it is freed.
    ///
    /// - Throws: ``Failure/status(_:)`` if the core cannot take the font. That happens when the
    ///   font has no `cmap` table, when one of the feature values that ``features(of:)`` gives is
    ///   above 255, or when the state already holds 65,536 fonts. It also happens when the font's matrix has a value that is not
    ///   finite, an a that is not positive or a b that is not 0.
    package func add(_ font: CTFont) throws(Failure) -> UInt16 {
        let instance = Instance(font)
        return try fonts.withLock { fonts throws(Failure) in
            let index = try addToCore(instance)
            fonts.fonts.append(instance)
            if fonts.indices[instance] == nil {
                fonts.indices[instance] = index
            }
            return index
        }
    }

    /// Returns whether the matrix of a font lets the core draw it.
    ///
    /// The core refuses a font that a transform rotates, as ``add(_:)`` describes. The check reads
    /// nothing but the matrix, so it costs little on the main thread.
    package static func canDraw(_ font: CTFont) -> Bool {
        let matrix = CTFontGetMatrix(font)
        return matrix.a > 0 && matrix.b == 0
            && [matrix.a, matrix.c, matrix.d].allSatisfy(\.isFinite)
    }

    /// The number of fonts that the state holds, with those that fallback added.
    package var fontCount: Int {
        fonts.withLock { $0.fonts.count }
    }

    /// Returns the font that ``add(_:)`` or fallback gave `index`, or nil when the state holds no
    /// font with that index.
    package func font(at index: UInt16) -> CTFont? {
        instance(at: index)?.font.font
    }

    private func instance(at index: UInt16) -> Instance? {
        fonts.withLock { fonts in
            fonts.fonts.indices.contains(Int(index)) ? fonts.fonts[Int(index)] : nil
        }
    }

    /// Returns the index of the font at `index` at another point size, after adding that size
    /// when the state holds no equal font, or nil when the state holds no font at `index` or the
    /// core cannot take the copy.
    private func sizedFont(of index: UInt16, pointSize: CGFloat) -> UInt16? {
        instance(at: index).flatMap { self.index(of: $0.sized(pointSize)) }
    }

    /// Gives the core ``sizedFont(of:pointSize:)`` of the state that `context` points to.
    private static let sizedFont: RmdSizedFontCallback = { context, font, pointSize, out in
        guard let context, let out else {
            return false
        }
        let state = Unmanaged<CoreFontState>.fromOpaque(context).takeUnretainedValue()
        guard let index = state.sizedFont(of: font, pointSize: CGFloat(pointSize)) else {
            return false
        }
        out.pointee = index
        return true
    }

    /// Returns the index of a font instance equal to `font`, after adding `font` as ``add(_:)``
    /// does when the state holds none.
    ///
    /// Two fonts are equal when `CFEqual` says so, as for two copies of one `UIFont`. Layouts that
    /// share a state can so name the fonts of their styles without adding them again. A font that
    /// the state added as a fallback is added once more, because Core Text shapes it in the
    /// reader's languages only there.
    ///
    /// - Throws: ``Failure/status(_:)`` if the core cannot take the font, as ``add(_:)`` does.
    package func instance(of font: CTFont) throws(Failure) -> UInt16 {
        try index(adding: Instance(font))
    }

    /// Returns the index of an instance equal to `instance`, after adding `instance` when the state
    /// holds none.
    private func index(adding instance: Instance) throws(Failure) -> UInt16 {
        try fonts.withLock { fonts throws(Failure) in
            if let index = fonts.indices[instance] {
                return index
            }
            let index = try addToCore(instance)
            fonts.fonts.append(instance)
            fonts.indices[instance] = index
            return index
        }
    }

    /// Returns the index of an instance as ``index(adding:)`` does, or nil when the core cannot take
    /// it.
    private func index(of instance: Instance) -> UInt16? {
        try? index(adding: instance)
    }

    /// Returns the index of a font that Core Text picked for text that the font at `base` lacks,
    /// which is `base` when Core Text picked the same font.
    private func index(ofPicked font: CTFont, for base: UInt16, in baseFont: CTFont) -> UInt16? {
        CFEqual(font, baseFont) ? base : index(of: Instance(picked: font))
    }

    /// Returns whether Core Text hides a font behind the system font, as it does with
    /// `.SFUI-Regular` and with the fonts that the system font falls back to.
    private static func isSystemFont(_ font: CTFont) -> Bool {
        (CTFontCopyPostScriptName(font) as String).hasPrefix(".")
    }

    /// Sets the entry of each code unit of `text` where a line can start to 1 in `starts`, which
    /// holds as many entries.
    ///
    /// The breaks are those of `CFStringTokenizer`'s line break unit, which are the ones where iOS
    /// breaks Thai, Lao, Khmer and Burmese text. Inside a run of these letters the tokenizer finds
    /// the same breaks in every locale. Beside quotation marks its breaks depend on the device's
    /// preferred languages, as those of a `UITextView` do (iOS 26.5 and 27.2 simulators,
    /// 2026-12-22).
    private static func markLineBreaks(
        in text: UnsafeBufferPointer<UInt16>,
        starts: UnsafeMutableBufferPointer<UInt8>
    ) {
        let string = CFStringCreateWithCharacters(nil, text.baseAddress, text.count)
        let tokenizer = CFStringTokenizerCreate(
            nil,
            string,
            CFRange(location: 0, length: text.count),
            kCFStringTokenizerUnitLineBreak,
            nil
        )
        while !CFStringTokenizerAdvanceToNextToken(tokenizer).isEmpty {
            let start = CFStringTokenizerGetCurrentTokenRange(tokenizer).location
            if starts.indices.contains(start) {
                starts[start] = 1
            }
        }
    }

    /// Returns the index of the font that Core Text picks for a grapheme cluster that the font at
    /// `base` cannot show.
    private func fallbackFont(for cluster: String, base: UInt16, language: String?) -> UInt16? {
        guard let font = font(at: base) else {
            return nil
        }
        let picked = CTFontCreateForStringWithLanguage(
            font,
            cluster as CFString,
            CFRange(location: 0, length: cluster.utf16.count),
            language as CFString?
        )
        return index(ofPicked: picked, for: base, in: font)
    }

    /// Returns the index of the font at `position` of the cascade list of the font at `base`, with
    /// that font's size and matrix.
    ///
    /// The list starts with the fonts that the font's descriptor holds under
    /// `kCTFontCascadeListAttribute`, which `CTFontCopyDefaultCascadeListForLanguages` leaves out,
    /// and goes on with that function's list. In Helvetica Neue whose descriptor lists PingFang SC
    /// and then Hiragino Mincho W6, iOS gives 中 followed by U+0301 Hiragino Mincho W6, where the
    /// default list would give Hiragino Sans. The fonts of the list have no matrix of their own,
    /// and `CTFontCreateForStringWithLanguage` gives its font the matrix of the font it starts from
    /// (iOS 27.2 simulator, 2026-12-17).
    ///
    /// The state keeps one list for each font and language, and the index of each font it gives,
    /// so a list that the system changes while the state lives stays as it was. Layouts that look
    /// up a list for the first time at about the same time can each build it, and the state keeps
    /// the one that it stores first.
    private func cascadeFont(at position: Int, base: UInt16, language: String?) -> UInt16? {
        let key = CascadeKey(base: base, language: language)
        let kept = cascades.withLock { $0[key] }
        if let index = kept?.indices[position] {
            return index
        }
        guard let font = font(at: base) else {
            return nil
        }
        let cascade = kept ?? cascadeList(of: font, key: key)
        guard cascade.descriptors.indices.contains(position) else {
            return nil
        }
        var matrix = CTFontGetMatrix(font)
        let listed = CTFontCreateWithFontDescriptor(
            cascade.descriptors[position],
            CTFontGetSize(font),
            &matrix
        )
        guard let index = index(ofPicked: listed, for: base, in: font) else {
            return nil
        }
        cascades.withLock { $0[key]?.indices[position] = index }
        return index
    }

    /// Returns the cascade list of `font` for the language of `key`, which the state keeps under
    /// `key` unless another thread kept one first.
    private func cascadeList(of font: CTFont, key: CascadeKey) -> Cascade {
        let languages = key.language.map { [$0] as CFArray }
        let descriptor = CTFontCopyFontDescriptor(font)
        let own = CTFontDescriptorCopyAttribute(descriptor, kCTFontCascadeListAttribute)
        let defaults = CTFontCopyDefaultCascadeListForLanguages(font, languages)
        let listed = (own as? [CTFontDescriptor] ?? []) + (defaults as? [CTFontDescriptor] ?? [])
        let built = Cascade(descriptors: listed)
        return cascades.withLock { cascades in
            if let kept = cascades[key] {
                return kept
            }
            cascades[key] = built
            return built
        }
    }

    /// Returns the elements of a glyph's outline in font units without the font's matrix, or `nil`
    /// for a glyph without an outline.
    private static func outline(of glyph: CGGlyph, in font: CTFont) -> Outline? {
        guard let path = CTFontCreatePathForGlyph(font, glyph, nil), !path.isEmpty else {
            return nil
        }
        let unitsPerPoint = CGFloat(CTFontGetUnitsPerEm(font)) / CTFontGetSize(font)
        let transform = CTFontGetMatrix(font).inverted()
            .concatenating(CGAffineTransform(scaleX: unitsPerPoint, y: unitsPerPoint))
        var elements: [RmdPathElement] = []
        path.applyWithBlock { element in
            let (kind, count) =
                switch element.pointee.type {
                case .moveToPoint: (RMD_PATH_ELEMENT_MOVE_TO_POINT, 1)
                case .addLineToPoint: (RMD_PATH_ELEMENT_ADD_LINE_TO_POINT, 1)
                case .addQuadCurveToPoint: (RMD_PATH_ELEMENT_ADD_QUAD_CURVE_TO_POINT, 2)
                case .addCurveToPoint: (RMD_PATH_ELEMENT_ADD_CURVE_TO_POINT, 3)
                default: (RMD_PATH_ELEMENT_CLOSE_SUBPATH, 0)
                }
            var result = RmdPathElement()
            result.kind = kind
            withUnsafeMutableBytes(of: &result.points) { bytes in
                let points = bytes.assumingMemoryBound(to: Float.self)
                for index in 0..<count {
                    let point = element.pointee.points[index].applying(transform)
                    points[2 * index] = Float(point.x)
                    points[2 * index + 1] = Float(point.y)
                }
            }
            elements.append(result)
        }
        return Outline(elements)
    }

    /// The elements of a glyph's outline at an address that stays the same.
    private final class Outline {
        let elements: UnsafeMutableBufferPointer<RmdPathElement>

        init(_ elements: [RmdPathElement]) {
            self.elements = .allocate(capacity: elements.count)
            _ = self.elements.initialize(from: elements)
        }

        deinit {
            elements.deallocate()
        }
    }

    /// Adds a font to the core and returns the index that the core gave it.
    ///
    /// The core takes the font's line metrics from UIKit, because a `UITextView` stacks lines with
    /// them. They hold the leading of the Dynamic Type text styles, which the font's tables lack,
    /// and UIKit raises the ascender of Helvetica by 0.15 em over the one that Core Text gives, as
    /// on the iOS 27.2 simulator (2026-12-20).
    private func addToCore(_ instance: Instance) throws(Failure) -> UInt16 {
        let font = instance.font.font
        var source = RmdFontSource(
            context: Unmanaged.passRetained(font).toOpaque(),
            copy_table: { context, tag, table in
                guard let context, let table else {
                    return
                }
                let font = Unmanaged<CTFont>.fromOpaque(context).takeUnretainedValue()
                guard let data = CTFontCopyTable(font, tag, []) else {
                    return
                }
                table.pointee = RmdFontTable(
                    bytes: CFDataGetBytePtr(data),
                    len: CFDataGetLength(data),
                    owner: Unmanaged.passRetained(data).toOpaque()
                )
            },
            copy_outline: { context, glyph, outline in
                guard let context, let outline else {
                    return
                }
                let font = Unmanaged<CTFont>.fromOpaque(context).takeUnretainedValue()
                guard let result = CoreFontState.outline(of: glyph, in: font) else {
                    return
                }
                outline.pointee = RmdOutline(
                    elements: UnsafePointer(result.elements.baseAddress),
                    count: result.elements.count,
                    owner: Unmanaged.passRetained(result).toOpaque()
                )
            },
            release_owner: { owner in
                owner.map { Unmanaged<AnyObject>.fromOpaque($0).release() }
            },
            release_context: { context in
                context.map { Unmanaged<CTFont>.fromOpaque($0).release() }
            }
        )
        let variations = Self.variations(of: font)
        let features = Self.features(of: font)
        let matrix = CTFontGetMatrix(font)
        let characterSet = Self.characterSet(of: font)
        let lines = font as UIFont
        var metrics = RmdFontMetrics(
            ascent: lines.ascender,
            descent: -lines.descender,
            leading: lines.leading,
            background_ascent: CTFontGetAscent(font),
            background_descent: CTFontGetDescent(font),
            x_height: lines.xHeight,
            underline_position: CTFontGetUnderlinePosition(font),
            underline_thickness: CTFontGetUnderlineThickness(font)
        )
        let enlargesSmallEmoji = Self.enlargesSmallEmoji(font)
        let takesLanguages = instance.isFallback || Self.isSystemFont(font)
        let languages = Array((takesLanguages ? languages : "").utf8)
        var index: UInt16 = 0
        let status = rmd_font_state_add_font(
            state,
            &source,
            Float(CTFontGetSize(font)),
            enlargesSmallEmoji ? 0 : Self.tracking(of: font),
            variations,
            variations.count,
            features,
            features.count,
            RmdFontMatrix(
                a: Float(matrix.a),
                b: Float(matrix.b),
                c: Float(matrix.c),
                d: Float(matrix.d)
            ),
            characterSet,
            characterSet.count,
            enlargesSmallEmoji,
            &metrics,
            languages,
            languages.count,
            &index
        )
        guard status == RMD_OK else {
            throw .status(status)
        }
        return index
    }

    /// Returns the values of the variation axes of `font` in the order of the axes' tags, which can
    /// leave out an axis at its default, where the core keeps it too.
    ///
    /// `CTFontCopyVariation` reports the values, among them the optical size that Core Text gives
    /// the system font for its point size (iOS 27.2 simulator, 2026-12-17). It reports nothing for
    /// the hidden font `.ThonburiUI-Bold`, which draws bold Thai and is a variable font at the
    /// weight 700 (iOS 27.2 simulator, 2026-12-22). Core Graphics still gives the values of such a
    /// font, but it names each axis instead of giving its tag, so the tags come from the `fvar`
    /// table, which lists the axes in the same order.
    private static func variations(of font: CTFont) -> [RmdVariation] {
        if let variation = CTFontCopyVariation(font) as? [NSNumber: NSNumber] {
            return variation.map {
                RmdVariation(tag: $0.key.uint32Value, value: $0.value.floatValue)
            }
            .sorted { $0.tag < $1.tag }
        }
        let graphics = CTFontCopyGraphicsFont(font, nil)
        guard let values = graphics.variations as? [String: NSNumber],
            let axes = graphics.variationAxes as? [[String: Any]],
            let table = CTFontCopyTable(font, CTFontTableTag(kCTFontTableFvar), []) as Data?
        else {
            return []
        }
        return zip(axes, variationAxisTags(inTable: Array(table))).compactMap { axis, tag in
            (axis[CGFont.variationAxisName as String] as? String).flatMap { values[$0] }.map {
                RmdVariation(tag: tag, value: $0.floatValue)
            }
        }
        .sorted { $0.tag < $1.tag }
    }

    /// Returns the tag of each axis in the bytes of an `fvar` table, in the table's order, or as
    /// many of them as a truncated table holds.
    private static func variationAxisTags(inTable table: [UInt8]) -> [UInt32] {
        func integer(at offset: Int, length: Int) -> Int? {
            guard offset + length <= table.count else {
                return nil
            }
            return table[offset..<(offset + length)].reduce(0) { $0 << 8 | Int($1) }
        }
        guard let first = integer(at: 4, length: 2), let count = integer(at: 8, length: 2),
            let length = integer(at: 10, length: 2)
        else {
            return []
        }
        return (0..<count).compactMap { axis in
            integer(at: first + axis * length, length: 4).map { UInt32($0) }
        }
    }

    /// Returns the tracking in font units that Core Text adds to the advance of each glyph of
    /// `font`, which the core adds in turn.
    ///
    /// Core Text tracks its hidden system fonts, such as `.SFUI-Regular`, by their `trak` table,
    /// and no public font, such as Helvetica or PingFangSC-Regular, even one with such a table, so
    /// the test asks Core Text. A glyph's advance in Core Text, in font units before the matrix,
    /// minus its advance in Core Graphics is the tracking plus a fraction below half a unit,
    /// because Core Graphics rounds an advance that the font's variations move. The difference
    /// nearest a whole number among the glyphs with an advance gives the tracking. On the iOS 27.2
    /// simulator, `.SFUI-Regular` at 25 points gives 11.271, 10.545 and 10.908 for three of its
    /// glyphs, and its `trak` table gives 11.5 there, which Core Text truncates to 11
    /// (2026-12-20). A difference of half a unit leaves the tracking open, so the font takes none
    /// when no difference lies nearer a whole number. `.SFArabic-Regular`, which has no `trak`
    /// table, gives −0.5 at 22.5 points for its first eight glyphs with an advance and 0 for the
    /// ninth (macOS 27.0.1, 2026-12-20).
    private static func tracking(of font: CTFont) -> Int32 {
        let graphics = CTFontCopyGraphicsFont(font, nil)
        let scale = CTFontGetMatrix(font).a * CTFontGetSize(font) / CGFloat(graphics.unitsPerEm)
        let count = min(CTFontGetGlyphCount(font), 64)
        guard scale > 0, count > 1 else {
            return 0
        }
        var glyphs = (1..<count).map { CGGlyph($0) }
        var units = [Int32](repeating: 0, count: glyphs.count)
        var advances = [CGSize](repeating: .zero, count: glyphs.count)
        guard graphics.getGlyphAdvances(glyphs: &glyphs, count: glyphs.count, advances: &units)
        else {
            return 0
        }
        CTFontGetAdvancesForGlyphs(font, .horizontal, &glyphs, &advances, glyphs.count)
        let differences = zip(units, advances)
            .filter { units, _ in units != 0 }
            .map { units, advance in advance.width / scale - CGFloat(units) }
        guard
            let nearest = differences.min(by: {
                abs($0 - $0.rounded()) < abs($1 - $1.rounded())
            }),
            abs(nearest - nearest.rounded()) < 0.25,
            let tracking = Int32(exactly: nearest.rounded())
        else {
            return 0
        }
        return tracking
    }

    /// Returns whether Core Text enlarges the font's small emoji, as it does for the installed
    /// Apple Color Emoji faces.
    ///
    /// At 12 points Core Text draws such a face's emoji at 15 points, so a 12-point copy advances
    /// 😀 at least 1.25 times as far as its `hmtx` table says. The test asks Core Text, because
    /// neither the font's tables nor its file tell. On the iOS 27.2 simulator a face that Core Text
    /// creates from the data of the installed file is enlarged too, while on macOS 27.0.1 one that
    /// it creates from that file's descriptors is not (2026-12-18). Only a font with color glyphs
    /// counts, because the tracking of a `trak` table can widen an outline 😀 that far too.
    private static func enlargesSmallEmoji(_ font: CTFont) -> Bool {
        guard CTFontGetSymbolicTraits(font).contains(.traitColorGlyphs) else {
            return false
        }
        var identity = CGAffineTransform.identity
        let copy = CTFontCreateCopyWithAttributes(font, 12, &identity, nil)
        let graphics = CTFontCopyGraphicsFont(copy, nil)
        var characters = Array("\u{1F600}".utf16)
        var glyphs = [CGGlyph](repeating: 0, count: characters.count)
        var units: Int32 = 0
        guard CTFontGetGlyphsForCharacters(copy, &characters, &glyphs, characters.count),
            graphics.getGlyphAdvances(glyphs: &glyphs, count: 1, advances: &units),
            units > 0
        else {
            return false
        }
        let plain = Double(units) * 12 / Double(graphics.unitsPerEm)
        return CTFontGetAdvancesForGlyphs(copy, .horizontal, &glyphs, nil, 1) >= 1.25 * plain
    }

    /// Returns the ranges of the code points that Core Text limits a font to, or no ranges when
    /// the font's descriptor holds no character set and the font's character map alone decides.
    ///
    /// An empty set gives one range that holds no code point, because the core reads no ranges as
    /// no limit.
    ///
    /// The fonts that Core Text picks for fallback hold such a set. On the iOS 27.2 simulator, the
    /// font that it picks for 漢 maps ㊗ to a glyph but leaves ㊗ out of its set, so Core Text takes
    /// ㊗ from another font (2026-12-17).
    private static func characterSet(of font: CTFont) -> [RmdCodePointRange] {
        let descriptor = CTFontCopyFontDescriptor(font)
        guard CTFontDescriptorCopyAttribute(descriptor, kCTFontCharacterSetAttribute) != nil,
            let bitmap = CFCharacterSetCreateBitmapRepresentation(nil, CTFontCopyCharacterSet(font))
        else {
            return []
        }
        let bytes = [UInt8](bitmap as Data)
        let planeLength = 8192
        var ranges: [RmdCodePointRange] = []
        var first: UInt32?
        func mark(_ codePoint: UInt32, isMember: Bool) {
            if isMember, first == nil {
                first = codePoint
            } else if !isMember, let start = first {
                ranges.append(RmdCodePointRange(first: start, last: codePoint - 1))
                first = nil
            }
        }
        var offset = 0
        var plane: UInt32 = 0
        while offset + planeLength <= bytes.count {
            let base = plane << 16
            for index in 0..<planeLength {
                let codePoint = base + UInt32(index) * 8
                switch bytes[offset + index] {
                case 0:
                    mark(codePoint, isMember: false)
                case 0xFF:
                    mark(codePoint, isMember: true)
                case let byte:
                    for bit in 0..<8 {
                        mark(codePoint + UInt32(bit), isMember: byte & 1 << bit != 0)
                    }
                }
            }
            mark(base + 0x10000, isMember: false)
            offset += planeLength
            guard offset < bytes.count else {
                break
            }
            plane = UInt32(bytes[offset])
            offset += 1
        }
        return ranges.isEmpty ? [RmdCodePointRange(first: 1, last: 0)] : ranges
    }

    /// Lays out a paragraph and returns its display list.
    ///
    /// The runs cover the text in order without gaps, and each names a font that ``add(_:)``
    /// added to this state. Empty text gives a display list without line groups. A paragraph with
    /// formulas lays each one out as inline boxes of its display list, or as its text when the core
    /// cannot typeset it, which ``CoreDisplayList/formulasShownAsSource()`` then names. Each
    /// attachment is one inline box. The attachments come in the order of the text, outside the
    /// formulas.
    ///
    /// - Throws: ``Failure/status(_:)`` if the core refuses the runs, the formulas, the
    ///   attachments or the style, such as a tab stop that aligns other than left or natural, or a
    ///   math font without a `MATH` table, or if a font cannot shape the text.
    package func displayList(
        for text: String,
        runs: [StyleRun],
        style: ParagraphStyle,
        formulas: Formulas? = nil,
        attachments: [Attachment] = []
    ) throws(Failure) -> CoreDisplayList {
        let coreRuns = runs.map { run in
            RmdStyleRun(
                start: UInt32(clamping: run.range.lowerBound),
                end: UInt32(clamping: run.range.upperBound),
                font: run.fontInstance,
                style: run.textStyle
            )
        }
        let tabStops = style.tabStops.map { stop in
            RmdTabStop(location: stop.location, alignment: Self.tabAlignment(stop.alignment))
        }
        let coreFormulas = (formulas?.formulas ?? []).map { formula in
            RmdFormula(
                start: UInt32(clamping: formula.range.lowerBound),
                end: UInt32(clamping: formula.range.upperBound),
                identity: formula.identity,
                closed: formula.isClosed,
                display: formula.isDisplay,
                shows_source: formula.showsSource
            )
        }
        let coreAttachments = attachments.map { attachment in
            RmdAttachment(
                start: UInt32(clamping: attachment.offset),
                identity: attachment.identity,
                width: Float(attachment.width),
                height: Float(attachment.height),
                depth: Float(attachment.depth)
            )
        }
        var text = text
        var language = style.language ?? ""
        var displayList: OpaquePointer?
        let status = text.withUTF8 { bytes in
            language.withUTF8 { language in
                tabStops.withUnsafeBufferPointer { tabStops in
                    coreFormulas.withUnsafeBufferPointer { coreFormulas in
                        var coreStyle = RmdParagraphStyle(
                            width: style.width,
                            direction: Self.direction(style.baseWritingDirection),
                            first_line_head_indent: style.firstLineHeadIndent,
                            head_indent: style.headIndent,
                            tail_indent: style.tailIndent,
                            tab_stops: tabStops.baseAddress,
                            tab_stop_count: tabStops.count,
                            default_tab_interval: style.defaultTabInterval,
                            minimum_line_height: style.minimumLineHeight,
                            line_spacing: style.lineSpacing,
                            paragraph_spacing_before: style.paragraphSpacingBefore,
                            paragraph_spacing: style.paragraphSpacing,
                            language: language.isEmpty ? nil : language.baseAddress,
                            language_len: language.count
                        )
                        guard let formulas else {
                            return rmd_display_list_create(
                                state,
                                bytes.baseAddress,
                                bytes.count,
                                coreRuns,
                                coreRuns.count,
                                nil,
                                coreAttachments,
                                coreAttachments.count,
                                &coreStyle,
                                &displayList
                            )
                        }
                        var paragraphFormulas = RmdFormulas(
                            formulas: coreFormulas.baseAddress,
                            formula_count: coreFormulas.count,
                            math_font: formulas.mathFont,
                            text_fonts: RmdTextFonts(
                                regular: formulas.textFonts.regular,
                                bold: formulas.textFonts.bold,
                                italic: formulas.textFonts.italic,
                                bold_italic: formulas.textFonts.boldItalic,
                                sans_serif: formulas.textFonts.sansSerif,
                                monospace: formulas.textFonts.monospace
                            ),
                            style: formulas.textStyle,
                            error_style: formulas.errorTextStyle,
                            rule_color: formulas.ruleColorRole,
                            context: Unmanaged.passUnretained(self).toOpaque(),
                            sized_font: Self.sizedFont
                        )
                        return rmd_display_list_create(
                            state,
                            bytes.baseAddress,
                            bytes.count,
                            coreRuns,
                            coreRuns.count,
                            &paragraphFormulas,
                            coreAttachments,
                            coreAttachments.count,
                            &coreStyle,
                            &displayList
                        )
                    }
                }
            }
        }
        guard status == RMD_OK, let displayList else {
            throw .status(status)
        }
        return CoreDisplayList(taking: displayList)
    }

    /// Lays out the text of an element that the core built with this state.
    ///
    /// - Parameters:
    ///   - text: The text.
    ///   - scrollsFormulas: Whether a part of a formula that is wider than its line scrolls on a
    ///     card of its own.
    /// - Returns: The lines and what lies on them.
    /// - Throws: ``Failure/status(_:)`` if the core refuses the text.
    func layoutFragment(
        of text: CoreAttributedText,
        scrollsFormulas: Bool
    ) throws(Failure) -> CoreLayoutFragment {
        var layout: OpaquePointer?
        let status = withLayoutInput(of: text) { input in
            input.scrolls_formulas = scrollsFormulas
            return rmd_layout_fragment_create(state, &input, &layout)
        }
        guard status == RMD_OK, let layout else {
            throw .status(status)
        }
        return try CoreLayoutFragment(taking: layout)
    }

    /// Lays out the cells of a table row on lines that do not wrap.
    ///
    /// - Parameter text: The text of the row, which the core built with this state.
    /// - Returns: The cells with the widths of their text.
    /// - Throws: ``Failure/status(_:)`` if the core refuses the text.
    func unwrappedRow(of text: CoreAttributedText) throws(Failure) -> CoreTableRow {
        var row: OpaquePointer?
        let status = withLayoutInput(of: text) { rmd_table_row_create(state, &$0, &row) }
        guard status == RMD_OK, let row else {
            throw .status(status)
        }
        return CoreTableRow(taking: row)
    }

    /// Lays out a table row in the columns of its table.
    ///
    /// - Parameters:
    ///   - text: The text of the row, which the core built with this state.
    ///   - unwrapped: What ``unwrappedRow(of:)`` gave for the text, or `nil` when nothing measured
    ///     the row. A cell that fits its column keeps its lines.
    ///   - columns: The columns of the table. The core refuses fewer columns than cells.
    ///   - cells: The widths of the cells, which tell whether a cell wraps when `unwrapped` is `nil`,
    ///     or nothing when they are not known.
    ///   - borderWidth: The width in points of the lines between two rows.
    ///   - leastWrappingWidth: The least width in points of a column in which text may wrap, or 0
    ///     for columns that fit the text of the row.
    /// - Returns: The lines of all cells, or `nil` when text would wrap in a narrower column or a
    ///   part of a formula that no line can break is wider than its column.
    /// - Throws: ``Failure/status(_:)`` if the core refuses the text.
    func rowLayout(
        of text: CoreAttributedText,
        unwrapped: CoreTableRow?,
        in columns: TableColumns,
        cells: [RmdCellWidths],
        borderWidth: CGFloat,
        leastWrappingWidth: CGFloat
    ) throws(Failure) -> CoreLayoutFragment? {
        let places = columns.widths.indices.prefix(text.cells.count).map { column in
            RmdCellPlacement(
                left: columns.textEdge(ofColumn: column),
                width: columns.widths[column],
                text_width: cells[safe: column].map { Double($0.text) } ?? .infinity
            )
        }
        var layout: OpaquePointer?
        let status = places.withUnsafeBufferPointer { places in
            var placement = RmdRowPlacement(
                cells: places.baseAddress,
                cell_count: places.count,
                top_padding: columns.padding.top,
                bottom_padding: columns.padding.bottom,
                border_width: borderWidth,
                least_wrapping_width: leastWrappingWidth,
                is_right_to_left: columns.isRightToLeft
            )
            return withLayoutInput(of: text) { input in
                withExtendedLifetime(unwrapped) {
                    rmd_layout_fragment_create_row(
                        state,
                        &input,
                        unwrapped?.pointer,
                        &placement,
                        &layout
                    )
                }
            }
        }
        guard status == RMD_OK else {
            throw .status(status)
        }
        guard let layout else {
            return nil
        }
        return try CoreLayoutFragment(taking: layout)
    }

    /// Calls a closure with text and what the core asks this state for while it lays it out.
    private func withLayoutInput(
        of text: CoreAttributedText,
        _ body: (inout RmdLayoutInput) -> RmdStatus
    ) -> RmdStatus {
        withExtendedLifetime(text) {
            var input = text.contents.input
            input.context = Unmanaged.passUnretained(self).toOpaque()
            input.sized_font = Self.sizedFont
            input.splits_ligature = Self.splitsLigature
            return body(&input)
        }
    }

    /// Calls ``splitsLigature(in:at:font:)`` of the state that the context is.
    private static let splitsLigature: RmdSplitsLigatureCallback = {
        context,
        font,
        text,
        length,
        change in
        guard let context, let text else {
            return false
        }
        let state = Unmanaged<CoreFontState>.fromOpaque(context).takeUnretainedValue()
        let characters = UnsafeBufferPointer(start: text, count: length)
        return state.splitsLigature(in: characters, at: change, font: font)
    }

    /// Returns whether Core Text starts a glyph at a change of attributes inside a glyph of the
    /// core, because it splits a ligature there.
    ///
    /// Core Text gives all the letters around the glyph the font that the core drew it in, because
    /// fallback depends on the text before them. It splits a ligature alike for any attribute that
    /// changes, so a color stands for each of them (macOS 27.0.1, 2026-12-26).
    ///
    /// The core shapes each part without the text around it when the font has a `morx` table, so
    /// the ligature then stays whole if its letters take other forms apart than Core Text gives
    /// them, as joined Arabic letters do.
    private func splitsLigature(
        in characters: UnsafeBufferPointer<UInt16>,
        at change: Int,
        font index: UInt16
    ) -> Bool {
        guard let font = font(at: index) else {
            return false
        }
        let text = NSMutableAttributedString(
            string: String(decoding: characters, as: UTF16.self),
            attributes: [.font: font, .foregroundColor: UIColor.black]
        )
        let parts = [0..<change, change..<text.length].map { NSRange($0) }
        text.addAttribute(.foregroundColor, value: UIColor.white, range: parts[1])
        let line = Self.shape(text)
        guard line.indices.contains(change) else {
            return false
        }
        guard CTFontCopyTable(font, CTFontTableTag(kCTFontTableMorx), []) != nil else {
            return true
        }
        let glyphs = parts.flatMap { Self.shape(text.attributedSubstring(from: $0)).glyphs }
        return glyphs.sorted() == line.glyphs.sorted()
    }

    /// Returns the glyphs that Core Text gives a text on one line, and the UTF-16 offsets of the
    /// characters that they start at.
    private static func shape(
        _ text: NSAttributedString
    ) -> (glyphs: [CGGlyph], indices: [CFIndex]) {
        let runs = CTLineGetGlyphRuns(CTLineCreateWithAttributedString(text)) as? [CTRun] ?? []
        var glyphs: [CGGlyph] = []
        var indices: [CFIndex] = []
        for run in runs {
            let count = CTRunGetGlyphCount(run)
            var runGlyphs = [CGGlyph](repeating: 0, count: count)
            var runIndices = [CFIndex](repeating: 0, count: count)
            CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &runGlyphs)
            CTRunGetStringIndices(run, CFRange(location: 0, length: 0), &runIndices)
            glyphs += runGlyphs
            indices += runIndices
        }
        return (glyphs, indices)
    }

    /// Returns how wide the core lays out a text on one line in a font, in points.
    ///
    /// The width runs from the left edge of the line's leftmost run to the right edge of its
    /// rightmost, so it counts kerning and the fonts that fallback picks for characters that the
    /// font lacks. Empty text is 0 points wide.
    ///
    /// - Parameters:
    ///   - text: The text, without a line break or a tab.
    ///   - font: The font, which the call adds to the state if ``add(_:)`` has not.
    /// - Returns: The width in points.
    /// - Throws: ``Failure/status(_:)`` if the core refuses the font or cannot shape the text.
    package func width(of text: String, in font: CTFont) throws(Failure) -> CGFloat {
        try glyphPositions(of: text, in: font).width
    }

    /// Returns where the core places the glyphs of a text on one line in a font, with the line's
    /// width as ``width(of:in:)`` measures it.
    ///
    /// - Parameters:
    ///   - text: The text, without a line break or a tab.
    ///   - font: The font, which the call adds to the state if ``add(_:)`` has not.
    /// - Returns: For each UTF-16 offset of `text`, the distance in points from the left edge of
    ///   the line to the origin of the leftmost glyph whose cluster starts there, or `nil` where
    ///   no glyph's cluster starts, as inside a ligature.
    /// - Throws: ``Failure/status(_:)`` if the core refuses the font or cannot shape the text.
    package func glyphPositions(
        of text: String,
        in font: CTFont
    ) throws(Failure) -> (positions: [CGFloat?], width: CGFloat) {
        var positions = [CGFloat?](repeating: nil, count: text.utf16.count)
        guard !text.isEmpty else {
            return (positions, 0)
        }
        let run = StyleRun(
            range: 0..<text.utf8.count,
            fontInstance: try instance(of: font),
            textStyle: 0
        )
        let displayList = try displayList(
            for: text,
            runs: [run],
            style: ParagraphStyle(width: .infinity)
        )
        var left = Float.infinity
        var right = -Float.infinity
        var origins: [(offset: Int, x: Float)] = []
        for group in displayList.lineGroups {
            for line in group.lines {
                for index in line.runIndices {
                    let run = group.run(at: index)
                    left = min(left, run.x)
                    right = max(right, run.x + run.advance)
                    for glyphIndex in run.glyphIndices {
                        let glyph = group.glyph(at: glyphIndex)
                        origins.append(
                            (run.textRange.lowerBound + Int(glyph.cluster), run.x + glyph.x)
                        )
                    }
                }
            }
        }
        guard left <= right else {
            return (positions, 0)
        }
        for (offset, x) in origins where positions.indices.contains(offset) {
            let x = CGFloat(x - left)
            positions[offset] = min(positions[offset] ?? x, x)
        }
        return (positions, CGFloat(right - left))
    }

    /// A feature type and one of its selectors in Apple's font feature registry, such as
    /// `kNumberSpacingType` and `kMonospacedNumbersSelector`.
    struct FeatureSelector: Hashable, Sendable {
        /// The feature type, which `kCTFontFeatureTypeIdentifierKey` holds.
        var type: Int

        /// The selector, which `kCTFontFeatureSelectorIdentifierKey` holds.
        var selector: Int
    }

    /// The setting of one OpenType feature, such as `tnum` at 1 for tabular digits.
    struct OpenTypeFeature: Hashable, Sendable {
        /// The feature's tag of four characters, which `kCTFontOpenTypeFeatureTag` holds.
        var tag: String

        /// The feature's value, 0 for off and 1 for on, which `kCTFontOpenTypeFeatureValue` holds.
        var value: UInt32
    }

    /// The OpenType feature settings that each selector of Apple's font feature registry stands
    /// for.
    ///
    /// The registry at
    /// <https://developer.apple.com/fonts/TrueType-Reference-Manual/RM09/AppendixF.html>
    /// describes each feature type and selector, and pairs the stylistic alternatives with `ss01`
    /// through `ss20`. A character alternative's selector is the number of the alternate, which
    /// `aalt` takes as its value, and selector 0 turns `aalt` off. The other pairs follow what Core Text did for each selector on
    /// the iOS 27.2 simulator (2026-12-17). A test font with a substitution under each OpenType
    /// feature showed which features a selector turns on, and proportional text turns on both
    /// `pwid` and `pkna` and historical ligatures both `hlig` and `hist`. The selectors that turn
    /// required ligatures on or off and old small caps on changed nothing in that font, so their
    /// pairs follow Sathu from macOS 27, Geeza Pro and Hoefler Text. Core Text also reports and
    /// applies selectors that neither the registry nor the SDK's headers name, which the table
    /// pairs by number. It reports historical ligatures in an OpenType font as type 1 selector 22
    /// for `hlig` and type 40 selector 0 for `hist`, and it keeps type 3 selector 14 for `unic`
    /// and type 4 selector 2 for `vrtr`.
    static let openTypeFeatures: [FeatureSelector: [OpenTypeFeature]] = {
        var features: [FeatureSelector: [OpenTypeFeature]] = [:]
        func pair(_ type: Int, _ selector: Int, _ tag: String, _ value: UInt32) {
            features[FeatureSelector(type: type, selector: selector), default: []].append(
                OpenTypeFeature(tag: tag, value: value)
            )
        }
        pair(kLigaturesType, kRequiredLigaturesOnSelector, "rlig", 1)
        pair(kLigaturesType, kRequiredLigaturesOffSelector, "rlig", 0)
        pair(kLigaturesType, kCommonLigaturesOnSelector, "liga", 1)
        pair(kLigaturesType, kCommonLigaturesOffSelector, "liga", 0)
        pair(kLigaturesType, kRareLigaturesOnSelector, "dlig", 1)
        pair(kLigaturesType, kHistoricalLigaturesOnSelector, "hlig", 1)
        pair(kLigaturesType, kHistoricalLigaturesOnSelector, "hist", 1)
        pair(kLigaturesType, 22, "hlig", 1)
        pair(40, 0, "hist", 1)
        pair(kLigaturesType, kContextualLigaturesOffSelector, "clig", 0)
        pair(kNumberSpacingType, kMonospacedNumbersSelector, "tnum", 1)
        pair(kNumberSpacingType, kProportionalNumbersSelector, "pnum", 1)
        pair(kVerticalPositionType, kSuperiorsSelector, "sups", 1)
        pair(kVerticalPositionType, kInferiorsSelector, "subs", 1)
        pair(kVerticalPositionType, kOrdinalsSelector, "ordn", 1)
        pair(kVerticalPositionType, kScientificInferiorsSelector, "sinf", 1)
        pair(kFractionsType, kVerticalFractionsSelector, "afrc", 1)
        pair(kFractionsType, kDiagonalFractionsSelector, "frac", 1)
        pair(kTypographicExtrasType, kSlashedZeroOnSelector, "zero", 1)
        pair(kMathematicalExtrasType, kMathematicalGreekOnSelector, "mgrk", 1)
        pair(kStyleOptionsType, kTitlingCapsSelector, "titl", 1)
        pair(kNumberCaseType, kLowerCaseNumbersSelector, "onum", 1)
        pair(kNumberCaseType, kUpperCaseNumbersSelector, "lnum", 1)
        pair(kCharacterShapeType, kTraditionalCharactersSelector, "trad", 1)
        pair(kCharacterShapeType, kSimplifiedCharactersSelector, "smpl", 1)
        pair(kCharacterShapeType, kJIS1978CharactersSelector, "jp78", 1)
        pair(kCharacterShapeType, kJIS1983CharactersSelector, "jp83", 1)
        pair(kCharacterShapeType, kJIS1990CharactersSelector, "jp90", 1)
        pair(kCharacterShapeType, kExpertCharactersSelector, "expt", 1)
        pair(kCharacterShapeType, kJIS2004CharactersSelector, "jp04", 1)
        pair(kCharacterShapeType, kHojoCharactersSelector, "hojo", 1)
        pair(kCharacterShapeType, kNLCCharactersSelector, "nlck", 1)
        pair(kCharacterShapeType, kTraditionalNamesCharactersSelector, "tnam", 1)
        pair(kTextSpacingType, kProportionalTextSelector, "pwid", 1)
        pair(kTextSpacingType, kProportionalTextSelector, "pkna", 1)
        pair(kTextSpacingType, kMonospacedTextSelector, "fwid", 1)
        pair(kTextSpacingType, kHalfWidthTextSelector, "hwid", 1)
        pair(kTextSpacingType, kThirdWidthTextSelector, "twid", 1)
        pair(kTextSpacingType, kQuarterWidthTextSelector, "qwid", 1)
        pair(kTextSpacingType, kAltProportionalTextSelector, "palt", 1)
        pair(kTextSpacingType, kAltHalfWidthTextSelector, "halt", 1)
        pair(kTransliterationType, kHanjaToHangulSelector, "hngl", 1)
        pair(kRubyKanaType, kRubyKanaOnSelector, "ruby", 1)
        pair(kItalicCJKRomanType, kCJKItalicRomanOnSelector, "ital", 1)
        pair(kCaseSensitiveLayoutType, kCaseSensitiveLayoutOnSelector, "case", 1)
        pair(kCaseSensitiveLayoutType, kCaseSensitiveSpacingOnSelector, "cpsp", 1)
        pair(kAlternateKanaType, kAlternateHorizKanaOnSelector, "hkna", 1)
        pair(kContextualAlternatesType, kContextualAlternatesOffSelector, "calt", 0)
        pair(kContextualAlternatesType, kSwashAlternatesOnSelector, "swsh", 1)
        pair(kContextualAlternatesType, kContextualSwashAlternatesOnSelector, "cswh", 1)
        pair(kLetterCaseType, kSmallCapsSelector, "smcp", 1)
        pair(kLetterCaseType, 14, "unic", 1)
        pair(kVerticalSubstitutionType, 2, "vrtr", 1)
        pair(kLowerCaseType, kLowerCaseSmallCapsSelector, "smcp", 1)
        pair(kLowerCaseType, kLowerCasePetiteCapsSelector, "pcap", 1)
        pair(kUpperCaseType, kUpperCaseSmallCapsSelector, "c2sc", 1)
        pair(kUpperCaseType, kUpperCasePetiteCapsSelector, "c2pc", 1)
        for alternate in 0...255 {
            pair(kCharacterAlternativesType, alternate, "aalt", UInt32(alternate))
        }
        for set in 1...20 {
            let name = set < 10 ? "ss0\(set)" : "ss\(set)"
            let on = kStylisticAltOneOnSelector + 2 * (set - 1)
            pair(kStylisticAlternativesType, on, name, 1)
            pair(kStylisticAlternativesType, on + 1, name, 0)
        }
        return features
    }()

    /// Returns the OpenType feature settings of a font, in the reverse of the order that
    /// `CTFontCopyFeatureSettings` reports them.
    ///
    /// That function lists the settings from the one set last, and when two settings in different
    /// forms set the same feature, Core Text applies the one set last. Reversing the list puts it
    /// last, where the core lets it win.
    ///
    /// A setting that names an OpenType feature keeps its tag and value, except that a value above
    /// 1 becomes 1 when the setting also names a feature type and selector other than character
    /// alternatives. Core Text applies such a setting through its selector, which can only turn
    /// the feature on or off. It passes the value of any other setting to the font, which takes it
    /// as the number of an alternate in `salt` at 3 or `swsh` at 2.
    ///
    /// A setting with only a feature type and selector, the form that
    /// `monospacedDigitSystemFont(ofSize:weight:)` and `UIFontDescriptor.FeatureKey.type` give,
    /// becomes the settings that ``openTypeFeatures`` pairs it with. Any other setting is left
    /// out. In a font whose `halt` is on, Core Text ignores `palt` and turns kerning off, so the
    /// settings then leave `palt` out and end with `kern` off. Before iOS 27, Core Text turns
    /// kerning off for any setting that it reports with the text spacing type, such as `palt` or
    /// `pwid`, so the settings end with `kern` off then too. These rules follow Core Text on the
    /// iOS 27.2 simulator, and the rule before iOS 27 follows the iOS 26.1 and 26.5 simulators
    /// (2026-12-17).
    static func features(of font: CTFont) -> [RmdFeature] {
        let settings = CTFontCopyFeatureSettings(font) as? [[String: Any]] ?? []
        var features = settings.reversed().flatMap(openTypeSettings)
        if let halt = features.last(where: { $0.tag == "halt" }), halt.value != 0 {
            features.removeAll { $0.tag == "palt" }
            features.append(OpenTypeFeature(tag: "kern", value: 0))
        } else if spacingTurnsKerningOff,
            settings.contains(where: {
                $0[kCTFontFeatureTypeIdentifierKey as String] as? Int == kTextSpacingType
            })
        {
            features.append(OpenTypeFeature(tag: "kern", value: 0))
        }
        return features.compactMap { feature in
            tag(feature.tag).map { RmdFeature(tag: $0, value: feature.value) }
        }
    }

    /// Whether Core Text turns kerning off in a font with any setting of the text spacing type, as
    /// it does before iOS 27.
    private static var spacingTurnsKerningOff: Bool {
        if #available(iOS 27, *) { false } else { true }
    }

    /// Returns the OpenType feature settings that one of the settings of
    /// `CTFontCopyFeatureSettings` stands for, which are none when it stands for none.
    static func openTypeSettings(_ setting: [String: Any]) -> [OpenTypeFeature] {
        if let tag = setting[kCTFontOpenTypeFeatureTag as String] as? String {
            let number = setting[kCTFontOpenTypeFeatureValue as String] as? NSNumber
            guard let value = number.flatMap({ UInt32(exactly: $0.int64Value) }) else {
                return []
            }
            let type = setting[kCTFontFeatureTypeIdentifierKey as String] as? Int
            let onOff = type.map { $0 != kCharacterAlternativesType } ?? false
            return [OpenTypeFeature(tag: tag, value: onOff ? min(value, 1) : value)]
        }
        guard let type = setting[kCTFontFeatureTypeIdentifierKey as String] as? Int,
            let selector = setting[kCTFontFeatureSelectorIdentifierKey as String] as? Int
        else {
            return []
        }
        return openTypeFeatures[FeatureSelector(type: type, selector: selector)] ?? []
    }

    /// Returns an OpenType tag as the number whose bytes, from the most significant, are its
    /// characters, or nil when the tag is not four printable ASCII characters.
    private static func tag(_ name: String) -> UInt32? {
        let bytes = Array(name.utf8)
        guard bytes.count == 4, bytes.allSatisfy({ $0 >= 0x20 && $0 <= 0x7E }) else {
            return nil
        }
        return bytes.reduce(0) { $0 << 8 | UInt32($1) }
    }

    /// Returns the language that the core gives a fallback callback, or nil when it gives none.
    private static func language(_ bytes: UnsafePointer<UInt8>?, _ count: Int) -> String? {
        bytes.map { String(decoding: UnsafeBufferPointer(start: $0, count: count), as: UTF8.self) }
    }

    /// Returns the C ABI's value for a tab stop's alignment, or one that the core refuses for an
    /// alignment other than left and natural.
    private static func tabAlignment(_ alignment: NSTextAlignment) -> RmdTabAlignment {
        switch alignment {
        case .left:
            RMD_TAB_ALIGNMENT_LEFT
        case .natural:
            RMD_TAB_ALIGNMENT_NATURAL
        default:
            .max
        }
    }

    /// Returns the C ABI's value for a writing direction.
    private static func direction(_ direction: NSWritingDirection) -> RmdWritingDirection {
        switch direction {
        case .leftToRight:
            RMD_WRITING_DIRECTION_LEFT_TO_RIGHT
        case .rightToLeft:
            RMD_WRITING_DIRECTION_RIGHT_TO_LEFT
        default:
            RMD_WRITING_DIRECTION_NATURAL
        }
    }
}
