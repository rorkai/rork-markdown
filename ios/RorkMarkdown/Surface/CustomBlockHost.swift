import SwiftUI
import UIKit

/// The view of a code block that a renderer of the app draws, while the block is near the
/// visible area of a ``MarkdownSurfaceView``.
///
/// A SwiftUI view sits in a hosting controller that the surface measures and places without
/// adding it as a child view controller. A UIKit view is the renderer's own, and the host gives
/// it the block's code as the code arrives.
@MainActor
final class CustomBlockHost {
    /// The view that the surface places.
    let view: UIView

    /// The serial of the content that the host shows.
    let serial: UInt64

    /// The revision of the block's code that a UIKit view last received, or `nil` before it
    /// received any.
    var receivedRevision: UInt64?

    private let controller: UIHostingController<AnyView>?
    private let root: AnyView?
    private let renderer: CodeBlockRenderer?

    /// The number of the block's lines that the UIKit view received at least a part of.
    private var receivedLineCount = 0

    /// The part of the last of those lines that the UIKit view received.
    private var receivedLastLine = ""

    /// Makes the view of a block's content.
    ///
    /// - Parameters:
    ///   - content: What draws the block.
    ///   - serial: The serial of the content.
    ///   - environment: The environment that a SwiftUI view reads, or `nil` to give it only what
    ///     the hosting controller gets from its traits.
    init(content: CustomBlockContent, serial: UInt64, environment: EnvironmentValues?) {
        self.serial = serial
        switch content {
        case .swiftUI(let root):
            let controller = UIHostingController(
                rootView: Self.rootView(root, environment: environment)
            )
            controller.sizingOptions = []
            controller.safeAreaRegions = []
            controller.view.backgroundColor = .clear
            self.controller = controller
            self.root = root
            renderer = nil
            view = controller.view
        case .uiKit(let renderer, let language):
            controller = nil
            root = nil
            self.renderer = renderer
            view = renderer.makeUIView(language: language)
        }
    }

    /// Gives a SwiftUI view a new environment.
    func setEnvironment(_ environment: EnvironmentValues) {
        guard let controller, let root else {
            return
        }
        controller.rootView = Self.rootView(root, environment: environment)
    }

    private static func rootView(_ root: AnyView, environment: EnvironmentValues?) -> AnyView {
        let sized = root.fixedSize(horizontal: false, vertical: true)
        guard let environment else {
            return AnyView(sized)
        }
        return AnyView(sized.environment(\.self, environment))
    }

    /// Returns the height in points that the view asks for at a width.
    ///
    /// If the surface placed a SwiftUI view before, the view first applies the changes that it
    /// has not drawn yet, such as new lines of a live block. The height then includes them.
    func height(at width: CGFloat) -> CGFloat {
        let size = CGSize(width: width, height: .greatestFiniteMagnitude)
        guard let controller else {
            return view.sizeThatFits(size).height
        }
        if !view.bounds.isEmpty {
            view.layoutIfNeeded()
        }
        return controller.sizeThatFits(in: size).height
    }

    /// Gives a UIKit view the code of its block that arrived since its last call.
    ///
    /// The host reads only the lines from the last one that the view received, so the time this
    /// takes grows with the new code. A SwiftUI view receives nothing.
    ///
    /// - Parameters:
    ///   - id: The id of the block.
    ///   - reply: The reply that holds the block.
    /// - Returns: `false` if the block's code no longer starts with the code that the view
    ///   received, or if that code now ends inside a character, so that the view needs
    ///   replacing.
    func appendCode(ofBlock id: UInt64, in reply: ReplyLayout) -> Bool {
        guard let renderer else {
            return true
        }
        let start = max(0, receivedLineCount - 1)
        guard let lines = reply.codeLines(ofBlock: id, from: start) else {
            return false
        }
        var added = ""
        if receivedLineCount == 0 {
            added = lines.joined(separator: "\n")
        } else {
            let scalars = receivedLastLine.unicodeScalars
            guard let first = lines.first, first.unicodeScalars.starts(with: scalars),
                let end = String.Index(
                    first.unicodeScalars.index(first.startIndex, offsetBy: scalars.count),
                    within: first
                )
            else {
                return false
            }
            added = String(first[end...])
            for line in lines.dropFirst() {
                added += "\n" + line
            }
        }
        if let last = lines.last {
            receivedLineCount = start + lines.count
            receivedLastLine = last
        }
        if !added.isEmpty {
            renderer.append(added, to: view)
        }
        return true
    }
}
