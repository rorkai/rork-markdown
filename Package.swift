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
            url: "https://github.com/rorkai/rork-markdown/releases/download/0.1.0-beta.29/CRorkMarkdown.xcframework.zip",
            checksum: "526177d0449670d11cbb56280f4b63d341071a56c59e9cff9db4ed6ab13f46a4"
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
