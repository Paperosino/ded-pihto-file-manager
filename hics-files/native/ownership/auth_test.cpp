#include "auth.h"
#include <cstdio>

#define CHECK(condition) do { if (!(condition)) { \
    std::fprintf(stderr, "auth_test line %d: %s\n", __LINE__, #condition); return 1; \
} } while (false)

int main()
{
    const auto sender = QStringLiteral(":1.23");
    std::atomic_bool cancelled{false};
    // These must reject before any bus or NSS access.
    CHECK(!ownership::authorize(QStringLiteral("org.example.App"), 42, 43, cancelled, false));
    CHECK(!ownership::authorize(sender, 0, 43, cancelled, false));
    CHECK(!ownership::authorize(sender, 42, 0, cancelled, false));
    CHECK(!ownership::authorize(sender, 0xffffffffU, 43, cancelled, false));
    CHECK(!ownership::authorize(sender, 42, 0xffffffffU, cancelled, false));
    cancelled = true;
    CHECK(!ownership::authorize(sender, 42, 43, cancelled, false));
    cancelled = false;

    int challenges = 0;
    enum Scenario { Inactive, Unknown, Denied, Cancel, Changed, Logout, Success };
    auto simulate = [&](Scenario scenario) {
        bool prompted = false;
        auto session = [&](const QString &identity) {
            return identity == sender && scenario != Inactive && !(prompted && scenario == Logout);
        };
        auto lookup = [&](quint32 uid, quint32 gid) -> std::optional<ownership::detail::Accounts> {
            if (scenario == Unknown || uid != 42 || gid != 43)
                return std::nullopt;
            return ownership::detail::Accounts{"user", prompted && scenario == Changed ? "new" : "old"};
        };
        auto challenge = [&](const QString &identity, quint32 uid, quint32 gid, const std::atomic_bool &) {
            ++challenges;
            prompted = true;
            cancelled = scenario == Cancel;
            return identity == sender && uid == 42 && gid == 43 && scenario != Denied;
        };
        return ownership::detail::check(sender, 42, 43, cancelled, session, lookup, challenge);
    };
    CHECK(!simulate(Inactive));
    CHECK(!simulate(Unknown));
    CHECK(challenges == 0);
    CHECK(!simulate(Denied));
    CHECK(!simulate(Cancel));
    cancelled = false;
    CHECK(!simulate(Changed));
    CHECK(!simulate(Logout));
    CHECK(simulate(Success));
    CHECK(challenges == 5);
    return 0;
}
