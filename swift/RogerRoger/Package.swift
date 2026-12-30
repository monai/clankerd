// swift-tools-version: 5.9
import PackageDescription

// The static library is linked with `-L` on `swift build`; CMake's
// `roger-roger-app` target builds it and assembles the .app.
let package = Package(
    name: "RogerRoger",
    platforms: [.macOS("15.0")],
    dependencies: [
        .package(path: "../ClankerdFFI"),
    ],
    targets: [
        .executableTarget(
            name: "RogerRoger",
            dependencies: [.product(name: "ClankerdFFI", package: "ClankerdFFI")],
            path: "Sources/RogerRoger"
        ),
    ]
)
