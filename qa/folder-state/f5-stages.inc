// Optional GUI-thread diagnostics. Buffer events until both measurements end.
class F5Stages : public QObject {
    struct Event { const char *name; qint64 ns; int entries; };
    QVector<Event> events;
    QElapsedTimer &clock;
    QPointer<QObject> destination;

    void mark(const char *name) {
        const auto ns = clock.nsecsElapsed();
        if (!destination) qFatal("F5 destination disappeared");
        events.append(Event{name, ns, destination->property("totalCount").toInt()});
    }

    template<class Callback>
    void watch(QObject *sender, const char *signal, Callback callback) {
        auto *mapper = new QSignalMapper(this);
        mapper->setMapping(sender, 1);
        if (!QObject::connect(sender, signal, mapper, SLOT(map())))
            qFatal("Missing F5 signal %s", signal);
        QObject::connect(mapper, &QSignalMapper::mappedInt, this, callback);
    }

public:
    qint64 pollNs = -1;

    F5Stages(QElapsedTimer &timer, QObject *job, QObject *folder)
        : clock(timer), destination(folder) {
        events.reserve(64);
        watch(job, SIGNAL(busyChanged()), [this, job] {
            mark(job->property("busy").toBool() ? "start" : "idle");
        });
        watch(folder, SIGNAL(refreshingChanged()), [this, folder] {
            mark(folder->property("refreshing").toBool() ? "scan" : "settled");
        });
        watch(folder, SIGNAL(refreshAboutToApply()), [this] { mark("apply"); });
        watch(folder, SIGNAL(refreshApplied()), [this] { mark("applied"); });
    }

    bool observe(const QString &path) {
        if (pollNs < 0) {
            mark("poll");
            pollNs = events.last().ns;
        }
        if (!destination || destination->property("location").toString() != path)
            qFatal("F5 lost destination B");
        for (auto flag : {"busy", "refreshing", "sorting"})
            if (destination->property(flag).toBool()) return false;
        if (!destination->property("error").toString().isEmpty())
            qFatal("F5 destination refresh failed");
        if (destination->property("totalCount").toInt() != 5001) return false;
        mark("done");
        fprintf(stderr, "MEASURE f5_stages_ns");
        for (const auto &event : events)
            fprintf(stderr, " %s:%lld:%d", event.name, static_cast<long long>(event.ns), event.entries);
        fprintf(stderr, "\n");
        return true;
    }
};
