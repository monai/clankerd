include("${CONFIG}")
include("${CLANKERD_INPUTS}")
if(NOT CLANKERD_BUNDLED_LIBRARIES)
    message(FATAL_ERROR "release requires bundled libraries (use the dev or stable preset, not homebrew)")
endif()

# Workspace version, from Cargo.toml.
file(READ "${CLANKERD_SOURCE_DIR}/Cargo.toml" cargo_toml)
string(REGEX MATCH "\\[workspace\.package\][^\[]*\nversion = \"([^\"]+)\"" _ ${cargo_toml})
set(CLANKERD_VERSION "${CMAKE_MATCH_1}")
if(NOT CLANKERD_VERSION)
    message(FATAL_ERROR "Could not read workspace version from Cargo.toml")
endif()

if(CLANKERD_INTERNAL_CHANNEL STREQUAL "stable")
    set(asset_base "clankerd-${CLANKERD_VERSION}-aarch64-apple-darwin")
else()
    # The VM work copy is not a git checkout; the sync recipe records the
    # synced HEAD in .synced-from there.
    execute_process(COMMAND git -C "${CLANKERD_SOURCE_DIR}" rev-parse --short HEAD
        OUTPUT_VARIABLE git_sha OUTPUT_STRIP_TRAILING_WHITESPACE ERROR_QUIET RESULT_VARIABLE git_status)
    if(NOT git_status EQUAL 0)
        file(READ "${CLANKERD_SOURCE_DIR}/.synced-from" git_sha)
        string(STRIP "${git_sha}" git_sha)
    endif()
    if(NOT git_sha)
        message(FATAL_ERROR "Could not determine the commit for the dev release name")
    endif()
    set(asset_base "clankerd-dev-${CLANKERD_VERSION}-g${git_sha}-aarch64-apple-darwin")
endif()

set(stage_root "${CLANKERD_BINARY_DIR}/release-stage")
set(top "${stage_root}/${asset_base}")
file(REMOVE_RECURSE "${stage_root}" "${CLANKERD_RELEASE_DIR}")
file(MAKE_DIRECTORY
    "${top}/bin"
    "${top}/libexec/${CLANKERD_DIRECTORY_NAME}"
    "${top}/lib/${CLANKERD_DIRECTORY_NAME}"
    "${top}/share/${CLANKERD_DIRECTORY_NAME}/guest-management-environment"
    "${top}/share/${CLANKERD_DIRECTORY_NAME}/launchd"
    "${top}/share/doc/${CLANKERD_DIRECTORY_NAME}"
    "${CLANKERD_RELEASE_DIR}")

# Programs: bin/ holds only the two user programs; the helpers are private.
foreach(program cli mcp)
    if(program STREQUAL "cli")
        set(published "${CLANKERD_CLI_PROGRAM}")
    else()
        set(published "${CLANKERD_MCP_PROGRAM}")
    endif()
    file(COPY_FILE "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/${published}" "${top}/bin/${published}")
endforeach()
foreach(program clankerd-vmspawn "${CLANKERD_HELPER_PROGRAM}")
    file(COPY_FILE "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/${program}" "${top}/libexec/${CLANKERD_DIRECTORY_NAME}/${program}")
