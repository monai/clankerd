if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
    add_custom_target(verify-network-helper
        COMMAND "${CMAKE_COMMAND}" -E env ${check_env}
            ${run_tests} native --ignored --nocapture --test-threads=1 clankerd_network_ipc::
        WORKING_DIRECTORY "${CLANKERD_SOURCE_DIR}" USES_TERMINAL VERBATIM)
else()
    add_custom_target(verify-network-helper
        COMMAND "${CMAKE_COMMAND}" -E echo "Native verification requires Apple Silicon macOS"
        COMMAND "${CMAKE_COMMAND}" -E false USES_TERMINAL VERBATIM)
endif()
