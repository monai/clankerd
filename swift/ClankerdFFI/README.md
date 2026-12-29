# ClankerdFFI

SwiftPM package holding the UniFFI-generated Swift bindings and module
maps for the `clankerd-ffi` static library, plus the `clankerd-ffi-smoke`
executable, which calls `networkLs` and prints one virtual network
name per line.

The generated files under `Sources/` are committed. The CMake
`clankerd-ffi-smoke` target (macOS only) rebuilds the static library, runs
UniFFI's Swift generator into a staging copy of this package, and runs
`swift build` there — no XCFramework, no `xcodebuild`.
