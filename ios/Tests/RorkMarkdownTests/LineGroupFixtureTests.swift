import Foundation
import RorkMarkdown
import Testing
import UIKit

@Test("Every display list fixture reads to the transcript that the Rust reader wrote")
func lineGroupFixturesMatchTheirTranscripts() throws {
    let directory = URL(filePath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .appending(path: "fixtures/display-lists", directoryHint: .isDirectory)
    let manager = FileManager.default
    let cases = try manager.contentsOfDirectory(atPath: directory.path(percentEncoded: false))
        .filter {
            manager.fileExists(
                atPath: directory.appending(path: "\($0)/expected.txt").path(percentEncoded: false)
            )
        }
        .sorted()
    #expect(!cases.isEmpty, "\(directory.path(percentEncoded: false)) holds no fixture case")
    for name in cases {
        let folder = directory.appending(path: name, directoryHint: .isDirectory)
        let files = try manager.contentsOfDirectory(atPath: folder.path(percentEncoded: false))
            .filter { $0.hasSuffix(".bin") }
            .sorted { (Int($0.dropLast(4)) ?? 0) < (Int($1.dropLast(4)) ?? 0) }
        var transcript = ""
        for file in files {
            let bytes = try [UInt8](Data(contentsOf: folder.appending(path: file)))
            transcript += "> \(file)\n"
            do {
                transcript += describe(try LineGroup(checking: bytes))
            } catch {
                transcript += "rejected \(error.name)\n"
            }
        }
        let expected = try Data(contentsOf: folder.appending(path: "expected.txt"))
        #expect(Data(transcript.utf8) == expected, "fixture case \(name)")
    }
}

private func describe(_ group: LineGroup) -> String {
    var text =
        "group version=\(LineGroup.majorVersion).\(group.minorVersion) lines=\(group.lineCount)"
        + " runs=\(group.runCount) glyphs=\(group.glyphCount) offsets=\(group.verticalOffsetCount)"
        + " rectangles=\(group.rectangleCount) strokes=\(group.strokeCount)"
        + " pieces=\(group.inlineBoxCount) top=\(decimal(group.top)) bottom=\(decimal(group.bottom))"
    if group.continuesFromPrevious {
        text += " continues-from-previous"
    }
    if group.continuesIntoNext {
        text += " continues-into-next"
    }
    text += "\n"
    for line in group.lines {
        text +=
            "line top=\(decimal(line.top)) height=\(decimal(line.height))"
            + " baseline=\(decimal(line.baseline))"
            + " ink=\(decimal(line.inkTop))..\(decimal(line.inkBottom))"
            + " edges=\(decimal(line.left))..\(decimal(line.right))"
            + " text=\(line.textRange.lowerBound)..\(line.textRange.upperBound)"
            + " direction=\(line.writingDirection == .rightToLeft ? "rtl" : "ltr")"
        if (line.clearInkTop, line.clearInkBottom) != (line.inkTop, line.inkBottom) {
            text += " clear-ink=\(decimal(line.clearInkTop))..\(decimal(line.clearInkBottom))"
        }
        text += "\n"
        for index in line.runIndices {
            let run = group.run(at: index)
            text +=
                "  run font=\(run.fontInstance) style=\(run.textStyle) level=\(run.bidiLevel)"
                + " text=\(run.textRange.lowerBound)..\(run.textRange.upperBound)"
                + " x=\(decimal(run.x)) advance=\(decimal(run.advance))"
                + (run.hasColorGlyphs ? " color" : "") + (run.hangs ? " hangs" : "") + "\n"
            var offsets = run.verticalOffsetIndices.makeIterator()
            for glyphIndex in run.glyphIndices {
                let glyph = group.glyph(at: glyphIndex)
                text += "    glyph \(glyph.id) cluster=\(glyph.cluster) x=\(decimal(glyph.x))"
                if let offset = offsets.next() {
                    text += " y=\(decimal(group.verticalOffset(at: offset)))"
                }
                text += "\n"
            }
        }
        for index in line.inlineBoxIndices {
            let inlineBox = group.inlineBox(at: index)
            text +=
                "  piece object=\(inlineBox.objectID)"
                + " object-text=\(inlineBox.objectTextRange.lowerBound)..\(inlineBox.objectTextRange.upperBound)"
                + " text=\(inlineBox.textRange.lowerBound)..\(inlineBox.textRange.upperBound)"
                + " level=\(inlineBox.bidiLevel)"
                + " edges=\(decimal(inlineBox.left))..\(decimal(inlineBox.right))"
                + " height=\(decimal(inlineBox.height)) depth=\(decimal(inlineBox.depth))"
                + " runs=\(inlineBox.runIndices.lowerBound)..\(inlineBox.runIndices.upperBound)"
                + " rectangles=\(inlineBox.rectangleIndices.lowerBound)..\(inlineBox.rectangleIndices.upperBound)"
                + " strokes=\(inlineBox.strokeIndices.lowerBound)..\(inlineBox.strokeIndices.upperBound)"
                + (inlineBox.scrolls ? " scrolls" : "")
                + (inlineBox.isAttachment ? " attachment" : "")
                + "\n"
        }
    }
    for rectangle in group.rectangles {
        let kind =
            switch rectangle.kind {
            case .background: "background"
            case .underline: "underline"
            case .strikethrough: "strikethrough"
            case .rule: "rule"
            case .uncheckedTaskBox: "unchecked-task-box"
            case .checkedTaskBox: "checked-task-box"
            case .unknown(let byte): "unknown-\(byte)"
            }
        let frame = rectangle.frame
        text +=
            "rectangle \(kind) color=\(rectangle.colorRole) x=\(decimal(Float(frame.origin.x)))"
            + " y=\(decimal(Float(frame.origin.y))) width=\(decimal(Float(frame.size.width)))"
            + " height=\(decimal(Float(frame.size.height)))\n"
    }
    for stroke in group.strokes {
        text +=
            "stroke color=\(stroke.colorRole)"
            + " start=\(decimal(Float(stroke.start.x))),\(decimal(Float(stroke.start.y)))"
            + " end=\(decimal(Float(stroke.end.x))),\(decimal(Float(stroke.end.y)))"
            + " thickness=\(decimal(Float(stroke.thickness)))\n"
    }
    return text
}

/// Writes a float as the transcript in `docs/DisplayList.md` requires.
///
/// The result has the fewest significant digits that read back as the same float, with no exponent
/// and no trailing `.0`. Swift's `description` gives such digits and picks the closer decimal when
/// two with that many digits read back. On an exact tie it picks the one with an even last digit, where the
/// format picks the one further from 0, so the float 16.0703125 is written `16.070313`.
private func decimal(_ value: Float) -> String {
    let shortest = DecimalDigits(value.magnitude.description)
    let exact = DecimalDigits(String(format: "%.120e", Double(value.magnitude)))
    let isTie = exact.point == shortest.point && exact.digits == shortest.digits + [5]
    let chosen = isTie ? shortest.incremented() : shortest
    return (value.sign == .minus ? "-" : "") + chosen.text
}

/// A decimal as its significant digits and the position of its point among them.
///
/// The digits have no leading or trailing zeros. A point of 0 sits before the first digit, and a
/// negative point adds zeros after it, so the digits 5 with a point of -1 are 0.05.
private struct DecimalDigits {
    var digits: [Int]
    var point: Int

    /// Reads a decimal such as `16.070312`, `1e-05` or `1.6070312500e+01`.
    init(_ text: String) {
        let parts = text.split(separator: "e", maxSplits: 1)
        let mantissa = parts[0]
        let exponent = parts.count == 2 ? Int(parts[1]) ?? 0 : 0
        let integerLength = mantissa.prefix { $0 != "." }.count
        var digits = mantissa.compactMap(\.wholeNumberValue)
        var point = integerLength + exponent
        while digits.first == 0 {
            digits.removeFirst()
            point -= 1
        }
        while digits.last == 0 {
            digits.removeLast()
        }
        self.digits = digits
        self.point = digits.isEmpty ? 0 : point
    }

    /// Returns the decimal with one added to its last digit.
    func incremented() -> DecimalDigits {
        var result = self
        var index = result.digits.count - 1
        while index >= 0, result.digits[index] == 9 {
            result.digits[index] = 0
            index -= 1
        }
        if index < 0 {
            result.digits.insert(1, at: 0)
            result.point += 1
        } else {
            result.digits[index] += 1
        }
        while result.digits.last == 0 {
            result.digits.removeLast()
        }
        return result
    }

    /// The decimal without an exponent or a trailing `.0`, such as `0`, `0.05` or `120`.
    var text: String {
        let all = digits.map(String.init).joined()
        if digits.isEmpty {
            return "0"
        }
        if point <= 0 {
            return "0." + String(repeating: "0", count: -point) + all
        }
        if point >= digits.count {
            return all + String(repeating: "0", count: point - digits.count)
        }
        return String(all.prefix(point)) + "." + String(all.dropFirst(point))
    }
}
