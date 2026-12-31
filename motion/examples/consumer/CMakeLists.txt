cmake_minimum_required(VERSION 3.24)
project(MotionConsumer LANGUAGES CXX)
find_package(HicsMotion 1.0 REQUIRED COMPONENTS Core Quick)
add_executable(consumer main.cpp)
target_link_libraries(consumer PRIVATE Hics::MotionCore Hics::MotionQuick)
configure_file(Probe.qml Probe.qml COPYONLY)
target_compile_definitions(consumer PRIVATE MOTION_IMPORTS="${HicsMotion_QML_IMPORT_PATH}")
file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/import-path" "${HicsMotion_QML_IMPORT_PATH}")

# A QML-only user must also be able to load the plugin without linking its backing library.
add_executable(plugin_consumer main.cpp)
target_link_libraries(plugin_consumer PRIVATE Hics::MotionCore Qt6::Quick)
target_compile_definitions(plugin_consumer PRIVATE MOTION_IMPORTS="${HicsMotion_QML_IMPORT_PATH}")
