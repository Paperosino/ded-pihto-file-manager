#ifndef HICS_OWNERSHIP_TEST
#error "Compile walk.cpp and walk_test.cpp with -DHICS_OWNERSHIP_TEST"
#endif

#include "walk.h"

#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <fcntl.h>
#include <filesystem>
#include <string>
#include <string_view>
#include <sys/stat.h>
#include <unistd.h>

namespace fs = std::filesystem;
namespace {
unsigned calls{};
unsigned rejectCall{};
const uid_t target = getuid() + 1;

void require(bool ok, const char* reason)
{
    if (!ok) {
        std::fprintf(stderr, "FAIL %s (errno %d)\n", reason, errno);
        std::exit(1);
    }
}

void create(const fs::path& path)
{
    int fd = open(path.c_str(), O_CREAT | O_EXCL | O_WRONLY | O_CLOEXEC, 0600);
    require(fd >= 0 && close(fd) == 0, "create private fixture");
}

ownership::Result run(const fs::path& path, bool recursive = true,
                      const std::function<bool()>& stop = {})
{
    calls = 0;
    int fd = open(path.c_str(), O_PATH | O_NOFOLLOW | O_CLOEXEC);
    require(fd >= 0, "open fixture");
    auto r = ownership::walkForTest(fd, getuid(), target, getgid(), recursive, stop);
    require(close(fd) == 0, "descriptor remains borrowed");
    require(r.visited == r.changed + r.failed + r.skipped, "counter invariant");
    return r;
}
} // namespace

int ownership::simulateChange(int fd, uid_t uid, gid_t gid)
{
    struct stat st{};
    require(!fstat(fd, &st) && (S_ISDIR(st.st_mode) || S_ISREG(st.st_mode))
            && st.st_uid == getuid() && uid == target && gid == getgid(),
            "simulation received validated descriptor and IDs");
    if (++calls == rejectCall) {
        errno = EACCES;
        return -1;
    }
    return 0;
}

int main(int argc, char** argv)
{
    require(getuid() && geteuid() == getuid(), "nonprivileged account required");
    const char* temp = std::getenv("TMPDIR");
    require(temp && fs::canonical(temp).string().starts_with("/var/tmp/"),
            "use a dedicated TMPDIR under /var/tmp");
    std::string pattern = std::string(temp) + "/ownership-XXXXXX";
    require(mkdtemp(pattern.data()), "mkdtemp");
    const fs::path base(pattern);
    const auto root = base / "tree";
    fs::create_directory(root);
    create(root / "file");
    if (argc == 2 && std::string_view(argv[1]) == "--probe") {
        const auto result = run(root / "file", false);
        std::printf("changed=%u failed=%u error=%d calls=%u\n",
                    result.changed, result.failed, result.firstError, calls);
        fs::remove_all(base);
        return 0;
    }
    create(base / "outside");
    fs::create_symlink(base / "outside", root / "trap");
    create(base / "linked");
    fs::create_hard_link(base / "linked", root / "alias");
    require(!mkfifo((root / "pipe").c_str(), 0600), "fixture FIFO");

    for (const char* name : {"trap", "alias", "pipe"}) {
        auto r = run(root / name);
        require(r.failed == 1 && r.firstError == EPERM && !calls, "unsafe root denied");
    }
    auto r = run(root);
    require(r.visited == 5 && r.changed == 2 && r.failed == 3 && calls == 2,
            "recursive symlink, hard link and FIFO denied");
    require(run(root, false).changed == 1 && calls == 1, "nonrecursive");
    r = run(root, true, [] { return true; });
    require(r.cancelled && !r.visited && !calls, "pre-cancelled");
    fs::remove(root / "trap");
    fs::remove(root / "alias");
    fs::remove(root / "pipe");
    create(root / "other");
    r = run(root, true, [] { return calls == 1; });
    require(r.cancelled && r.changed == 1 && r.skipped == 1 && calls == 1,
            "cancelled after first child");
    rejectCall = 1;
    r = run(root);
    require(r.changed == 2 && r.failed == 1 && r.firstError == EACCES,
            "partial after refused change");
    rejectCall = 0;

    unsigned checks = 0;
    r = run(root / "file", false, [&] {
        if (++checks == 2)
            fs::create_hard_link(root / "file", base / "race");
        return false;
    });
    require(checks == 2 && r.failed == 1 && r.firstError == EPERM && !calls,
            "link count revalidated before mutation");
    fs::remove(base / "race");

    int fd = open((root / "file").c_str(), O_RDONLY | O_CLOEXEC);
    require(fd >= 0, "open ordinary fd");
    require(ownership::walkForTest(fd, getuid(), target, getgid(), false, {}).failed == 1,
            "ordinary fd rejected");
    require(!calls && !close(fd), "ordinary fd remains borrowed");
    fd = open((root / "file").c_str(), O_PATH | O_CLOEXEC);
    require(fd >= 0, "open file");
    calls = 0;
    require(ownership::walkForTest(fd, target, target, getgid(), false, {}).failed == 1,
            "foreign file");
    require(ownership::walkForTest(fd, getuid(), uid_t(-1), getgid(), false, {}).failed == 1,
            "sentinel uid");
    require(ownership::eligible(fd, getuid()), "eligible pinned file");
    require(ownership::walkForTest(fd, getuid(), 0, getgid(), false, {}).failed == 1, "root uid");
    require(ownership::walkForTest(fd, getuid(), target, 0, false, {}).failed == 1, "root gid");
    struct stat st{};
    require(!fstat(fd, &st), "stat fixture");
    require(ownership::walkForTest(fd, getuid(), getuid(), st.st_gid, false, {}).skipped == 1,
            "unchanged");
    require(!calls && !close(fd), "no mutation on validation failure or no-op");

    if (argc == 2 && std::string_view(argv[1]) == "--large") {
        const auto large = base / "large";
        fs::create_directory(large);
        for (unsigned i = 0; i < 200000; ++i)
            create(large / std::to_string(i));
        r = run(large);
        require(r.limited && r.visited == 100000 && r.changed == 99999
                && r.skipped == 1 && !r.failed && calls == 99999, "100k object cap");
        std::puts("PASS 200000 files, 100000 visits including root");
    }
    fs::remove_all(base);
    std::puts("PASS ownership fd traversal with simulated mutation");
}
