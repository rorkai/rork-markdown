public import SwiftUI

/// A type that draws the images of Markdown views with a SwiftUI view of its own.
///
/// The library loads no image by itself. Without a renderer, an image shows its alternative text.
/// With one, the text keeps a frame free for each image, and the renderer's view shows in it. The
/// view can load the image, show a placeholder or a notice, clip its corners and handle a tap.
///
/// The renderer tells in ``size(of:in:)`` how large the frame is. If the app does not know the size
/// before the picture is there, the renderer returns ``MarkdownImageSize/unknown``, and the view
/// tells the size with ``SwiftUICore/View/markdownImageSize(_:)`` later. The frame then takes the
/// shape of the picture, and the text that the reader sees stays in place. A frame wraps with the
/// text like a letter, and its line grows to hold it.
///
/// ```swift
/// struct PhotoRenderer: MarkdownImageRenderer {
///     nonisolated func size(
///         of image: MarkdownImage,
///         in context: MarkdownImageContext
///     ) -> MarkdownImageSize {
///         URL(string: image.source)?.host() == "images.example.com" ? .unknown : .alternativeText
///     }
///
///     func makeBody(image: MarkdownImage) -> some View {
///         PhotoView(source: image.source)
///             .clipShape(.rect(cornerRadius: 12))
///             .accessibilityElement(children: .ignore)
///             .accessibilityLabel(image.alternativeText)
///             .accessibilityAddTraits(.isImage)
///     }
/// }
///
/// struct PhotoView: View {
///     let source: String
///     @State private var photo: UIImage?
///
///     var body: some View {
///         Color(.secondarySystemFill)
///             .overlay {
///                 if let photo {
///                     Image(uiImage: photo).resizable().scaledToFit()
///                 }
///             }
///             .markdownImageSize(photo?.size)
///             .task { photo = await PhotoCache.shared.load(source) }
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
/// can carry data to a server, so load only the addresses that you trust and return
/// ``MarkdownImageSize/alternativeText`` for the others.
///
/// The columns of a table make room for the images in their cells. See
/// [Showing Images](doc:ShowingImages) for tables, a list that scrolls and accessibility.
@MainActor
@preconcurrency
public protocol MarkdownImageRenderer: Equatable, Sendable {
    /// The type of view that draws an image.
    associatedtype Body: View

    /// Returns how much room the text keeps free for an image.
    ///
    /// The layout calls this method off the main thread as well as on it, and can call it several
    /// times for one image, so use only values that are at hand. Return ``MarkdownImageSize/unknown``
    /// if the app does not know the size yet.
    ///
    /// The library never changes a ``MarkdownImageSize/fixed(_:)`` size by itself. If the app wants
    /// another one later, give the Markdown view a renderer whose value has changed. The view then
    /// lays out the text around its images again and keeps the text that the reader sees in place.
    ///
    /// - Parameters:
    ///   - image: The image.
    ///   - context: The room that the image has and the text around it.
    /// - Returns: The size of the frame, or how the library finds it.
    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize

    /// Returns the view that shows in the frame of an image.
    ///
    /// The view gets the size of the frame as its proposal. The library makes it when the image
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
    ///
    /// In the cell of a table, it is an equal part of the text's width for each column, but at least 8
    /// times the size of the letters. It does not depend on how wide the column is, because the column
    /// makes room for the frame.
    public var maximumWidth: CGFloat

    /// The height in points of the letters around the image, from the top of the font's ascenders to
    /// the bottom of its descenders, rounded down.
    ///
    /// An image between words that is no higher leaves its line as high as the lines around it.
    public var lineHeight: CGFloat

    /// The Dynamic Type size of the text around the image.
    public var dynamicTypeSize: DynamicTypeSize

    /// What else the core tells about an image in the cell of a table, or `nil` for one elsewhere.
    var cell: Cell?

    /// The room of an image in the cell of a table besides ``maximumWidth``.
    struct Cell: Hashable, Sendable {
        /// The largest width in points that the frame of a low picture can have, such as a badge.
        var largestWidth: CGFloat

        /// The size in points of the letters of the table.
        var pointSize: CGFloat
    }

    /// The largest width in points that a frame can have.
    var largestWidth: CGFloat { cell?.largestWidth ?? maximumWidth }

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
    private let measure: @Sendable (MarkdownImage, MarkdownImageContext) -> MarkdownImageSize

    package init<Renderer: MarkdownImageRenderer>(_ renderer: Renderer) {
        self.renderer = renderer
        measure = { renderer.size(of: $0, in: $1) }
    }

    /// Returns the size of an image's box in points, which is no wider than the line that holds it.
    ///
    /// - Parameters:
    ///   - image: The image.
    ///   - context: The room that the image has.
    ///   - sizes: The sizes of the pictures that the document knows, or `nil` while it knows none.
    /// - Returns: The size, or `nil` for an image that shows its alternative text.
    func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext,
        with sizes: CoreImageSizes?
    ) -> CGSize? {
        switch measure(image, context) {
        case .fixed(let size):
            guard size.width.isFinite, size.height.isFinite, size.width > 0, size.height > 0 else {
                return nil
            }
            let scale = min(1, max(1, context.largestWidth) / size.width)
            return CGSize(width: size.width * scale, height: size.height * scale)
        case .unknown:
            return CoreImageSizes.box(of: image, in: context, with: sizes)
        case .alternativeText:
            return nil
        }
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
