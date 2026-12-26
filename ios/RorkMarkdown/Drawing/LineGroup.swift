package import UIKit

/// One line group of a paragraph's display list, read in place from its bytes.
///
/// `docs/DisplayList.md` specifies the format. Creating a line group runs every check of the
/// format in the order the specification gives and throws the first that fails, so the readers in
/// every language reject a broken line group with the same check. Positions are in points from the
/// paragraph's top left corner, with y growing down. Text ranges count UTF-16 code units of the
/// paragraph's rendered text from the start of the paragraph.
package struct LineGroup: Sendable {
    /// One line of the paragraph, or the part of a line that this line group holds.
    package struct Line: Equatable, Sendable {
        /// The top of the line box.
        package var top: Float

        /// The height of the line box, at least 0.
        package var height: Float

        /// The baseline, on which the glyphs of the line's runs sit.
        package var baseline: Float

        /// The top of what the line's glyphs and the boxes of its pieces cover, which can lie above
        /// the line box.
        package var inkTop: Float

        /// The bottom of what the line's glyphs and the boxes of its pieces cover, which can lie
        /// below the line box.
        package var inkBottom: Float

        /// The top of the ink that the lines around stay clear of, or ``inkTop`` in a line without
        /// such ink.
        ///
        /// Fonts draw some characters past the line box to join the lines around them, such as
        /// U+2502, the vertical line that boxes in a terminal are made of. What those draw past the
        /// box does not count here.
        package var clearInkTop: Float

        /// The bottom of the ink that the lines around stay clear of, or ``inkTop`` in a line
        /// without such ink.
        package var clearInkBottom: Float

        /// The left edge of the line's content, without the whitespace at the line's logical end
        /// and with every piece that does not scroll.
        package var left: Float

        /// The right edge of the line's content, without the whitespace at the line's logical end
        /// and with every piece that does not scroll.
        package var right: Float

        /// The line's text range.
        package var textRange: Range<Int>

        /// The indices of the line's runs in the line group, in visual order apart from the runs
        /// inside a formula piece.
        package var runIndices: Range<Int>

        /// The indices of the line's pieces in the line group, in visual order.
        package var pieceIndices: Range<Int>

        /// The paragraph's direction.
        package var writingDirection: NSWritingDirection
    }

    /// A run of glyphs that share a font instance, a text style and a bidi level.
    package struct Run: Equatable, Sendable {
        /// The index of the font instance in the core's shared font state.
        package var fontInstance: UInt16

        /// The index of the text style in the theme.
        package var textStyle: UInt16

        /// The bidi level, at most 126, which is even for left to right and odd for right to left.
        package var bidiLevel: UInt8

        /// Whether the run has a vertical offset for each of its glyphs.
        package var hasVerticalOffsets: Bool

        /// Whether the run's glyphs are color glyphs, which draw in their own colors.
        ///
        /// A run holds only color glyphs or only outline glyphs. Apple Color Emoji also has outline
        /// glyphs, which draw in the text color. A color glyph's foreground layers, and the
        /// `currentColor` of an SVG glyph that sets no color of its own, take the color of the
        /// run's text style.
        package var hasColorGlyphs: Bool

        /// Whether the run's text hangs past the end of its line, as the spaces at the end of a
        /// line that wraps do, so that the line's content edges leave the run out.
        package var hangs: Bool

        /// The run's text range, at least one code unit long.
        package var textRange: Range<Int>

        /// The x of the run's left edge.
        package var x: Float

        /// The run's width from its left edge to its right edge.
        package var advance: Float

        /// The indices of the run's glyphs in the line group, in visual order unless the run lies
        /// inside a formula piece.
        package var glyphIndices: Range<Int>

        /// The indices of the run's vertical offsets in the line group.
        ///
        /// The range is empty if the run has no vertical offsets.
        package var verticalOffsetIndices: Range<Int>
    }

    /// One glyph of a run.
    package struct Glyph: Equatable, Sendable {
        /// The glyph's identifier in the run's font.
        package var id: CGGlyph

        /// The start of the glyph's cluster, counted from the start of the run's text range.
        package var cluster: UInt16

        /// The x of the glyph's origin from the run's left edge.
        package var x: Float
    }

    /// A rectangle that draws a background or a line, such as an underline.
    package struct Rectangle: Equatable, Sendable {
        /// What a rectangle draws.
        package enum Kind: Equatable, Hashable, Sendable {
            /// A background, which draws before the glyphs, such as the background of inline code.
            case background

            /// An underline, which draws after the glyphs and breaks around their ink.
            case underline

            /// A strikethrough, which draws after the glyphs.
            case strikethrough

            /// A rule, which draws after the glyphs, such as the rule beside a quote or a fraction
            /// bar.
            case rule

            /// The box of an unchecked task list item, which draws in the style of the platform's
            /// task boxes and not in the rectangle's color role.
            case uncheckedTaskBox

            /// The box of a checked task list item, which draws in the style of the platform's
            /// task boxes and not in the rectangle's color role.
            case checkedTaskBox

            /// A kind that a newer minor version defines, which a renderer skips.
            ///
            /// Reading never gives a byte from 1 to 6 here, because those name the kinds above.
            case unknown(UInt8)

            init(_ byte: UInt8) {
                switch byte {
                case 1: self = .background
                case 2: self = .underline
                case 3: self = .strikethrough
                case 4: self = .rule
                case 5: self = .uncheckedTaskBox
                case 6: self = .checkedTaskBox
                default: self = .unknown(byte)
                }
            }
        }

        /// What the rectangle draws.
        package var kind: Kind

        /// The index of the rectangle's color role in the theme.
        package var colorRole: UInt16

        /// The rectangle in the paragraph's coordinates, with a width and height of at least 0.
        package var frame: CGRect
    }

    /// A straight line that a rectangle cannot draw, such as the diagonal line that cancels a term
    /// in a formula.
    ///
    /// The line is centered on the segment between its end points and ends square at each of
    /// them. A renderer draws strokes after every rectangle.
    package struct Stroke: Equatable, Sendable {
        /// The index of the stroke's color role in the theme.
        package var colorRole: UInt16

        /// Where the stroke starts, in the paragraph's coordinates.
        package var start: CGPoint

        /// Where the stroke ends, in the paragraph's coordinates.
        package var end: CGPoint

        /// The stroke's thickness, at least 0.
        package var thickness: CGFloat
    }

    /// An attachment, or the part of a formula that lies on one line, between two places where the
    /// line may break.
    ///
    /// An attachment is a box in which the host shows a picture or another view of its own. A
    /// display formula is one piece, which has a line of its own unless it follows other text, such
    /// as the marker of a list item. The piece's box, not its glyphs, gives its caret positions and
    /// hit area, and the runs of a formula and their glyphs may overlap and come in any order.
    package struct Piece: Equatable, Sendable {
        /// The identity of the formula, which is the offset of its opening delimiter in the reply's
        /// source, in UTF-16 code units, or the identity that the host gave the attachment.
        package var objectID: Int

        /// The text range of the attachment or of the whole formula, which every piece of the
        /// formula repeats.
        package var objectTextRange: Range<Int>

        /// The piece's text range, at least one code unit long, inside the object's and the line's.
        package var textRange: Range<Int>

        /// The left edge of the piece's box, at or left of its right edge.
        package var left: Float

        /// The right edge of the piece's box.
        package var right: Float

        /// The height of the piece's box above the line's baseline.
        package var height: Float

        /// The depth of the piece's box below the line's baseline, which can be negative but not
        /// below the negative of the height.
        package var depth: Float

        /// The indices of the piece's runs in the line group, inside its line's runs.
        package var runIndices: Range<Int>

        /// The indices of the piece's rectangles in the line group.
        package var rectangleIndices: Range<Int>

        /// The indices of the piece's strokes in the line group.
        package var strokeIndices: Range<Int>

        /// The bidi level, at most 126, which is even for left to right and odd for right to left.
        ///
        /// The content of a formula always runs from left to right.
        package var bidiLevel: UInt8

        /// Whether the piece is an attachment, which has no runs, rectangles or strokes and does
        /// not scroll.
        package var isAttachment: Bool

        /// Whether the piece is wider than its line and scrolls sideways in a view of its own,
        /// where a renderer draws its runs, rectangles and strokes.
        package var scrolls: Bool
    }

    /// The major version of the format that this reader reads.
    package static let majorVersion: UInt16 = 1

    /// The most lines that a line group holds.
    package static let maximumLineCount = 32

    /// The most glyphs that a line group holds.
    package static let maximumGlyphCount = 4096

    /// The highest bidi level that a run can resolve to.
    package static let maximumBidiLevel: UInt8 = 126

    private static let headerLength = 56
    private static let lineLength = 64
    private static let runLength = 32
    private static let glyphLength = 8
    private static let verticalOffsetLength = 4
    private static let rectangleLength = 20
    private static let strokeLength = 24
    private static let pieceLength = 64

    /// The line group's bytes.
    package let bytes: LineGroupBytes

    /// The minor version of the format that the line group was written with.
    ///
    /// It can be newer than the version that this reader knows.
    package let minorVersion: UInt16

    /// Whether the first line continues the last line of the previous line group.
    package let continuesFromPrevious: Bool

    /// Whether the last line continues into the next line group.
    package let continuesIntoNext: Bool

    /// A y at or above the top of every line's box and ink, every rectangle and every stroke.
    package let top: Float

    /// A y at or below the bottom of every line's box and ink, every rectangle and every stroke.
    package let bottom: Float

    /// The number of lines, at most ``maximumLineCount``.
    package let lineCount: Int

    /// The number of runs, at most ``glyphCount`` because every run holds at least one glyph.
    package let runCount: Int

    /// The number of glyphs, at most ``maximumGlyphCount``.
    package let glyphCount: Int

    /// The number of vertical offsets, one for each glyph of every run that has them.
    package let verticalOffsetCount: Int

    /// The number of rectangles, which can be 0.
    package let rectangleCount: Int

    /// The number of strokes, which can be 0.
    package let strokeCount: Int

    /// The number of pieces, which can be 0.
    package let pieceCount: Int

    private let linesStart: Int
    private let runsStart: Int
    private let glyphsStart: Int
    private let verticalOffsetsStart: Int
    private let rectanglesStart: Int
    private let strokesStart: Int
    private let piecesStart: Int

    /// Reads a copy of a line group's bytes after checking every rule of the format.
    ///
    /// - Parameter bytes: The line group's bytes.
    /// - Throws: The first check that the bytes fail, in the order that `docs/DisplayList.md`
    ///   gives.
    package init(bytes: [UInt8]) throws(LineGroupError) {
        try self.init(bytes: LineGroupBytes(bytes))
    }

    /// Reads a line group after checking every rule of the format.
    ///
    /// - Parameter bytes: The line group's bytes.
    /// - Throws: The first check that the bytes fail, in the order that `docs/DisplayList.md`
    ///   gives.
    package init(bytes: LineGroupBytes) throws(LineGroupError) {
        guard bytes.count >= Self.headerLength else {
            throw .short
        }
        guard bytes[0..<4].elementsEqual("RMDL".utf8) else {
            throw .magic
        }
        guard Self.uint16(in: bytes, at: 4) == Self.majorVersion else {
            throw .version
        }
        let headerLength = Int(Self.uint32(in: bytes, at: 8))
        guard headerLength >= Self.headerLength, headerLength.isMultiple(of: 4),
            headerLength <= bytes.count
        else {
            throw .headerLength
        }
        let counts = stride(from: 16, to: 44, by: 4).map { Int(Self.uint32(in: bytes, at: $0)) }
        let lengths = [
            Self.lineLength, Self.runLength, Self.glyphLength, Self.verticalOffsetLength,
            Self.rectangleLength, Self.strokeLength, Self.pieceLength,
        ]
        var starts = [headerLength]
        for (count, length) in zip(counts, lengths) {
            let (size, sizeOverflows) = count.multipliedReportingOverflow(by: length)
            let (end, endOverflows) = starts[starts.count - 1].addingReportingOverflow(size)
            guard !sizeOverflows, !endOverflows else {
                throw .length
            }
            starts.append(end)
        }
        guard Int(Self.uint32(in: bytes, at: 12)) == bytes.count, starts[7] == bytes.count else {
            throw .length
        }
        guard counts[0] <= Self.maximumLineCount, counts[2] <= Self.maximumGlyphCount else {
            throw .limit
        }
        self.bytes = bytes
        minorVersion = Self.uint16(in: bytes, at: 6)
        let flags = Self.uint32(in: bytes, at: 44)
        continuesFromPrevious = flags & 1 != 0
        continuesIntoNext = flags & 2 != 0
        top = Self.float(in: bytes, at: 48)
        bottom = Self.float(in: bytes, at: 52)
        lineCount = counts[0]
        runCount = counts[1]
        glyphCount = counts[2]
        verticalOffsetCount = counts[3]
        rectangleCount = counts[4]
        strokeCount = counts[5]
        pieceCount = counts[6]
        linesStart = starts[0]
        runsStart = starts[1]
        glyphsStart = starts[2]
        verticalOffsetsStart = starts[3]
        rectanglesStart = starts[4]
        strokesStart = starts[5]
        piecesStart = starts[6]
        try checkFloats()
        try checkLineRuns()
        try checkLinePieces()
        try checkLineText()
        try checkRunGlyphs()
        try checkRunVerticalOffsets()
        try checkRunText()
        try checkClusters()
        try checkPieceRuns()
        try checkPieceDecorations()
        try checkPieceText()
        try checkBounds()
    }

    /// The lines in order from the top.
    package var lines: some RandomAccessCollection<Line> {
        (0..<lineCount).lazy.map { line(at: $0) }
    }

    /// The rectangles in the order that the line group stores them.
    ///
    /// A renderer draws backgrounds before the glyphs and the other kinds after them, whatever
    /// their order here.
    package var rectangles: some RandomAccessCollection<Rectangle> {
        (0..<rectangleCount).lazy.map { rectangle(at: $0) }
    }

    /// The strokes in the order that a renderer draws them, after every rectangle.
    package var strokes: some RandomAccessCollection<Stroke> {
        (0..<strokeCount).lazy.map { stroke(at: $0) }
    }

    /// Returns a line.
    ///
    /// - Parameter index: The line's index, less than ``lineCount``.
    /// - Returns: The line at `index`, counted from the top.
    package func line(at index: Int) -> Line {
        let start = linesStart + index * Self.lineLength
        let textStart = Int(uint32(at: start + 28))
        let firstRun = Int(uint32(at: start + 36))
        let firstPiece = Int(uint32(at: start + 44))
        return Line(
            top: float(at: start),
            height: float(at: start + 4),
            baseline: float(at: start + 8),
            inkTop: float(at: start + 12),
            inkBottom: float(at: start + 16),
            clearInkTop: float(at: start + 56),
            clearInkBottom: float(at: start + 60),
            left: float(at: start + 20),
            right: float(at: start + 24),
            textRange: textStart..<(textStart + Int(uint32(at: start + 32))),
            runIndices: firstRun..<(firstRun + Int(uint32(at: start + 40))),
            pieceIndices: firstPiece..<(firstPiece + Int(uint32(at: start + 48))),
            writingDirection: bytes[start + 52] == 1 ? .rightToLeft : .leftToRight
        )
    }

    /// Returns a run.
    ///
    /// - Parameter index: The run's index, less than ``runCount``.
    /// - Returns: The run at `index`. A line's ``Line/runIndices`` give the indices of its runs.
    package func run(at index: Int) -> Run {
        let start = runsStart + index * Self.runLength
        let flags = bytes[start + 5]
        let hasVerticalOffsets = flags & 1 != 0
        let textStart = Int(uint32(at: start + 16))
        let firstGlyph = Int(uint32(at: start + 20))
        let glyphCount = Int(uint32(at: start + 24))
        let firstVerticalOffset = hasVerticalOffsets ? Int(uint32(at: start + 28)) : 0
        let verticalOffsetCount = hasVerticalOffsets ? glyphCount : 0
        return Run(
            fontInstance: uint16(at: start),
            textStyle: uint16(at: start + 2),
            bidiLevel: bytes[start + 4],
            hasVerticalOffsets: hasVerticalOffsets,
            hasColorGlyphs: flags & 2 != 0,
            hangs: flags & 4 != 0,
            textRange: textStart..<(textStart + Int(uint16(at: start + 6))),
            x: float(at: start + 8),
            advance: float(at: start + 12),
            glyphIndices: firstGlyph..<(firstGlyph + glyphCount),
            verticalOffsetIndices: firstVerticalOffset..<(firstVerticalOffset + verticalOffsetCount)
        )
    }

    /// Returns a glyph.
    ///
    /// - Parameter index: The glyph's index, less than ``glyphCount``.
    /// - Returns: The glyph at `index`. A run's ``Run/glyphIndices`` give the indices of its
    ///   glyphs.
    package func glyph(at index: Int) -> Glyph {
        let start = glyphsStart + index * Self.glyphLength
        return Glyph(id: uint16(at: start), cluster: uint16(at: start + 2), x: float(at: start + 4))
    }

    /// Returns whether a run has the same glyphs as a run of another line group, at the same
    /// distances from the run's left edge and from the baseline.
    func hasGlyphs(of run: Run, like other: Run, in group: LineGroup) -> Bool {
        glyphBytes(of: run).elementsEqual(group.glyphBytes(of: other))
            && verticalOffsetBytes(of: run).elementsEqual(group.verticalOffsetBytes(of: other))
    }

    private func glyphBytes(of run: Run) -> Slice<LineGroupBytes> {
        let start = glyphsStart + run.glyphIndices.lowerBound * Self.glyphLength
        return bytes[start..<start + run.glyphIndices.count * Self.glyphLength]
    }

    private func verticalOffsetBytes(of run: Run) -> Slice<LineGroupBytes> {
        let indices = run.verticalOffsetIndices
        let start = verticalOffsetsStart + indices.lowerBound * Self.verticalOffsetLength
        return bytes[start..<start + indices.count * Self.verticalOffsetLength]
    }

    /// Returns how far a glyph moves down from the baseline.
    ///
    /// - Parameter index: The vertical offset's index, less than ``verticalOffsetCount``.
    /// - Returns: The offset in points. A run's ``Run/verticalOffsetIndices`` give the indices of
    ///   its glyphs' offsets, in the order of its glyphs.
    package func verticalOffset(at index: Int) -> Float {
        float(at: verticalOffsetsStart + index * Self.verticalOffsetLength)
    }

    /// Returns a rectangle.
    ///
    /// - Parameter index: The rectangle's index, less than ``rectangleCount``.
    /// - Returns: The rectangle at `index`, in the order that the line group stores them.
    package func rectangle(at index: Int) -> Rectangle {
        let start = rectanglesStart + index * Self.rectangleLength
        return Rectangle(
            kind: Rectangle.Kind(bytes[start]),
            colorRole: uint16(at: start + 2),
            frame: CGRect(
                x: CGFloat(float(at: start + 4)),
                y: CGFloat(float(at: start + 8)),
                width: CGFloat(float(at: start + 12)),
                height: CGFloat(float(at: start + 16))
            )
        )
    }

    /// Returns a stroke.
    ///
    /// - Parameter index: The stroke's index, less than ``strokeCount``.
    /// - Returns: The stroke at `index`, in the order that the line group stores them.
    package func stroke(at index: Int) -> Stroke {
        let start = strokesStart + index * Self.strokeLength
        return Stroke(
            colorRole: uint16(at: start),
            start: CGPoint(x: CGFloat(float(at: start + 4)), y: CGFloat(float(at: start + 8))),
            end: CGPoint(x: CGFloat(float(at: start + 12)), y: CGFloat(float(at: start + 16))),
            thickness: CGFloat(float(at: start + 20))
        )
    }

    /// Returns a piece.
    ///
    /// - Parameter index: The piece's index, less than ``pieceCount``.
    /// - Returns: The piece at `index`. A line's ``Line/pieceIndices`` give the indices of
    ///   its pieces.
    package func piece(at index: Int) -> Piece {
        let start = piecesStart + index * Self.pieceLength
        let objectStart = Int(uint32(at: start + 4))
        let textStart = Int(uint32(at: start + 12))
        let firstRun = Int(uint32(at: start + 36))
        let firstRectangle = Int(uint32(at: start + 44))
        let firstStroke = Int(uint32(at: start + 52))
        let flags = bytes[start + 60]
        return Piece(
            objectID: Int(uint32(at: start)),
            objectTextRange: objectStart..<(objectStart + Int(uint32(at: start + 8))),
            textRange: textStart..<(textStart + Int(uint32(at: start + 16))),
            left: float(at: start + 20),
            right: float(at: start + 24),
            height: float(at: start + 28),
            depth: float(at: start + 32),
            runIndices: firstRun..<(firstRun + Int(uint32(at: start + 40))),
            rectangleIndices: firstRectangle..<(firstRectangle + Int(uint32(at: start + 48))),
            strokeIndices: firstStroke..<(firstStroke + Int(uint32(at: start + 56))),
            bidiLevel: bytes[start + 61],
            isAttachment: flags & 2 != 0,
            scrolls: flags & 1 != 0
        )
    }

    private func checkFloats() throws(LineGroupError) {
        var offsets = [48, 52]
        for line in 0..<lineCount {
            let start = linesStart + line * Self.lineLength
            offsets += (0..<7).map { start + $0 * 4 }
            offsets += [start + 56, start + 60]
        }
        for run in 0..<runCount {
            offsets += [8, 12].map { runsStart + run * Self.runLength + $0 }
        }
        offsets += (0..<glyphCount).map { glyphsStart + $0 * Self.glyphLength + 4 }
        offsets += (0..<verticalOffsetCount).map {
            verticalOffsetsStart + $0 * Self.verticalOffsetLength
        }
        for rectangle in 0..<rectangleCount {
            offsets += (1..<5).map { rectanglesStart + rectangle * Self.rectangleLength + $0 * 4 }
        }
        for stroke in 0..<strokeCount {
            offsets += (1..<6).map { strokesStart + stroke * Self.strokeLength + $0 * 4 }
        }
        for piece in 0..<pieceCount {
            offsets += (5..<9).map { piecesStart + piece * Self.pieceLength + $0 * 4 }
        }
        guard offsets.allSatisfy({ float(at: $0).isFinite }) else {
            throw .float
        }
    }

    private func checkLineRuns() throws(LineGroupError) {
        var next = 0
        for index in 0..<lineCount {
            let runs = rawRange(at: linesStart + index * Self.lineLength + 36)
            guard runs.first == next, let end = runs.end, end <= runCount else {
                throw .lineRuns
            }
            next = end
        }
        guard next == runCount else {
            throw .lineRuns
        }
    }

    private func checkLinePieces() throws(LineGroupError) {
        var next = 0
        for index in 0..<lineCount {
            let pieces = rawRange(at: linesStart + index * Self.lineLength + 44)
            guard pieces.first == next, let end = pieces.end, end <= pieceCount else {
                throw .linePieces
            }
            next = end
        }
        guard next == pieceCount else {
            throw .linePieces
        }
    }

    private func checkLineText() throws(LineGroupError) {
        var previousEnd: UInt64 = 0
        for index in 0..<lineCount {
            let start = linesStart + index * Self.lineLength
            let textStart = UInt64(uint32(at: start + 28))
            guard bytes[start + 52] <= 1, textStart >= previousEnd else {
                throw .lineText
            }
            previousEnd = textStart + UInt64(uint32(at: start + 32))
        }
    }

    private func checkRunGlyphs() throws(LineGroupError) {
        var next = 0
        for index in 0..<runCount {
            let glyphs = rawRange(at: runsStart + index * Self.runLength + 20)
            guard glyphs.count > 0, glyphs.first == next, let end = glyphs.end, end <= glyphCount
            else {
                throw .runGlyphs
            }
            next = end
        }
        guard next == glyphCount else {
            throw .runGlyphs
        }
    }

    private func checkRunVerticalOffsets() throws(LineGroupError) {
        var next = 0
        for index in 0..<runCount {
            let start = runsStart + index * Self.runLength
            guard bytes[start + 5] & 1 != 0 else {
                continue
            }
            let first = Int(uint32(at: start + 28))
            let (end, overflows) = first.addingReportingOverflow(Int(uint32(at: start + 24)))
            guard first == next, !overflows, end <= verticalOffsetCount else {
                throw .runOffsets
            }
            next = end
        }
        guard next == verticalOffsetCount else {
            throw .runOffsets
        }
    }

    private func checkRunText() throws(LineGroupError) {
        for line in lines {
            for index in line.runIndices {
                let run = run(at: index)
                guard !run.textRange.isEmpty, line.textRange.contains(run.textRange.lowerBound),
                    run.textRange.upperBound <= line.textRange.upperBound,
                    run.bidiLevel <= Self.maximumBidiLevel
                else {
                    throw .runText
                }
            }
        }
    }

    private func checkClusters() throws(LineGroupError) {
        for index in 0..<runCount {
            let run = run(at: index)
            guard run.glyphIndices.allSatisfy({ Int(glyph(at: $0).cluster) < run.textRange.count })
            else {
                throw .cluster
            }
        }
    }

    private func checkPieceRuns() throws(LineGroupError) {
        var previousEnd = 0
        for line in lines {
            for index in line.pieceIndices {
                let start = piecesStart + index * Self.pieceLength
                let runs = rawRange(at: start + 36)
                guard runs.first >= max(previousEnd, line.runIndices.lowerBound),
                    let end = runs.end, end <= line.runIndices.upperBound
                else {
                    throw .pieceRuns
                }
                previousEnd = end
            }
        }
    }

    private func checkPieceDecorations() throws(LineGroupError) {
        var rectanglesEnd = 0
        var strokesEnd = 0
        for index in 0..<pieceCount {
            let start = piecesStart + index * Self.pieceLength
            let rectangles = rawRange(at: start + 44)
            let strokes = rawRange(at: start + 52)
            guard rectangles.first >= rectanglesEnd, let rectangleEnd = rectangles.end,
                rectangleEnd <= rectangleCount, strokes.first >= strokesEnd,
                let strokeEnd = strokes.end, strokeEnd <= strokeCount
            else {
                throw .pieceDecorations
            }
            rectanglesEnd = rectangleEnd
            strokesEnd = strokeEnd
        }
    }

    private func checkPieceText() throws(LineGroupError) {
        for line in lines {
            for index in line.pieceIndices {
                let piece = piece(at: index)
                let text = piece.textRange
                let runsInside = piece.runIndices.allSatisfy { runIndex in
                    let runText = run(at: runIndex).textRange
                    return runText.lowerBound >= text.lowerBound
                        && runText.upperBound <= text.upperBound
                }
                guard !text.isEmpty, text.lowerBound >= piece.objectTextRange.lowerBound,
                    text.upperBound <= piece.objectTextRange.upperBound,
                    text.lowerBound >= line.textRange.lowerBound,
                    text.upperBound <= line.textRange.upperBound,
                    piece.bidiLevel <= Self.maximumBidiLevel, runsInside
                else {
                    throw .pieceText
                }
            }
        }
    }

    private func checkBounds() throws(LineGroupError) {
        for line in lines {
            let lineTop = min(line.top, line.inkTop)
            let lineBottom = max(line.top + line.height, line.inkBottom)
            guard line.height >= 0, line.inkTop <= line.clearInkTop,
                line.clearInkTop <= line.clearInkBottom, line.clearInkBottom <= line.inkBottom,
                lineTop >= top, lineBottom <= bottom
            else {
                throw .bounds
            }
        }
        for index in 0..<rectangleCount {
            let start = rectanglesStart + index * Self.rectangleLength
            let y = float(at: start + 8)
            let width = float(at: start + 12)
            let height = float(at: start + 16)
            guard width >= 0, height >= 0, y >= top, y + height <= bottom else {
                throw .bounds
            }
        }
        for index in 0..<strokeCount {
            let start = strokesStart + index * Self.strokeLength
            let startY = float(at: start + 8)
            let endY = float(at: start + 16)
            let thickness = float(at: start + 20)
            let half = thickness / 2
            guard thickness >= 0, min(startY, endY) - half >= top,
                max(startY, endY) + half <= bottom
            else {
                throw .bounds
            }
        }
        for line in lines {
            for index in line.pieceIndices {
                let piece = piece(at: index)
                let pieceTop = line.baseline - piece.height
                let pieceBottom = line.baseline + piece.depth
                let insideEdges = piece.left >= line.left && piece.right <= line.right
                guard piece.left <= piece.right, -piece.height <= piece.depth,
                    pieceTop >= line.clearInkTop,
                    pieceBottom <= line.clearInkBottom, piece.scrolls || insideEdges
                else {
                    throw .bounds
                }
            }
        }
    }

    private func rawRange(at offset: Int) -> (first: Int, count: Int, end: Int?) {
        let first = Int(uint32(at: offset))
        let count = Int(uint32(at: offset + 4))
        let (end, overflows) = first.addingReportingOverflow(count)
        return (first, count, overflows ? nil : end)
    }

    private func uint16(at offset: Int) -> UInt16 {
        Self.uint16(in: bytes, at: offset)
    }

    private func uint32(at offset: Int) -> UInt32 {
        Self.uint32(in: bytes, at: offset)
    }

    private func float(at offset: Int) -> Float {
        Self.float(in: bytes, at: offset)
    }

    private static func uint16(in bytes: LineGroupBytes, at offset: Int) -> UInt16 {
        UInt16(bytes[offset]) | UInt16(bytes[offset + 1]) << 8
    }

    private static func uint32(in bytes: LineGroupBytes, at offset: Int) -> UInt32 {
        (0..<4).reduce(0) { $0 | UInt32(bytes[offset + $1]) << (8 * $1) }
    }

    private static func float(in bytes: LineGroupBytes, at offset: Int) -> Float {
        Float(bitPattern: uint32(in: bytes, at: offset))
    }
}

