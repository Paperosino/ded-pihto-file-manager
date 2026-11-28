#include "clipboard_reader.h"
#include "clipboard_intent.h"
#include "hics-fm-qt/src/clipboard.cxx.h"
#include <QGuiApplication>
#include <QClipboard>
#include <QThread>
#include <QPointer>
#include <QDebug>
#include <QTimer>
#include <QtConcurrent/QtConcurrentRun>
#include <wayland-client.h>
#include <algorithm>
#include <chrono>
#include <cerrno>
#include <cstring>
#include <fcntl.h>
#include <map>
#include <set>
#include <poll.h>
#include <unistd.h>

namespace hics {
namespace {
constexpr size_t byteLimit = 4 * 1024 * 1024;
constexpr const char* formats[] = {"text/uri-list", "x-special/gnome-copied-files", "application/x-kde-cutselection", "text/plain"};
struct ReadJob {
    std::array<int, 4> fds;
    explicit ReadJob(std::array<int, 4> descriptors) : fds(descriptors) {}
    ReadJob(const ReadJob&) = delete;
    ~ReadJob() { for (int fd : fds) if (fd >= 0) ::close(fd); }
};
ClipboardReadResult decodeParts(const std::array<QByteArray,4>& parts, uint8_t present) {
    ClipboardReadResult result;
    try {
        auto slice = [](const auto& part) { return ::rust::Slice<const uint8_t>(reinterpret_cast<const uint8_t*>(part.constData()),static_cast<size_t>(part.size())); };
        const auto parsed = decode_file_clipboard(slice(parts[0]),slice(parts[1]),slice(parts[2]),slice(parts[3]),present);
        for (const auto& uri : parsed.uris) result.uris.append(QString::fromUtf8(uri.data(), static_cast<qsizetype>(uri.size())));
        result.cut = parsed.cut;
    } catch (const std::exception& error) {
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NATIVE_CLIPBOARD") == 1) {
            for (size_t i=0;i<parts.size();++i)
                qWarning() << "private native clipboard format bytes" << i << parts[i].size();
        }
        result.error = QStringLiteral("Не удалось прочитать файловый буфер: ") + QString::fromUtf8(error.what());
    }
    return result;
}
ClipboardReadResult receive(ReadJob& job, const std::atomic_bool& cancel, std::chrono::steady_clock::time_point deadline) {
    ClipboardReadResult result;
    auto fail = [&](const char* message) { result.error = QString::fromUtf8(message);return result; };
    std::array<QByteArray,4> parts;
    uint8_t present = 0;
    std::array<pollfd, 4> polling{};
    int remaining = 0;
    for (size_t i = 0; i < job.fds.size(); ++i) {
        const int fd = job.fds[i];
        if (fd >= 0) present |= 1u << i;
        polling[i] = {fd, POLLIN, 0};
        if (fd < 0) continue;
        const int flags = ::fcntl(fd, F_GETFL);
        if (flags < 0 || ::fcntl(fd, F_SETFL, flags | O_NONBLOCK) < 0)
            return fail("Не удалось открыть канал буфера обмена.");
        ++remaining;
    }
    size_t total = 0;
    while (remaining) {
        if (cancel.load()) return fail("Чтение буфера обмена отменено.");
        const auto left = std::chrono::duration_cast<std::chrono::milliseconds>(deadline - std::chrono::steady_clock::now()).count();
        if (left <= 0) return fail("Источник буфера обмена не ответил вовремя.");
        const int ready = ::poll(polling.data(), polling.size(), static_cast<int>(std::min<qint64>(left, 50)));
        if (ready < 0) {
            if (errno == EINTR) continue;
            return fail("Ошибка чтения канала буфера обмена.");
        }
        for (size_t i = 0; i < polling.size(); ++i) {
            auto& item = polling[i];
            if (item.fd < 0 || !item.revents) continue;
            if (item.revents & (POLLNVAL | POLLERR)) return fail("Канал буфера обмена закрыт с ошибкой.");
            // One bounded chunk per ready FD; no busy loop on an untrusted producer.
            std::array<uint8_t, 16384> bytes;
            const auto count = ::read(item.fd, bytes.data(), bytes.size());
            if (count < 0) {
                if (errno == EAGAIN || errno == EINTR) continue;
                return fail("Ошибка чтения данных буфера обмена.");
            }
            if (!count) {
                ::close(job.fds[i]);job.fds[i] = -1;item.fd = -1;--remaining;continue;
            }
            if (static_cast<size_t>(count) > byteLimit - total) return fail("Данные буфера обмена превышают лимит 4 МиБ.");
            total += static_cast<size_t>(count);
            parts[i].append(reinterpret_cast<const char*>(bytes.data()),static_cast<qsizetype>(count));
        }
    }
    if (cancel.load()) return fail("Чтение буфера обмена отменено.");
    return decodeParts(parts, present);
}
}
ClipboardBarrier::ClipboardBarrier(QObject* parent) : QObject(parent) {
    m_timeout.setSingleShot(true);
    connect(&m_timeout,&QTimer::timeout,this,[this] { resolve(false); });
}
ClipboardBarrier::~ClipboardBarrier() { if (m_callback) wl_callback_destroy(m_callback); }
bool ClipboardBarrier::start(wl_display* display, int timeoutMs) {
    Q_ASSERT(QThread::currentThread() == thread());
    if (busy() || !display || timeoutMs < 1 || timeoutMs > 5000) return false;
    m_token = std::make_shared<std::atomic_bool>(false);
    m_callback = wl_display_sync(display);
    if (!m_callback) { m_token.reset();return false; }
    static const wl_callback_listener listener = {
        [](void* data, wl_callback*, uint32_t) { static_cast<ClipboardBarrier*>(data)->resolve(true); }
    };
    wl_callback_add_listener(m_callback,&listener,this);
    m_timeout.start(timeoutMs);
    if (wl_display_flush(display) < 0 && errno != EAGAIN) resolve(false);
    return true;
}
void ClipboardBarrier::cancel() { if (busy()) resolve(false); }
void ClipboardBarrier::resolve(bool success) {
    if (!m_token) return;
    if (!success) m_token->store(true);
    if (m_callback) { wl_callback_destroy(m_callback);m_callback = nullptr; }
    m_timeout.stop();
    if (m_queued) return;
    m_queued = true;
    const auto token = m_token;
    QMetaObject::invokeMethod(this,[this,token] {
        if (m_token != token) return;
        m_token.reset();m_queued = false;
        emit finished(!token->load());
    },Qt::QueuedConnection);
}
ClipboardPipeReader::ClipboardPipeReader(QObject* parent) : QObject(parent) {
    connect(&m_worker, &QFutureWatcher<ClipboardReadResult>::finished, this, [this] {
        auto future = m_worker.future();
        auto result = future.takeResult();
        const auto token = m_cancel;
        QPointer<ClipboardPipeReader> guard(this);
        m_busy = false;emit busyChanged();
        if (!guard || m_cancel != token) return; // A busyChanged handler can destroy/restart us.
        m_cancel.reset();
        if (token->load()) emit failed(tr("Чтение буфера обмена отменено: данные или цель изменились."));
        else if (!result.error.isEmpty()) emit failed(result.error);
        else emit ready(result.uris, result.cut);
    });
}
ClipboardPipeReader::~ClipboardPipeReader() { cancel(); }
void ClipboardPipeReader::cancel() { if (m_cancel) m_cancel->store(true); }
std::shared_ptr<const std::atomic_bool> ClipboardPipeReader::start(std::array<int, 4> descriptors, int timeoutMs) {
    Q_ASSERT(QThread::currentThread() == thread());
    auto job = std::make_shared<ReadJob>(descriptors);
    if (m_busy || timeoutMs < 1 || timeoutMs > 5000) return {};
    cancel();
    m_cancel = std::make_shared<std::atomic_bool>(false);
    m_busy = true;
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeoutMs);
    m_worker.setFuture(QtConcurrent::run([job, cancel = m_cancel, deadline]() mutable { auto result = receive(*job, *cancel, deadline);job.reset();return result; }));
    const auto token = m_cancel;
    emit busyChanged();
    return token;
}

