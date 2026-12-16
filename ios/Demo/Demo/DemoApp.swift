@_spi(TextEngine) import RorkMarkdown
import SwiftUI

@main
struct DemoApp: App {
    /// Draws the text with Metal when the app launches with `-metal 1`.
    init() {
        Markdown.drawsTextWithMetal = UserDefaults.standard.bool(forKey: "metal")
    }

    var body: some Scene {
        WindowGroup {
            ChatView(conversation: Conversation(scenario: DemoScenario.fromLaunchArguments()))
        }
    }
}
