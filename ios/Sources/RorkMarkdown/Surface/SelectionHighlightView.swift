import UIKit

/// The highlight of a selection, with one layer for each color.
///
/// UIKit draws its own highlight in one color, and it copies each rectangle several times, which costs
/// more than finding it (iOS 27.2 simulator, 2026-12-29). So UIKit gets only the two ends, where it
/// puts the handles, and this view draws the rest. UIKit takes a highlight view of an app in place of
/// its own, but then it shows no menu after a selection.
final class SelectionHighlightView: UIView {
    /// The layers with the colors that they have, where `nil` stands for ``color``.
    private var layers: [(color: UIColor?, layer: CAShapeLayer)] = []

    /// The rectangles in the coordinates of the view around this one, with their colors.
    private(set) var parts: [(rect: CGRect, color: UIColor?)] = []

    /// The color of the parts without one of their own, with its transparency.
    var color: UIColor? {
        didSet {
            if color != oldValue {
                updateColors()
            }
        }
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        registerForTraitChanges(UITraitCollection.systemTraitsAffectingColorAppearance) {
            (view: Self, _: UITraitCollection) in
            view.updateColors()
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("SelectionHighlightView is created in code only.")
    }

    /// Draws rectangles in place of the earlier ones.
    func show(_ parts: [(rect: CGRect, color: UIColor?)]) {
        guard !parts.elementsEqual(self.parts, by: ==) else {
            return
        }
        self.parts = parts
        var paths: [(color: UIColor?, path: CGMutablePath)] = []
        for part in parts where !part.rect.isEmpty {
            let index = paths.firstIndex { $0.color == part.color } ?? paths.endIndex
            if index == paths.endIndex {
                paths.append((part.color, CGMutablePath()))
            }
            paths[index].path.addRect(part.rect)
        }
        for _ in paths.dropFirst(layers.count) {
            let shape = CAShapeLayer()
            shape.actions = ["path": NSNull(), "fillColor": NSNull()]
            layer.addSublayer(shape)
            layers.append((nil, shape))
        }
        for index in layers.indices {
            let path = index < paths.count ? paths[index] : nil
            layers[index].color = path?.color
            layers[index].layer.path = path?.path
        }
        updateColors()
    }

    private func updateColors() {
        for (own, shape) in layers {
            shape.fillColor = (own ?? color)?.resolvedColor(with: traitCollection).cgColor
        }
    }
}
