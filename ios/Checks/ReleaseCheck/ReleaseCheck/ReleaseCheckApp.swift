import RorkMarkdown
import SwiftUI

/// An app that depends on a released version of `RorkMarkdown` and on nothing else in the repository.
///
/// `make check-release` builds it against the package that the release would publish and launches
/// it on a simulator.
@main
struct ReleaseCheckApp: App {
    var body: some Scene {
        WindowGroup {
            Markdown("The total is $t = p \\cdot n$.\n\n```swift\nlet total = price * count\n```")
                .padding()
                .writesLabelsAndQuits()
        }
    }
}
