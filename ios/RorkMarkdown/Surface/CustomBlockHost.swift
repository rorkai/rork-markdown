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

    /// Whether the view has been measured.
    private(set) var isMeasured = false

    /// A height measured before the reply takes it, with the width and the
    /// ``PlacedCustomBlock/heightGeneration`` that it was measured for.
    private var heightAhead: (height: CGFloat, width: CGFloat, generation: UInt64)?

    /// The size that the view laid itself out at while it was hidden, or `nil` if it has not.
    private(set) var hiddenLayoutSize: CGSize?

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
        isMeasured = true
        let size = CGSize(width: width, height: .greatestFiniteMagnitude)
        guard let controller else {
            return view.sizeThatFits(size).height
        }
        if !view.bounds.isEmpty {
            view.layoutIfNeeded()
        }
        return controller.sizeThatFits(in: size).height
    }

    /// Measures the view ahead of the reply, which takes the height in a later turn of the main
    /// run loop.
    func measureAhead(at width: CGFloat, generation: UInt64) {
        heightAhead = (height(at: width), width, generation)
    }

    /// Returns the height that ``measureAhead(at:generation:)`` measured, or `nil` if it measured
    /// none at the width or the reply has dropped the block's heights since.
    func heightAhead(at width: CGFloat, generation: UInt64) -> CGFloat? {
        guard let heightAhead, heightAhead.width == width, heightAhead.generation == generation
        else {
            return nil
        }
        return heightAhead.height
    }

    /// Lays out and draws a hidden view at the size it will show at.
    ///
    /// A SwiftUI view draws its content the first time that it lays out. Doing that before the
    /// reply shows the view keeps it out of the turn that moves the blocks below.
    func layOutWhileHidden(at size: CGSize) {
        view.bounds.size = size
        view.layoutIfNeeded()
        hiddenLayoutSize = size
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
