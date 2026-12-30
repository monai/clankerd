include("${CONFIG}")
include("${CLANKERD_INPUTS}")

# Workspace version, from Cargo.toml.
file(READ "${CLANKERD_SOURCE_DIR}/Cargo.toml" cargo_toml)
string(REGEX MATCH "\\[workspace\.package\][^\[]*\nversion = \"([^\"]+)\"" _ ${cargo_toml})
set(CKBUILD_VERSION "${CMAKE_MATCH_1}")
if(NOT CKBUILD_VERSION)
    message(FATAL_ERROR "Could not read workspace version from Cargo.toml")
endif()

if(CKBUILD_CHANNEL STREQUAL "stable")
    set(asset_base "clankerd-${CKBUILD_VERSION}-aarch64-apple-darwin")
else()
    set(asset_base "clankerd-dev-${CKBUILD_VERSION}-aarch64-apple-darwin")
endif()

set(stage_root "${CKBUILD_BINARY_DIR}/release-stage")
set(top "${stage_root}/${asset_base}")
file(REMOVE_RECURSE "${stage_root}")
file(REMOVE
    "${CKBUILD_RELEASE_DIR}/${asset_base}.tar.gz"
    "${CKBUILD_RELEASE_DIR}/${asset_base}.tar.gz.sha256"
    "${CKBUILD_RELEASE_DIR}/sha256.sum")
file(MAKE_DIRECTORY
    "${top}/bin"
    "${top}/libexec/${CKBUILD_DIRECTORY_NAME}"
    "${top}/share/${CKBUILD_DIRECTORY_NAME}/guest-management-environment"
    "${top}/share/${CKBUILD_DIRECTORY_NAME}/launchd"
    "${top}/share/doc/${CKBUILD_DIRECTORY_NAME}"
    "${CKBUILD_RELEASE_DIR}")

# Programs: bin/ holds only the two user programs; the helpers are private.
foreach(program cli mcp)
    if(program STREQUAL "cli")
        set(published "${CKBUILD_CLI_PROGRAM}")
    else()
        set(published "${CKBUILD_MCP_PROGRAM}")
    endif()
    file(COPY_FILE "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/${published}" "${top}/bin/${published}")
endforeach()
set(CKBUILD_ARCHIVE_HELPERS clankerd-vmspawn "${CKBUILD_HELPER_PROGRAM}")
if(CKBUILD_CHANNEL STREQUAL "dev")
    list(APPEND CKBUILD_ARCHIVE_HELPERS clankerd-internal-fake-guestd)
endif()
foreach(program ${CKBUILD_ARCHIVE_HELPERS})
    file(COPY_FILE "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/${program}" "${top}/libexec/${CKBUILD_DIRECTORY_NAME}/${program}")
endforeach()
file(GLOB release_programs "${top}/bin/*" "${top}/libexec/${CKBUILD_DIRECTORY_NAME}/*")
foreach(file ${release_programs})
    file(CHMOD "${file}" PERMISSIONS OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
endforeach()
file(COPY "${CLANKERD_ARTIFACT_DIR}/linux-arm64/guest-management-environment/"
    DESTINATION "${top}/share/${CKBUILD_DIRECTORY_NAME}/guest-management-environment/"
    USE_SOURCE_PERMISSIONS)
# The helper plist for this channel.
configure_file("${CLANKERD_SOURCE_DIR}/cmake/launchd/io.clankerd.network.plist.in"
    "${top}/share/${CKBUILD_DIRECTORY_NAME}/launchd/${CKBUILD_HELPER_LABEL}.plist" @ONLY)

if(CKBUILD_SIGNING_IDENTITY STREQUAL "-")
    set(CKBUILD_SIGNING_LINE "Signing: ad hoc.")
    set(CKBUILD_SIGNING_NOTE "This build is signed ad hoc.")
else()
    set(CKBUILD_SIGNING_LINE "Signing: ${CKBUILD_SIGNING_IDENTITY}.")
    set(CKBUILD_SIGNING_NOTE "This build is not signed ad hoc.")
endif()
set(CKBUILD_CHANNEL "${CKBUILD_CHANNEL}")
set(CKBUILD_ASSET "${asset_base}.tar.gz")
configure_file("${CLANKERD_SOURCE_DIR}/cmake/release/README.md.in"
    "${top}/share/doc/${CKBUILD_DIRECTORY_NAME}/README.md" @ONLY)

# Sign last.
# Hardened runtime always; timestamp only for a real identity (ad hoc has
# none to timestamp against).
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
foreach(program ${CKBUILD_ARCHIVE_HELPERS})
    sign_file("${top}/libexec/${CKBUILD_DIRECTORY_NAME}/${program}" "${CKBUILD_SIGNING_PREFIX}${program}")
endforeach()
foreach(program "${CKBUILD_CLI_PROGRAM}" "${CKBUILD_MCP_PROGRAM}")
    sign_file("${top}/bin/${program}" "${CKBUILD_SIGNING_PREFIX}${program}")
endforeach()

# Pack without extended attributes, so no AppleDouble (._*) entries appear.
set(archive "${CKBUILD_RELEASE_DIR}/${asset_base}.tar.gz")
execute_process(COMMAND "${CMAKE_COMMAND}" -E env "COPYFILE_DISABLE=1"
    tar --no-xattrs -czf "${archive}" -C "${stage_root}" "${asset_base}"
    RESULT_VARIABLE status)
if(NOT status EQUAL 0)
    message(FATAL_ERROR "Packing ${archive} failed")
endif()

file(SHA256 "${archive}" archive_sha)
file(WRITE "${archive}.sha256" "${archive_sha}  ${asset_base}.tar.gz\n")
file(WRITE "${CKBUILD_RELEASE_DIR}/sha256.sum" "${archive_sha}  ${asset_base}.tar.gz\n")
