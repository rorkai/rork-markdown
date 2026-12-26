import SwiftUI

@main
struct DemoApp: App {
    var body: some Scene {
        WindowGroup {
            ChatView(conversation: Conversation(scenario: DemoScenario.fromLaunchArguments()))
        }
    }
}
