@_spi(TextEngine) import RorkMarkdown
import SwiftUI
import UIKit

/// Draws each image as one of ten photos with round corners.
///
/// The photos are in memory from the start, as in an app's cache, so each view shows its photo in
/// its first frame.
struct BenchmarkImageRenderer: MarkdownImageRenderer {
    /// The addresses of the photos.
    nonisolated static let addresses = (1...10).map { "photo\($0)" }

    private let photos: [String: UIImage]

    @MainActor
    init() {
        photos = Dictionary(
            uniqueKeysWithValues: Self.addresses.enumerated().map { ($1, Self.makePhoto($0)) }
        )
    }

    nonisolated func size(
        of image: MarkdownImage,
        in context: MarkdownImageContext
    ) -> MarkdownImageSize {
        .fixed(context.size(fitting: 3 / 2, maximumHeight: 240))
    }

    func makeBody(image: MarkdownImage) -> some View {
        BenchmarkPhotoView(photo: photos[image.source])
            .clipShape(.rect(cornerRadius: 12))
            .accessibilityLabel(image.alternativeText)
    }

    /// Draws a photo of 1,200 × 800 pixels.
    @MainActor
    private static func makePhoto(_ seed: Int) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let size = CGSize(width: 1_200, height: 800)
        return UIGraphicsImageRenderer(size: size, format: format).image { context in
            for row in 0..<40 {
                for column in 0..<60 {
                    let hue = CGFloat((row * column + seed * 17) % 100) / 100
                    UIColor(hue: hue, saturation: 0.6, brightness: 0.9, alpha: 1).setFill()
                    context.fill(CGRect(x: column * 20, y: row * 20, width: 20, height: 20))
                }
            }
        }
    }
}

/// A photo that fills its box over a placeholder, with the state that a view needs to load one.
private struct BenchmarkPhotoView: View {
    @State private var photo: UIImage?

    init(photo: UIImage?) {
        _photo = State(initialValue: photo)
    }

    var body: some View {
        Color(.secondarySystemFill)
            .overlay {
                if let photo {
                    Image(uiImage: photo)
                        .resizable()
                        .scaledToFill()
                }
            }
    }
}

/// The CPU time that the main thread takes to make the view of an image and lay it out hidden, as
/// a Markdown view does in its spare time before the image scrolls into view.
struct ImageViewTimes: Encodable {
    /// The time for the first view of the run, which also loads what SwiftUI needs for it.
    let firstMilliseconds: Double

    /// The median of the other views.
    let medianMilliseconds: Double

    /// The longest time for one of the other views.
    let longestMilliseconds: Double

    /// Makes the view of each image of a document that is laid out, one after another, or returns
    /// `nil` for a document with fewer than two images.
    ///
    /// - Parameters:
    ///   - document: The document.
    ///   - parent: The view that holds the views while they are measured.
    @MainActor
    init?(of document: MarkdownDocument, in parent: UIView) {
        guard let layout = document.storage?.layout else {
            return nil
        }
        let area = CGRect(x: 0, y: 0, width: layout.width, height: layout.height)
        var times = layout.images(in: area).map { image in
            let start = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
            let host = ImageHost(image, environment: nil)
            host.view.isHidden = true
            parent.addSubview(host.view)
            host.layout(at: image.frame.size)
            let end = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
            host.view.removeFromSuperview()
            return Double(end - start) / 1_000_000
        }
        guard times.count > 1 else {
            return nil
        }
        firstMilliseconds = times.removeFirst()
        times.sort()
        medianMilliseconds = times[times.count / 2]
        longestMilliseconds = times[times.count - 1]
    }
}
