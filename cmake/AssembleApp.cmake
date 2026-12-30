include("${CONFIG}")

set(app "${CKBUILD_APP_DIR}/${CKBUILD_APP_BUNDLE_NAME}")
set(iconset "${CKBUILD_APP_DIR}/AppIcon.iconset")
file(REMOVE_RECURSE "${CKBUILD_APP_DIR}")
file(MAKE_DIRECTORY "${CKBUILD_APP_DIR}" "${iconset}" "${app}/Contents/MacOS")
file(COPY "${CKBUILD_BUNDLE_DIR}/${CKBUILD_APP_BUNDLE_NAME}/Contents/" DESTINATION "${app}/Contents/" USE_SOURCE_PERMISSIONS)
file(COPY "${swift_scratch}/release/RogerRoger" DESTINATION "${app}/Contents/MacOS/" USE_SOURCE_PERMISSIONS)
file(COPY_FILE "${info_plist}" "${app}/Contents/Info.plist")

function(run)
    execute_process(COMMAND ${ARGN} RESULT_VARIABLE status)
    if(NOT status EQUAL 0)
        message(FATAL_ERROR "failed: ${ARGN}")
    endif()
endfunction()
run(swift "${CLANKERD_SOURCE_DIR}/cmake/scripts/make-icon.swift" "${iconset}")
run(iconutil -c icns "${iconset}" -o "${app}/Contents/Resources/AppIcon.icns")
file(REMOVE_RECURSE "${iconset}")

# The payload's helpers are already signed; the bundle signature seals them
# and signs the main executable.
set(args --force --options runtime --identifier "${CKBUILD_ROGER_ROGER_BUNDLE_ID}" --sign "${CKBUILD_SIGNING_IDENTITY}")
if(NOT CKBUILD_SIGNING_IDENTITY STREQUAL "-")
    list(APPEND args --timestamp)
endif()
run(codesign ${args} "${app}")
