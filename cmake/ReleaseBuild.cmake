include("${CONFIG}")
include("${CLANKERD_INPUTS}")
if(NOT CKBUILD_BUNDLED_LIBRARIES)
    message(FATAL_ERROR "release requires bundled libraries (use the dev or stable preset, not homebrew)")
endif()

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
file(REMOVE_RECURSE "${stage_root}" "${CKBUILD_RELEASE_DIR}")
file(MAKE_DIRECTORY
    "${top}/bin"
    "${top}/libexec/${CKBUILD_DIRECTORY_NAME}"
    "${top}/lib/${CKBUILD_DIRECTORY_NAME}"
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
foreach(program clankerd-vmspawn "${CKBUILD_HELPER_PROGRAM}")
    file(COPY_FILE "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/${program}" "${top}/libexec/${CKBUILD_DIRECTORY_NAME}/${program}")
endforeach()
file(GLOB release_programs "${top}/bin/*" "${top}/libexec/${CKBUILD_DIRECTORY_NAME}/*")
foreach(file ${release_programs})
    file(CHMOD "${file}" PERMISSIONS OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
endforeach()
foreach(library "libkrun.1.dylib" "libkrunfw.5.dylib")
    file(COPY_FILE "${CLANKERD_ARTIFACT_DIR}/darwin-arm64/lib/${library}" "${top}/lib/${CKBUILD_DIRECTORY_NAME}/${library}")
    file(CHMOD "${top}/lib/${CKBUILD_DIRECTORY_NAME}/${library}" PERMISSIONS OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE WORLD_READ WORLD_EXECUTE)
endforeach()
file(COPY "${CLANKERD_ARTIFACT_DIR}/linux-arm64/guest-management-environment/"
    DESTINATION "${top}/share/${CKBUILD_DIRECTORY_NAME}/guest-management-environment/"
    USE_SOURCE_PERMISSIONS)
# The helper plist for this channel.
configure_file("${CLANKERD_SOURCE_DIR}/cmake/launchd/io.clankerd.network.plist.in"
    "${top}/share/${CKBUILD_DIRECTORY_NAME}/launchd/${CKBUILD_HELPER_LABEL}.plist" @ONLY)

# README: whether library validation was needed follows the entitlements
# file actually signed below, so the note cannot drift from the build.
file(READ "${CLANKERD_SOURCE_DIR}/crates/clankerd-vmspawn/entitlements.plist" entitlements_text)
if(entitlements_text MATCHES "disable-library-validation")
    set(CKBUILD_LIBRARY_VALIDATION_LINE "Library validation: disable-library-validation was needed. Ad hoc signatures have no common Team ID, so libkrun failed to load without it.")
else()
    set(CKBUILD_LIBRARY_VALIDATION_LINE "Library validation: disable-library-validation was not needed. libkrun loaded without it.")
endif()
if(CKBUILD_SIGNING_IDENTITY STREQUAL "-")
    set(CKBUILD_SIGNING_LINE "Signing: ad hoc.")
    set(CKBUILD_SIGNING_NOTE "This build is signed ad hoc, so the network helper's caller check is weak: the helper accepts any program signed with a clankerd identifier and does not check a Team ID.")
else()
    set(CKBUILD_SIGNING_LINE "Signing: ${CKBUILD_SIGNING_IDENTITY}.")
    set(CKBUILD_SIGNING_NOTE "This build is not signed ad hoc.")
endif()
set(CKBUILD_CHANNEL "${CKBUILD_CHANNEL}")
set(CKBUILD_ASSET "${asset_base}.tar.gz")
set(CKBUILD_LIBKRUN_VERSION "${libkrun_VERSION}")
set(CKBUILD_LIBKRUNFW_VERSION "${libkrunfw_VERSION}")
configure_file("${CLANKERD_SOURCE_DIR}/cmake/release/README.md.in"
    "${top}/share/doc/${CKBUILD_DIRECTORY_NAME}/README.md" @ONLY)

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
foreach(program "${CKBUILD_CLI_PROGRAM}" "${CKBUILD_MCP_PROGRAM}")
    add_rpath_if_missing("${top}/bin/${program}" "@executable_path/../lib/${CKBUILD_DIRECTORY_NAME}")
endforeach()
foreach(program clankerd-vmspawn "${CKBUILD_HELPER_PROGRAM}")
    add_rpath_if_missing("${top}/libexec/${CKBUILD_DIRECTORY_NAME}/${program}" "@executable_path/../../lib/${CKBUILD_DIRECTORY_NAME}")
endforeach()

# Sign dylibs first, then executables, after every install-name/rpath change.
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
foreach(library "libkrun.1.dylib" "libkrunfw.5.dylib")
    string(REGEX REPLACE "\\..*\.dylib$" "" stem "${library}")
    sign_file("${top}/lib/${CKBUILD_DIRECTORY_NAME}/${library}" "${CKBUILD_SIGNING_PREFIX}${stem}")
endforeach()
foreach(program clankerd-vmspawn "${CKBUILD_HELPER_PROGRAM}")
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
file(SHA256 "${archive}.sha256" checksum_sha)
file(WRITE "${CKBUILD_RELEASE_DIR}/sha256.sum"
    "${archive_sha}  ${asset_base}.tar.gz\n${checksum_sha}  ${asset_base}.tar.gz.sha256\n")
