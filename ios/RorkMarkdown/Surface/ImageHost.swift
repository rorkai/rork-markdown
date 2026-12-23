package import SwiftUI
package import UIKit

/// The view of an image that a renderer of the app draws, while the image is near the visible area
/// of a ``MarkdownSurfaceView``.
///
/// The view sits in a hosting controller that the surface places over the image's box without
/// adding it as a child view controller.
@MainActor
package final class ImageHost {
    /// The view that the surface places.
    package var view: UIView {
        controller.view
    }

    private let controller: UIHostingController<AnyView>
    private var image: MarkdownImage
    private var renderer: ImageRenderer
    private var environment: EnvironmentValues?

    /// Makes the view of an image.
    ///
    /// The colors of the view stay as they are under Smart Invert, as those of a photo should.
    ///
    /// - Parameters:
    ///   - placed: The image.
    ///   - environment: The environment that the view reads, or `nil` to give it only what the
    ///     hosting controller gets from its traits.
    package init(_ placed: PlacedImage, environment: EnvironmentValues?) {
        image = placed.image
        renderer = placed.renderer
        self.environment = environment
        controller = UIHostingController(
            rootView: Self.rootView(of: image, renderer: renderer, environment: environment)
        )
        controller.sizingOptions = []
        controller.safeAreaRegions = []
        controller.view.backgroundColor = .clear
        controller.view.accessibilityIgnoresInvertColors = true
    }

    /// Shows an image that takes the place of the current one, or the same image with another
    /// renderer.
    ///
    /// The view keeps its state while the address of the image and the type of the renderer stay
    /// the same.
    func show(_ placed: PlacedImage) {
        guard placed.image != image || placed.renderer !== renderer else {
            return
        }
        image = placed.image
        renderer = placed.renderer
        updateRootView()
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
            renderer: renderer,
            environment: environment
        )
    }

    private static func rootView(
        of image: MarkdownImage,
        renderer: ImageRenderer,
        environment: EnvironmentValues?
    ) -> AnyView {
        let view = renderer.makeView(image: image)
        return environment.map { AnyView(view.environment(\.self, $0)) } ?? view
    }
}
