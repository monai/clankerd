# Headless release, notarize and verify-package targets (macOS only).
# The release script runs at build time, after `build` has published the
# channel artifact, so a bad signing identity fails the release build
# with codesign's own error.
if(NOT CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
    add_custom_target(release COMMAND "${CMAKE_COMMAND}" -E echo "release requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    add_custom_target(notarize COMMAND "${CMAKE_COMMAND}" -E echo "notarize requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    add_custom_target(bundle-payload COMMAND "${CMAKE_COMMAND}" -E echo "bundle-payload requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    add_custom_target(verify-package COMMAND "${CMAKE_COMMAND}" -E echo "verify-package requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    return()
endif()

set(CLANKERD_BINARY_DIR "${CMAKE_BINARY_DIR}")
set(release_config "${CMAKE_BINARY_DIR}/ReleaseConfig.cmake")
set(config "")
foreach(variable Python3_EXECUTABLE CLANKERD_SOURCE_DIR CLANKERD_WORK_DIR CLANKERD_BINARY_DIR CLANKERD_ARTIFACT_DIR CLANKERD_INPUTS CLANKERD_INTERNAL_CHANNEL CLANKERD_CLI_PROGRAM CLANKERD_MCP_PROGRAM CLANKERD_SIGNING_PREFIX CLANKERD_DIRECTORY_NAME CLANKERD_HELPER_LABEL CLANKERD_HELPER_PROGRAM CLANKERD_HELPER_LOG CLANKERD_ROGER_ROGER_BUNDLE_ID CLANKERD_INTERNAL_SIGNING_IDENTITY CLANKERD_RELEASE_DIR CLANKERD_BUNDLE_DIR CLANKERD_APP_BUNDLE_NAME CLANKERD_BUNDLED_LIBRARIES)
    string(APPEND config "set(${variable} [==[${${variable}}]==])\n")
endforeach()
file(GENERATE OUTPUT "${release_config}" CONTENT "${config}")

add_custom_target(release
    COMMAND "${CMAKE_COMMAND}" "-DCONFIG=${release_config}" -P "${CLANKERD_SOURCE_DIR}/cmake/ReleaseBuild.cmake"
    DEPENDS build
    USES_TERMINAL VERBATIM)

add_custom_target(bundle-payload
    COMMAND "${CMAKE_COMMAND}" "-DCONFIG=${release_config}" -P "${CLANKERD_SOURCE_DIR}/cmake/BundlePayload.cmake"
    DEPENDS build
    USES_TERMINAL VERBATIM)

add_custom_target(notarize
    COMMAND "${CMAKE_COMMAND}" "-DCONFIG=${release_config}" -P "${CLANKERD_SOURCE_DIR}/cmake/Notarize.cmake"
    DEPENDS release
    USES_TERMINAL VERBATIM)

if(CLANKERD_INTERNAL_CHANNEL STREQUAL "stable")
    set(CLANKERD_OTHER_CHANNEL "dev")
else()
    set(CLANKERD_OTHER_CHANNEL "stable")
endif()
# The other channel's directories follow the same
# build/release-<channel> and build/bundle-<channel> rules.
add_custom_target(verify-package
    COMMAND "${Python3_EXECUTABLE}" "${CLANKERD_SOURCE_DIR}/cmake/scripts/verify-package.py"
        --source-dir "${CLANKERD_SOURCE_DIR}"
        --channel "${CLANKERD_INTERNAL_CHANNEL}"
        --release-dir "${CLANKERD_RELEASE_DIR}"
        --bundle-dir "${CLANKERD_BUNDLE_DIR}"
        --other-channel "${CLANKERD_OTHER_CHANNEL}"
        --other-release-dir "${CLANKERD_SOURCE_DIR}/build/release-${CLANKERD_OTHER_CHANNEL}"
        --other-bundle-dir "${CLANKERD_SOURCE_DIR}/build/bundle-${CLANKERD_OTHER_CHANNEL}"
    DEPENDS release bundle-payload
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}"
    USES_TERMINAL VERBATIM)
