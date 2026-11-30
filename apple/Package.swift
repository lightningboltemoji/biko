// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Biko",
    platforms: [.macOS(.v14)],
    products: [
        .executable(name: "Biko", targets: ["Biko"]),
        .executable(name: "BikoShare", targets: ["BikoShare"]),
    ],
    dependencies: [
        .package(url: "https://github.com/groue/GRDB.swift", from: "7.0.0"),
    ],
    targets: [
        // The Rust core (biko-swift), built by `make xcframework`.
        .binaryTarget(name: "BikoCoreFFI", path: "BikoCore.xcframework"),
        // UniFFI's generated Swift for it.
        .target(name: "BikoCore", dependencies: ["BikoCoreFFI"], path: "Sources/BikoCore"),
        // Everything but the views: the engine host, storage, Keychain, models, editor logic.
        .target(
            name: "BikoKit",
            dependencies: ["BikoCore", .product(name: "GRDB", package: "GRDB.swift")],
            path: "Sources/BikoKit"
        ),
        .executableTarget(name: "Biko", dependencies: ["BikoKit"], path: "Sources/Biko"),
        // The share extension: an app extension's entry point is NSExtensionMain.
        .executableTarget(
            name: "BikoShare",
            path: "Sources/BikoShare",
            linkerSettings: [.unsafeFlags(["-Xlinker", "-e", "-Xlinker", "_NSExtensionMain"])]
        ),
        .testTarget(
            name: "BikoKitTests",
            dependencies: ["BikoKit", .product(name: "GRDB", package: "GRDB.swift")],
            path: "Tests/BikoKitTests"
        ),
    ],
    swiftLanguageModes: [.v5]
)
