package import SwiftUI
package import UIKit

/// The view of an image that a renderer of the app draws, while the image is near the visible area
/// of a ``MarkdownSurfaceView``.
///
/// The surface places the view over the image's box and makes its hosting controller a child of
/// the nearest view controller.
@MainActor
package final class ImageHost {
    /// The view that the surface places.
    package var view: UIView {
        controller.view
    }

    let controller: RendererHostingController

    /// The image that the view shows.
    private(set) var image: PlacedImage

    /// Whether the view may still tell sizes that an earlier view of the image told, as
    /// ``PictureSizes`` describes.
    var repeatsSizes = true

    private let receiver = PictureSizeReceiver()
    private var environment: EnvironmentValues?

    /// Makes the view of an image.
    ///
    /// The colors of the view stay as they are under Smart Invert, as those of a photo should.
    ///
    /// - Parameters:
    ///   - placed: The image.
    ///   - environment: The environment that the view reads, or `nil` to give it only what the
    ///     hosting controller gets from its traits.
    ///   - onPictureSize: Runs when the view tells the size of its picture, also while it is laid out.
    package init(
        _ placed: PlacedImage,
        environment: EnvironmentValues?,
        onPictureSize: @escaping (ImageHost, CGSize) -> Void = { _, _ in }
    ) {
        image = placed
        self.environment = environment
        controller = RendererHostingController(
            rootView: Self.rootView(of: placed, receiver: receiver, environment: environment)
        )
        controller.sizingOptions = []
        controller.safeAreaRegions = []
        controller.view.backgroundColor = .clear
        controller.view.accessibilityIgnoresInvertColors = true
        receiver.receive = { [weak self] size in
            if let self {
                onPictureSize(self, size)
            }
        }
    }

    /// Shows an image that takes the place of the current one, or the same image with another
    /// renderer.
    ///
    /// The view keeps its state while the address of the image and the type of the renderer stay
    /// the same.
    func show(_ placed: PlacedImage) {
        let earlier = image
        image = placed
        if placed.image != earlier.image || placed.renderer !== earlier.renderer {
            updateRootView()
        }
    }

    /// Gives the view a new environment.
    func setEnvironment(_ environment: EnvironmentValues) {
        self.environment = environment
        updateRootView()
    }

    /// Lays out the view at the size of the image's box, so that it shows its content in the frame
    /// that first shows the view.
    ///
    /// - Parameter size: The size in points of the image's box.
    package func layout(at size: CGSize) {
        UIView.performWithoutAnimation {
            view.bounds.size = size
            view.layoutIfNeeded()
        }
    }

    private func updateRootView() {
        controller.rootView = Self.rootView(
            of: image,
            receiver: receiver,
            environment: environment
        )
    }

    private static func rootView(
        of image: PlacedImage,
        receiver: PictureSizeReceiver,
        environment: EnvironmentValues?
    ) -> AnyView {
        let view = image.renderer.makeView(image: image.image)
            .environment(\.pictureSizeReceiver, receiver)
        return environment.map { AnyView(view.environment(\.self, $0)) } ?? AnyView(view)
    }
}
