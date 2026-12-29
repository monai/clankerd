// swift-tools-version: 5.9
import PackageDescription

// UniFFI Swift bindings for the `clankerd-ffi` static library.
// The generated Swift and C headers live under Sources/; the two C
// targets expose the low-level FFI modules `clankerd_ffiFFI` and
// `clankerd_commandsFFI` (the latter holds the commands crate's result
// records). The static library itself is built by the CMake
// `clankerd-ffi-smoke` target and linked with `-L` on `swift build`; there is
// no XCFramework and no `xcodebuild`.
let package = Package(
    name: "ClankerdFFI",
    platforms: [.macOS(.v13)],
    products: [
        .library(name: "ClankerdFFI", targets: ["ClankerdFFI"]),
    ],
    targets: [
        .target(
            name: "ClankerdFFIFFI",
            path: "Sources/ClankerdFFIFFI",
            linkerSettings: [.linkedLibrary("clankerd_ffi")]
        ),
        .target(
            name: "ClankerdCommandsFFI",
            path: "Sources/ClankerdCommandsFFI"
        ),
        .target(
            name: "ClankerdFFI",
            dependencies: ["ClankerdFFIFFI", "ClankerdCommandsFFI"],
            path: "Sources/ClankerdFFI"
        ),
        .executableTarget(
            name: "clankerd-ffi-smoke",
            dependencies: ["ClankerdFFI"],
            path: "Sources/clankerd-ffi-smoke"
        ),
    ]
)
