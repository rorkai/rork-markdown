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
            url: "https://github.com/rorkai/rork-markdown/releases/download/0.1.0-beta.20/CRorkMarkdown.xcframework.zip",
            checksum: "2d91f2ca06000c23866a30523ca68c675033fb8bf3f5eaa346884dd023144ff3"
        ),
        .target(
            name: "RorkMarkdown",
            dependencies: ["CRorkMarkdown"],
            path: "ios/Sources/RorkMarkdown",
            resources: [.process("Localizable.xcstrings")],
            swiftSettings: swiftSettings
        ),
        .testTarget(
            name: "RorkMarkdownTests",
            dependencies: ["RorkMarkdown"],
            path: "ios/Tests/RorkMarkdownTests",
            exclude: ["Fixtures"],
            swiftSettings: swiftSettings
        ),
    ],
    swiftLanguageModes: [.v6]
)
