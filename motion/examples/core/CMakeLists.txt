cmake_minimum_required(VERSION 3.24)
project(StandaloneMotion LANGUAGES CXX)
find_package(HicsMotion 1.0 REQUIRED COMPONENTS Core)
add_executable(standalone main.cpp)
# Exercise the entire archive including any future unreferenced translation units.
target_link_libraries(standalone PRIVATE "$<LINK_LIBRARY:WHOLE_ARCHIVE,Hics::MotionCore>")
