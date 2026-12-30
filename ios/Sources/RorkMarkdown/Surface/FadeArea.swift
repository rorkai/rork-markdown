import UIKit

/// A part of a layer that fades in while the rest of the layer shows.
struct FadeArea: Equatable {
    /// The part, which can reach past the layer.
    var frame: CGRect

    /// The time at which the part starts to fade in.
    var start: CFTimeInterval

    /// Returns rectangles that cover a box except for some frames.
    ///
    /// The rectangles lie between the tops and bottoms of the frames. The search goes down through
    /// these edges once, so its time grows with the number of frames as long as only a few of them
    /// lie side by side.
    static func frames(of box: CGRect, around frames: [CGRect]) -> [CGRect] {
        let edges = Set(frames.flatMap { [$0.minY, $0.maxY] } + [box.minY, box.maxY]).sorted()
        let frames = frames.sorted { $0.minY < $1.minY }
        var next = 0
        var covered: [CGRect] = []
        var rest: [CGRect] = []
        for (top, bottom) in zip(edges, edges.dropFirst()) {
            covered.removeAll { $0.maxY <= top }
            while next < frames.count, frames[next].minY <= top {
                if frames[next].maxY > top {
                    covered.append(frames[next])
                }
                next += 1
            }
            var left = box.minX
            for frame in covered.sorted(by: { $0.minX < $1.minX }) {
                if frame.minX > left {
                    rest.append(
                        CGRect(x: left, y: top, width: frame.minX - left, height: bottom - top)
                    )
                }
                left = max(left, frame.maxX)
            }
            if box.maxX > left {
                rest.append(CGRect(x: left, y: top, width: box.maxX - left, height: bottom - top))
            }
        }
        return rest
    }
}

/// The parts of a layer that fade in.
struct FadingAreas: Equatable {
    /// The parts, which do not overlap.
    var areas: [FadeArea] = []

    /// The time at which everything outside the parts starts to fade in, or `nil` when it shows.
    var rest: CFTimeInterval?

    /// Whether the whole layer shows.
    var isEmpty: Bool {
        areas.isEmpty && rest == nil
    }

    /// The time at which the last part starts to fade in, or `nil` when the whole layer shows.
    var lastStart: CFTimeInterval? {
        (areas.map(\.start) + [rest].compactMap(\.self)).max()
    }

    /// Returns the parts in the coordinates of a layer whose origin lies at a point of these.
    func offsetBy(dx: CGFloat, dy: CGFloat) -> FadingAreas {
        FadingAreas(
            areas: areas.map {
                FadeArea(frame: $0.frame.offsetBy(dx: dx, dy: dy), start: $0.start)
            },
            rest: rest
        )
    }
}

extension CALayer {
    private static let fadeKey = "markdownContentTransition"

    /// Fades the layer in, or shows it at once.
    ///
    /// Core Animation runs the fade, so nothing draws again and the main thread does nothing
    /// meanwhile. The layer itself keeps its opacity, and the fade ends there. The layer therefore
    /// shows its content if the system removes the animation, as it does when the app goes to the
    /// background. A fade that runs already goes on.
    ///
    /// - Parameter start: The time at which the fade starts, or `nil` to show the layer at once.
    func fadeIn(from start: CFTimeInterval?) {
        guard let start else {
            removeAnimation(forKey: Self.fadeKey)
            return
        }
        let begin = convertTime(start, from: nil)
        guard animation(forKey: Self.fadeKey)?.beginTime != begin else {
            return
        }
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0
        fade.beginTime = begin
        fade.duration = CoreFades.duration
        fade.fillMode = .backwards
        fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
        fade.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 60, preferred: 60)
        add(fade, forKey: Self.fadeKey)
    }

    /// Fades some areas of the layer in, and the rest of it on its own.
    ///
    /// - Parameters:
    ///   - fading: The areas in the coordinates of the layer, or none to show all of the layer.
    ///   - scale: The number of pixels in a point.
    func fadeIn(_ fading: FadingAreas, scale: CGFloat) {
        CATransaction.begin()
        defer { CATransaction.commit() }
        CATransaction.setDisableActions(true)
        let bounds = bounds
        let areas = fading.areas.compactMap { area -> FadeArea? in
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
            fadeIn(from: fading.rest)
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
        mask.setAreas(areas, rest: fading.rest)
        self.mask = mask
    }
}

/// A mask with areas that fade in one after another, around which it is opaque or fades in too.
private final class FadeMask: CALayer {
    /// The layers that draw the mask, by the time at which they start to fade in.
    ///
    /// Those of areas that show already have no start.
    private var parts: [CFTimeInterval?: [CALayer]] = [:]

    private static let opaque = CGColor(gray: 0, alpha: 1)

    /// Sets the areas that fade in.
    ///
    /// The mask uses its layers again for areas with the same start, so their animations go on.
    ///
    /// - Parameters:
    ///   - areas: Areas inside the bounds of the mask.
    ///   - rest: The time at which everything around them starts to fade in, or `nil` when it shows.
    func setAreas(_ areas: [FadeArea], rest: CFTimeInterval?) {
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
            setPart(frame, start: rest)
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
