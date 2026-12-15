// swift-tools-version: 6.2
import PackageDescription

let nonisolatedApproachableSettings: [SwiftSetting] = [
    .enableUpcomingFeature("NonisolatedNonsendingByDefault"),
    .enableUpcomingFeature("InferIsolatedConformances"),
]

let mainActorApproachableSettings: [SwiftSetting] = [
    .defaultIsolation(MainActor.self),
    .enableUpcomingFeature("NonisolatedNonsendingByDefault"),
    .enableUpcomingFeature("InferIsolatedConformances"),
]

let package = Package(
    name: "CubbyIOS",
    platforms: [
        .iOS(.v17),
        .macOS(.v14),
    ],
    products: [
        .library(name: "CubbyClient", targets: ["CubbyClient"]),
        .library(name: "CubbyFaceCoreML", targets: ["CubbyFaceCoreML"]),
        .library(name: "CubbyShareExtensionCore", targets: ["CubbyShareExtensionCore"]),
        .library(name: "CubbySync", targets: ["CubbySync"]),
        .library(name: "CubbyGemini", targets: ["CubbyGemini"]),
        .library(name: "CubbyAppCore", targets: ["CubbyAppCore"]),
        .executable(name: "cubby-face-worker", targets: ["CubbyFaceWorker"]),
    ],
    targets: [
        .binaryTarget(
            name: "CubbyCoreFFIInternal",
            path: "Frameworks/CubbyCore.xcframework"
        ),
        .target(
            name: "CubbyCoreFFI",
            dependencies: ["CubbyCoreFFIInternal"],
            path: "Packages/CubbyCoreFFI/Sources/CubbyCoreFFI",
            swiftSettings: nonisolatedApproachableSettings
        ),
        .target(
            name: "CubbyShareStaging",
            dependencies: [],
            path: "Sources/CubbyShareStaging",
            swiftSettings: nonisolatedApproachableSettings
        ),
        .target(
            name: "CubbyClient",
            dependencies: ["CubbyCoreFFI", "CubbyShareStaging"],
            path: "Sources/CubbyClient",
            swiftSettings: nonisolatedApproachableSettings
        ),
        .target(
            name: "CubbyFaceCoreML",
            dependencies: [],
            path: "Sources/CubbyFaceCoreML",
            resources: [
                .copy("Resources/Models"),
            ],
            swiftSettings: nonisolatedApproachableSettings
        ),
        .executableTarget(
            name: "CubbyFaceWorker",
            dependencies: ["CubbyFaceCoreML"],
            path: "Sources/CubbyFaceWorker",
            swiftSettings: nonisolatedApproachableSettings
        ),
        .target(
            name: "CubbyShareExtensionCore",
            dependencies: ["CubbyShareStaging"],
            path: "Sources/CubbyShareExtensionCore",
            swiftSettings: mainActorApproachableSettings
        ),
        .target(
            name: "CubbySync",
            dependencies: ["CubbyClient"],
            path: "Sources/CubbySync",
            swiftSettings: mainActorApproachableSettings
        ),
        .target(
            name: "CubbyGemini",
            dependencies: ["CubbyClient"],
            path: "Sources/CubbyGemini",
            swiftSettings: mainActorApproachableSettings
        ),
        .target(
            name: "CubbyAppCore",
            dependencies: ["CubbyClient", "CubbyFaceCoreML", "CubbySync", "CubbyGemini"],
            path: "Sources/CubbyAppCore",
            swiftSettings: mainActorApproachableSettings
        ),
        .testTarget(
            name: "CubbyClientTests",
            dependencies: ["CubbyClient", "CubbyAppCore"],
            path: "Tests/CubbyClientTests",
            swiftSettings: nonisolatedApproachableSettings
        ),
        .testTarget(
            name: "CubbySyncTests",
            dependencies: ["CubbySync", "CubbyClient"],
            path: "Tests/CubbySyncTests",
            swiftSettings: mainActorApproachableSettings
        ),
        .testTarget(
            name: "CubbyGeminiTests",
            dependencies: ["CubbyGemini", "CubbyClient"],
            path: "Tests/CubbyGeminiTests",
            swiftSettings: mainActorApproachableSettings
        ),
        .testTarget(
            name: "CubbyShareExtensionTests",
            dependencies: ["CubbyShareExtensionCore", "CubbyShareStaging"],
            path: "Tests/CubbyShareExtensionTests",
            swiftSettings: mainActorApproachableSettings
        ),
        .testTarget(
            name: "CubbyFaceCoreMLTests",
            dependencies: ["CubbyFaceCoreML"],
            path: "Tests/CubbyFaceCoreMLTests",
            resources: [
                .copy("Fixtures"),
            ],
            swiftSettings: nonisolatedApproachableSettings
        ),
        .testTarget(
            name: "CubbyAppCoreTests",
            dependencies: ["CubbyAppCore", "CubbyClient", "CubbyFaceCoreML", "CubbySync", "CubbyGemini"],
            path: "Tests/CubbyAppCoreTests",
            swiftSettings: mainActorApproachableSettings
        ),
    ],
    swiftLanguageModes: [.v6]
)
