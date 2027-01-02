public import SwiftUI

/// How much room the text keeps free for an image.
///
/// A ``MarkdownImageRenderer`` returns it from ``MarkdownImageRenderer/size(of:in:)``.
public enum MarkdownImageSize: Hashable, Sendable {
    /// A frame of this size in points, which stays as it is when the picture arrives.
    ///
    /// A frame wider than ``MarkdownImageContext/maximumWidth`` shrinks to that width and keeps its
    /// proportions. In the cell of a table, it shrinks only to 16 times the size of the letters if that
    /// is more, so a badge keeps its size. A size that is not positive and finite counts as
    /// ``alternativeText``.
    case fixed(CGSize)

    /// The app learns the size only once the picture is there.
    ///
    /// An image that is alone then gets a frame in the shape 3:2, as wide as its line but at most 480
    /// points wide and 320 points high. One between words gets a square as high as the letters. The
    /// frame takes the shape of the picture once the view of the image tells its size with
    /// ``SwiftUICore/View/markdownImageSize(_:)``. In the cell of a table, an image that is alone gets a
    /// square of 20 points, or as high as the letters if they are higher.
    case unknown

    /// The image shows its alternative text, and the renderer makes no view for it.
    case alternativeText
}

extension View {
    /// Tells the Markdown view how large the picture in this view is.
    ///
    /// Use it in ``MarkdownImageRenderer/makeBody(image:)`` for an image whose size is
    /// ``MarkdownImageSize/unknown``. The frame then takes the shape of the picture. A picture that
    /// is alone shows at its own size, but no wider than its line and at most twice as high as that.
    /// One between words is at most as high as the letters. The text that the reader sees stays in
    /// place.
    ///
    /// ```swift
    /// Color(.secondarySystemFill)
    ///     .overlay {
    ///         if let photo {
    ///             Image(uiImage: photo).resizable().scaledToFit()
    ///         }
    ///     }
    ///     .markdownImageSize(photo?.size)
    /// ```
    ///
    /// The document remembers the size for every image with the same address. The view can tell
    /// another size later, for example that of the full picture after a small preview. The larger one
    /// counts, unless the later one has another shape. The view goes away while its image is far from
    /// the visible area, and what a new view repeats of its sizes changes nothing.
    ///
    /// Pass the size of the picture itself and not that of a smaller copy, because a small picture is
    /// not enlarged.
    ///
    /// - Parameter size: The size of the picture in points, such as that of a `UIImage`, or `nil`
    ///   while it loads. A size that is not positive and finite tells nothing.
    /// - Returns: A view that tells the size, and has no other effect outside a Markdown view.
    public func markdownImageSize(_ size: CGSize?) -> some View {
        modifier(PictureSizeModifier(size: size))
    }
}

/// Gives the size of a picture to the object that the environment has for it.
private struct PictureSizeModifier: ViewModifier {
    let size: CGSize?

    @Environment(\.pictureSizeReceiver) private var receiver

    func body(content: Content) -> some View {
        content.onChange(of: size, initial: true) { _, size in
            if let size {
                receiver?.receive(size)
            }
        }
    }
}

/// Takes the size of the picture that the view of an image shows.
///
/// It is an object and no closure, so that SwiftUI sees that the environment of the view stays the
/// same.
@MainActor
final class PictureSizeReceiver {
    /// Runs with each new size, also while the view of the image is laid out.
    var receive: (CGSize) -> Void = { _ in }
}

extension EnvironmentValues {
    /// What takes the size of a picture in the view of an image, or `nil` outside of one.
    @Entry var pictureSizeReceiver: PictureSizeReceiver?
}
