import UIKit

/// A layer that draws the border of a block's background when the border lies on some edges only.
///
/// The `borderWidth` of a `CALayer` draws a line along every edge. This layer fills its superlayer
/// and draws the lines above the other sublayers, where the border of a `CALayer` lies too. One path
/// holds all of its lines, so a color with some transparency doesn't get darker where two lines meet.
final class EdgeBorderLayer: CAShapeLayer {
    private var background: BlockBackground?

    /// Creates a layer for the border of a background, or returns `nil` if the background has no
    /// border or has one on every edge.
    convenience init?(of background: BlockBackground?) {
        guard let background, background.borderWidth > 0, !background.hasBorderOnEveryEdge else {
            return nil
        }
        self.init()
        self.background = background
        zPosition = 1
    }

    /// Places the lines along the edges of the layer's bounds.
    override func layoutSublayers() {
        super.layoutSublayers()
        guard let background else {
            return
        }
        let lines = CGMutablePath()
        let edges: [(UIRectEdge, CGRectEdge)] = [
            (.top, .minYEdge), (.left, .minXEdge), (.bottom, .maxYEdge), (.right, .maxXEdge),
        ]
        for (edge, side) in edges where background.borderEdges.contains(edge) {
            lines.addRect(bounds.divided(atDistance: background.borderWidth, from: side).slice)
        }
        path = lines
    }

    /// Returns no action for any change, so the lines follow their block without animating.
    override func action(forKey event: String) -> (any CAAction)? {
        nil
    }
}
