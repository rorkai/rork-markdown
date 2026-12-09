// swift-tools-version: 6.2

import PackageDescription

let swiftSettings: [SwiftSetting] = [
    .enableUpcomingFeature("ExistentialAny"),
    .enableUpcomingFeature("InternalImportsByDefault"),
    .enableUpcomingFeature("MemberImportVisibility"),
    .treatAllWarnings(as: .error),
]

let package = Package(
    name: "rork-markdown-tools",
    platforms: [.macOS(.v15)],
    products: [
        .executable(name: "check-swift", targets: ["check-swift"]),
        .executable(name: "check-text", targets: ["check-text"]),
    ],
    dependencies: [
        .package(url: "https://github.com/swiftlang/swift-markdown.git", exact: "0.9.0"),
        .package(url: "https://github.com/swiftlang/swift-syntax.git", exact: "604.0.0"),
    ],
    targets: [
        .target(
            name: "RepositoryRules",
            dependencies: [.product(name: "Markdown", package: "swift-markdown")],
            swiftSettings: swiftSettings
        ),
        .target(
            name: "SwiftRules",
            dependencies: [
                "RepositoryRules",
                .product(name: "SwiftParser", package: "swift-syntax"),
                .product(name: "SwiftSyntax", package: "swift-syntax"),
            ],
            swiftSettings: swiftSettings
        ),
        .executableTarget(
            name: "check-text",
            dependencies: ["RepositoryRules"],
            swiftSettings: swiftSettings
        ),
        .executableTarget(
            name: "check-swift",
            dependencies: ["RepositoryRules", "SwiftRules"],
            swiftSettings: swiftSettings
        ),
        .testTarget(
            name: "RepositoryRulesTests",
            dependencies: ["RepositoryRules"],
            swiftSettings: swiftSettings
        ),
        .testTarget(
            name: "SwiftRulesTests",
            dependencies: ["RepositoryRules", "SwiftRules"],
            swiftSettings: swiftSettings
        ),
    ],
    swiftLanguageModes: [.v6]
)
