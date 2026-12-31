cmake_minimum_required(VERSION 3.24)
project(HicsMotion VERSION 1.0.0 LANGUAGES CXX)

include(GNUInstallDirs)
include(CMakePackageConfigHelpers)

option(HICS_MOTION_QUICK "Build the Qt Quick module" ON)
option(HICS_MOTION_LAB "Build MotionLab" ${HICS_MOTION_QUICK})
option(HICS_MOTION_TESTS "Build standalone tests" ${PROJECT_IS_TOP_LEVEL})

add_library(MotionCore STATIC src/spring.cpp)
add_library(Hics::MotionCore ALIAS MotionCore)
target_compile_features(MotionCore PUBLIC cxx_std_20)
target_include_directories(MotionCore PUBLIC
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>)
set_target_properties(MotionCore PROPERTIES POSITION_INDEPENDENT_CODE ON)

if(HICS_MOTION_TESTS)
    enable_testing()
    add_executable(MotionCoreTests tests/core.cpp)
    target_link_libraries(MotionCoreTests PRIVATE MotionCore)
    add_test(NAME MotionCore.numeric COMMAND MotionCoreTests)
    add_executable(MotionReferenceTests tests/reference.cpp)
    target_link_libraries(MotionReferenceTests PRIVATE MotionCore)
    add_test(NAME MotionCore.reference COMMAND MotionReferenceTests)
    add_executable(MotionReversalTests tests/reversal.cpp)
    target_link_libraries(MotionReversalTests PRIVATE MotionCore)
    add_test(NAME MotionCore.reversal COMMAND MotionReversalTests)
endif()

install(TARGETS MotionCore EXPORT HicsMotionTargets ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR})
install(DIRECTORY include/ DESTINATION ${CMAKE_INSTALL_INCLUDEDIR})
set(token_dir "${CMAKE_INSTALL_DATADIR}/HicsMotion")
install(FILES tokens-v1.json DESTINATION "${token_dir}")
set(package_dir "${CMAKE_INSTALL_LIBDIR}/cmake/HicsMotion")
set(motion_qml_dir "${CMAKE_INSTALL_LIBDIR}/qt6/qml")
configure_package_config_file(cmake/HicsMotionConfig.cmake.in
    "${CMAKE_CURRENT_BINARY_DIR}/HicsMotionConfig.cmake"
    INSTALL_DESTINATION "${package_dir}" PATH_VARS motion_qml_dir token_dir)
write_basic_package_version_file("${CMAKE_CURRENT_BINARY_DIR}/HicsMotionConfigVersion.cmake"
    COMPATIBILITY SameMajorVersion)
install(EXPORT HicsMotionTargets NAMESPACE Hics:: DESTINATION "${package_dir}")
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/HicsMotionConfig.cmake"
              "${CMAKE_CURRENT_BINARY_DIR}/HicsMotionConfigVersion.cmake"
        DESTINATION "${package_dir}")

if(NOT HICS_MOTION_QUICK)
    if(HICS_MOTION_LAB)
        message(FATAL_ERROR "MotionLab requires HICS_MOTION_QUICK=ON")
    endif()
    return()
endif()

# Respect a deliberately pinned SDK. CMake may otherwise silently prefer a
# newer system installation when the selected version is too old.
if(Qt6_ROOT)
    find_package(Qt6 CONFIG REQUIRED COMPONENTS Core PATHS "${Qt6_ROOT}" NO_DEFAULT_PATH)
    if(Qt6_VERSION VERSION_LESS 6.9)
        message(FATAL_ERROR "HICS Motion requires Qt >= 6.9. Found Qt ${Qt6_VERSION} in ${Qt6_DIR}")
    endif()
