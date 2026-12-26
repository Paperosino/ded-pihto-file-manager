// Test-only wall time in the real fsync. No substitution of durability policy.
#include <atomic>
#include <cerrno>
#include <chrono>
#include <cstdio>
#include <dlfcn.h>
#include <sys/stat.h>
#include <unistd.h>
#include <cstring>
#include <cstdlib>

namespace {
struct Metric {
    std::atomic<long long> calls{}, ns{}, errors{};
};
Metric groups[3];
int category(int fd) {
    struct stat s{};
    if (fstat(fd, &s)==0 && S_ISDIR(s.st_mode)) return 0;
    char path[64], name[4096];
    snprintf(path,sizeof path,"/proc/self/fd/%d",fd);
    auto n=readlink(path,name,sizeof(name)-1);
    if (n<0) return 2;
    name[n]=0;
    return strstr(name,"/state/hics-fm/undo.jsonl") ? 1 : 2;
}
__attribute__((destructor)) void report() {
    const char *names[]={"directory","journal","other"};
    for (int i=0;i<3;++i)
        fprintf(stderr,"SYNC %s calls=%lld ns=%lld errors=%lld\n",names[i],
                groups[i].calls.load(),groups[i].ns.load(),groups[i].errors.load());
}
}
extern "C" int fsync(int fd) {
    using namespace std::chrono;
    static auto real=reinterpret_cast<int(*)(int)>(dlsym(RTLD_NEXT,"fsync"));
    if (!real) { errno=ENOSYS; return -1; }
    const auto start=steady_clock::now();
    const int rc=real(fd);
    const int saved=errno;
    const auto duration=duration_cast<nanoseconds>(steady_clock::now()-start).count();
    const int kind=category(fd);
    auto &metric=groups[kind];
    const auto count=++metric.calls;
    if (!rc && kind==1) {
        const char *stop=getenv("F01_EXIT_AFTER_SYNC");
        if (stop && count==std::atoll(stop)) _exit(86);
        // Model a lost acknowledgement. The bytes may already be durable.
        const auto policy=getenv("F01_POLICY");
        const auto failure=policy && !strcmp(policy,"normal") ? 2 : 65;
        if (stop && !strcmp(stop,"eio") && count==failure) {
            fprintf(stderr,"INJECT journal sync %d EIO\n",failure);
            ++metric.errors;
            errno=EIO;
            return -1;
        }
    }
    metric.ns+=duration;
    if (rc) ++metric.errors;
    errno=saved;
    return rc;
}
