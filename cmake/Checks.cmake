set(CLANKERD_COVERAGE_TOOLCHAIN nightly-2026-10-08 CACHE STRING "Rust branch coverage toolchain")
set(check_env "CARGO_TARGET_DIR=${CLANKERD_CARGO_TARGET_DIR}" "CKBUILD_CHANNELS_FILE=${CKBUILD_CHANNELS_FILE}")
set(run_cargo "${Python3_EXECUTABLE}" "${CLANKERD_SOURCE_DIR}/cmake/scripts/run_cargo.py")
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
    list(APPEND check_env ${CLANKERD_HOST_ENV})
endif()
add_custom_target(test-build
    COMMAND "${Python3_EXECUTABLE}" -u -m unittest discover -q -s cmake/tests -p "test_*.py"
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
set(run_tests "${Python3_EXECUTABLE}" -u "${CLANKERD_SOURCE_DIR}/cmake/scripts/run-tests.py" "${CLANKERD_CARGO_EXECUTABLE}")
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
    add_custom_target(test-native
        COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "OUT=${CLANKERD_ARTIFACT_DIR}" ${run_tests} native --ignored --test-threads=1 vmctl::native_bind_semantics::
        DEPENDS build WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
elseif(CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux")
    set(linux_env ${check_env})
    if(CMAKE_HOST_SYSTEM_PROCESSOR MATCHES "^(aarch64|arm64)$" AND TARGET guest-management-environment)
        set(tools "${CLANKERD_WORK_DIR}/linux-test-tools")
        file(MAKE_DIRECTORY "${tools}")
        configure_file("${CLANKERD_SOURCE_DIR}/cmake/scripts/run-linux-test-tool.sh" "${tools}/run-tool" COPYONLY)
        file(CREATE_LINK "${CLANKERD_GUEST_MANAGEMENT_ENVIRONMENT_DIR}" "${tools}/guest-management-environment" SYMBOLIC)
        foreach(tool mke2fs e2fsck resize2fs debugfs)
            file(CREATE_LINK run-tool "${tools}/${tool}" SYMBOLIC)
        endforeach()
        list(APPEND linux_env "CLANKERD_INTERNAL_TEST_TOOLS=${tools}")
        set(linux_prerequisites guest-management-environment)
    endif()
    set(test_env ${linux_env})
    set(test_prerequisites ${linux_prerequisites})
    add_custom_target(test-native COMMAND "${CMAKE_COMMAND}" -E echo "Native VM tests require Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
else()
    add_custom_target(test-native COMMAND "${CMAKE_COMMAND}" -E echo "Developer checks require Linux or macOS" COMMAND "${CMAKE_COMMAND}" -E false)
endif()
if(CMAKE_HOST_SYSTEM_NAME MATCHES "^(Linux|Darwin)$")
find_program(CLANKERD_CLANG_FORMAT_EXECUTABLE NAMES clang-format)
if(NOT CLANKERD_CLANG_FORMAT_EXECUTABLE)
    set(CLANKERD_CLANG_FORMAT_EXECUTABLE clang-format)
endif()
set(c_sources
    crates/clankerd-network/src/vmnet.c
    crates/clankerd-network/src/vmnet-abi.h
    crates/clankerd-network-ipc/src/xpc.c)
add_custom_target(format-c
    COMMAND "${CLANKERD_CLANG_FORMAT_EXECUTABLE}" --style=file -i ${c_sources}
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
add_custom_target(lint-c-format
    COMMAND "${CLANKERD_CLANG_FORMAT_EXECUTABLE}" --style=file --dry-run --Werror ${c_sources}
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
add_custom_target(lint-generated
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} ${run_cargo} --check-one-copy
    COMMAND "${CMAKE_COMMAND}" -E remove_directory "${CMAKE_BINARY_DIR}/generated/clankerd-ffi/src"
    COMMAND "${CMAKE_COMMAND}" -E remove_directory "${CMAKE_BINARY_DIR}/generated/swift"
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} ${run_cargo} "${CLANKERD_CARGO_EXECUTABLE}" build --locked --workspace --all-targets
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "${CLANKERD_CARGO_TARGET_DIR}/debug/clankerd-ffi-gen" --output-dir "${CMAKE_BINARY_DIR}/generated/clankerd-ffi/src"
    COMMAND "${Python3_EXECUTABLE}" cmake/scripts/check-generated.py "${CLANKERD_SOURCE_DIR}/crates/clankerd-ffi/src" "${CMAKE_BINARY_DIR}/generated/clankerd-ffi/src"
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "${CLANKERD_CARGO_TARGET_DIR}/debug/uniffi-bindgen" generate --language swift --no-format --out-dir "${CMAKE_BINARY_DIR}/generated/swift" "${CLANKERD_CARGO_TARGET_DIR}/debug/libclankerd_ffi.a"
    COMMAND "${Python3_EXECUTABLE}" cmake/scripts/check-swift.py "${CMAKE_BINARY_DIR}/generated/swift" "${CLANKERD_SOURCE_DIR}/swift/ClankerdFFI"
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
add_custom_target(lint-app-generated
    COMMAND "${CMAKE_COMMAND}" -E remove_directory "${CMAKE_BINARY_DIR}/generated/roger-roger"
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} ${run_cargo} "${CLANKERD_CARGO_EXECUTABLE}" build --locked -p clankerd-app-gen
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "${CLANKERD_CARGO_TARGET_DIR}/debug/clankerd-app-gen" --output-dir "${CMAKE_BINARY_DIR}/generated/roger-roger" --check-sources swift/RogerRoger/Sources/RogerRoger
    COMMAND "${Python3_EXECUTABLE}" cmake/scripts/check-generated.py "${CLANKERD_SOURCE_DIR}/swift/RogerRoger/Sources/RogerRoger/Generated" "${CMAKE_BINARY_DIR}/generated/roger-roger"
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
add_custom_target(generate-app
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} ${run_cargo} "${CLANKERD_CARGO_EXECUTABLE}" build --locked -p clankerd-app-gen
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "${CLANKERD_CARGO_TARGET_DIR}/debug/clankerd-app-gen" --output-dir "${CLANKERD_SOURCE_DIR}/swift/RogerRoger/Sources/RogerRoger/Generated"
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
add_custom_target(lint
    DEPENDS lint-c-format lint-generated lint-app-generated
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "${CLANKERD_CARGO_EXECUTABLE}" fmt --all -- --check
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} ${run_cargo} "${CLANKERD_CARGO_EXECUTABLE}" clippy --locked --workspace --all-targets -- -D warnings
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} ${run_cargo} --check-one-copy
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} ${run_cargo} --warn-if-large
    COMMAND "${Python3_EXECUTABLE}" cmake/scripts/check-tests.py
    COMMAND "${Python3_EXECUTABLE}" cmake/scripts/check-stories.py swift/StoryWalk/stories
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
    set(test_env ${check_env})
endif()
add_custom_target(check
    COMMAND "${CMAKE_COMMAND}" -E env ${test_env} ${run_tests} code --changed
    DEPENDS lint ${test_prerequisites} WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
add_custom_target(test-code
    COMMAND "${CMAKE_COMMAND}" -E env ${test_env} ${run_tests} code
    DEPENDS lint ${test_prerequisites} WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
add_custom_target(test-end-to-end
    COMMAND "${CMAKE_COMMAND}" -E env ${test_env} ${run_tests} end-to-end
    DEPENDS ${test_prerequisites} WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux")
    add_custom_target(test-code-superuser
        COMMAND "${CMAKE_COMMAND}" -E env ${test_env} ${run_tests} code --superuser
        DEPENDS ${test_prerequisites} WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
    add_custom_target(test-end-to-end-superuser
        COMMAND "${CMAKE_COMMAND}" -E env ${test_env} ${run_tests} end-to-end --superuser
        DEPENDS ${test_prerequisites} WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
else()
    foreach(target test-code-superuser test-end-to-end-superuser)
        add_custom_target(${target} COMMAND "${CMAKE_COMMAND}" -E echo "Superuser tests require Linux" COMMAND "${CMAKE_COMMAND}" -E false)
    endforeach()
endif()
else()
foreach(target check test-code test-end-to-end test-code-superuser test-end-to-end-superuser)
    add_custom_target(${target} COMMAND "${CMAKE_COMMAND}" -E echo "Developer checks require Linux or macOS" COMMAND "${CMAKE_COMMAND}" -E false)
endforeach()
add_custom_target(lint COMMAND "${CMAKE_COMMAND}" -E echo "Developer checks require Linux or macOS" COMMAND "${CMAKE_COMMAND}" -E false)
endif()
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Linux")
add_custom_target(coverage-setup COMMAND rustup toolchain install "${CLANKERD_COVERAGE_TOOLCHAIN}" --profile minimal --component llvm-tools-preview USES_TERMINAL VERBATIM)
add_custom_target(coverage COMMAND "${CMAKE_COMMAND}" -E env ${linux_env} "RUST_COVERAGE_TOOLCHAIN=${CLANKERD_COVERAGE_TOOLCHAIN}" "${Python3_EXECUTABLE}" cmake/scripts/rust-coverage.py DEPENDS coverage-setup ${linux_prerequisites} WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
else()
add_custom_target(coverage-setup COMMAND "${CMAKE_COMMAND}" -E echo "Coverage requires Linux" COMMAND "${CMAKE_COMMAND}" -E false)
add_custom_target(coverage COMMAND "${CMAKE_COMMAND}" -E echo "Coverage requires Linux" COMMAND "${CMAKE_COMMAND}" -E false)
endif()
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
    add_custom_target(verify-host-lifecycle
        COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "OUT=${CLANKERD_ARTIFACT_DIR}"
            ${run_tests} native vmctl::native_verification::lifecycle_preserves_machine_after_workload_exit_and_disk_across_boots --exact --ignored --nocapture --test-threads=1
        DEPENDS build WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
    add_custom_target(verify-host-networking
        COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "OUT=${CLANKERD_ARTIFACT_DIR}"
            ${run_tests} native vmctl::native_verification::networking_check_reports_address_timing_reuse_and_idle_silence --exact --ignored --nocapture --test-threads=1
        DEPENDS build WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
    add_custom_target(verify-host-mcp
        COMMAND "${Python3_EXECUTABLE}" cmake/scripts/smoke-mcp.py "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/${CKBUILD_MCP_PROGRAM}"
        DEPENDS build WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
    set(CLANKERD_MCP_HOST_ONLY_SUBNET "192.168.231.0/24" CACHE STRING "Unused IPv4 subnet for the host-only MCP test")
    add_custom_target(verify-host-mcp-host-only
        COMMAND "${Python3_EXECUTABLE}" cmake/scripts/smoke-mcp.py "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/${CKBUILD_MCP_PROGRAM}"
            --host-only-subnet "${CLANKERD_MCP_HOST_ONLY_SUBNET}"
        DEPENDS build WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
    # clankerd-ffi smoke: static lib + UniFFI Swift generation + swift build
    # only (no XCFramework, no xcodebuild). The checked-in Swift package is
    # copied to a staging tree, regenerated from the freshly built library,
    # and built there so the source tree is never written by the target.
    add_custom_target(verify-ffi-smoke
        COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "${CLANKERD_CARGO_EXECUTABLE}" build --locked --release --workspace
        COMMAND "${CMAKE_COMMAND}" -E remove_directory "${CMAKE_BINARY_DIR}/swift/ClankerdFFI"
        COMMAND "${CMAKE_COMMAND}" -E remove_directory "${CMAKE_BINARY_DIR}/swift/generated"
        COMMAND "${CMAKE_COMMAND}" -E copy_directory "${CLANKERD_SOURCE_DIR}/swift/ClankerdFFI" "${CMAKE_BINARY_DIR}/swift/ClankerdFFI"
        COMMAND "${CLANKERD_CARGO_TARGET_DIR}/release/uniffi-bindgen" generate --language swift --no-format --out-dir "${CMAKE_BINARY_DIR}/swift/generated" "${CLANKERD_CARGO_TARGET_DIR}/release/libclankerd_ffi.a"
        COMMAND "${Python3_EXECUTABLE}" cmake/scripts/check-swift.py "${CMAKE_BINARY_DIR}/swift/generated" "${CLANKERD_SOURCE_DIR}/swift/ClankerdFFI"
        COMMAND "${CMAKE_COMMAND}" -E copy "${CMAKE_BINARY_DIR}/swift/generated/clankerd_ffi.swift" "${CMAKE_BINARY_DIR}/swift/ClankerdFFI/Sources/ClankerdFFI/"
        COMMAND "${CMAKE_COMMAND}" -E copy "${CMAKE_BINARY_DIR}/swift/generated/clankerd_commands.swift" "${CMAKE_BINARY_DIR}/swift/ClankerdFFI/Sources/ClankerdFFI/"
        COMMAND "${CMAKE_COMMAND}" -E copy "${CMAKE_BINARY_DIR}/swift/generated/clankerd_ffiFFI.h" "${CMAKE_BINARY_DIR}/swift/ClankerdFFI/Sources/ClankerdFFIFFI/include/"
        COMMAND "${CMAKE_COMMAND}" -E copy "${CMAKE_BINARY_DIR}/swift/generated/clankerd_ffiFFI.modulemap" "${CMAKE_BINARY_DIR}/swift/ClankerdFFI/Sources/ClankerdFFIFFI/include/module.modulemap"
        COMMAND "${CMAKE_COMMAND}" -E copy "${CMAKE_BINARY_DIR}/swift/generated/clankerd_commandsFFI.h" "${CMAKE_BINARY_DIR}/swift/ClankerdFFI/Sources/ClankerdCommandsFFI/include/"
        COMMAND "${CMAKE_COMMAND}" -E copy "${CMAKE_BINARY_DIR}/swift/generated/clankerd_commandsFFI.modulemap" "${CMAKE_BINARY_DIR}/swift/ClankerdFFI/Sources/ClankerdCommandsFFI/include/module.modulemap"
        COMMAND swift build --package-path "${CMAKE_BINARY_DIR}/swift/ClankerdFFI" -Xlinker "-L${CLANKERD_CARGO_TARGET_DIR}/release"
        WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
else()
    add_custom_target(verify-host-lifecycle COMMAND "${CMAKE_COMMAND}" -E echo "Native verification requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    add_custom_target(verify-host-networking COMMAND "${CMAKE_COMMAND}" -E echo "Native verification requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    add_custom_target(verify-host-mcp COMMAND "${CMAKE_COMMAND}" -E echo "Native verification requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    add_custom_target(verify-host-mcp-host-only COMMAND "${CMAKE_COMMAND}" -E echo "Native verification requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    add_custom_target(verify-ffi-smoke COMMAND "${CMAKE_COMMAND}" -E echo "verify-ffi-smoke requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
endif()
