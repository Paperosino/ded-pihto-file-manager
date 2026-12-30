add_executable(hics-fm-admin-copy admin_client.cpp)
target_compile_features(hics-fm-admin-copy PRIVATE cxx_std_20)
target_link_libraries(hics-fm-admin-copy PRIVATE Qt6::DBus)
add_executable(hics-fm-helper helper.cpp copy_owner.cpp auth.cpp admin.cpp walk.cpp)
target_link_libraries(hics-fm-helper PRIVATE Qt6::DBus Qt6::Concurrent)
add_executable(ownership-auth-test auth_test.cpp auth.cpp)
target_link_libraries(ownership-auth-test PRIVATE Qt6::DBus)
add_executable(ownership-walk-test walk_test.cpp walk.cpp)
target_compile_definitions(ownership-walk-test PRIVATE HICS_OWNERSHIP_TEST)
foreach(target hics-fm-helper ownership-auth-test ownership-walk-test)
    target_compile_features(${target} PRIVATE cxx_std_20)
endforeach()
add_test(NAME ownership-auth COMMAND ownership-auth-test)
add_test(NAME ownership-copy-fd COMMAND python3 -B
    "${CMAKE_CURRENT_SOURCE_DIR}/../../scripts/test-copy-owner-fd.py" $<TARGET_FILE:hics-fm-helper>)
add_test(NAME ownership-boundary COMMAND python3 -B
    "${CMAKE_CURRENT_SOURCE_DIR}/../../scripts/test-owner-boundary.py")
add_test(NAME ownership-walk COMMAND ownership-walk-test)
add_test(NAME ownership-walk-fd COMMAND python3 -B
    "${CMAKE_CURRENT_SOURCE_DIR}/../../scripts/test-owner-walk-fd.py" $<TARGET_FILE:ownership-walk-test>)

set(client ../../crates/hics-fm-qt/cpp/ownership_client)
add_executable(ownership-wire-test wire_test.cpp auth.cpp admin.cpp walk.cpp ${client}.cpp ${client}.h)
set_target_properties(ownership-wire-test PROPERTIES AUTOMOC ON)
target_compile_features(ownership-wire-test PRIVATE cxx_std_20)
target_compile_definitions(ownership-wire-test PRIVATE HICS_OWNERSHIP_TEST)
target_link_libraries(ownership-wire-test PRIVATE Qt6::DBus Qt6::Concurrent)
add_test(NAME ownership-wire COMMAND bash ${CMAKE_CURRENT_SOURCE_DIR}/private-bus.sh $<TARGET_FILE:ownership-wire-test>)
set_tests_properties(ownership-wire PROPERTIES TIMEOUT 20)

# Invoked only by the disposable KVM harness, never installed.
add_executable(ownership-guest-client EXCLUDE_FROM_ALL guest_client.cpp)
target_compile_features(ownership-guest-client PRIVATE cxx_std_20)
target_link_libraries(ownership-guest-client PRIVATE Qt6::DBus)
