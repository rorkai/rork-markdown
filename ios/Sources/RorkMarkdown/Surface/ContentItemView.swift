import UIKit

/// Holds a view of the app in a ``MarkdownScrollView`` and tells when it needs another height.
///
/// The view of the app comes from a content configuration, as in a cell. It sits below the top edge
/// with constraints, so UIKit lays out this view after the content asks for another size. That holds
/// for a `UIHostingConfiguration` whose SwiftUI view changes and for a view with constraints of its
/// own.
final class ContentItemView: UIView {
    /// Called after the content needs another height than the latest one.
    var onHeightChange: ((CGFloat) -> Void)?

    /// The color that covers the content while it is selected, or `nil`.
    ///
    /// The content can be opaque, so nobody would see a highlight below it.
    var highlightColor: UIColor? {
        didSet {
            guard highlightColor != oldValue else {
                return
            }
            if highlightColor != nil, highlight.superview == nil {
                highlight.frame = bounds
                highlight.autoresizingMask = [.flexibleWidth, .flexibleHeight]
                highlight.isUserInteractionEnabled = false
                addSubview(highlight)
            }
            highlight.backgroundColor = highlightColor
        }
    }

    private lazy var highlight = UIView()
    private let content: any UIView & UIContentView

    /// The width and the height that the content needed there, or `nil` before the view measured it.
    private var measuredSize: CGSize?

    /// The size of the view at its latest layout pass.
    private var latestSize: CGSize?

    /// Creates a view that shows a configuration.
    init(_ configuration: any UIContentConfiguration) {
        content = configuration.makeContentView()
        super.init(frame: .zero)
        insetsLayoutMarginsFromSafeArea = false
        content.translatesAutoresizingMaskIntoConstraints = false
        addSubview(content)
        NSLayoutConstraint.activate([
            content.leadingAnchor.constraint(equalTo: leadingAnchor),
            content.trailingAnchor.constraint(equalTo: trailingAnchor),
            content.topAnchor.constraint(equalTo: topAnchor),
        ])
    }

    /// No insets, because the scroll view keeps its items out of the safe area.
    ///
    /// SwiftUI would add them to the content while the item lies under a bar, and its height would
    /// then depend on its place. The content also takes its margins from this view, and UIKit adds the
    /// insets to those unless ``insetsLayoutMarginsFromSafeArea`` is off (iOS 27.2, 2026-12-30).
    override var safeAreaInsets: UIEdgeInsets {
        .zero
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ContentItemView is created in code only.")
    }

    /// Shows another configuration if the view can.
    ///
    /// - Parameter configuration: What the view shows next.
    /// - Returns: Whether the view shows it, which it cannot for a configuration of another type.
    func reuse(for configuration: any UIContentConfiguration) -> Bool {
        guard content.supports(configuration) else {
            return false
        }
        content.configuration = configuration
        measuredSize = nil
        latestSize = nil
        return true
    }

    /// The width that the view measured its content at last, or `nil` before the first time.
    var measuredWidth: CGFloat? {
        measuredSize?.width
    }

    /// Whether the content has the focus, such as a text field or text that someone has selected.
    var hasFocus: Bool {
        focusedView != nil
    }

    private var focusedView: UIView? {
        func focusedView(in view: UIView) -> UIView? {
            view.isFirstResponder ? view : view.subviews.lazy.compactMap(focusedView).first
        }
        return focusedView(in: content)
    }

    /// Returns the frame of the text field with the focus.
    ///
    /// Text that someone can only select is no text field.
    ///
    /// - Parameters:
    ///   - view: The view for the coordinates of the frame.
    ///   - height: The space for the field.
    /// - Returns: The frame, or that of the caret if the field is taller than the space, or `nil`
    ///   without such a field.
    func frameOfFocusedField(in view: UIView, fitting height: CGFloat) -> CGRect? {
        guard let field = focusedView, field.takesTypedText else {
            return nil
        }
        let frame = field.convert(field.bounds, to: view)
        guard frame.height > height, let input = field as? any UITextInput,
            let caret = input.selectedTextRange.map({ input.caretRect(for: $0.end) }),
            !caret.isInfinite, !caret.isNull
        else {
            return frame
        }
        return field.convert(caret, to: view)
    }

    /// Returns the height that the content needs at a width.
    func measure(at width: CGFloat) -> CGFloat {
        let size = content.systemLayoutSizeFitting(
            CGSize(width: width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        )
        let height = size.height.isFinite ? max(0, size.height) : 0
        measuredSize = CGSize(width: width, height: height)
        return height
    }

    /// Lays out the content, and measures it again unless the pass only follows a new size of the
    /// view.
    ///
    /// SwiftUI gives its view at most the height of this one, so a taller content shows only in a
    /// measurement.
    override func layoutSubviews() {
        super.layoutSubviews()
        let hasNewSize = latestSize != bounds.size
        latestSize = bounds.size
        let earlier = measuredSize
        if hasNewSize, let earlier, earlier.width == bounds.width,
            earlier.height == content.frame.height
        {
            return
        }
        let height = measure(at: bounds.width)
        if height != earlier?.height {
            onHeightChange?(height)
        }
    }
}

extension UIView {
    /// Whether a keyboard types into the view while it has the focus.
    fileprivate var takesTypedText: Bool {
        if let textView = self as? UITextView {
            return textView.isEditable
        }
        return !interactions.contains {
            ($0 as? UITextInteraction)?.textInteractionMode == .nonEditable
        }
    }
}
