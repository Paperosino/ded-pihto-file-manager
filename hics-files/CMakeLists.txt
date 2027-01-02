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
# Keep tooling metadata private to this application. The runtime registers
# the C++ types itself and must never load a second copy of the plugin.
set(QML_TOOLING_DIR "${CMAKE_BINARY_DIR}/qml-tooling")
set(QML_CARGO_CONFIG "${CMAKE_BINARY_DIR}/qml-cargo.toml")
string(REPLACE "\\" "\\\\" QML_CONFIG_PATH "${QML_TOOLING_DIR}")
string(REPLACE "\"" "\\\"" QML_CONFIG_PATH "${QML_CONFIG_PATH}")
file(WRITE "${QML_CARGO_CONFIG}" "[env]\nHICS_FM_QML_TOOLING = { value = \"${QML_CONFIG_PATH}\", force = true }\n")
# Only the unprivileged descriptor-copy mode ships with the file manager.
# The separate polkit service remains opt-in and has no install rule.
add_executable(hics-copy-owner native/ownership/helper.cpp native/ownership/copy_owner.cpp)
target_compile_features(hics-copy-owner PRIVATE cxx_std_20)
target_compile_definitions(hics-copy-owner PRIVATE HICS_COPY_ONLY)
install(PROGRAMS "$<TARGET_FILE:hics-copy-owner>"
    DESTINATION "${CMAKE_INSTALL_LIBEXECDIR}/hics-files" RENAME hics-fm-helper)
add_custom_target(hics-fm ALL
    COMMAND "${CMAKE_COMMAND}" -E env
        "HICS_COPY_INSTALL=${CMAKE_INSTALL_FULL_LIBEXECDIR}/hics-files/hics-fm-helper"
        "${CARGO_EXECUTABLE}" build --locked --workspace --config "${QML_CARGO_CONFIG}"
        --manifest-path "${CMAKE_SOURCE_DIR}/Cargo.toml"
        --target-dir "${CARGO_OUTPUT_DIRECTORY}" ${CARGO_PROFILE_ARGUMENT}
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    USES_TERMINAL
    VERBATIM)
install(DIRECTORY "${QML_TOOLING_DIR}/Hics"
    DESTINATION "${CMAKE_INSTALL_DATADIR}/hics-files/qml"
    COMPONENT QmlTooling
    FILES_MATCHING PATTERN "qmldir" PATTERN "*.qmltypes")
install(PROGRAMS
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm"
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm-app"
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm-cli"
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm-preview"
    "${CARGO_OUTPUT_DIRECTORY}/${CARGO_PROFILE_DIRECTORY}/hics-fm-media"
    DESTINATION "${CMAKE_INSTALL_BINDIR}")
enable_testing()
add_test(NAME qml-tooling-install
    COMMAND python3 -B "${CMAKE_SOURCE_DIR}/scripts/test-qml-tooling-install.py"
        "${CMAKE_COMMAND}" "${CMAKE_BINARY_DIR}" "${CMAKE_INSTALL_DATADIR}")
add_test(NAME rust-contracts COMMAND "${CARGO_EXECUTABLE}" test --locked --workspace
    --manifest-path "${CMAKE_SOURCE_DIR}/Cargo.toml"
    --target-dir "${CARGO_OUTPUT_DIRECTORY}"
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}")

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

install(FILES data/org.hics.Files.desktop DESTINATION "${CMAKE_INSTALL_DATADIR}/applications" COMPONENT Icons)
install(DIRECTORY data/icons/hicolor DESTINATION "${CMAKE_INSTALL_DATADIR}/icons" COMPONENT Icons)
install(FILES data/dbus/org.freedesktop.FileManager1.xml DESTINATION "${CMAKE_INSTALL_DATADIR}/hics-files/dbus")

