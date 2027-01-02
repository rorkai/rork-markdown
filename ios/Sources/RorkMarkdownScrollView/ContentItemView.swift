import RorkMarkdown
import SwiftUI
import UIKit

/// Holds a view of the app in a ``MarkdownScrollView`` and tells when it needs another height.
///
/// The view of the app comes from a content configuration, as in a cell. It sits below the top edge
/// with constraints, so UIKit lays out this view after the content asks for another size. That holds
/// for a `UIHostingConfiguration` whose SwiftUI view changes and for a view with constraints of its
/// own.
final class ContentItemView: UIView {
    /// Called after the content needs another height than the latest one, with whether people have
    /// seen it at the earlier height and at the same width.
    var onHeightChange: ((_ height: CGFloat, _ isSeen: Bool) -> Void)?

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

    /// Whether another item can use the view once its own one does not need it anymore.
    ///
    /// A hosting view keeps the `@State` of its content, which the other item would show. UIKit ends that
    /// state for a cell with a call of its own, which other views do not get (iOS 27.2, 2027-01-02).
    let fitsOtherItems: Bool

    /// What the view shows between two items, or `nil` if it can keep the content of the first one.
    private let configurationBetweenItems: (any UIContentConfiguration)?

    private lazy var highlight = UIView()
    private let content: any UIView & UIContentView

    /// The width and the height that the content needed there, or `nil` before the view measured it.
    private var measuredSize: CGSize?

    /// The size of the view at its latest layout pass.
    private var latestSize: CGSize?

    /// Whether the content had a layout pass since the view got it for its item.
    private var hasLaidOut = false

    /// Creates a view that shows a configuration.
    init(_ configuration: any UIContentConfiguration) {
        content = configuration.makeContentView()
        configurationBetweenItems = (configuration as? any ReusableConfiguration)?.withoutContent
        fitsOtherItems =
            configurationBetweenItems != nil || !(configuration is any StatefulConfiguration)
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

    /// Returns whether a touch is on the part of the view that shows.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        super.point(inside: point, with: event) && shows(point)
    }

    /// Returns whether the view can show a configuration, which it cannot for one of another type.
    func supports(_ configuration: any UIContentConfiguration) -> Bool {
        content.supports(configuration)
    }

    /// Hides the view until another item needs it.
    func putAway() {
        isHidden = true
        highlightColor = nil
        onHeightChange = nil
        if let configurationBetweenItems {
            content.configuration = configurationBetweenItems
        }
    }

    /// Shows a configuration that the view supports, for another item.
    func reuse(for configuration: any UIContentConfiguration) {
        content.configuration = configuration
        measuredSize = nil
        latestSize = nil
        hasLaidOut = false
    }

    /// Shows another configuration in place, and measures it in the next layout pass.
    ///
    /// - Parameter configuration: What the view shows next.
    /// - Returns: Whether the view shows it, which it cannot for a configuration of another type.
    func show(_ configuration: any UIContentConfiguration) -> Bool {
        guard content.supports(configuration) else {
            return false
        }
        content.configuration = configuration
        latestSize = nil
        setNeedsLayout()
        return true
    }

    /// The width that the view measured its content at last, or `nil` before the first time.
    var measuredWidth: CGFloat? {
        measuredSize?.width
    }

    /// Whether the content has the focus, such as a text field or text that someone has selected.
    var hasFocus: Bool {
        content.findFirstResponder() != nil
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
        guard let field = content.findFirstResponder() as? any UIView & UITextInput,
            field.takesTypedText
        else {
            return nil
        }
        let frame = field.convert(field.bounds, to: view)
        guard frame.height > height,
            let caret = field.selectedTextRange.map({ field.caretRect(for: $0.end) }),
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
        defer { hasLaidOut = true }
        let earlier = measuredSize
        if hasNewSize, let earlier, earlier.width == bounds.width,
            earlier.height == content.frame.height
        {
            return
        }
        let height = measure(at: bounds.width)
        if height != earlier?.height {
            onHeightChange?(height, hasLaidOut && earlier?.width == bounds.width)
        }
    }
}

/// A configuration whose view keeps state of its own.
private protocol StatefulConfiguration {}

/// A configuration whose view keeps state of its own, but not from one item to another.
protocol ReusableConfiguration {
    /// A configuration for the same view that ends the state and the tasks of the content.
    var withoutContent: any UIContentConfiguration { get }
}

extension UIHostingConfiguration: StatefulConfiguration {}

extension UIView {
    /// Whether a keyboard types into the text of the view while it has the focus.
    fileprivate var takesTypedText: Bool {
        if let textView = self as? UITextView {
            return textView.isEditable
        }
        return !interactions.contains {
            ($0 as? UITextInteraction)?.textInteractionMode == .nonEditable
        }
    }
}
