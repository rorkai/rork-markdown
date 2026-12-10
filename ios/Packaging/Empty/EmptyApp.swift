import SwiftUI

/// An app that links neither library, which the size and launch measurements subtract.
@main
struct EmptyApp: App {
    var body: some Scene {
        WindowGroup {
            Text("Empty")
                .background(
                    FirstFrameProbe { milliseconds in
                        guard Harness.mode == "launch" else {
                            return
                        }
                        Harness.reportLaunch(milliseconds)
                        Harness.end()
                    }
                )
        }
    }
}
