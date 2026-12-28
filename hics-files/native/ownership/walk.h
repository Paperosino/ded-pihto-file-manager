#pragma once

#include <cstdint>
#include <functional>
#include <sys/types.h>

namespace ownership {

struct Result {
    uint32_t visited{}, changed{}, failed{}, skipped{};
    bool limited{}, cancelled{};
    int firstError{};
};

bool eligible(int fd, uid_t caller);

// Borrowed O_PATH fd. The caller must authenticate and validate target IDs.
// visited = changed + failed + skipped (unchanged or interrupted ancestors).
Result walk(int fd, uid_t caller, uid_t uid, gid_t gid, bool recursive,
            const std::function<bool()>& cancelled);

#ifdef HICS_OWNERSHIP_TEST
Result walkForTest(
            int fd, uid_t caller, uid_t uid, gid_t gid, bool recursive,
            const std::function<bool()>& cancelled);

int simulateChange(int fd, uid_t uid, gid_t gid);
#endif

} // namespace ownership
