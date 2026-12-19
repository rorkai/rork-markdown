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

    /// The size that ``layoutIfNeeded(at:)`` last laid the view out at, or `nil` if it has not.
    private(set) var laidOutSize: CGSize?

    /// The environment that a SwiftUI view reads, or `nil` if the view reads only what the hosting
    /// controller gets from its traits.
    private(set) var environment: RendererEnvironment?

    private let controller: UIHostingController<AnyView>?
    private let root: AnyView?
    private let renderer: CodeBlockRenderer?

    /// The end of the block's code that the UIKit view received.
    private var received = CodePlace.start

    /// Whether that code ends with a line break that the view gets only once more code follows.
    private var holdsLineBreak = false

    /// Whether that code ends with a carriage return, so that a line feed after it ends no line.
    private var endsWithCarriageReturn = false

    /// The last character of the line that the view received last, or `nil` if that line is
    /// empty or a held line break ends it.
    private var lastCharacter: Character?

    /// Makes the view of a block's content.
    ///
    /// - Parameters:
    ///   - content: What draws the block.
    ///   - serial: The serial of the content.
    ///   - environment: The environment that a SwiftUI view reads, or `nil` to give it only what
    ///     the hosting controller gets from its traits.
    init(content: CustomBlockContent, serial: UInt64, environment: RendererEnvironment?) {
        self.serial = serial
        self.environment = environment
        switch content {
        case .swiftUI(let root):
            let controller = UIHostingController(
                rootView: Self.rootView(root, environment: environment?.values)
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
    func setEnvironment(_ environment: RendererEnvironment) {
        self.environment = environment
        guard let controller, let root else {
            return
        }
        controller.rootView = Self.rootView(root, environment: environment.values)
    }

    private static func rootView(_ root: AnyView, environment: EnvironmentValues?) -> AnyView {
        let sized = root.fixedSize(horizontal: false, vertical: true)
        guard let environment else {
            return AnyView(sized)
        }
        return AnyView(sized.environment(\.self, environment))
    }

    /// Returns the height in points that the view asks for at a width, or 0 if the view asks for
    /// a height that is not finite or is negative.
    ///
    /// If the surface placed a SwiftUI view before, the view first applies the changes that it
    /// has not drawn yet, such as new lines of a live block. The height then includes them.
    func height(at width: CGFloat) -> CGFloat {
        let size = CGSize(width: width, height: .greatestFiniteMagnitude)
        let height: CGFloat
        if let controller {
            if !view.bounds.isEmpty {
                view.layoutIfNeeded()
            }
            height = controller.sizeThatFits(in: size).height
        } else {
            height = view.sizeThatFits(size).height
        }
        return height.isFinite ? max(0, height) : 0
    }

    /// Lays out the view at the size it shows at, unless it was laid out at that size already.
    ///
    /// A SwiftUI view builds its content the first time that it lays out. Doing that while the
    /// view is hidden keeps it out of the turn that moves the blocks below. Doing it in the layout
    /// pass that shows the view lets the pass time it.
    func layoutIfNeeded(at size: CGSize) {
        guard laidOutSize != size else {
            return
        }
        UIView.performWithoutAnimation {
            view.bounds.size = size
            view.layoutIfNeeded()
        }
        laidOutSize = size
    }

    /// Gives a UIKit view the code of its block that arrived since its last call.
    ///
    /// The host reads only the code after the end of what the view received, so the time this
    /// takes grows with the new code. The view receives lines joined by line feeds. A line break
    /// reaches it once the code after it starts. A SwiftUI view receives nothing.
    ///
    /// - Parameters:
    ///   - id: The id of the block.
    ///   - reply: The reply that holds the block.
    /// - Returns: `false` if the code that the view received changed, or if the new code
    ///   continues its last character, so that the view needs replacing.
    func appendCode(ofBlock id: UInt64, in reply: ReplyLayout) -> Bool {
        guard let renderer else {
            return true
        }
        guard let code = reply.code(ofBlock: id, after: received) else {
            return false
        }
        var scalars = String.UnicodeScalarView()
        for scalar in code.text.unicodeScalars {
            if scalar == "\n", endsWithCarriageReturn {
                endsWithCarriageReturn = false
                continue
            }
            endsWithCarriageReturn = scalar == "\r"
            if scalar == "\n" || scalar == "\r" {
                if holdsLineBreak {
                    scalars.append("\n")
                }
                holdsLineBreak = true
            } else {
                if holdsLineBreak {
                    scalars.append("\n")
                    holdsLineBreak = false
                }
                scalars.append(scalar)
            }
        }
        let added = String(scalars)
        if let last = lastCharacter, let first = scalars.first, first != "\n" {
            let joined = String(last) + added.prefix { $0 != "\n" }
            guard joined.first?.unicodeScalars.count == last.unicodeScalars.count else {
                return false
            }
        }
        if holdsLineBreak {
            lastCharacter = nil
        } else if let lineFeed = added.lastIndex(of: "\n") {
            lastCharacter = added[added.index(after: lineFeed)...].last
        } else if !added.isEmpty {
            lastCharacter = (lastCharacter.map(String.init) ?? "").appending(added).last
        }
        received = code.end
        if !added.isEmpty {
            renderer.append(added, to: view)
        }
        return true
    }
}

/// The SwiftUI environment that a view showing a reply gives the views of renderers.
///
/// A view that shows a reply tells by identity whether a host has this environment.
final class RendererEnvironment {
    /// The values that the views read.
    let values: EnvironmentValues

    /// Wraps the values of an environment.
    ///
    /// - Parameter values: The values that the views read.
    init(_ values: EnvironmentValues) {
        self.values = values
    }
}
