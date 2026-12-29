public import SwiftUI

/// A type that draws the images of Markdown views with a SwiftUI view of its own.
///
/// The library loads no image by itself. Without a renderer, an image shows its alternative text.
/// With one, the text keeps a box free for each image, and the renderer's view shows in it. The
/// view can load the image, show a placeholder or a notice, clip its corners and handle a tap.
///
/// The renderer gives the size of the box in ``size(of:in:)`` before anything loads, so the text
/// around the image does not move when it arrives. A box wraps with the text like a letter, and its
/// line grows to hold it.
///
/// ```swift
/// struct PhotoRenderer: MarkdownImageRenderer {
///     nonisolated func size(of image: MarkdownImage, in context: MarkdownImageContext) -> CGSize? {
///         guard image.isAlone else {
///             return CGSize(width: context.lineHeight, height: context.lineHeight)
///         }
///         return context.size(fitting: 3 / 2, maximumHeight: 320)
///     }
///
///     func makeBody(image: MarkdownImage) -> some View {
///         Color(.secondarySystemFill)
///             .overlay {
///                 AsyncImage(url: URL(string: image.source)) { photo in
///                     photo.resizable().scaledToFill()
///                 } placeholder: {
///                     ProgressView()
///                 }
///             }
///             .clipShape(.rect(cornerRadius: 12))
///             .accessibilityElement(children: .ignore)
///             .accessibilityLabel(image.alternativeText)
///             .accessibilityAddTraits(.isImage)
///     }
/// }
///
/// Markdown(text)
///     .markdownImageRenderer(PhotoRenderer())
/// ```
///
/// A Markdown view compares renderers with `==`. When the renderer changes, the view asks for the
/// size of every image again, lays out the text around them and makes their views again. Give
/// Markdown views that share a renderer the same value each time.
///
/// The text decides which images it has, and an app may show text that it did not write. An address
/// can carry data to a server, so load only the addresses that you trust and return `nil` for the
/// others.
///
/// An image in a table cell shows its alternative text. See [Showing Images](doc:ShowingImages) for
/// sizes that the app learns later, images in a list that scrolls and accessibility.
@MainActor
@preconcurrency
public protocol MarkdownImageRenderer: Equatable, Sendable {
    /// The type of view that draws an image.
    associatedtype Body: View

    /// Returns the size of the box that the text keeps free for an image.
    ///
    /// The layout calls this method off the main thread as well as on it, and can call it several
    /// times for one image, so take the size from values at hand, such as a size that the address
    /// states. A box wider than ``MarkdownImageContext/maximumWidth`` shrinks to that width and
    /// keeps its proportions.
    ///
    /// The library never changes the box by itself. If the app learns the size of an image later
    /// and wants the box to grow, give the Markdown view a renderer whose value has changed. The
    /// view then lays out the text around its images again and keeps the text that the reader
    /// sees in place.
    ///
    /// - Parameters:
    ///   - image: The image.
    ///   - context: The room that the image has and the text around it.
    /// - Returns: The size in points, or `nil` to show the alternative text in place of the image.
    ///   A size that is not positive and finite counts as `nil`.
    nonisolated func size(of image: MarkdownImage, in context: MarkdownImageContext) -> CGSize?

    /// Returns the view that shows in the box of an image.
    ///
    /// The view gets the size of the box as its proposal. The library makes it when the image
    /// comes near the visible area and drops it with its state when the image moves away.
    ///
    /// - Parameter image: The image.
    /// - Returns: The view of the image.
    @ViewBuilder
    func makeBody(image: MarkdownImage) -> Body
}

/// An image in Markdown text, such as `![A lighthouse](lighthouse.jpg)`.
public struct MarkdownImage: Hashable, Sendable {
    /// The address of the image, with its backslash escapes and character references resolved.
    public var source: String

    /// The title after the address, or `nil` if the image has none.
    public var title: String?

    /// The text that describes the image, without the marks of its formatting.
    public var alternativeText: String

    /// The destination of the link around the image, or `nil` if the image is not in a link.
    ///
    /// A tap on such an image opens the link unless the renderer's view handles the tap.
    public var linkDestination: String?

    /// Whether the image shares its line of the paragraph with no text.
    ///
    /// The line can hold other images. In a list, the marker of the item does not count as text.
    /// While the text grows, an image that starts a line stands alone until text follows it.
    public var isAlone: Bool

    /// Creates an image, for example to preview a renderer.
    ///
    /// - Parameters:
    ///   - source: The address of the image.
    ///   - title: The title after the address.
    ///   - alternativeText: The text that describes the image.
    ///   - linkDestination: The destination of the link around the image.
    ///   - isAlone: Whether the image shares its line with no text.
    public init(
        source: String,
        title: String? = nil,
        alternativeText: String,
        linkDestination: String? = nil,
        isAlone: Bool = true
    ) {
        self.source = source
        self.title = title
        self.alternativeText = alternativeText
        self.linkDestination = linkDestination
        self.isAlone = isAlone
    }
}

