if(NOT CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
    add_custom_target(roger-roger-app COMMAND "${CMAKE_COMMAND}" -E echo "roger-roger-app requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    foreach(target test-app-walk test-app-walk-superuser test-app-walk-real)
        add_custom_target(${target} COMMAND "${CMAKE_COMMAND}" -E echo "${target} requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    endforeach()
    add_custom_target(test-app COMMAND "${CMAKE_COMMAND}" -E echo "test-app requires Apple Silicon macOS" COMMAND "${CMAKE_COMMAND}" -E false)
    return()
endif()

set(CKBUILD_APP_DIR "${CLANKERD_SOURCE_DIR}/build/app-${CKBUILD_CHANNEL}" CACHE PATH "Assembled Roger Roger app for this channel")
string(REGEX REPLACE "\\.app$" "" CKBUILD_APP_NAME "${CKBUILD_APP_BUNDLE_NAME}")
file(READ "${CLANKERD_SOURCE_DIR}/Cargo.toml" cargo_toml)
string(REGEX MATCH "\\[workspace\.package\][^\[]*\nversion = \"([^\"]+)\"" _ "${cargo_toml}")
set(CKBUILD_VERSION "${CMAKE_MATCH_1}")
if(NOT CKBUILD_VERSION)
    message(FATAL_ERROR "Could not read workspace version from Cargo.toml")
endif()
file(READ "${CKBUILD_CHANNELS_FILE}" channels_json)
set(CKBUILD_CHANNEL_PLIST "")
string(JSON member_count LENGTH "${channels_json}" "${CKBUILD_CHANNEL}")
math(EXPR last "${member_count} - 1")
foreach(i RANGE ${last})
    string(JSON key MEMBER "${channels_json}" "${CKBUILD_CHANNEL}" ${i})
    string(JSON type TYPE "${channels_json}" "${CKBUILD_CHANNEL}" "${key}")
    string(JSON value GET "${channels_json}" "${CKBUILD_CHANNEL}" "${key}")
    if(type STREQUAL "NUMBER")
        set(element "<integer>${value}</integer>")
    else()
        set(element "<string>${value}</string>")
    endif()
    string(APPEND CKBUILD_CHANNEL_PLIST "        <key>${key}</key>\n        ${element}\n")
endforeach()
set(info_plist "${CMAKE_BINARY_DIR}/roger-roger/Info.plist")
configure_file("${CLANKERD_SOURCE_DIR}/cmake/Info.plist.in" "${info_plist}" @ONLY)

set(swift_scratch "${CMAKE_BINARY_DIR}/swift/RogerRoger")
set(app_config "${CMAKE_BINARY_DIR}/AppConfig.cmake")
set(config "")
foreach(variable CLANKERD_SOURCE_DIR CKBUILD_BUNDLE_DIR CKBUILD_APP_DIR CKBUILD_APP_BUNDLE_NAME CKBUILD_SIGNING_IDENTITY CKBUILD_ROGER_ROGER_BUNDLE_ID info_plist swift_scratch)
    string(APPEND config "set(${variable} [==[${${variable}}]==])\n")
endforeach()
file(GENERATE OUTPUT "${app_config}" CONTENT "${config}")

# SwiftPM does not track the static library given by -L, so a Rust-only change would not relink.
set(swift_with_engine "${CLANKERD_SOURCE_DIR}/cmake/scripts/swift-with-engine.sh" "${CLANKERD_CARGO_TARGET_DIR}/release/libclankerd_ffi.a")

add_custom_target(roger-roger-app
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "${CLANKERD_CARGO_EXECUTABLE}" build --locked --release -p clankerd-ffi
    COMMAND ${swift_with_engine} build -c release --package-path swift/RogerRoger --scratch-path "${swift_scratch}" --product RogerRoger -Xlinker "-L${CLANKERD_CARGO_TARGET_DIR}/release"
    COMMAND "${CMAKE_COMMAND}" "-DCONFIG=${app_config}" -P "${CLANKERD_SOURCE_DIR}/cmake/AssembleApp.cmake"
    DEPENDS bundle-payload
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)

add_custom_target(test-app
    COMMAND "${CMAKE_COMMAND}" -E env ${check_env} "${CLANKERD_CARGO_EXECUTABLE}" build --locked --release -p clankerd-ffi
    COMMAND ${swift_with_engine} test --package-path swift/RogerRoger --scratch-path "${swift_scratch}-test" -Xlinker "-L${CLANKERD_CARGO_TARGET_DIR}/release"
    WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)

# Story walks drive the assembled dev app through accessibility; see swift/StoryWalk/run.sh. Pass STORYWALK_ADMIN_PASSWORD in the environment for the superuser walks.
add_custom_target(test-app-walk
    COMMAND "${CMAKE_COMMAND}" -E env "STORYWALK_APP=${CKBUILD_APP_DIR}/${CKBUILD_APP_BUNDLE_NAME}" sh swift/StoryWalk/run.sh
    DEPENDS roger-roger-app WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
add_custom_target(test-app-walk-superuser
    COMMAND "${CMAKE_COMMAND}" -E env "STORYWALK_APP=${CKBUILD_APP_DIR}/${CKBUILD_APP_BUNDLE_NAME}" sh swift/StoryWalk/run.sh --superuser
    DEPENDS roger-roger-app WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
# Only the steps marked "requires": "real", against the real hypervisor; see swift/StoryWalk/run.sh for the prerequisites it checks.
add_custom_target(test-app-walk-real
    COMMAND "${CMAKE_COMMAND}" -E env "STORYWALK_APP=${CKBUILD_APP_DIR}/${CKBUILD_APP_BUNDLE_NAME}" sh swift/StoryWalk/run.sh --real
    DEPENDS roger-roger-app WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
