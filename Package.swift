// swift-tools-version: 6.2

import PackageDescription

let swiftSettings: [SwiftSetting] = [
    .enableUpcomingFeature("ExistentialAny"),
    .enableUpcomingFeature("InternalImportsByDefault"),
    .enableUpcomingFeature("MemberImportVisibility"),
    .treatAllWarnings(as: .error),
]

let package = Package(
    name: "rork-markdown",
    platforms: [.iOS(.v26)],
    products: [
        .library(name: "RorkMarkdown", targets: ["RorkMarkdown"])
    ],
    targets: [
        .target(
            name: "RorkMarkdown",
            path: "ios/RorkMarkdown",
            swiftSettings: swiftSettings
        ),
        .testTarget(
            name: "RorkMarkdownTests",
            dependencies: ["RorkMarkdown"],
            path: "ios/RorkMarkdownTests",
            exclude: ["Fixtures"],
            swiftSettings: swiftSettings
        ),
    ],
    swiftLanguageModes: [.v6]
)