/// The room that an image has in the text and what surrounds it.
public struct MarkdownImageContext: Hashable, Sendable {
    /// The width in points of the lines that the image lies on, inside the list or quote that holds
    /// it.
    public var maximumWidth: CGFloat

    /// The height in points of the letters around the image, from the top of the font's ascenders to
    /// the bottom of its descenders, rounded down.
    ///
    /// An image between words that is no higher leaves its line as high as the lines around it.
    public var lineHeight: CGFloat

    /// The Dynamic Type size of the text around the image.
    public var dynamicTypeSize: DynamicTypeSize

    /// Creates a context, for example to test a renderer.
    ///
    /// - Parameters:
    ///   - maximumWidth: The width in points of the lines that the image lies on.
    ///   - lineHeight: The height in points of the letters around the image.
    ///   - dynamicTypeSize: The Dynamic Type size of the text.
    public init(maximumWidth: CGFloat, lineHeight: CGFloat, dynamicTypeSize: DynamicTypeSize) {
        self.maximumWidth = maximumWidth
        self.lineHeight = lineHeight
        self.dynamicTypeSize = dynamicTypeSize
    }

    /// Returns the largest size of a shape that fits the line and a height.
    ///
    /// - Parameters:
    ///   - aspectRatio: The width of the shape divided by its height.
    ///   - maximumHeight: The largest height in points.
    /// - Returns: The size in points.
    public func size(fitting aspectRatio: CGFloat, maximumHeight: CGFloat) -> CGSize {
        let width = min(maximumWidth, maximumHeight * aspectRatio)
        return CGSize(width: width, height: width / aspectRatio)
    }
}

/// A renderer of the app for images, without its type.
package final class ImageRenderer: Sendable {
    fileprivate let renderer: any MarkdownImageRenderer
    private let measure: @Sendable (MarkdownImage, MarkdownImageContext) -> CGSize?

    package init<Renderer: MarkdownImageRenderer>(_ renderer: Renderer) {
        self.renderer = renderer
        measure = { renderer.size(of: $0, in: $1) }
    }

    /// Returns the size of an image's box, no wider than the line that holds it, or `nil` for an
    /// image that shows its alternative text.
    package func size(of image: MarkdownImage, in context: MarkdownImageContext) -> CGSize? {
        guard let size = measure(image, context), size.width.isFinite, size.height.isFinite,
            size.width > 0, size.height > 0
        else {
            return nil
        }
        let scale = min(1, max(1, context.maximumWidth) / size.width)
        return CGSize(width: size.width * scale, height: size.height * scale)
    }

    /// Returns whether two values hold renderers of one type that are equal, or are both `nil`.
    @MainActor
    package static func isSame(_ first: ImageRenderer?, _ second: ImageRenderer?) -> Bool {
        func isEqual<Renderer: MarkdownImageRenderer>(_ renderer: Renderer) -> Bool {
            (second?.renderer as? Renderer) == renderer
        }
        guard first !== second else {
            return true
        }
        return first.map { isEqual($0.renderer) } ?? false
    }

    /// Returns the view of an image, whose state starts over when the image's address changes.
    @MainActor
    package func makeView(image: MarkdownImage) -> AnyView {
        func body<Renderer: MarkdownImageRenderer>(_ renderer: Renderer) -> AnyView {
            AnyView(renderer.makeBody(image: image).id(image.source))
        }
        return body(renderer)
    }
}

extension EnvironmentValues {
    /// The renderer that draws the images of Markdown views, or `nil` if images show their
    /// alternative text.
    ///
    /// The modifier ``SwiftUICore/View/markdownImageRenderer(_:)`` sets it for the views inside a
    /// view. Set it here to call ``Markdown/prepareForDisplay(_:width:environment:)`` for documents
    /// that each have a renderer of their own.
    public var markdownImageRenderer: (any MarkdownImageRenderer)? {
        get { imageRenderer?.renderer }
        set { imageRenderer = newValue.map { ImageRenderer($0) } }
    }

    @Entry var imageRenderer: ImageRenderer?
}

extension View {
    /// Draws the images of the Markdown views inside this view with a SwiftUI view.
    ///
    /// If several renderers apply to a Markdown view, the closest one draws all of its images.
    ///
    /// - Parameter renderer: The renderer.
    /// - Returns: A view whose Markdown views draw their images with the renderer.
    public func markdownImageRenderer(_ renderer: some MarkdownImageRenderer) -> some View {
        environment(\.imageRenderer, ImageRenderer(renderer))
    }
}
