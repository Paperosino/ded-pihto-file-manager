// Synthetic slow mount for the private GUI probe. Only delay the destination
// directory itself, never a service descriptor or the original test process.
#include <dlfcn.h>
#include <sys/vfs.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include <cerrno>
#include <cstdlib>
#include <cstdio>

extern "C" int fstatfs(int fd, struct statfs *out) noexcept {
    static const auto real = reinterpret_cast<decltype(&fstatfs)>(dlsym(RTLD_NEXT, "fstatfs"));
    if (!real) std::_Exit(91);
    const int result = real(fd, out);
    if (result != 0) return result;
    const int saved = errno;
    struct stat expected{}, actual{};
    const char *path = std::getenv("SLOW_DESTINATION");
    if (path && stat(path, &expected) == 0 && fstat(fd, &actual) == 0 &&
        expected.st_dev == actual.st_dev && expected.st_ino == actual.st_ino) {
        timespec remaining{0, 12000000};
        while (nanosleep(&remaining, &remaining) < 0 && errno == EINTR) {}
        std::fprintf(stderr, "INJECT destination fstatfs 12ms\n");
    }
    errno = saved;
    return result;
}
