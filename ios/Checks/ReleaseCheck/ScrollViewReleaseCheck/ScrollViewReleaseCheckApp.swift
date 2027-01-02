import RorkMarkdown
import RorkMarkdownScrollView
import SwiftUI

/// An app that depends on a released version of `RorkMarkdownScrollView` alone, which has to bring
/// `RorkMarkdown`, its resources and the core with it.
///
/// `make check-release` builds it against the package that the release would publish and launches
/// it on a simulator.
@main
struct ScrollViewReleaseCheckApp: App {
    var body: some Scene {
        WindowGroup {
            Markdown("The total is $t = p \\cdot n$.\n\n```swift\nlet total = price * count\n```")
                .padding()
                .writesLabelsAndQuits()
        }
    }
}
