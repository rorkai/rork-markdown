@_spi(TextEngine) import RorkMarkdown
import SwiftUI

@main
struct DemoApp: App {
    /// Draws the text with Metal when the app launches with `-metal 1`, and lays it out with
    /// TextKit when it launches with `-core 0`.
    init() {
        Markdown.drawsTextWithMetal = UserDefaults.standard.bool(forKey: "metal")
        Markdown.laysOutTextWithCore = UserDefaults.standard.string(forKey: "core") != "0"
    }

    var body: some Scene {
        WindowGroup {
            ChatView(conversation: Conversation(scenario: DemoScenario.fromLaunchArguments()))
        }
    }
}
