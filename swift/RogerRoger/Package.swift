// swift-tools-version: 5.9
import PackageDescription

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
        .testTarget(name: "RogerRogerTests", dependencies: ["RogerRoger"], path: "Tests/RogerRogerTests"),
    ]
)
