import UIKit

/// A part of a layer that fades in while the rest of the layer shows.
struct FadeArea: Equatable {
    /// The part, which can reach past the layer.
    var frame: CGRect

    /// The time at which the part starts to fade in.
    var start: CFTimeInterval

    /// Returns the areas of the text in a unit that fades in.
    ///
    /// The area of a word is as tall as its line. If all of a line's text is new, the areas at the
    /// ends of the line reach to the sides, so that the rule of a quote, a thematic break or the
    /// box of a task fades in with the text beside it.
    ///
    /// - Parameters:
    ///   - ranges: The parts of the text that fade in, in order, with their starts.
    ///   - layout: The unit's layout.
    /// - Returns: The areas in the coordinates of the unit.
    @MainActor
    static func areas(
        of ranges: [(range: Range<Int>, start: CFTimeInterval)],
        in layout: any UnitLayout
    ) -> [FadeArea] {
        guard let first = ranges.first, let last = ranges.last else {
            return []
        }
        if first.start == last.start, first.range.lowerBound == 0 {
            return [FadeArea(frame: .infinite, start: first.start)]
        }
        if layout is TableRowLayout {
            return zip(ranges, layout.frames(of: ranges.map(\.range))).flatMap { piece, frames in
                frames.map { FadeArea(frame: $0, start: piece.start) }
            }
        }
        var areas: [FadeArea] = []
        for line in layout.lines.indices {
            let start = layout.start(ofLine: line)
            let end = line + 1 < layout.lines.count ? layout.start(ofLine: line + 1) : .max
            let onLine = ranges.filter { $0.range.lowerBound < end && $0.range.upperBound > start }
            guard let first = onLine.first else {
                continue
            }
            let heights = layout.heights(ofLine: line)
            let extents = layout.extents(
                of: onLine.map { $0.range.clamped(to: start..<end) },
                onLine: line
            )
            var inLine = zip(onLine, extents).flatMap { piece, extents in
                extents.map { extent in
                    FadeArea(
                        frame: CGRect(
                            x: extent.lowerBound,
                            y: heights.lowerBound,
                            width: extent.upperBound - extent.lowerBound,
                            height: heights.upperBound - heights.lowerBound
                        ),
                        start: piece.start
                    )
                }
            }
            .sorted { $0.frame.minX < $1.frame.minX }
            if first.range.lowerBound <= start {
                if inLine.isEmpty {
                    inLine = [
                        FadeArea(
                            frame: CGRect(
                                x: 0,
                                y: heights.lowerBound,
                                width: 0,
                                height: heights.upperBound - heights.lowerBound
                            ),
                            start: first.start
                        )
                    ]
                }
                inLine[0].extend(to: -reach)
                inLine[inLine.count - 1].extend(to: reach)
            }
            areas += inLine
        }
        return areas
    }

    /// How far in points an area reaches past the text to cover all that a line draws.
    private static let reach: CGFloat = 100_000

    private mutating func extend(to x: CGFloat) {
        frame = frame.union(CGRect(x: x, y: frame.minY, width: 0, height: frame.height))
    }
}

extension CALayer {
    private static let fadeKey = "fadeIn"

    /// Fades the layer in, or shows it at once.
    ///
    /// Core Animation runs the fade, so nothing draws again and the main thread does nothing
    /// meanwhile. The layer itself is opaque from the start. It therefore shows all of its content
    /// if the system removes the animation, as it does when the app goes to the background.
    ///
    /// - Parameter start: The time at which the fade starts, or `nil` to show the layer at once.
    func fadeIn(from start: CFTimeInterval?) {
        guard let start else {
            removeAnimation(forKey: Self.fadeKey)
            return
        }
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0
        fade.toValue = 1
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
        let mask = mask as? FadeMask ?? FadeMask()
        mask.frame = bounds
        mask.setAreas(areas)
        self.mask = mask
    }
}

/// A mask with areas that fade in one after another, which is opaque everywhere else.
private final class FadeMask: CALayer {
    private var fadingParts: [(area: FadeArea, layer: CALayer)] = []
    private var opaqueParts: [CALayer] = []
    private static let opaque = CGColor(gray: 0, alpha: 1)

    /// Sets the areas that fade in.
    ///
    /// An area that fades already keeps its layer and its running animation, so an update costs
    /// only what it adds.
    ///
    /// - Parameter areas: Areas inside the bounds of the mask.
    func setAreas(_ areas: [FadeArea]) {
        var previous = fadingParts
        fadingParts = areas.map { area in
            if let index = previous.firstIndex(where: { $0.area == area }) {
                return previous.remove(at: index)
            }
            let part = makePart()
            part.frame = area.frame
            part.fadeIn(from: area.start)
            return (area, part)
        }
        for part in previous {
            part.layer.removeFromSuperlayer()
        }
        let frames = opaqueFrames(around: areas.map(\.frame))
        while opaqueParts.count > frames.count {
            opaqueParts.removeLast().removeFromSuperlayer()
        }
        while opaqueParts.count < frames.count {
            opaqueParts.append(makePart())
        }
        for (part, frame) in zip(opaqueParts, frames) where part.frame != frame {
            part.frame = frame
        }
    }

    private func makePart() -> CALayer {
        let part = CALayer()
        part.backgroundColor = Self.opaque
        addSublayer(part)
        return part
    }

    /// Returns rectangles that cover the bounds except for some frames.
    private func opaqueFrames(around frames: [CGRect]) -> [CGRect] {
        let edges = Set(frames.flatMap { [$0.minY, $0.maxY] } + [bounds.minY, bounds.maxY]).sorted()
        return zip(edges, edges.dropFirst()).flatMap { top, bottom in
            var left = bounds.minX
            var opaque: [CGRect] = []
            let covered = frames.filter { $0.minY <= top && $0.maxY >= bottom }
                .sorted { $0.minX < $1.minX }
            for frame in covered + [CGRect(x: bounds.maxX, y: top, width: 0, height: 0)] {
                if frame.minX > left {
                    opaque.append(
                        CGRect(x: left, y: top, width: frame.minX - left, height: bottom - top)
                    )
                }
                left = max(left, frame.maxX)
            }
            return opaque
        }
    }
}
