include("${CONFIG}")
include("${CLANKERD_INPUTS}")

set(app "${CKBUILD_BUNDLE_DIR}/${CKBUILD_APP_BUNDLE_NAME}")
set(contents "${app}/Contents")
set(stage_root "${CKBUILD_BINARY_DIR}/bundle-payload-stage")
set(stage_app "${stage_root}/${CKBUILD_APP_BUNDLE_NAME}")
file(REMOVE_RECURSE "${stage_root}" "${app}")
file(MAKE_DIRECTORY
    "${stage_app}/Contents/Helpers"
    "${stage_app}/Contents/Resources/guest-management-environment"
    "${stage_app}/Contents/Resources/launchd")
set(staged "${stage_app}/Contents")

set(CKBUILD_BUNDLE_HELPERS clankerd-vmspawn "${CKBUILD_HELPER_PROGRAM}")
if(CKBUILD_CHANNEL STREQUAL "dev")
    list(APPEND CKBUILD_BUNDLE_HELPERS clankerd-internal-fake-guestd)
endif()
foreach(program "${CKBUILD_CLI_PROGRAM}" "${CKBUILD_MCP_PROGRAM}" ${CKBUILD_BUNDLE_HELPERS})
    file(COPY_FILE "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/${program}" "${staged}/Helpers/${program}")
    file(CHMOD "${staged}/Helpers/${program}" PERMISSIONS OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
endforeach()
file(COPY "${CLANKERD_ARTIFACT_DIR}/linux-arm64/guest-management-environment/"
    DESTINATION "${staged}/Resources/guest-management-environment/"
    USE_SOURCE_PERMISSIONS)
configure_file("${CLANKERD_SOURCE_DIR}/cmake/launchd/io.clankerd.network.plist.in"
    "${staged}/Resources/launchd/${CKBUILD_HELPER_LABEL}.plist" @ONLY)

function(sign_file file identifier)
    set(args --force --options runtime)
    if(NOT CKBUILD_SIGNING_IDENTITY STREQUAL "-")
        list(APPEND args --timestamp)
    endif()
    list(APPEND args --identifier "${identifier}" --sign "${CKBUILD_SIGNING_IDENTITY}")
    if(identifier MATCHES "clankerd-vmspawn$")
        list(APPEND args --entitlements "${CLANKERD_SOURCE_DIR}/crates/clankerd-vmspawn/entitlements.plist")
    endif()
    execute_process(COMMAND codesign ${args} "${file}" RESULT_VARIABLE status)
    if(NOT status EQUAL 0)
        message(FATAL_ERROR "codesign failed for ${file} (identity ${CKBUILD_SIGNING_IDENTITY})")
    endif()
endfunction()
foreach(program ${CKBUILD_BUNDLE_HELPERS})
    sign_file("${staged}/Helpers/${program}" "${CKBUILD_SIGNING_PREFIX}${program}")
endforeach()
foreach(program "${CKBUILD_CLI_PROGRAM}" "${CKBUILD_MCP_PROGRAM}")
    sign_file("${staged}/Helpers/${program}" "${CKBUILD_SIGNING_PREFIX}${program}")
endforeach()

file(MAKE_DIRECTORY "${CKBUILD_BUNDLE_DIR}")
file(RENAME "${stage_app}" "${app}")
file(REMOVE_RECURSE "${stage_root}")
