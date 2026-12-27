import RorkMarkdown
import SwiftUI
import UIKit

/// An app that depends on a released version of the package and on nothing else in the repository.
///
/// `make check-release` builds it against the package that the release would publish and launches
/// it on a simulator. The app shows a document, writes what VoiceOver reads of it to
/// `release-check.txt` in its temporary directory and quits.
@main
struct ReleaseCheckApp: App {
    var body: some Scene {
        WindowGroup {
            Markdown("The total is $t = p \\cdot n$.\n\n```swift\nlet total = price * count\n```")
                .padding()
                .task {
                    await writeLabels()
                }
        }
    }

    /// Waits until the document has elements for VoiceOver, for at most 10 seconds, and writes
    /// their labels.
    private func writeLabels() async {
        var labels: [String] = []
        for _ in 0..<100 where labels.isEmpty {
            try? await Task.sleep(for: .milliseconds(100))
            labels = UIApplication.shared.connectedScenes
                .compactMap { ($0 as? UIWindowScene)?.keyWindow }
                .flatMap(Self.labels(in:))
        }
        let file = FileManager.default.temporaryDirectory.appending(path: "release-check.txt")
        do {
            try labels.joined(separator: "\n").write(to: file, atomically: true, encoding: .utf8)
        } catch {
            print("The app could not write \(file.path): \(error).")
            exit(EXIT_FAILURE)
        }
        exit(EXIT_SUCCESS)
    }

    private static func labels(in view: UIView) -> [String] {
        let elements = (view.accessibilityElements ?? []).compactMap {
            ($0 as? UIAccessibilityElement)?.accessibilityLabel
        }
        return elements + view.subviews.flatMap(labels(in:))
    }
}
