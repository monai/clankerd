#!/bin/sh
# Usage: swift-with-engine.sh <libclankerd_ffi.a> <swift args...>
# SwiftPM does not track the static library passed with -L, so a Rust-only change would leave the
# old engine linked. The library's digest in a compiler flag changes the build signature exactly
# when the library changes, which relinks; an unchanged library leaves the build a no-op.
lib=$1
shift
exec swift "$@" -Xswiftc "-DCLANKERD_ENGINE_$(shasum -a 256 "$lib" | cut -c1-16)"