endif()
find_package(Qt6 6.9 REQUIRED COMPONENTS Core Qml Quick)
message(STATUS "HICS Motion Qt ${Qt6_VERSION} from ${Qt6_DIR}")
qt_standard_project_setup(REQUIRES 6.9)
set(QT_QML_OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/${motion_qml_dir}")
if(NOT PROJECT_IS_TOP_LEVEL)
    set(HicsMotion_QML_IMPORT_PATH "${QT_QML_OUTPUT_DIRECTORY}" PARENT_SCOPE)
endif()
set_source_files_properties(src/MotionDiagnostics.qml PROPERTIES QT_RESOURCE_ALIAS MotionDiagnostics.qml)
set_source_files_properties(src/MotionReflow.qml PROPERTIES QT_RESOURCE_ALIAS MotionReflow.qml)
set_source_files_properties(src/MotionBlob.qml PROPERTIES QT_RESOURCE_ALIAS MotionBlob.qml)
set_source_files_properties(src/MotionTypePlaceholder.qml PROPERTIES QT_RESOURCE_ALIAS MotionTypePlaceholder.qml)
set_source_files_properties(src/MotionMorph.qml PROPERTIES QT_RESOURCE_ALIAS MotionMorph.qml)
set_source_files_properties(src/MotionPresets.qml PROPERTIES QT_RESOURCE_ALIAS MotionPresets.qml)
set_source_files_properties(src/MotionPriority.qml PROPERTIES QT_RESOURCE_ALIAS MotionPriority.qml)
qt_add_qml_module(MotionQuick SHARED
    URI Hics.Motion VERSION 1.0
    NO_CACHEGEN
    QML_FILES src/MotionPriority.qml src/MotionPresets.qml src/MotionMorph.qml src/MotionTypePlaceholder.qml src/MotionBlob.qml src/MotionReflow.qml src/MotionDiagnostics.qml
    DEPENDENCIES QtQuick
    SOURCES src/morphimage.h src/morphimage.cpp src/driver.h src/driver.cpp src/blob.h src/blob.cpp src/anchor.h src/anchor.cpp src/value.h src/value.cpp src/tokens.cpp src/theme.h src/theme.cpp src/drag.h src/drag.cpp src/bounds.h src/reply.h src/reply.cpp src/group.h src/group.cpp src/offset.h src/policy.h src/scalar.h src/scalar.cpp src/host.h src/host.cpp)
qt_add_resources(MotionQuick motion_defaults PREFIX "/hics/motion" FILES tokens-v1.json)
add_library(Hics::MotionQuick ALIAS MotionQuick)
target_include_directories(MotionQuick PRIVATE src)
target_link_libraries(MotionQuick PUBLIC Qt6::Quick PRIVATE MotionCore)

set(module_dir "${motion_qml_dir}/Hics/Motion")
install(TARGETS MotionQuick EXPORT HicsMotionTargets LIBRARY DESTINATION ${CMAKE_INSTALL_LIBDIR})
install(TARGETS MotionQuickplugin LIBRARY DESTINATION "${module_dir}")
set_target_properties(MotionQuickplugin PROPERTIES INSTALL_RPATH "$ORIGIN/../../../..")
install(FILES "${QT_QML_OUTPUT_DIRECTORY}/Hics/Motion/qmldir"
              src/MotionPriority.qml src/MotionPresets.qml src/MotionMorph.qml src/MotionTypePlaceholder.qml src/MotionBlob.qml src/MotionReflow.qml src/MotionDiagnostics.qml
              "${QT_QML_OUTPUT_DIRECTORY}/Hics/Motion/MotionQuick.qmltypes"
        DESTINATION "${module_dir}")

if(HICS_MOTION_LAB)
    find_package(Qt6 6.9 REQUIRED COMPONENTS QuickControls2)
    qt_add_executable(MotionLab lab/main.cpp)
    set_source_files_properties(lab/Main.qml PROPERTIES QT_RESOURCE_ALIAS Main.qml)
    # Qt 6.12 AOT output imports Qt_6_PRIVATE_API. Keep the gallery source portable.
    qt_add_qml_module(MotionLab NO_CACHEGEN URI Hics.MotionLab VERSION 1.0 QML_FILES lab/Main.qml lab/Nested.qml)
    target_link_libraries(MotionLab PRIVATE Qt6::QuickControls2 Qt6::Quick)
    add_dependencies(MotionLab MotionQuickplugin)
    file(RELATIVE_PATH lab_imports "/${CMAKE_INSTALL_BINDIR}" "/${motion_qml_dir}")
    target_compile_definitions(MotionLab PRIVATE LAB_IMPORTS="${lab_imports}")
    set_target_properties(MotionLab PROPERTIES
        RUNTIME_OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/${CMAKE_INSTALL_BINDIR}")
    install(TARGETS MotionLab RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
    if(HICS_MOTION_TESTS)
        add_test(NAME MotionLab.reverse COMMAND MotionLab --smoke)
        add_test(NAME MotionLab.themes COMMAND MotionLab --themes)
        set_tests_properties(MotionLab.reverse MotionLab.themes PROPERTIES TIMEOUT 10
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
    endif()
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionWindowTests tests/windows.cpp)
    target_link_libraries(MotionWindowTests PRIVATE Qt6::Quick)
    add_dependencies(MotionWindowTests MotionQuickplugin)
    add_test(NAME MotionQuick.windows COMMAND MotionWindowTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.windows PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionKeyTests tests/keys.cpp)
    target_link_libraries(MotionKeyTests PRIVATE Qt6::Quick)
    add_dependencies(MotionKeyTests MotionQuickplugin)
    add_test(NAME MotionQuick.keys COMMAND MotionKeyTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.keys PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionLayoutTests tests/layout.cpp)
    target_link_libraries(MotionLayoutTests PRIVATE Qt6::Quick)
    add_dependencies(MotionLayoutTests MotionQuickplugin)
    add_test(NAME MotionQuick.layout COMMAND MotionLayoutTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.layout PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionRequestTests tests/requests.cpp)
    target_include_directories(MotionRequestTests PRIVATE src)
    target_link_libraries(MotionRequestTests PRIVATE MotionQuick MotionCore)
    add_test(NAME MotionQuick.requests COMMAND MotionRequestTests)
    set_tests_properties(MotionQuick.requests PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionBurstTests tests/burst.cpp)
    target_link_libraries(MotionBurstTests PRIVATE Qt6::Quick)
    add_dependencies(MotionBurstTests MotionQuickplugin)
    add_test(NAME MotionQuick.burst COMMAND MotionBurstTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.burst PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionGroupTests tests/group.cpp)
    target_link_libraries(MotionGroupTests PRIVATE Qt6::Quick)
    add_dependencies(MotionGroupTests MotionQuickplugin)
    add_test(NAME MotionQuick.group COMMAND MotionGroupTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.group PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionReentryTests tests/reentry.cpp)
    target_include_directories(MotionReentryTests PRIVATE src)
    target_link_libraries(MotionReentryTests PRIVATE MotionQuick MotionCore)
    add_test(NAME MotionQuick.reentry COMMAND MotionReentryTests)
    set_tests_properties(MotionQuick.reentry PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionLifetimeTests tests/lifetime.cpp)
    target_include_directories(MotionLifetimeTests PRIVATE src)
    target_link_libraries(MotionLifetimeTests PRIVATE MotionQuick)
    add_test(NAME MotionQuick.lifetime COMMAND MotionLifetimeTests)
    set_tests_properties(MotionQuick.lifetime PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    find_package(Qt6 6.9 REQUIRED COMPONENTS Test)
    qt_add_executable(MotionPriorityTests tests/priority.cpp)
    target_link_libraries(MotionPriorityTests PRIVATE Qt6::Quick Qt6::Test)
    add_dependencies(MotionPriorityTests MotionQuickplugin)
    add_test(NAME MotionQuick.priority COMMAND MotionPriorityTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.priority PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionPolicyTests tests/policy.cpp)
    target_link_libraries(MotionPolicyTests PRIVATE Qt6::Quick)
    add_dependencies(MotionPolicyTests MotionQuickplugin)
    add_test(NAME MotionQuick.policy COMMAND MotionPolicyTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.policy PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionClockTests tests/clock.cpp)
    target_include_directories(MotionClockTests PRIVATE src)
    target_link_libraries(MotionClockTests PRIVATE MotionQuick MotionCore)
    add_test(NAME MotionQuick.clock COMMAND MotionClockTests)
    set_tests_properties(MotionQuick.clock PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionBoundsTests tests/bounds.cpp)
    target_include_directories(MotionBoundsTests PRIVATE src)
    target_link_libraries(MotionBoundsTests PRIVATE MotionQuick MotionCore)
    add_test(NAME MotionQuick.bounds COMMAND MotionBoundsTests)
    set_tests_properties(MotionQuick.bounds PROPERTIES TIMEOUT 10)
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionDragTests tests/drag.cpp)
    target_include_directories(MotionDragTests PRIVATE src)
    target_link_libraries(MotionDragTests PRIVATE MotionQuick MotionCore)
    add_test(NAME MotionQuick.drag COMMAND MotionDragTests)
    set_tests_properties(MotionQuick.drag PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionThemeTests tests/theme.cpp)
    target_link_libraries(MotionThemeTests PRIVATE Qt6::Quick)
    add_dependencies(MotionThemeTests MotionQuickplugin)
    add_test(NAME MotionQuick.theme COMMAND MotionThemeTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.theme PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionModeTests tests/modes.cpp)
    target_link_libraries(MotionModeTests PRIVATE Qt6::Quick)
    add_dependencies(MotionModeTests MotionQuickplugin)
    add_test(NAME MotionQuick.modes COMMAND MotionModeTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.modes PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionTokenTests tests/tokens.cpp)
    target_include_directories(MotionTokenTests PRIVATE src)
    target_link_libraries(MotionTokenTests PRIVATE MotionQuick MotionCore)
    add_test(NAME MotionQuick.tokens COMMAND MotionTokenTests "${CMAKE_CURRENT_SOURCE_DIR}/tokens-v1.json")
    set_tests_properties(MotionQuick.tokens PROPERTIES TIMEOUT 10)
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionHostTests tests/host.cpp)
    target_link_libraries(MotionHostTests PRIVATE Qt6::Quick)
    add_dependencies(MotionHostTests MotionQuickplugin)
    add_test(NAME MotionQuick.host COMMAND MotionHostTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.host PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionValueTests tests/value.cpp)
    target_include_directories(MotionValueTests PRIVATE src)
    target_link_libraries(MotionValueTests PRIVATE MotionQuick MotionCore)
    add_dependencies(MotionValueTests MotionQuickplugin)
    add_test(NAME MotionQuick.value COMMAND MotionValueTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.value PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()

if(HICS_MOTION_TESTS)
    qt_add_executable(MotionMorphTests tests/morph.cpp)
    target_link_libraries(MotionMorphTests PRIVATE Qt6::Quick)
    add_dependencies(MotionMorphTests MotionQuickplugin)
    add_test(NAME MotionQuick.morph COMMAND MotionMorphTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.morph PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionAnchorTests tests/anchor.cpp)
    target_link_libraries(MotionAnchorTests PRIVATE Qt6::Quick)
    add_dependencies(MotionAnchorTests MotionQuickplugin)
    add_test(NAME MotionQuick.anchor COMMAND MotionAnchorTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.anchor PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()
if(HICS_MOTION_TESTS)
    find_package(Qt6 6.9 REQUIRED COMPONENTS Test)
    qt_add_executable(MotionBlobTests tests/blob.cpp)
    target_link_libraries(MotionBlobTests PRIVATE Qt6::Quick Qt6::Test)
    add_dependencies(MotionBlobTests MotionQuickplugin)
    add_test(NAME MotionQuick.blob COMMAND MotionBlobTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.blob PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionReflowTests tests/reflow.cpp)
    target_link_libraries(MotionReflowTests PRIVATE Qt6::Quick)
    add_dependencies(MotionReflowTests MotionQuickplugin)
    add_test(NAME MotionQuick.reflow COMMAND MotionReflowTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.reflow PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionDriverTests tests/driver.cpp)
    target_link_libraries(MotionDriverTests PRIVATE Qt6::Quick Qt6::Test)
    add_dependencies(MotionDriverTests MotionQuickplugin)
    add_test(NAME MotionQuick.driver COMMAND MotionDriverTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.driver PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionDiagnosticsTests tests/diagnostics.cpp)
    target_link_libraries(MotionDiagnosticsTests PRIVATE Qt6::Quick Qt6::Test)
    add_dependencies(MotionDiagnosticsTests MotionQuickplugin)
    add_test(NAME MotionQuick.diagnostics COMMAND MotionDiagnosticsTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.diagnostics PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionEndpointTests tests/endpoints.cpp)
    target_include_directories(MotionEndpointTests PRIVATE src)
    target_link_libraries(MotionEndpointTests PRIVATE MotionQuick MotionCore Qt6::Test)
    add_dependencies(MotionEndpointTests MotionQuickplugin)
    foreach(scale IN ITEMS 1 1.25 1.5 2)
        add_test(NAME MotionQuick.endpoints-${scale} COMMAND MotionEndpointTests
            "${QT_QML_OUTPUT_DIRECTORY}" "${scale}")
        set_tests_properties(MotionQuick.endpoints-${scale} PROPERTIES TIMEOUT 10
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_SCALE_FACTOR=${scale}")
    endforeach()
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionContentTests tests/content.cpp)
    target_include_directories(MotionContentTests PRIVATE src)
    target_link_libraries(MotionContentTests PRIVATE MotionQuick MotionCore Qt6::Test)
    add_dependencies(MotionContentTests MotionQuickplugin)
    foreach(scale IN ITEMS 1 1.25 1.5 2)
        add_test(NAME MotionQuick.content-${scale} COMMAND MotionContentTests
            "${QT_QML_OUTPUT_DIRECTORY}" "${scale}")
        set_tests_properties(MotionQuick.content-${scale} PROPERTIES TIMEOUT 10
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_SCALE_FACTOR=${scale}")
    endforeach()
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionHandoffTests tests/handoff.cpp)
    target_include_directories(MotionHandoffTests PRIVATE src)
    target_link_libraries(MotionHandoffTests PRIVATE MotionQuick MotionCore Qt6::Test)
    add_dependencies(MotionHandoffTests MotionQuickplugin)
    foreach(scale IN ITEMS 1 1.25 1.5 2)
        add_test(NAME MotionQuick.handoff-${scale} COMMAND MotionHandoffTests
            "${QT_QML_OUTPUT_DIRECTORY}" "${scale}")
        set_tests_properties(MotionQuick.handoff-${scale} PROPERTIES TIMEOUT 10
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_SCALE_FACTOR=${scale}")
    endforeach()
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionResolutionTests tests/resolution.cpp)
    target_include_directories(MotionResolutionTests PRIVATE src)
    target_link_libraries(MotionResolutionTests PRIVATE MotionQuick MotionCore Qt6::Test)
    add_dependencies(MotionResolutionTests MotionQuickplugin)
    add_test(NAME MotionQuick.resolution COMMAND MotionResolutionTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.resolution PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
    if(HICS_MOTION_LAB)
        qt_add_executable(MotionNestedTests tests/nested.cpp)
        target_link_libraries(MotionNestedTests PRIVATE Qt6::QuickControls2 Qt6::Quick Qt6::Test)
        add_dependencies(MotionNestedTests MotionQuickplugin)
        add_test(NAME MotionQuick.nested COMMAND MotionNestedTests "${QT_QML_OUTPUT_DIRECTORY}" "${CMAKE_CURRENT_SOURCE_DIR}/lab/Nested.qml")
        set_tests_properties(MotionQuick.nested PROPERTIES TIMEOUT 15
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
    endif()
    qt_add_executable(MotionTypesTests tests/types.cpp)
    target_include_directories(MotionTypesTests PRIVATE src)
    target_link_libraries(MotionTypesTests PRIVATE MotionQuick MotionCore Qt6::Test)
    add_dependencies(MotionTypesTests MotionQuickplugin)
    add_test(NAME MotionQuick.types COMMAND MotionTypesTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.types PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionSelectionTests tests/selection.cpp)
    target_include_directories(MotionSelectionTests PRIVATE src)
    target_link_libraries(MotionSelectionTests PRIVATE MotionQuick MotionCore Qt6::Test)
    add_dependencies(MotionSelectionTests MotionQuickplugin)
    add_test(NAME MotionQuick.selection COMMAND MotionSelectionTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.selection PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionLossTests tests/loss.cpp)
    target_include_directories(MotionLossTests PRIVATE src)
    target_link_libraries(MotionLossTests PRIVATE MotionQuick MotionCore Qt6::Test)
    add_dependencies(MotionLossTests MotionQuickplugin)
    add_test(NAME MotionQuick.loss COMMAND MotionLossTests "${QT_QML_OUTPUT_DIRECTORY}")
    set_tests_properties(MotionQuick.loss PROPERTIES TIMEOUT 10
        ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
endif()
if(HICS_MOTION_TESTS)
    qt_add_executable(MotionResizeTests tests/resize.cpp)
    target_include_directories(MotionResizeTests PRIVATE src)
    target_link_libraries(MotionResizeTests PRIVATE MotionQuick MotionCore Qt6::Test)
    add_dependencies(MotionResizeTests MotionQuickplugin)
    foreach(scale IN ITEMS 1 1.25 1.5 2)
        add_test(NAME MotionQuick.resize-${scale} COMMAND MotionResizeTests
            "${QT_QML_OUTPUT_DIRECTORY}" "${scale}")
        set_tests_properties(MotionQuick.resize-${scale} PROPERTIES TIMEOUT 10
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_SCALE_FACTOR=${scale}")
    endforeach()
endif()
