import SwiftUI
import UIKit

extension View {
    /// Writes what VoiceOver reads of the window to `release-check.txt` in the temporary directory of
    /// the app, and quits the app.
    ///
    /// It waits for at most 10 seconds until a document has elements for VoiceOver.
    func writesLabelsAndQuits() -> some View {
        task {
            var labels: [String] = []
            for _ in 0..<100 where labels.isEmpty {
                try? await Task.sleep(for: .milliseconds(100))
                labels = UIApplication.shared.connectedScenes
                    .compactMap { ($0 as? UIWindowScene)?.keyWindow }
                    .flatMap(\.labels)
            }
            let file = FileManager.default.temporaryDirectory.appending(path: "release-check.txt")
            do {
                try labels.joined(separator: "\n")
                    .write(to: file, atomically: true, encoding: .utf8)
            } catch {
                print("The app could not write \(file.path): \(error).")
                exit(EXIT_FAILURE)
            }
            exit(EXIT_SUCCESS)
        }
    }
}

extension UIView {
    /// The labels of the elements for VoiceOver in the view and the views below it.
    fileprivate var labels: [String] {
        let elements = (accessibilityElements ?? []).compactMap {
            ($0 as? UIAccessibilityElement)?.accessibilityLabel
        }
        return elements + subviews.flatMap(\.labels)
    }
}
