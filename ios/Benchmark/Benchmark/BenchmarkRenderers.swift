import RorkMarkdown
import SwiftUI
import UIKit

/// The kinds of code block renderer that a run can draw its code blocks with.
enum RendererKind: String {
    /// A cheap SwiftUI view of a fixed height for each closed block.
    case closed

    /// A SwiftUI view that lists the lines of each block as they stream.
    case streaming

    /// A view that adds a layer for each line of each block as it streams.
    case uiKit = "uikit"

    /// Returns the renderer that draws code blocks this way.
    @MainActor
    func makeRenderer() -> CodeBlockRenderer {
        switch self {
        case .closed:
            CodeBlockRenderer(BenchmarkCardRenderer())
        case .streaming:
            CodeBlockRenderer(BenchmarkLinesRenderer())
        case .uiKit:
            CodeBlockRenderer(BenchmarkTextRenderer())
        }
    }
}

/// Draws a closed code block as a card that names its language and counts its lines, the
/// cheapest view a renderer can give.
struct BenchmarkCardRenderer: MarkdownCodeBlockRenderer {
    func makeBody(code: MarkdownCode) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(code.language ?? "code")
                .font(.headline)
            Text("\(code.text.count { $0 == "\n" } + 1) lines")
                .font(.subheadline)
                .foregroundStyle(.secondary)
        }
        .padding(12)
        .frame(maxWidth: .infinity, minHeight: 96, alignment: .topLeading)
        .background(.quaternary, in: .rect(cornerRadius: 12))
    }
}

/// Draws each code block as a list of its lines while it streams.
struct BenchmarkLinesRenderer: MarkdownStreamingCodeBlockRenderer {
    func makeBody(code: MarkdownStreamingCode) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(code.lines) { line in
                BenchmarkCodeLine(line: line)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.quaternary, in: .rect(cornerRadius: 12))
    }
}

/// One line of a streaming code block, which SwiftUI compares by value before it updates.
struct BenchmarkCodeLine: View, Equatable {
    let line: MarkdownCodeLine

    var body: some View {
        Text(line.text)
    }
}

/// Draws each code block in a view that adds a layer for each line as the block's text arrives.
struct BenchmarkTextRenderer: MarkdownCodeBlockUIViewRepresentable {
    func makeUIView(language: String?) -> BenchmarkCodeView {
        BenchmarkCodeView()
    }

    func append(_ code: String, to view: BenchmarkCodeView) {
        view.append(code)
    }
}

/// A view that draws each line of its text in a layer of its own, without wrapping.
///
/// Appending text redraws only the last line and adds layers for the new lines, and the view's
/// height is its line count times the line height. That keeps both steps independent of the
/// length of the text.
final class BenchmarkCodeView: UIView {
    private static let inset: CGFloat = 12
    private let font = UIFont.monospacedSystemFont(ofSize: 15, weight: .regular)
    private var lineLayers: [CATextLayer] = []
    private var lastLine = ""

    init() {
        super.init(frame: .zero)
        backgroundColor = .secondarySystemBackground
        layer.cornerRadius = 12
        clipsToBounds = true
        registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (view: Self, _) in
            for line in view.lineLayers {
                line.foregroundColor =
                    UIColor.label.resolvedColor(
                        with: view.traitCollection
                    ).cgColor
            }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("BenchmarkCodeView is created in code only.")
    }

    /// Adds text to the end of the last line, and starts a line at each line break.
    func append(_ code: String) {
        let parts = code.split(separator: "\n", omittingEmptySubsequences: false)
        if lineLayers.isEmpty {
            lineLayers.append(makeLineLayer(at: 0))
        }
        lastLine += parts[0]
        lineLayers[lineLayers.count - 1].string = lastLine
        for part in parts.dropFirst() {
            lastLine = String(part)
            let line = makeLineLayer(at: lineLayers.count)
            line.string = lastLine
            lineLayers.append(line)
        }
    }

    override func sizeThatFits(_ size: CGSize) -> CGSize {
        let lines = CGFloat(max(1, lineLayers.count))
        return CGSize(width: size.width, height: lines * font.lineHeight + 2 * Self.inset)
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        let width = bounds.width - 2 * Self.inset
        guard let first = lineLayers.first, first.bounds.width != width else {
            return
        }
        for line in lineLayers {
            line.frame.size.width = width
        }
    }

    private func makeLineLayer(at index: Int) -> CATextLayer {
        let line = CATextLayer()
        line.font = font
        line.fontSize = font.pointSize
        line.foregroundColor = UIColor.label.resolvedColor(with: traitCollection).cgColor
        line.contentsScale = traitCollection.displayScale
        line.truncationMode = .end
        line.actions = ["contents": NSNull(), "bounds": NSNull(), "position": NSNull()]
        line.frame = CGRect(
            x: Self.inset,
            y: Self.inset + CGFloat(index) * font.lineHeight,
            width: bounds.width - 2 * Self.inset,
            height: font.lineHeight
        )
        layer.addSublayer(line)
        return line
    }
}
