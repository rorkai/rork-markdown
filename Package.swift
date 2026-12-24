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
            url: "https://github.com/rorkai/rork-markdown/releases/download/0.1.0-beta.2/CRorkMarkdown.xcframework.zip",
            checksum: "d2f0a48e8a4ba54db7822ebb8094a6948710b64223dea346bc4336ada1f71972"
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