# Product license, bundled font texts, vendored notices and generated
# third-party notices accompany every installation (REQ-UX-026).
find_package(Python3 REQUIRED COMPONENTS Interpreter)
set(HICS_NOTICE_FILE "${CMAKE_BINARY_DIR}/THIRD_PARTY_NOTICES.md")
set(HICS_LICENSE_INPUTS
    LICENSE
    data/fonts/GoogleSansFlex-LICENSE data/fonts/MaterialSymbols-LICENSE
    vendor/lopdf/LICENSE
    vendor/qt-build-utils/LICENSE-Apache-2.0 vendor/qt-build-utils/LICENSE-MIT
    vendor/suppaftp/LICENSE-APACHE vendor/suppaftp/LICENSE-MIT
    vendor/webpki-root-certs/LICENSE
    vendor/xxhash-rust/LICENSE)
add_custom_command(
    OUTPUT "${HICS_NOTICE_FILE}"
    COMMAND "${Python3_EXECUTABLE}" -B "${CMAKE_SOURCE_DIR}/scripts/collect-notices.py"
        --root "${CMAKE_SOURCE_DIR}" --output "${HICS_NOTICE_FILE}"
    DEPENDS "${CMAKE_SOURCE_DIR}/scripts/collect-notices.py"
        "${CMAKE_SOURCE_DIR}/Cargo.toml" "${CMAKE_SOURCE_DIR}/Cargo.lock"
        ${HICS_LICENSE_INPUTS}
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    COMMENT "Collect third-party license notices"
    VERBATIM)
add_custom_target(hics-fm-notices ALL DEPENDS "${HICS_NOTICE_FILE}")
add_dependencies(hics-fm-notices hics-fm)
set(HICS_INSTALL_LICENSEDIR "${CMAKE_INSTALL_DATADIR}/licenses/hics-files")
install(FILES LICENSE DESTINATION "${HICS_INSTALL_LICENSEDIR}" COMPONENT Licenses)
install(FILES data/fonts/GoogleSansFlex-LICENSE data/fonts/MaterialSymbols-LICENSE
    DESTINATION "${HICS_INSTALL_LICENSEDIR}/fonts" COMPONENT Licenses)
install(FILES vendor/lopdf/LICENSE
    DESTINATION "${HICS_INSTALL_LICENSEDIR}/vendor/lopdf" COMPONENT Licenses)
install(FILES vendor/qt-build-utils/LICENSE-Apache-2.0 vendor/qt-build-utils/LICENSE-MIT
    DESTINATION "${HICS_INSTALL_LICENSEDIR}/vendor/qt-build-utils" COMPONENT Licenses)
install(FILES vendor/suppaftp/LICENSE-APACHE vendor/suppaftp/LICENSE-MIT
    DESTINATION "${HICS_INSTALL_LICENSEDIR}/vendor/suppaftp" COMPONENT Licenses)
install(FILES vendor/webpki-root-certs/LICENSE
    DESTINATION "${HICS_INSTALL_LICENSEDIR}/vendor/webpki-root-certs" COMPONENT Licenses)
install(FILES vendor/xxhash-rust/LICENSE
    DESTINATION "${HICS_INSTALL_LICENSEDIR}/vendor/xxhash-rust" COMPONENT Licenses)
install(FILES "${HICS_NOTICE_FILE}" DESTINATION "${HICS_INSTALL_LICENSEDIR}" COMPONENT Licenses)
add_test(NAME license-install
    COMMAND "${Python3_EXECUTABLE}" -B "${CMAKE_SOURCE_DIR}/scripts/test-license-install.py"
        "${CMAKE_COMMAND}" "${CMAKE_BINARY_DIR}" "${CMAKE_SOURCE_DIR}"
        "${CMAKE_INSTALL_DATADIR}")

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

option(HICS_GIT_EXTENSION "Build the optional read-only Git inspector" OFF)
if(HICS_GIT_EXTENSION)
    pkg_check_modules(GIT_EXTENSION REQUIRED IMPORTED_TARGET libgit2>=1.8)
    add_executable(hics-fm-git extensions/git/main.cpp)
    target_compile_features(hics-fm-git PRIVATE cxx_std_20)
    target_link_libraries(hics-fm-git PRIVATE Qt6::Core PkgConfig::GIT_EXTENSION)
    install(TARGETS hics-fm-git RUNTIME DESTINATION "${CMAKE_INSTALL_BINDIR}")
endif()
