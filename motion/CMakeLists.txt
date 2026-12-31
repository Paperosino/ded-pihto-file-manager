cmake_minimum_required(VERSION 3.24)
project(HicsMotion VERSION 1.0.0 LANGUAGES CXX)

option(HICS_MOTION_QUICK "Build the Qt Quick module" ON)
option(HICS_MOTION_LAB "Build MotionLab" ${HICS_MOTION_QUICK})
option(HICS_MOTION_TESTS "Build standalone tests" ${PROJECT_IS_TOP_LEVEL})

add_library(MotionCore STATIC src/spring.cpp)
add_library(Hics::MotionCore ALIAS MotionCore)
target_compile_features(MotionCore PUBLIC cxx_std_20)
target_include_directories(MotionCore PUBLIC
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<INSTALL_INTERFACE:include>)
set_target_properties(MotionCore PROPERTIES POSITION_INDEPENDENT_CODE ON)

if(HICS_MOTION_TESTS)
    enable_testing()
    add_executable(MotionCoreTests tests/core.cpp)
    target_link_libraries(MotionCoreTests PRIVATE MotionCore)
    add_test(NAME MotionCore.numeric COMMAND MotionCoreTests)
endif()

if(NOT HICS_MOTION_QUICK)
    if(HICS_MOTION_LAB)
        message(FATAL_ERROR "MotionLab requires HICS_MOTION_QUICK=ON")
    endif()
    return()
endif()

find_package(Qt6 6.9 REQUIRED COMPONENTS Core Qml Quick)
qt_standard_project_setup(REQUIRES 6.9)
set(QT_QML_OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/qml")
qt_add_qml_module(MotionQuick STATIC
    URI Hics.Motion VERSION 1.0
    SOURCES src/scalar.h src/scalar.cpp)
target_include_directories(MotionQuick PRIVATE src)
target_link_libraries(MotionQuick PUBLIC Qt6::Quick PRIVATE MotionCore)

if(HICS_MOTION_LAB)
    find_package(Qt6 6.9 REQUIRED COMPONENTS QuickControls2)
    qt_add_executable(MotionLab lab/main.cpp)
    set_source_files_properties(lab/Main.qml PROPERTIES QT_RESOURCE_ALIAS Main.qml)
    qt_add_qml_module(MotionLab URI Hics.MotionLab VERSION 1.0 QML_FILES lab/Main.qml)
    target_link_libraries(MotionLab PRIVATE Qt6::QuickControls2 MotionQuickplugin)
    if(HICS_MOTION_TESTS)
        add_test(NAME MotionLab.reverse COMMAND MotionLab --smoke)
        set_tests_properties(MotionLab.reverse PROPERTIES TIMEOUT 10
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
    endif()
endif()
