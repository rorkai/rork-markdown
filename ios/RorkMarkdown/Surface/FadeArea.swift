import UIKit

/// A part of a layer that fades in while the rest of the layer shows.
struct FadeArea: Equatable {
    /// The part, which can reach past the layer.
    var frame: CGRect

    /// The time at which the part starts to fade in.
    var start: CFTimeInterval

    /// Returns the areas of a unit that fade in.
    ///
    /// The area of a word is as tall as its line. If all of a line's text is new, the areas at the
    /// ends of the line reach to the sides, so that the rule of a quote, a thematic break or the
    /// box of a task fades in with the text beside it.
    ///
    /// - Parameters:
    ///   - ranges: The parts of the text that fade in, in order, with their starts.
    ///   - unitStart: The time at which everything else in the unit starts to fade in, or `nil` when
    ///     it shows already.
    ///   - layout: The unit's layout.
    /// - Returns: The areas in the coordinates of the unit.
    @MainActor
    static func areas(
        of ranges: [(range: Range<Int>, start: CFTimeInterval)],
        unitStart: CFTimeInterval?,
        in layout: any UnitLayout
    ) -> [FadeArea] {
        let ranges = ranges.filter { $0.start != unitStart }
        var areas: [FadeArea] = []
        if layout is TableRowLayout {
            for (piece, frames) in zip(ranges, layout.frames(of: ranges.map(\.range))) {
                areas += frames.map { FadeArea(frame: $0, start: piece.start) }
            }
        } else {
            for line in layout.lines.indices {
                let start = layout.start(ofLine: line)
                let end = line + 1 < layout.lines.count ? layout.start(ofLine: line + 1) : .max
                let onLine = ranges.filter {
                    $0.range.lowerBound < end && $0.range.upperBound > start
                }
                guard !onLine.isEmpty else {
                    continue
                }
                append(onLine, onLine: line, from: start..<end, of: layout, to: &areas)
            }
        }
        if let unitStart {
            areas += frames(of: everywhere, around: areas.map(\.frame)).map {
                FadeArea(frame: $0, start: unitStart)
            }
        }
        return areas
    }

    /// Adds the areas of the text on one line.
    @MainActor
    private static func append(
        _ ranges: [(range: Range<Int>, start: CFTimeInterval)],
        onLine line: Int,
        from text: Range<Int>,
        of layout: any UnitLayout,
        to areas: inout [FadeArea]
    ) {
        let heights = layout.heights(ofLine: line)
        func area(_ extent: ClosedRange<CGFloat>, start: CFTimeInterval) -> FadeArea {
            FadeArea(
                frame: CGRect(
                    x: extent.lowerBound,
                    y: heights.lowerBound,
                    width: extent.upperBound - extent.lowerBound,
                    height: heights.upperBound - heights.lowerBound
                ),
                start: start
            )
        }
        let extents = layout.extents(of: ranges.map { $0.range.clamped(to: text) }, onLine: line)
        var pieces: [(extent: ClosedRange<CGFloat>, start: CFTimeInterval)] = []
        for piece in zip(ranges, extents).flatMap({ range, extents in
            extents.map { (extent: $0, start: range.start) }
        }).sorted(by: { $0.extent.lowerBound < $1.extent.lowerBound }) {
            if let last = pieces.last, last.start == piece.start,
                piece.extent.lowerBound <= last.extent.upperBound + touchingDistance
            {
                let right = max(last.extent.upperBound, piece.extent.upperBound)
                pieces[pieces.count - 1].extent = last.extent.lowerBound...right
            } else {
                pieces.append(piece)
            }
        }
        guard ranges[0].range.lowerBound <= text.lowerBound else {
            areas += pieces.map { area($0.extent, start: $0.start) }
            return
        }
        guard pieces.count > 1 else {
            let whole = area(everywhere.minX...everywhere.maxX, start: ranges[0].start)
            if let last = areas.last, last.start == whole.start,
                last.frame.width == whole.frame.width
            {
                areas[areas.count - 1].frame = last.frame.union(whole.frame)
            } else {
                areas.append(whole)
            }
            return
        }
        let last = pieces.count - 1
        pieces[0].extent = everywhere.minX...pieces[0].extent.upperBound
        pieces[last].extent = pieces[last].extent.lowerBound...everywhere.maxX
        areas += pieces.map { area($0.extent, start: $0.start) }
    }