/// The check of the display list format that a line group fails.
///
/// `docs/DisplayList.md` defines each check. A reader in any language reports the same check for
/// the same bytes.
package enum LineGroupError: Error, Equatable, Sendable {
    /// The bytes are fewer than 56.
    case short

    /// The first four bytes are not `RMDL`.
    case magic

    /// The major version is not 1.
    case version

    /// The header's length is less than 56, is not a multiple of 4, or is more than the bytes.
    case headerLength

    /// The line group's length differs from the number of bytes or from what the counts give.
    case length

    /// The line group holds more than 32 lines or more than 4,096 glyphs.
    case limit

    /// A float is not finite.
    case float

    /// A line's runs do not follow the previous line's runs, or the lines miss a run.
    case lineRuns

    /// A line's pieces do not follow the previous line's pieces, or the lines miss one.
    case linePieces

    /// A line's text starts before the previous line's ends, or its direction is unknown.
    case lineText

    /// A run has no glyph, its glyphs do not follow the previous run's, or the runs miss a glyph.
    case runGlyphs

    /// A run's vertical offsets do not follow the previous run's, or the runs miss one.
    case runOffsets

    /// A run's text range is empty or outside its line's, or its bidi level is above 126.
    case runText

    /// A glyph's cluster starts at or after the end of its run's text range.
    case cluster

    /// A piece's runs lie outside its line's runs or start before the end of the previous piece's
    /// runs.
    case pieceRuns

    /// A piece's rectangles or strokes lie outside their arrays or start before the end of the
    /// previous piece's.
    case pieceDecorations

    /// A piece's text range is empty or outside its object's or its line's, one of its runs has a
    /// text range outside the piece's, or its bidi level is above 126.
    case pieceText

    /// The header's top or bottom does not contain a line, a rectangle or a stroke, a size is
    /// negative, or a range of heights is inverted or reaches outside the one that holds it.
    ///
    /// The ink that the lines around stay clear of lies inside a line's ink, and the boxes of the
    /// line's pieces lie inside the ink that the lines around stay clear of. A piece's box also lies
    /// inside the line's content edges when the piece does not scroll.
    case bounds

    /// The check's name in `docs/DisplayList.md`, such as `header-length`.
    package var name: String {
        switch self {
        case .short: "short"
        case .magic: "magic"
        case .version: "version"
        case .headerLength: "header-length"
        case .length: "length"
        case .limit: "limit"
        case .float: "float"
        case .lineRuns: "line-runs"
        case .linePieces: "line-pieces"
        case .lineText: "line-text"
        case .runGlyphs: "run-glyphs"
        case .runOffsets: "run-offsets"
        case .runText: "run-text"
        case .cluster: "cluster"
        case .pieceRuns: "piece-runs"
        case .pieceDecorations: "piece-decorations"
        case .pieceText: "piece-text"
        case .bounds: "bounds"
        }
    }
}
