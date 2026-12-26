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
        .library(name: "RorkMarkdown", targets: ["RorkMarkdown"])
    ],
    targets: [
        .binaryTarget(
            name: "CRorkMarkdown",
            url: "https://github.com/rorkai/rork-markdown/releases/download/0.1.0-beta.8/CRorkMarkdown.xcframework.zip",
            checksum: "ae51eb5c9027bb41f342214d7d467d35f36f13930050d1cd77b1b77a33bcfdc9"
        ),
        .target(
            name: "RorkMarkdown",
            dependencies: ["CRorkMarkdown"],
            path: "ios/RorkMarkdown",
            resources: [.process("Localizable.xcstrings")],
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