    /// Returns rectangles that cover a box except for some frames.
    static func frames(of box: CGRect, around frames: [CGRect]) -> [CGRect] {
        let edges = Set(frames.flatMap { [$0.minY, $0.maxY] } + [box.minY, box.maxY]).sorted()
        return zip(edges, edges.dropFirst()).flatMap { top, bottom in
            var left = box.minX
            var rest: [CGRect] = []
            let covered = frames.filter { $0.minY <= top && $0.maxY >= bottom }
                .sorted { $0.minX < $1.minX }
            for frame in covered + [CGRect(x: box.maxX, y: top, width: 0, height: 0)] {
                if frame.minX > left {
                    rest.append(
                        CGRect(x: left, y: top, width: frame.minX - left, height: bottom - top)
                    )
                }
                left = max(left, frame.maxX)
            }
            return rest
        }
    }

    /// A box around everything that a unit can draw, in the coordinates of the unit.
    private static let everywhere = CGRect(
        x: -100_000,
        y: -100_000,
        width: 200_000,
        height: 200_000
    )

    /// The largest gap in points between two characters that still count as next to each other.
    private static let touchingDistance: CGFloat = 0.5
}

extension CALayer {
    private static let fadeKey = "markdownContentTransition"

    /// Fades the layer in, or shows it at once.
    ///
    /// Core Animation runs the fade, so nothing draws again and the main thread does nothing
    /// meanwhile. The layer itself keeps its opacity, and the fade ends there. The layer therefore
    /// shows its content if the system removes the animation, as it does when the app goes to the
    /// background.
    ///
    /// - Parameter start: The time at which the fade starts, or `nil` to show the layer at once.
    func fadeIn(from start: CFTimeInterval?) {
        guard let start else {
            removeAnimation(forKey: Self.fadeKey)
            return
        }
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0
        fade.beginTime = convertTime(start, from: nil)
        fade.duration = FadeSchedule.duration
        fade.fillMode = .backwards
        fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
        fade.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 60, preferred: 60)
        add(fade, forKey: Self.fadeKey)
    }

    /// Fades some areas of the layer in, while the rest of it shows.
    ///
    /// - Parameters:
    ///   - areas: The areas in the coordinates of the layer, or none to show all of the layer.
    ///   - scale: The number of pixels in a point.
    func fadeIn(_ areas: [FadeArea], scale: CGFloat) {
        CATransaction.begin()
        defer { CATransaction.commit() }
        CATransaction.setDisableActions(true)
        let bounds = bounds
        let areas = areas.compactMap { area -> FadeArea? in
            let frame = area.frame.intersection(bounds)
            guard !frame.isNull else {
                return nil
            }
            let left = (frame.minX * scale).rounded() / scale
            let top = (frame.minY * scale).rounded() / scale
            let right = (frame.maxX * scale).rounded() / scale
            let bottom = (frame.maxY * scale).rounded() / scale
            guard right > left, bottom > top else {
                return nil
            }
            return FadeArea(
                frame: CGRect(x: left, y: top, width: right - left, height: bottom - top),
                start: area.start
            )
        }
        guard !areas.isEmpty else {
            mask = nil
            fadeIn(from: nil)
            return
        }
        if areas.count == 1, areas[0].frame.contains(bounds) {
            mask = nil
            fadeIn(from: areas[0].start)
            return
        }
        fadeIn(from: nil)
        let mask = mask as? FadeMask ?? FadeMask()
        mask.frame = bounds
        mask.setAreas(areas)
        self.mask = mask
    }
}

/// A mask with areas that fade in one after another, which is opaque everywhere else.
private final class FadeMask: CALayer {
    /// The layers that draw the mask, by the time at which they start to fade in.
    ///
    /// The opaque ones have no start.
    private var parts: [CFTimeInterval?: [CALayer]] = [:]

    private static let opaque = CGColor(gray: 0, alpha: 1)

    /// Sets the areas that fade in.
    ///
    /// The layers of a start that fades already stay with their running animations, so an update
    /// costs only what it adds.
    ///
    /// - Parameter areas: Areas inside the bounds of the mask.
    func setAreas(_ areas: [FadeArea]) {
        var unused = parts.mapValues { $0[...] }
        parts = [:]
        func setPart(_ frame: CGRect, start: CFTimeInterval?) {
            let part = unused[start]?.popFirst() ?? makePart(start: start)
            if part.frame != frame {
                part.frame = frame
            }
            parts[start, default: []].append(part)
        }
        for area in areas {
            setPart(area.frame, start: area.start)
        }
        for frame in FadeArea.frames(of: bounds, around: areas.map(\.frame)) {
            setPart(frame, start: nil)
        }
        for part in unused.values.joined() {
            part.removeFromSuperlayer()
        }
    }

    private func makePart(start: CFTimeInterval?) -> CALayer {
        let part = CALayer()
        part.backgroundColor = Self.opaque
        addSublayer(part)
        part.fadeIn(from: start)
        return part
    }
}
