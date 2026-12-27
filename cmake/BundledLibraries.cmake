# macOS-only bundled libkrun and libkrunfw, built from the pinned inputs in
# cmake/Inputs.cmake. The homebrew preset keeps using Homebrew libraries.
if(NOT CLANKERD_BUNDLED_LIBRARIES)
    return()
endif()
find_program(CLANKERD_MAKE NAMES make REQUIRED)
find_program(CLANKERD_TAR NAMES tar REQUIRED)
find_program(CLANKERD_INSTALL_NAME_TOOL NAMES install_name_tool REQUIRED)
set(CLANKERD_BUNDLED_SOURCE_DIR "${CLANKERD_BUNDLED_PREFIX}/src")

# libkrunfw: the prebuilt kernel.c tarball's own Makefile builds the dylib.
set(CLANKERD_KRUNFW_SOURCE "${CLANKERD_BUNDLED_SOURCE_DIR}/libkrunfw")
set(CLANKERD_KRUNFW_STAMP "${CLANKERD_BUNDLED_PREFIX}/libkrunfw.stamp")
add_custom_command(OUTPUT "${CLANKERD_KRUNFW_STAMP}"
    COMMAND "${CMAKE_COMMAND}" -E rm -rf "${CLANKERD_KRUNFW_SOURCE}"
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${CLANKERD_BUNDLED_SOURCE_DIR}"
    COMMAND "${CLANKERD_TAR}" -xzf "${libkrunfw_ARCHIVE}" -C "${CLANKERD_BUNDLED_SOURCE_DIR}"
    COMMAND "${CLANKERD_MAKE}" -C "${CLANKERD_KRUNFW_SOURCE}" "CC=cc -headerpad_max_install_names"
    COMMAND "${CLANKERD_MAKE}" -C "${CLANKERD_KRUNFW_SOURCE}" "PREFIX=${CLANKERD_BUNDLED_PREFIX}" install
    COMMAND "${CLANKERD_INSTALL_NAME_TOOL}" -id "@rpath/libkrunfw.5.dylib" -add_rpath "@executable_path/lib" "${CLANKERD_BUNDLED_LIB_DIR}/libkrunfw.5.dylib"
    COMMAND "${CMAKE_COMMAND}" -E touch "${CLANKERD_KRUNFW_STAMP}"
    DEPENDS "${libkrunfw_ARCHIVE}" "${CLANKERD_INPUTS}"
    VERBATIM)
add_custom_target(bundled-libkrunfw DEPENDS "${CLANKERD_KRUNFW_STAMP}")

# libkrun: BLK and NET, TIMESYNC in the init blob, and no GPU (no epoxy,
# virglrenderer or MoltenVK). The install name is rewritten before clankerd
# links, so executables record @rpath/libkrun.1.dylib. bindgen (display
# and input workspace members) needs libclang from the Command Line Tools.
set(CLANKERD_LIBCLANG_DIR "")
if(EXISTS "/Library/Developer/CommandLineTools/usr/lib/libclang.dylib")
    set(CLANKERD_LIBCLANG_DIR "/Library/Developer/CommandLineTools/usr/lib")
endif()
set(CLANKERD_KRUN_SOURCE "${CLANKERD_BUNDLED_SOURCE_DIR}/libkrun-${libkrun_VERSION}")
set(CLANKERD_KRUN_STAMP "${CLANKERD_BUNDLED_PREFIX}/libkrun.stamp")
add_custom_command(OUTPUT "${CLANKERD_KRUN_STAMP}"
    COMMAND "${CMAKE_COMMAND}" -E rm -rf "${CLANKERD_KRUN_SOURCE}"
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${CLANKERD_BUNDLED_SOURCE_DIR}"
    COMMAND "${CLANKERD_TAR}" -xzf "${libkrun_ARCHIVE}" -C "${CLANKERD_BUNDLED_SOURCE_DIR}"
    COMMAND "${CMAKE_COMMAND}" -E env "LIBCLANG_PATH=${CLANKERD_LIBCLANG_DIR}" "RUSTFLAGS=-Lnative=${CLANKERD_LIBCLANG_DIR} -C link-arg=-Wl,-rpath,${CLANKERD_LIBCLANG_DIR} -C link-arg=-Wl,-headerpad_max_install_names" "${CLANKERD_MAKE}" -C "${CLANKERD_KRUN_SOURCE}" BLK=1 NET=1 TIMESYNC=1
    COMMAND "${CLANKERD_MAKE}" -C "${CLANKERD_KRUN_SOURCE}" "PREFIX=${CLANKERD_BUNDLED_PREFIX}" install
    COMMAND "${CLANKERD_INSTALL_NAME_TOOL}" -id "@rpath/libkrun.1.dylib" -add_rpath "@executable_path/lib" "${CLANKERD_BUNDLED_LIB_DIR}/libkrun.1.dylib"
    COMMAND "${CMAKE_COMMAND}" -E touch "${CLANKERD_KRUN_STAMP}"
    DEPENDS "${libkrun_ARCHIVE}" "${CLANKERD_INPUTS}" "${CMAKE_CURRENT_SOURCE_DIR}/cmake/BundledLibraries.cmake"
    VERBATIM)
add_custom_target(bundled-libkrun DEPENDS "${CLANKERD_KRUN_STAMP}")
add_custom_target(bundled-libraries DEPENDS bundled-libkrun bundled-libkrunfw)
