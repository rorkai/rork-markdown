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

/// Runs the link check when the scene connects, writes the outcome to a file, prints it and
/// quits.
///
/// `make check-link` launches the app on a simulator and passes when `link-check.txt` in the
/// app's temporary directory says `LINK-CHECK passed`. The check reads the file rather than the
/// app's output, because in a CI run on iOS 27.2 on 2026-12-13, the console that `simctl launch`
/// relays lost what the app printed just before it quit.
final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options: UIScene.ConnectionOptions
    ) {
        let failures = LinkCheck.failures()
        let lines =
            failures.isEmpty
            ? ["LINK-CHECK passed"] : failures.map { "LINK-CHECK failed, because \($0)." }
        let outcome = lines.map { $0 + "\n" }.joined()
        let file = FileManager.default.temporaryDirectory.appending(path: "link-check.txt")
        do {
            try outcome.write(to: file, atomically: true, encoding: .utf8)
        } catch {
            print("LINK-CHECK failed, because the app could not write \(file.path): \(error).")
            exit(EXIT_FAILURE)
        }
        print(outcome, terminator: "")
        exit(failures.isEmpty ? EXIT_SUCCESS : EXIT_FAILURE)
    }
}
