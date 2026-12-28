include("${CONFIG}")
include("${CLANKERD_INPUTS}")
# The zip is made from the same staged tree the release target packed, so
# its entry count equals the archive's. Submission happens only when all
# three credential variables are given; without them this fails naming
# the missing ones.
file(READ "${CLANKERD_SOURCE_DIR}/Cargo.toml" cargo_toml)
string(REGEX MATCH "\\[workspace\.package\][^\[]*\nversion = \"([^\"]+)\"" _ ${cargo_toml})
set(CKBUILD_VERSION "${CMAKE_MATCH_1}")
if(CKBUILD_CHANNEL STREQUAL "stable")
    set(asset_base "clankerd-${CKBUILD_VERSION}-aarch64-apple-darwin")
else()
    set(asset_base "clankerd-dev-${CKBUILD_VERSION}-aarch64-apple-darwin")
endif()
set(stage_root "${CKBUILD_BINARY_DIR}/release-stage")
set(zip_dir "${CKBUILD_BINARY_DIR}/notarize")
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
foreach(var CKBUILD_NOTARIZE_APPLE_ID CKBUILD_NOTARIZE_TEAM_ID CKBUILD_NOTARIZE_APP_PASSWORD)
    if(NOT DEFINED ENV{${var}} OR "$ENV{${var}}" STREQUAL "")
        list(APPEND missing "${var}")
    endif()
endforeach()
if(missing)
    string(JOIN ", " missing_text ${missing})
    message(FATAL_ERROR "notarize needs ${missing_text} set (zip left at ${zip})")
endif()
execute_process(COMMAND xcrun notarytool submit "${zip}"
    --apple-id "$ENV{CKBUILD_NOTARIZE_APPLE_ID}"
    --team-id "$ENV{CKBUILD_NOTARIZE_TEAM_ID}"
    --password "$ENV{CKBUILD_NOTARIZE_APP_PASSWORD}"
    --wait RESULT_VARIABLE status)
if(NOT status EQUAL 0)
    message(FATAL_ERROR "notarytool submit failed for ${zip}")
endif()
