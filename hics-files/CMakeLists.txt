cmake_minimum_required(VERSION 3.27)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON CACHE BOOL "Export native compilation database")
project(hics_files VERSION 0.1.0 LANGUAGES C CXX)
include(GNUInstallDirs)
find_package(Qt6 6.9 REQUIRED COMPONENTS Core Gui Qml Quick QuickControls2 Concurrent DBus)
find_package(ICU 70 REQUIRED COMPONENTS uc)
find_package(PkgConfig REQUIRED)
pkg_check_modules(SECCOMP REQUIRED libseccomp)
find_program(CARGO_EXECUTABLE cargo HINTS "$ENV{HOME}/.cargo/bin" REQUIRED)
if(CMAKE_BUILD_TYPE STREQUAL "Release")
    set(CARGO_PROFILE_ARGUMENT --release)
    set(CARGO_PROFILE_DIRECTORY release)
else()
    set(CARGO_PROFILE_DIRECTORY debug)
endif()
set(CARGO_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/cargo" CACHE PATH "Cargo build output")
add_custom_target(hics-fm ALL
    COMMAND "${CARGO_EXECUTABLE}" build --locked --workspace
        --manifest-path "${CMAKE_SOURCE_DIR}/Cargo.toml"
        --target-dir "${CARGO_OUTPUT_DIRECTORY}" ${CARGO_PROFILE_ARGUMENT}
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    USES_TERMINAL
    VERBATIM)
install(PROGRAMS
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm"
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm-app"
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm-cli"
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm-preview"
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm-media"
    DESTINATION "${CMAKE_INSTALL_BINDIR}")
enable_testing()
add_test(NAME rust-contracts COMMAND "${CARGO_EXECUTABLE}" test --locked --workspace
    --manifest-path "${CMAKE_SOURCE_DIR}/Cargo.toml"
    --target-dir "${CARGO_OUTPUT_DIRECTORY}")

option(HICS_FM_FUSE "Read-only FUSE file export" ON)
if(HICS_FM_FUSE)
    pkg_check_modules(FUSE3 REQUIRED IMPORTED_TARGET fuse3>=3.5)
    add_executable(hics-fm-fuse native/hics-fm-fuse.c)
    target_compile_features(hics-fm-fuse PRIVATE c_std_17)
    target_link_libraries(hics-fm-fuse PRIVATE PkgConfig::FUSE3)
    set_target_properties(hics-fm-fuse PROPERTIES
        RUNTIME_OUTPUT_DIRECTORY "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}")
    install(TARGETS hics-fm-fuse RUNTIME DESTINATION "${CMAKE_INSTALL_BINDIR}")
endif()

option(HICS_FM_MTP "Native camera import" ON)
if(HICS_FM_MTP)
    pkg_check_modules(MTP REQUIRED IMPORTED_TARGET libmtp)
    add_executable(hics-fm-mtp native/hics-fm-mtp.c)
    target_compile_features(hics-fm-mtp PRIVATE c_std_17)
    target_link_libraries(hics-fm-mtp PRIVATE PkgConfig::MTP)
    set_target_properties(hics-fm-mtp PROPERTIES
        RUNTIME_OUTPUT_DIRECTORY "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}")
    install(TARGETS hics-fm-mtp RUNTIME DESTINATION "${CMAKE_INSTALL_BINDIR}")
endif()

install(FILES data/org.hics.Files.desktop DESTINATION "${CMAKE_INSTALL_DATADIR}/applications")
install(FILES data/dbus/org.freedesktop.FileManager1.xml DESTINATION "${CMAKE_INSTALL_DATADIR}/hics-files/dbus")

# Never replace the shell's hics.portal (Inhibit) or edit portals.conf.
option(HICS_INSTALL_FILECHOOSER "Install HICS Files portal activation metadata" OFF)
if(HICS_INSTALL_FILECHOOSER)
    set(provider_service org.freedesktop.impl.portal.desktop.hicsfiles.service)
    configure_file("data/dbus/${provider_service}.in" "${provider_service}" @ONLY)
    install(FILES "${CMAKE_CURRENT_BINARY_DIR}/${provider_service}"
            DESTINATION "${CMAKE_INSTALL_DATADIR}/dbus-1/services" COMPONENT FileChooser)
    install(FILES data/hicsfiles.portal DESTINATION "${CMAKE_INSTALL_DATADIR}/xdg-desktop-portal/portals" COMPONENT FileChooser)
endif()

# Separate build only. Never install a privileged service with the desktop app.
option(HICS_BUILD_OWNERSHIP "Build isolated fd-only ownership helper and tests" OFF)
if(HICS_BUILD_OWNERSHIP)
    add_subdirectory(native/ownership)
endif()
