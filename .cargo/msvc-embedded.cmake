# Opt-in for Windows builds whose MSVC program database manager fails with C1902.
# Keep compiler debug information in each object file instead of using mspdbsrv.
set(CMAKE_POLICY_DEFAULT_CMP0141 NEW)
set(CMAKE_MSVC_DEBUG_INFORMATION_FORMAT Embedded)

# Rust on MSVC uses the non-debug dynamic CRT by default, including in dev builds.
set(CMAKE_POLICY_DEFAULT_CMP0091 NEW)
set(CMAKE_MSVC_RUNTIME_LIBRARY MultiThreadedDLL)
