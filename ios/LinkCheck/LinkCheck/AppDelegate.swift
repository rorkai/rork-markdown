import Darwin
import UIKit

/// Opens the one scene that runs the link check.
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

/// Runs the link check when the scene connects, prints the outcome and quits.
///
/// `make check-link` launches the app on a simulator and passes when the app prints
/// `LINK-CHECK passed`.
final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options: UIScene.ConnectionOptions
    ) {
        let failures = LinkCheck.failures()
        if failures.isEmpty {
            print("LINK-CHECK passed")
        }
        for failure in failures {
            print("LINK-CHECK failed, because \(failure).")
        }
        exit(failures.isEmpty ? EXIT_SUCCESS : EXIT_FAILURE)
    }
}