bool ClipboardPipeReader::startSnapshot(const std::shared_ptr<const ClipboardIntent>& intent) {
    if (m_busy || !intent || !intent->snapshot) return false;
    m_cancel = std::make_shared<std::atomic_bool>(false);
    m_busy = true;
    m_worker.setFuture(QtConcurrent::run([intent] { return decodeParts(intent->payload, intent->present); }));
    emit busyChanged();
    return true;
}

struct WaylandClipboardReader::State {
    struct Offer {
        wl_data_offer* proxy;
        QStringList types;
        ~Offer() { wl_data_offer_destroy(proxy); }
    };
    WaylandClipboardReader& owner;
    wl_display* display = nullptr; // borrowed; Qt dispatches the default queue
    wl_registry* registry = nullptr;
    wl_data_device_manager* manager = nullptr;
    uint32_t managerName = 0;
    wl_data_device* device = nullptr;
    wl_seat* seat = nullptr; // identity only; never dereferenced after device creation
    wl_data_offer* selected = nullptr;
    wl_data_offer* drag = nullptr;
    std::map<wl_data_offer*, std::shared_ptr<Offer>> offers;
    std::set<uint32_t> seats;
    explicit State(WaylandClipboardReader& owner) : owner(owner) {}
    ~State() {
        resetDevice();
        if (manager) wl_data_device_manager_destroy(manager);
        if (registry) wl_registry_destroy(registry);
    }
    void resetDevice() {
        owner.cancel();selected = nullptr;drag = nullptr;offers.clear();
        if (device) {
            if (wl_data_device_get_version(device) >= 2) wl_data_device_release(device);
            else wl_data_device_destroy(device);
        }
        device = nullptr;seat = nullptr;
    }
    void clearDrag() {
        if (drag != selected) offers.erase(drag);
        drag = nullptr;
    }
    void updateSeat() {
#if QT_CONFIG(wayland)
        auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
        auto* current = native ? native->lastInputSeat() : nullptr;
        if (!current && native) current = native->seat();
        if (current == seat && device) return;
        resetDevice();
        if (!manager || !current) return;
        seat = current;
        device = wl_data_device_manager_get_data_device(manager, current);
        static const wl_data_device_listener listener = {
            [](void* data, wl_data_device*, wl_data_offer* proxy) {
                auto& state = *static_cast<State*>(data);
                if (state.offers.size() >= 8) { wl_data_offer_destroy(proxy);return; }
                auto offer = std::make_shared<Offer>();offer->proxy = proxy;
                static const wl_data_offer_listener listener = {
                    [](void* data, wl_data_offer*, const char* type) {
                        auto& offer = *static_cast<Offer*>(data);
                        // Retain only supported MIME names, never arbitrary server strings.
                        for (const auto* allowed : formats) {
                            if (!std::strcmp(type, allowed) && !offer.types.contains(QString::fromLatin1(allowed)))
                                offer.types.append(QString::fromLatin1(allowed));
                        }
                        if (!std::strcmp(type, "text/plain;charset=utf-8") && !offer.types.contains(QStringLiteral("text/plain;charset=utf-8")))
                            offer.types.append(QStringLiteral("text/plain;charset=utf-8"));
                    },
                    [](void*, wl_data_offer*, uint32_t) {},
                    [](void*, wl_data_offer*, uint32_t) {}
                };
                wl_data_offer_add_listener(proxy, &listener, offer.get());
                state.offers.emplace(proxy, std::move(offer));
            },
            [](void* data, wl_data_device*, uint32_t, wl_surface*, wl_fixed_t, wl_fixed_t, wl_data_offer* offer) {
                auto& state = *static_cast<State*>(data);state.drag = offer;
                // Observe lifetime only. Sending accept(nullptr) here could override Qt's DnD target.
            },
            [](void* data, wl_data_device*) { static_cast<State*>(data)->clearDrag(); },
            [](void*, wl_data_device*, uint32_t, wl_fixed_t, wl_fixed_t) {},
            [](void* data, wl_data_device*) { static_cast<State*>(data)->clearDrag(); },
            [](void* data, wl_data_device*, wl_data_offer* offer) {
                auto& state = *static_cast<State*>(data);state.owner.clipboardChanged();
                if (state.selected != offer && state.selected != state.drag) state.offers.erase(state.selected);
                state.selected = (state.offers.find(offer) != state.offers.end()) ? offer : nullptr;
            }
        };
        wl_data_device_add_listener(device, &listener, this);
        wl_display_flush(display); // nonblocking; Qt also flushes on its event dispatcher
#endif
    }
};
WaylandClipboardReader::WaylandClipboardReader(QObject* parent) : QObject(parent), m_state(std::make_unique<State>(*this)) {
    m_copyTimeout.setSingleShot(true);
    connect(&m_copyTimeout,&QTimer::timeout,this,[this] {
        if (m_waitingCopy) finish({},false,tr("Подготовка буфера обмена не завершилась за 5 секунд. Повторите вставку."));
    });
    connect(&ClipboardIntentTracker::instance(),&ClipboardIntentTracker::changed,this,&WaylandClipboardReader::checkCopy);
    connect(&m_barrier,&ClipboardBarrier::finished,this,[this](bool success) {
        if (!m_request) return;
        if (!success || m_request->load()) { finish({},false,tr("Ожидание буфера обмена отменено или источник не ответил."));return; }
        const auto remaining = 5000 - m_elapsed.elapsed();
        if (remaining <= 0) { finish({},false,tr("Источник буфера обмена не ответил вовремя."));return; }
        receiveOffer(static_cast<int>(remaining));
    });
    connect(&m_reader,&ClipboardPipeReader::ready,this,[this](const QStringList& uris,bool cut) { finish(uris,cut,{}); });
    connect(&m_reader,&ClipboardPipeReader::failed,this,[this](const QString& error) { finish({},false,error); });
    connect(qGuiApp, &QGuiApplication::focusWindowChanged, this, [this] { cancel();m_state->updateSeat(); });
    connect(QGuiApplication::clipboard(), &QClipboard::dataChanged, this, &WaylandClipboardReader::clipboardChanged);
#if QT_CONFIG(wayland)
    auto* native = qGuiApp->nativeInterface<QNativeInterface::QWaylandApplication>();
    if (!native) return;
    m_state->display = native->display();
    m_state->registry = wl_display_get_registry(m_state->display);
    static const wl_registry_listener listener = {
        [](void* data, wl_registry* registry, uint32_t name, const char* interface, uint32_t version) {
            auto& state = *static_cast<State*>(data);
            if (!std::strcmp(interface, "wl_seat")) {
                state.seats.insert(name);
                QTimer::singleShot(0, &state.owner, [&state] { state.updateSeat(); });
            }
            if (!state.manager && !std::strcmp(interface, "wl_data_device_manager")) {
                state.manager = static_cast<wl_data_device_manager*>(wl_registry_bind(registry, name, &wl_data_device_manager_interface, std::min(version, 3u)));
                state.managerName = name;state.updateSeat();
            }
        },
        [](void* data, wl_registry*, uint32_t name) {
            auto& state = *static_cast<State*>(data);
            if (state.seats.erase(name)) {
                state.resetDevice();
                QTimer::singleShot(0, &state.owner, [&state] { state.updateSeat(); });
            }
            if (name != state.managerName) return;
            state.resetDevice();wl_data_device_manager_destroy(state.manager);state.manager = nullptr;state.managerName = 0;
        }
    };
    wl_registry_add_listener(m_state->registry, &listener, m_state.get());
    wl_display_flush(m_state->display);
#endif
}
WaylandClipboardReader::~WaylandClipboardReader() { m_state.reset(); }
void WaylandClipboardReader::cancel() {
    if (m_request) m_request->store(true);
    if (m_waitingCopy) {
        m_waitingCopy=false;m_copyTimeout.stop();
        const auto token = m_request;
        QMetaObject::invokeMethod(this,[this,token] {
            if (m_request == token) finish({},false,tr("Ожидание копирования отменено."));
        },Qt::QueuedConnection);
    }
    m_barrier.cancel();m_reader.cancel();
}
void WaylandClipboardReader::checkCopy() {
    if (!m_request) return;
    if (!m_copyIntent) {
        if (ClipboardIntentTracker::instance().latest() != m_copyBaseline) cancel();
        return;
    }
    if (m_copyIntent->status == ClipboardIntent::Failed) { cancel();return; }
    if (m_waitingCopy && m_copyIntent->status == ClipboardIntent::Published) {
        m_waitingCopy=false;m_copyTimeout.stop();
        startBarrier();
    }
}
void WaylandClipboardReader::clipboardChanged() {
    if (ClipboardIntentTracker::instance().ownsPublished(m_copyBaseline)) return;
    // The barrier exists to collect these updates. Once capture starts, any change cancels it.
    if (!m_waitingCopy && !m_barrier.busy()) cancel();
}
void WaylandClipboardReader::finish(const QStringList& uris, bool cut, const QString& error) {
    if (!m_request) return;
    const auto token = m_request;
    if ((m_ownSnapshotRead && !ClipboardIntentTracker::instance().ownsPublished(m_copyBaseline))
        || (m_copyBaseline && m_copyBaseline->status == ClipboardIntent::Failed)
        || ClipboardIntentTracker::instance().latest() != m_copyBaseline) token->store(true);
    m_request.reset();
    m_copyIntent.reset();m_copyBaseline.reset();m_waitingCopy=false;m_ownSnapshotRead=false;m_copyTimeout.stop();
    QPointer<WaylandClipboardReader> guard(this);
    emit busyChanged();
    if (!guard || m_request) return; // A handler may destroy us or begin a newer request.
    if (token->load()) emit failed(tr("Чтение буфера обмена отменено: данные или цель изменились."));
    else if (!error.isEmpty()) emit failed(error);
    else emit ready(uris,cut);
}
bool WaylandClipboardReader::read() {
    Q_ASSERT(QThread::currentThread() == thread());
    if (busy() || m_reader.busy() || m_barrier.busy()) return false;
    m_state->updateSeat();
    if (!m_state->display || !qGuiApp->focusWindow()) {
        emit failed(tr("Файловый буфер Wayland недоступен. Дайте окну фокус и повторите вставку."));return false;
    }
    m_request = std::make_shared<std::atomic_bool>(false);
    m_elapsed.start();
    m_copyBaseline = ClipboardIntentTracker::instance().latest();
    m_copyIntent = ClipboardIntentTracker::instance().pending();
    if (m_copyIntent) { m_waitingCopy=true;m_copyTimeout.start(5000); }
    else {
        const auto token = m_request;
        QMetaObject::invokeMethod(this,[this,token] { if (m_request == token) startBarrier(); },Qt::QueuedConnection);
    }
    emit busyChanged();
    return true;
}
void WaylandClipboardReader::startBarrier() {
    if (!m_request) return;
    if (ClipboardIntentTracker::instance().latest() != m_copyBaseline
        || (m_copyIntent && m_copyIntent->status == ClipboardIntent::Failed)) m_request->store(true);
    if (m_request->load() || !qGuiApp->focusWindow()) { finish({},false,tr("Ожидание буфера обмена отменено."));return; }
    const auto remaining = 5000 - m_elapsed.elapsed();
    if (remaining <= 0) { finish({},false,tr("Источник буфера обмена не ответил вовремя."));return; }
    // Requests preceding sync include Qt's set_selection and our new data_device, if any.
    if (!m_barrier.start(m_state->display,static_cast<int>(remaining))) finish({},false,tr("Не удалось запросить актуальный буфер обмена."));
}
void WaylandClipboardReader::receiveOffer(int timeoutMs) {
    // Self-paste has an immutable eager snapshot. Do not receive our own stale second
    // data-device offer, and never substitute this for a foreign transfer.
    if (ClipboardIntentTracker::instance().ownsPublished(m_copyBaseline) && m_copyBaseline->snapshot) {
        m_ownSnapshotRead = true;
        if (!m_reader.startSnapshot(m_copyBaseline)) finish({},false,tr("Не удалось начать чтение буфера обмена."));
        return;
    }
    if (!qGuiApp->focusWindow() || !m_state->selected) {
        finish({},false,tr("Буфер обмена пуст или недоступен этому окну."));return;
    }
    const auto found = m_state->offers.find(m_state->selected);
    if (found == m_state->offers.end()) { finish({},false,tr("Буфер обмена изменился. Повторите вставку."));return; }
    // Keep this exact resource alive across reentrant busyChanged handlers. An address alone
    // is insufficient: a destroyed offer's allocation could be reused for a newer selection.
    const auto offer = found->second;
    const auto types = offer->types;
    std::array<int, 4> readFds{-1,-1,-1,-1}, writeFds{-1,-1,-1,-1};
    const bool structured = types.contains(QString::fromLatin1(formats[0])) || types.contains(QString::fromLatin1(formats[1]));
    for (size_t i = 0; i < readFds.size(); ++i) {
        const auto type = i == 3 && types.contains(QStringLiteral("text/plain;charset=utf-8")) ? QStringLiteral("text/plain;charset=utf-8") : QString::fromLatin1(formats[i]);
        if ((i == 3 && structured) || !types.contains(type)) continue;
        int fds[2];
        if (::pipe2(fds, O_CLOEXEC) < 0) {
            for (int fd : readFds) if (fd >= 0) ::close(fd);
            for (int fd : writeFds) if (fd >= 0) ::close(fd);
            finish({},false,tr("Не удалось создать канал буфера обмена."));return;
        }
        readFds[i] = fds[0];writeFds[i] = fds[1];
    }
    // Start draining before any source can write, including Qt's own synchronous sender.
    QPointer<WaylandClipboardReader> guard(this);
    const auto token = m_reader.start(readFds,timeoutMs);
    if (!guard || !token) {
        for (int fd : writeFds) if (fd >= 0) ::close(fd);
        if (guard) finish({},false,tr("Не удалось начать чтение буфера обмена."));
        return;
    }
    if (!m_reader.isCurrent(token)) { for (int fd : writeFds) if (fd >= 0) ::close(fd);return; }
    if (offer->proxy != m_state->selected || !qGuiApp->focusWindow()) {
        cancel();for (int fd : writeFds) if (fd >= 0) ::close(fd);return;
    }
    for (size_t i = 0; i < writeFds.size(); ++i) {
        if (writeFds[i] < 0) continue;
        const auto* type = i == 3 && types.contains(QStringLiteral("text/plain;charset=utf-8")) ? "text/plain;charset=utf-8" : formats[i];
        wl_data_offer_receive(m_state->selected, type, writeFds[i]);::close(writeFds[i]);
    }
    wl_display_flush(m_state->display);

}
}
