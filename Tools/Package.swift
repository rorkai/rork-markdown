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
        .executable(name: "check-swift", targets: ["check-swift"])
    ],
    dependencies: [
        .package(url: "https://github.com/swiftlang/swift-syntax.git", exact: "604.0.0")
    ],
    targets: [
        .target(
            name: "RepositoryRules",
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
            name: "check-swift",
            dependencies: ["RepositoryRules", "SwiftRules"],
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
