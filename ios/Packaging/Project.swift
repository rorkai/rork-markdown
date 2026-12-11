import ProjectDescription

/// The app to generate, from `TUIST_APP`.
///
/// Each app gets a project of its own, because the stream-only baseline resolves rork-stream by
/// its release URL and some options resolve a local copy of the same package, and one project
/// cannot hold both.
let appName = Environment.app.getString(default: "Empty")

/// The build of the core to link, from `TUIST_VARIANT`, which is `plain`, `injection` or `abort`.
let variant = Environment.variant.getString(default: "plain")

/// The prefix of every bundle identifier, from `TUIST_BUNDLE_PREFIX`.
let bundlePrefix = Environment.bundlePrefix.getString(default: "dev.rorkmarkdown.packaging")

/// The xcframeworks that `scripts/build-frameworks.sh` writes for the variant.
let frameworks = "../../.build/packaging/frameworks/\(variant)"

/// rork-stream 0.4.0 as an app gets it, by URL with the release's own xcframework.
let rorkStreamRelease = Package.package(
    url: "https://github.com/rorkai/rork-stream",
    .exact("0.4.0")
)

/// A copy of rork-stream 0.4.0 that `scripts/build-frameworks.sh` prepared for one app, with the
/// release's library repackaged the way that app's option needs.
func rorkStreamCopy(_ app: String) -> Package {
    .local(path: "../../.build/packaging/packages/\(variant)/\(app)/rork-stream")
}

/// What one app links and whether it calls the core.
struct AppSpec {
    let packages: [Package]
    let dependencies: [TargetDependency]
    let callsCore: Bool
}

let rorkStream = TargetDependency.package(product: "RorkStream")

let specs: [String: AppSpec] = [
    "Empty": AppSpec(packages: [], dependencies: [], callsCore: false),
    "StreamOnly": AppSpec(
        packages: [rorkStreamRelease],
        dependencies: [rorkStream],
        callsCore: false
    ),
    "PrelinkedCore": AppSpec(
        packages: [rorkStreamRelease],
        dependencies: [
            rorkStream, .xcframework(path: "\(frameworks)/static/CRorkMarkdown.xcframework"),
        ],
        callsCore: true
    ),
    "PrelinkedBoth": AppSpec(
        packages: [rorkStreamCopy("PrelinkedBoth")],
        dependencies: [
            rorkStream, .xcframework(path: "\(frameworks)/static/CRorkMarkdown.xcframework"),
        ],
        callsCore: true
    ),
    "Dynamic": AppSpec(
        packages: [rorkStreamCopy("Dynamic")],
        dependencies: [
            rorkStream, .xcframework(path: "\(frameworks)/dynamic/CRorkMarkdown.xcframework"),
        ],
        callsCore: true
    ),
]

let spec = specs[appName] ?? AppSpec(packages: [], dependencies: [], callsCore: false)

let sources: SourceFilesList =
    switch (appName, spec.callsCore) {
    case ("Empty", _): ["Shared/**", "Empty/**"]
    case (_, true): ["Shared/**", "Consumer/**", "../PanicChecks/PanicChecks.swift"]
    case (_, false): ["Shared/**", "Consumer/**"]
    }

let settings: SettingsDictionary = [
    "SWIFT_VERSION": "6.0",
    "SWIFT_TREAT_WARNINGS_AS_ERRORS": "YES",
    "SWIFT_ACTIVE_COMPILATION_CONDITIONS": spec.callsCore ? "$(inherited) CORE" : "$(inherited)",
    "MARKETING_VERSION": "0.1",
    "CURRENT_PROJECT_VERSION": "1",
    "EXCLUDED_ARCHS[sdk=iphonesimulator*]": "x86_64",
    "LD_GENERATE_MAP_FILE": "YES",
    "LD_MAP_FILE_PATH": "$(BUILD_DIR)/LinkMaps/$(TARGET_NAME)-$(PLATFORM_NAME).txt",
]

let project = Project(
    name: "Packaging",
    packages: spec.packages,
    targets: [
        .target(
            name: appName,
            destinations: [.iPhone],
            product: .app,
            bundleId: "\(bundlePrefix).\(appName.lowercased())",
            deploymentTargets: .iOS("26.0"),
            infoPlist: .extendingDefault(with: [
                "CFBundleName": .string(appName),
                "UILaunchScreen": [:],
                "UISupportedInterfaceOrientations": ["UIInterfaceOrientationPortrait"],
                "NSAppTransportSecurity": ["NSAllowsLocalNetworking": true],
                "NSLocalNetworkUsageDescription":
                    "The app streams from a test sender on your network.",
            ]),
            sources: sources,
            dependencies: spec.dependencies,
            settings: .settings(base: settings)
        )
    ]
)
