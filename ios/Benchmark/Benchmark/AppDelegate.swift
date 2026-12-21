import RorkMarkdown
import UIKit

/// Starts the benchmark in a single window.
@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        configurationForConnecting session: UISceneSession,
        options: UIScene.ConnectionOptions
    ) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = SceneDelegate.self
        return configuration
    }
}

/// Shows the benchmark's view controller.
final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?

    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options: UIScene.ConnectionOptions
    ) {
        guard let scene = scene as? UIWindowScene else {
            return
        }
        let arguments = ProcessInfo.processInfo.arguments
        MarkdownSurfaceView.drawsTextWithMetalByDefault = Scenario.drawsTextWithMetal(arguments)
        if let lead = Scenario.codeImageLead(arguments) {
            CodeTextLayer.lead = lead
        }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = BenchmarkViewController(scenarios: Scenario.parse(arguments))
        window.makeKeyAndVisible()
        self.window = window
    }
}
