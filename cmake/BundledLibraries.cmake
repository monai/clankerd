# macOS-only bundled libkrun and libkrunfw, built from the pinned inputs in
# cmake/Inputs.cmake. The homebrew preset keeps using Homebrew libraries.
if(NOT CKBUILD_BUNDLED_LIBRARIES)
    return()
endif()
find_program(CKBUILD_MAKE NAMES make REQUIRED)
find_program(CKBUILD_TAR NAMES tar REQUIRED)
find_program(CKBUILD_INSTALL_NAME_TOOL NAMES install_name_tool REQUIRED)
set(CKBUILD_BUNDLED_SOURCE_DIR "${CKBUILD_BUNDLED_PREFIX}/src")

# libkrunfw: the prebuilt kernel.c tarball's own Makefile builds the dylib.
set(CKBUILD_KRUNFW_SOURCE "${CKBUILD_BUNDLED_SOURCE_DIR}/libkrunfw")
set(CKBUILD_KRUNFW_STAMP "${CKBUILD_BUNDLED_PREFIX}/libkrunfw.stamp")
add_custom_command(OUTPUT "${CKBUILD_KRUNFW_STAMP}"
    COMMAND "${CMAKE_COMMAND}" -E rm -rf "${CKBUILD_KRUNFW_SOURCE}"
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${CKBUILD_BUNDLED_SOURCE_DIR}"
    COMMAND "${CKBUILD_TAR}" -xzf "${libkrunfw_ARCHIVE}" -C "${CKBUILD_BUNDLED_SOURCE_DIR}"
    COMMAND "${CKBUILD_MAKE}" -C "${CKBUILD_KRUNFW_SOURCE}" "CC=cc -headerpad_max_install_names"
    COMMAND "${CKBUILD_MAKE}" -C "${CKBUILD_KRUNFW_SOURCE}" "PREFIX=${CKBUILD_BUNDLED_PREFIX}" install
    COMMAND "${CKBUILD_INSTALL_NAME_TOOL}" -id "@rpath/libkrunfw.5.dylib" -add_rpath "@executable_path/lib" "${CKBUILD_BUNDLED_LIB_DIR}/libkrunfw.5.dylib"
    COMMAND "${CMAKE_COMMAND}" -E touch "${CKBUILD_KRUNFW_STAMP}"
    DEPENDS "${libkrunfw_ARCHIVE}" "${CLANKERD_INPUTS}"
    VERBATIM)
add_custom_target(bundled-libkrunfw DEPENDS "${CKBUILD_KRUNFW_STAMP}")

# libkrun: BLK and NET, TIMESYNC in the init blob, and no GPU (no epoxy,
# virglrenderer or MoltenVK). The install name is rewritten before clankerd
# links, so executables record @rpath/libkrun.1.dylib. bindgen (display
# and input workspace members) needs libclang from the Command Line Tools.
set(CKBUILD_LIBCLANG_DIR "")
if(EXISTS "/Library/Developer/CommandLineTools/usr/lib/libclang.dylib")
    set(CKBUILD_LIBCLANG_DIR "/Library/Developer/CommandLineTools/usr/lib")
endif()
set(CKBUILD_KRUN_SOURCE "${CKBUILD_BUNDLED_SOURCE_DIR}/libkrun-${libkrun_VERSION}")
set(CKBUILD_KRUN_STAMP "${CKBUILD_BUNDLED_PREFIX}/libkrun.stamp")
add_custom_command(OUTPUT "${CKBUILD_KRUN_STAMP}"
    COMMAND "${CMAKE_COMMAND}" -E rm -rf "${CKBUILD_KRUN_SOURCE}"
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${CKBUILD_BUNDLED_SOURCE_DIR}"
    COMMAND "${CKBUILD_TAR}" -xzf "${libkrun_ARCHIVE}" -C "${CKBUILD_BUNDLED_SOURCE_DIR}"
    COMMAND "${CMAKE_COMMAND}" -E env "LIBCLANG_PATH=${CKBUILD_LIBCLANG_DIR}" "RUSTFLAGS=-Lnative=${CKBUILD_LIBCLANG_DIR} -C link-arg=-Wl,-rpath,${CKBUILD_LIBCLANG_DIR} -C link-arg=-Wl,-headerpad_max_install_names" "${CKBUILD_MAKE}" -C "${CKBUILD_KRUN_SOURCE}" BLK=1 NET=1 TIMESYNC=1
    COMMAND "${CKBUILD_MAKE}" -C "${CKBUILD_KRUN_SOURCE}" "PREFIX=${CKBUILD_BUNDLED_PREFIX}" install
    COMMAND "${CKBUILD_INSTALL_NAME_TOOL}" -delete_rpath "${CKBUILD_LIBCLANG_DIR}" "${CKBUILD_BUNDLED_LIB_DIR}/libkrun.1.dylib"
    COMMAND "${CKBUILD_INSTALL_NAME_TOOL}" -id "@rpath/libkrun.1.dylib" -add_rpath "@executable_path/lib" "${CKBUILD_BUNDLED_LIB_DIR}/libkrun.1.dylib"
    COMMAND "${CMAKE_COMMAND}" -E touch "${CKBUILD_KRUN_STAMP}"
    DEPENDS "${libkrun_ARCHIVE}" "${CLANKERD_INPUTS}" "${CMAKE_CURRENT_SOURCE_DIR}/cmake/BundledLibraries.cmake"
    VERBATIM)
add_custom_target(bundled-libkrun DEPENDS "${CKBUILD_KRUN_STAMP}")
add_custom_target(bundled-libraries DEPENDS bundled-libkrun bundled-libkrunfw)
