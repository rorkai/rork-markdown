import ObjectiveC
import SwiftUI
import UIKit

/// The hosting controller of a SwiftUI view that a renderer of the app draws.
///
/// SwiftUI closes a sheet or a cover when the controller that presented it goes away. A
/// ``MarkdownSurfaceView`` lets go of a view that is far from the visible area, which happens under
/// an open cover when a document grows. The presentation controller therefore keeps this
/// controller. UIKit lets go of it when the sheet or the cover closes, also if the app keeps what
/// was shown.
final class RendererHostingController: UIHostingController<AnyView> {
    private static var presenterKey: UInt8 = 0

    override func present(
        _ viewControllerToPresent: UIViewController,
        animated flag: Bool,
        completion: (() -> Void)? = nil
    ) {
        super.present(viewControllerToPresent, animated: flag, completion: completion)
        if let presentation = viewControllerToPresent.presentationController {
            objc_setAssociatedObject(
                presentation,
                &Self.presenterKey,
                self,
                .OBJC_ASSOCIATION_RETAIN_NONATOMIC
            )
        }
    }
}
