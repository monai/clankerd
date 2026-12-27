include("${CONFIG}")
include("${CLANKERD_INPUTS}")
# The zip is made from the same staged tree the release target packed, so
# its entry count equals the archive's. Submission happens only when all
# three credential variables are given; without them this fails naming
# the missing ones.
file(READ "${CLANKERD_SOURCE_DIR}/Cargo.toml" cargo_toml)
string(REGEX MATCH "\\[workspace\.package\][^\[]*\nversion = \"([^\"]+)\"" _ ${cargo_toml})
set(CLANKERD_VERSION "${CMAKE_MATCH_1}")
if(CLANKERD_INTERNAL_CHANNEL STREQUAL "stable")
    set(asset_base "clankerd-${CLANKERD_VERSION}-aarch64-apple-darwin")
else()
    execute_process(COMMAND git -C "${CLANKERD_SOURCE_DIR}" rev-parse --short HEAD
        OUTPUT_VARIABLE git_sha OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET RESULT_VARIABLE git_status)
    if(NOT git_status EQUAL 0)
        file(READ "${CLANKERD_SOURCE_DIR}/.synced-from" git_sha)
        string(STRIP "${git_sha}" git_sha)
    endif()
    set(asset_base "clankerd-dev-${CLANKERD_VERSION}-g${git_sha}-aarch64-apple-darwin")
endif()
set(stage_root "${CLANKERD_BINARY_DIR}/release-stage")
set(zip_dir "${CLANKERD_BINARY_DIR}/notarize")
set(zip "${zip_dir}/${asset_base}.zip")
file(REMOVE_RECURSE "${zip_dir}")
file(MAKE_DIRECTORY "${zip_dir}")
if(NOT EXISTS "${stage_root}/${asset_base}")
    message(FATAL_ERROR "Run the release target before notarize (missing ${stage_root}/${asset_base})")
endif()
execute_process(COMMAND "${CMAKE_COMMAND}" -E env "COPYFILE_DISABLE=1"
    zip -r -y -q "${zip}" "${asset_base}" WORKING_DIRECTORY "${stage_root}" RESULT_VARIABLE status)
if(NOT status EQUAL 0)
    message(FATAL_ERROR "Zipping ${asset_base} for notarization failed")
endif()
foreach(var CLANKERD_NOTARIZE_APPLE_ID CLANKERD_NOTARIZE_TEAM_ID CLANKERD_NOTARIZE_APP_PASSWORD)
    if(NOT DEFINED ENV{${var}} OR "$ENV{${var}}" STREQUAL "")
        list(APPEND missing "${var}")
    endif()
endforeach()
if(missing)
    string(JOIN ", " missing_text ${missing})
    message(FATAL_ERROR "notarize needs ${missing_text} set (zip left at ${zip})")
endif()
execute_process(COMMAND xcrun notarytool submit "${zip}"
    --apple-id "$ENV{CLANKERD_NOTARIZE_APPLE_ID}"
    --team-id "$ENV{CLANKERD_NOTARIZE_TEAM_ID}"
    --password "$ENV{CLANKERD_NOTARIZE_APP_PASSWORD}"
    --wait RESULT_VARIABLE status)
if(NOT status EQUAL 0)
    message(FATAL_ERROR "notarytool submit failed for ${zip}")
endif()