endforeach()
file(GLOB release_programs "${top}/bin/*" "${top}/libexec/${CLANKERD_DIRECTORY_NAME}/*")
foreach(file ${release_programs})
    file(CHMOD "${file}" PERMISSIONS OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
endforeach()
foreach(library "libkrun.1.dylib" "libkrunfw.5.dylib")
    file(COPY_FILE "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/lib/${library}" "${top}/lib/${CLANKERD_DIRECTORY_NAME}/${library}")
    file(CHMOD "${top}/lib/${CLANKERD_DIRECTORY_NAME}/${library}" PERMISSIONS OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
endforeach()
file(COPY "${CLANKERD_ARTIFACT_DIR}/linux-arm64/guest-management-environment/"
    DESTINATION "${top}/share/${CLANKERD_DIRECTORY_NAME}/guest-management-environment/"
    USE_SOURCE_PERMISSIONS)
# The helper plist for this channel.
configure_file("${CLANKERD_SOURCE_DIR}/cmake/launchd/io.clankerd.network.plist.in"
    "${top}/share/${CLANKERD_DIRECTORY_NAME}/launchd/${CLANKERD_HELPER_LABEL}.plist" @ONLY)

# README: whether library validation was needed follows the entitlements
# file actually signed below, so the note cannot drift from the build.
file(READ "${CLANKERD_SOURCE_DIR}/crates/clankerd-vmspawn/entitlements.plist" entitlements_text)
if(entitlements_text MATCHES "disable-library-validation")
    set(CLANKERD_LIBRARY_VALIDATION_LINE "Library validation: disable-library-validation was needed. Ad hoc signatures have no common Team ID, so libkrun failed to load without it.")
else()
    set(CLANKERD_LIBRARY_VALIDATION_LINE "Library validation: disable-library-validation was not needed. libkrun loaded without it.")
endif()
if(CLANKERD_INTERNAL_SIGNING_IDENTITY STREQUAL "-")
    set(CLANKERD_SIGNING_LINE "Signing: ad hoc.")
    set(CLANKERD_SIGNING_NOTE "This build is signed ad hoc, so the network helper's caller check is weak: the helper accepts any program signed with a clankerd identifier and does not check a Team ID.")
else()
    set(CLANKERD_SIGNING_LINE "Signing: ${CLANKERD_INTERNAL_SIGNING_IDENTITY}.")
    set(CLANKERD_SIGNING_NOTE "This build is not signed ad hoc.")
endif()
set(CLANKERD_CHANNEL "${CLANKERD_INTERNAL_CHANNEL}")
set(CLANKERD_ASSET "${asset_base}.tar.gz")
set(CLANKERD_LIBKRUN_VERSION "${libkrun_VERSION}")
set(CLANKERD_LIBKRUNFW_VERSION "${libkrunfw_VERSION}")
configure_file("${CLANKERD_SOURCE_DIR}/cmake/release/README.md.in"
    "${top}/share/doc/${CLANKERD_DIRECTORY_NAME}/README.md" @ONLY)

# Archive rpaths, added before signing. The build-tree rpath
# (@executable_path/lib) stays, so the published artifact still runs.
function(add_rpath_if_missing file rpath)
    execute_process(COMMAND otool -l "${file}" OUTPUT_VARIABLE load_commands OUTPUT_STRIP_TRAILING_WHITESPACE)
    string(REGEX MATCH "(^|\n)[ \t]*path ${rpath} " found "${load_commands}")
    if(NOT found)
        execute_process(COMMAND install_name_tool -add_rpath "${rpath}" "${file}" RESULT_VARIABLE status)
        if(NOT status EQUAL 0)
            message(FATAL_ERROR "install_name_tool -add_rpath ${rpath} failed for ${file}")
        endif()
    endif()
endfunction()
foreach(program "${CLANKERD_CLI_PROGRAM}" "${CLANKERD_MCP_PROGRAM}")
    add_rpath_if_missing("${top}/bin/${program}" "@executable_path/../lib/${CLANKERD_DIRECTORY_NAME}")
endforeach()
foreach(program clankerd-vmspawn "${CLANKERD_HELPER_PROGRAM}")
    add_rpath_if_missing("${top}/libexec/${CLANKERD_DIRECTORY_NAME}/${program}" "@executable_path/../../lib/${CLANKERD_DIRECTORY_NAME}")
endforeach()

# Sign dylibs first, then executables, after every install-name/rpath change.
# Hardened runtime always; timestamp only for a real identity (ad hoc has
# none to timestamp against).
function(sign_file file identifier)
    set(args --force --options runtime)
    if(NOT CLANKERD_INTERNAL_SIGNING_IDENTITY STREQUAL "-")
        list(APPEND args --timestamp)
    endif()
    list(APPEND args --identifier "${identifier}" --sign "${CLANKERD_INTERNAL_SIGNING_IDENTITY}")
    if(identifier MATCHES "clankerd-vmspawn$")
        list(APPEND args --entitlements "${CLANKERD_SOURCE_DIR}/crates/clankerd-vmspawn/entitlements.plist")
    endif()
    execute_process(COMMAND codesign ${args} "${file}" RESULT_VARIABLE status)
    if(NOT status EQUAL 0)
        message(FATAL_ERROR "codesign failed for ${file} (identity ${CLANKERD_INTERNAL_SIGNING_IDENTITY})")
    endif()
endfunction()
foreach(library "libkrun.1.dylib" "libkrunfw.5.dylib")
    string(REGEX REPLACE "\\..*\.dylib$" "" stem "${library}")
    sign_file("${top}/lib/${CLANKERD_DIRECTORY_NAME}/${library}" "${CLANKERD_SIGNING_PREFIX}${stem}")
endforeach()
foreach(program clankerd-vmspawn "${CLANKERD_HELPER_PROGRAM}")
    sign_file("${top}/libexec/${CLANKERD_DIRECTORY_NAME}/${program}" "${CLANKERD_SIGNING_PREFIX}${program}")
endforeach()
foreach(program "${CLANKERD_CLI_PROGRAM}" "${CLANKERD_MCP_PROGRAM}")
    sign_file("${top}/bin/${program}" "${CLANKERD_SIGNING_PREFIX}${program}")
endforeach()

# Pack without extended attributes, so no AppleDouble (._*) entries appear.
set(archive "${CLANKERD_RELEASE_DIR}/${asset_base}.tar.gz")
execute_process(COMMAND "${CMAKE_COMMAND}" -E env "COPYFILE_DISABLE=1"
    tar --no-xattrs -czf "${archive}" -C "${stage_root}" "${asset_base}"
    RESULT_VARIABLE status)
if(NOT status EQUAL 0)
    message(FATAL_ERROR "Packing ${archive} failed")
endif()

file(SHA256 "${archive}" archive_sha)
file(WRITE "${archive}.sha256" "${archive_sha}  ${asset_base}.tar.gz\n")
file(SHA256 "${archive}.sha256" checksum_sha)
file(WRITE "${CLANKERD_RELEASE_DIR}/sha256.sum"
    "${archive_sha}  ${asset_base}.tar.gz\n${checksum_sha}  ${asset_base}.tar.gz.sha256\n")
