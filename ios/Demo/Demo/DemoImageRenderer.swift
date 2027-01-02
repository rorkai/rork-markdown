import RorkMarkdown
import SwiftUI

/// Draws the images of a document as pictures that the app makes from symbols, each after a moment
/// of loading.
///
/// The address of a picture names a symbol and a size, as in `demo:mountain.2.fill?300x200`. An
/// address without a size gets a notice in place of a picture, and an image between words is as
/// high as its line. With `later=` before the size, the app learns the size only from the picture
/// that arrives. An address such as `demo:badge?open` names a badge with that word. A tap opens a
/// picture on its own, or the link that the picture is in. VoiceOver finds that link in the text, so
/// the picture is hidden from it.
struct DemoImageRenderer: MarkdownImageRenderer {
    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize {
        guard DemoBadge(address: image.source) == nil else {
            return .unknown
        }
        guard image.isAlone else {
            return .fixed(CGSize(width: context.lineHeight, height: context.lineHeight))
        }
        guard let picture = DemoPicture(address: image.source) else {
            return .fixed(CGSize(width: context.maximumWidth, height: context.lineHeight * 2))
        }
        guard !picture.tellsSizeLater else {
            return .unknown
        }
        return .fixed(context.size(fitting: picture.aspectRatio, maximumHeight: 240))
    }

    func makeBody(image: MarkdownImage) -> some View {
        if let badge = DemoBadge(address: image.source) {
            BadgeView(word: badge.word)
                .accessibilityLabel(image.alternativeText)
        } else if let picture = DemoPicture(address: image.source) {
            if image.isAlone, image.linkDestination != nil {
                PictureView(picture: picture)
                    .accessibilityElement()
                    .accessibilityHidden(true)
            } else if image.isAlone {
                PictureButton(picture: picture)
                    .accessibilityLabel(image.alternativeText)
            } else {
                Image(systemName: picture.symbol)
                    .symbolRenderingMode(.multicolor)
                    .accessibilityLabel(image.alternativeText)
            }
        } else {
            Label("This picture is not available", systemImage: "photo.badge.exclamationmark")
                .font(.footnote)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(.fill.quaternary, in: .rect(cornerRadius: 12))
        }
    }
}

/// A picture that an address of the demo names.
struct DemoPicture {
    let symbol: String
    let size: CGSize

    /// Whether the app learns the size only once the picture is there.
    let tellsSizeLater: Bool

    var aspectRatio: CGFloat {
        size.width / size.height
    }

    init?(address: String) {
        guard let url = URL(string: address), url.scheme == "demo", let query = url.query() else {
            return nil
        }
        let later = "later="
        tellsSizeLater = query.hasPrefix(later)
        let sides = query.dropFirst(tellsSizeLater ? later.count : 0).split(separator: "x")
            .compactMap { Double($0) }
        guard sides.count == 2, sides[1] > 0 else {
            return nil
        }
        symbol = url.path()
        size = CGSize(width: sides[0], height: sides[1])
    }
}

/// A word on a color that an address of the demo names, such as the state of a build.
struct DemoBadge {
    let word: String

    init?(address: String) {
        guard let components = URLComponents(string: address), components.scheme == "demo",
            components.path == "badge", let word = components.query
        else {
            return nil
        }
        self.word = word
    }

}

/// A badge that takes a moment to load, in the same size at every text size.
private struct BadgeView: View {
    let word: String

    @State private var isLoaded = false
    @State private var size: CGSize?

    private var color: Color {
        let sum = word.unicodeScalars.reduce(0) { $0 + Int($1.value) }
        return Color(hue: Double(sum % 36) / 36, saturation: 0.75, brightness: 0.55)
    }

    var body: some View {
        RoundedRectangle(cornerRadius: 3)
            .fill(isLoaded ? AnyShapeStyle(color) : AnyShapeStyle(.fill.tertiary))
            .overlay {
                Text(word)
                    .font(.system(size: 11))
                    .foregroundStyle(.white)
                    .padding(.horizontal, 6)
                    .fixedSize()
                    .frame(height: 20)
                    .onGeometryChange(for: CGSize.self, of: \.size) { size = $0 }
                    .opacity(isLoaded ? 1 : 0)
            }
            .markdownImageSize(isLoaded ? size : nil)
            .task {
                try? await Task.sleep(for: .milliseconds(500))
                isLoaded = !Task.isCancelled
            }
    }
}

/// A picture that opens on its own when the reader taps it.
private struct PictureButton: View {
    let picture: DemoPicture

    @State private var isOpen = false

    var body: some View {
        Button {
            isOpen = true
        } label: {
            PictureView(picture: picture)
        }
        .buttonStyle(.plain)
        .sheet(isPresented: $isOpen) {
            PictureView(picture: picture)
                .aspectRatio(picture.aspectRatio, contentMode: .fit)
                .padding()
        }
    }
}

/// A picture that takes a moment to load.
private struct PictureView: View {
    let picture: DemoPicture

    @State private var isLoaded: Bool

    /// The symbols of the pictures that loaded, so that one that comes back on screen shows at
    /// once.
    @MainActor private static var loaded: Set<String> = []

    init(picture: DemoPicture) {
        self.picture = picture
        _isLoaded = State(initialValue: Self.loaded.contains(picture.symbol))
    }

    var body: some View {
        Rectangle()
            .fill(isLoaded ? AnyShapeStyle(.indigo.gradient) : AnyShapeStyle(.fill.tertiary))
            .overlay {
                if isLoaded {
                    Image(systemName: picture.symbol)
                        .font(.system(size: 72))
                        .foregroundStyle(.white)
                } else {
                    ProgressView()
                }
            }
            .clipShape(.rect(cornerRadius: 12))
            .markdownImageSize(isLoaded ? picture.size : nil)
            .task {
                guard !isLoaded else {
                    return
                }
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled else {
                    return
                }
                Self.loaded.insert(picture.symbol)
                withAnimation {
                    isLoaded = true
                }
            }
    }
}
