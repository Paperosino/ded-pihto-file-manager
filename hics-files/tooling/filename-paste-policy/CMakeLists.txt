cmake_minimum_required(VERSION 3.27)
project(filename_paste_policy_probe LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_AUTOMOC ON)
find_package(Qt6 6.9 REQUIRED COMPONENTS Quick Test Concurrent)
find_package(PkgConfig REQUIRED)
find_package(ICU 70 REQUIRED COMPONENTS uc i18n)
find_package(Threads REQUIRED)
pkg_check_modules(WAYLAND REQUIRED IMPORTED_TARGET wayland-client)
set(adapter ../../crates/hics-fm-qt/cpp)
set(policy_sources
    ${adapter}/filename_paste_policy.cpp ${adapter}/filename_paste_policy.h
    ${adapter}/filename_clipboard_reader.cpp ${adapter}/filename_clipboard_reader.h
    ${adapter}/filename_clipboard_stream.cpp ${adapter}/filename_clipboard_stream.h
    ${adapter}/clipboard_barrier.cpp ${adapter}/clipboard_barrier.h
    ${adapter}/preview_texture.cpp ${adapter}/preview_texture.h
    ${adapter}/clipboard_intent.cpp ${adapter}/clipboard_intent.h)
add_executable(filename-paste-probe probe.cpp ${policy_sources})
add_executable(filename-paste-lazy-red lazy_red_probe.cpp ${policy_sources})
add_executable(filename-paste-stream stream_probe.cpp ${adapter}/filename_clipboard_stream.cpp)
target_include_directories(filename-paste-stream PRIVATE ${adapter})
target_link_libraries(filename-paste-stream PRIVATE Threads::Threads)
add_executable(filename-paste-native native_probe.cpp)
add_executable(filename-paste-native-peer native_peer_probe.cpp ${policy_sources})
foreach(probe filename-paste-probe filename-paste-lazy-red filename-paste-native filename-paste-native-peer)
    target_include_directories(${probe} PRIVATE ${adapter})
    # Reuse qt-passive-tap's validated matching-header setup: this SDK need not
    # export a Qt6::QuickPrivate CMake target.
    foreach(module Core Gui Qml QmlModels Quick)
        pkg_check_modules(sdk REQUIRED Qt6${module})
        if(NOT sdk_VERSION VERSION_EQUAL Qt6Core_VERSION)
            message(FATAL_ERROR "Qt6${module} pkg-config ${sdk_VERSION} differs from CMake Qt ${Qt6Core_VERSION}")
        endif()
        pkg_get_variable(include_root Qt6${module} includedir)
        set(version_root "${include_root}/Qt${module}/${sdk_VERSION}")
        if(NOT IS_DIRECTORY "${version_root}/Qt${module}/private")
            message(FATAL_ERROR "Missing matching private SDK: ${version_root}/Qt${module}/private")
        endif()
        target_include_directories(${probe} PRIVATE "${version_root}" "${version_root}/Qt${module}")
    endforeach()
    target_link_libraries(${probe} PRIVATE Qt6::Quick Qt6::Test Qt6::Concurrent ICU::uc ICU::i18n PkgConfig::WAYLAND)
endforeach()
