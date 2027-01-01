// swift-tools-version: 6.2

import PackageDescription

let swiftSettings: [SwiftSetting] = [
    .enableUpcomingFeature("ExistentialAny"),
    .enableUpcomingFeature("InternalImportsByDefault"),
    .enableUpcomingFeature("MemberImportVisibility"),
]

let package = Package(
    name: "rork-markdown",
    defaultLocalization: "en",
    platforms: [.iOS(.v26)],
    products: [
        .library(name: "RorkMarkdown", targets: ["RorkMarkdown"]),
        .library(name: "RorkMarkdownScrollView", targets: ["RorkMarkdownScrollView"]),
    ],
    targets: [
        .binaryTarget(
            name: "CRorkMarkdown",
            path: ".build/xcframework/CRorkMarkdown.xcframework"
        ),
        .target(
            name: "RorkMarkdown",
            dependencies: ["CRorkMarkdown"],
            path: "ios/Sources/RorkMarkdown",
            resources: [.process("Localizable.xcstrings")],
            swiftSettings: swiftSettings
        ),
        .target(
            name: "RorkMarkdownScrollView",
            dependencies: ["RorkMarkdown", "CRorkMarkdown"],
            path: "ios/Sources/RorkMarkdownScrollView",
            swiftSettings: swiftSettings
        ),
        .testTarget(
            name: "RorkMarkdownTests",
            dependencies: ["RorkMarkdown", "RorkMarkdownScrollView"],
            path: "ios/Tests/RorkMarkdownTests",
            exclude: ["Fixtures"],
            swiftSettings: swiftSettings
        ),
    ],
    swiftLanguageModes: [.v6]
)
