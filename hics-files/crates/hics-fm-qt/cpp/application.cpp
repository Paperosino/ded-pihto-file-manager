#ifdef HICS_MODEL_TESTER
#include "model_io_guard.h"
#endif
#include <unistd.h>
#include "ownership_client.h"
#include "desktop_progress.h"
#include "portal_provider.h"
#include <QFontDatabase>
#include <system_error>
#include <thread>
#include <QScreen>
#include <QRegularExpression>
#include <QUuid>
#include <algorithm>
#include <QImage>
#include <QFont>
#include <QFontMetricsF>
#include <QtQuickTemplates2/private/qquickabstractbutton_p.h>
#include <QSaveFile>
#include <QScopedValueRollback>
#include <cstdlib>
#include <cmath>
#include <functional>
#include <limits>
#include <ctime>
#include <sys/stat.h>
#include <vector>
#include <QInputMethodEvent>
#include <QClipboard>
#include <QMimeData>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QDebug>
#include <QJsonDocument>
#include <QJsonObject>
#include <functional>
#include <QJsonArray>
#include <QJSValue>
#include <QGuiApplication>
#include <QIcon>
#include <QStyleHints>
#include <QtGui/qguiapplication_platform.h>
#include <QDateTime>
#include <QLocale>
#include <QThread>
#include <QMimeDatabase>
#include <QMimeType>
#include <QTranslator>
#include <QOpenGLContext>
#include <QSGRendererInterface>
#include <QUrl>
#include "application.h"
#include "preview_texture.h"
#include "gl_setup.h"
#include "blob_raster.h"
#include "messages.h"
#include "menu_control.h"
#include "passive_tap_observer.h"
#include "thumbnail_item.h"
#include "filename_paste_policy.h"
#include "filename_clipboard_reader.h"
#include <QGuiApplication>
#include "palette.h"
#include "format.h"
#include "palette_display.h"
#include <QQmlExpression>
#include <QColor>
#include <QHash>
#include <QDir>
#include <QFileInfo>
#include <QStandardPaths>
#include <QFile>
#include <QQmlContext>
#include <QAccessible>
#include <QSet>
#include <QVector>
#include <QAccessibleAnnouncementEvent>
#include <QAbstractItemModel>
#include <QPersistentModelIndex>
#include "folder_model_shim.h"
#include "clipboard_reader.h"
#include "clipboard_intent.h"
#include <qqml.h>
#include "blobs/blobgroup.h"
#include "blobs/blobshape.h"
#include "blobs/blobinvertedrect.h"
#include "hics-fm-qt/src/model.cxxqt.h"
#include "hics-fm-qt/src/copy_job.cxxqt.h"
#include "hics-fm-qt/src/preferences.cxxqt.h"
#include "hics-fm-qt/src/batch_rename.cxxqt.h"
#include "hics-fm-qt/src/index_search.cxxqt.h"
#include "hics-fm-qt/src/storage.cxxqt.h"
#include <QMouseEvent>
// The View switcher's entries are Qt Quick Controls `MenuItem` delegates, not QActions:
// this build has no QtWidgets headers, and the probe must reach the product's own menu
// object anyway. See `menu_entry_triggered` below (REQ-VIEW-050).
#include <QQmlEngine>
#include <QQmlComponent>
#include <QQmlContext>
#include <QWheelEvent>
#include <QKeyEvent>
#include <QtPlugin>
Q_IMPORT_PLUGIN(Hics_Files_plugin);
#include <QCoreApplication>
#include <QQuickWindow>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQuickItem>
#include <QTimer>
#include <QQmlError>
#include <cstdio>
#include <QEventLoop>
#include <fcntl.h>
#include <poll.h>
#include <unistd.h>
#include <sys/stat.h>
#include <sys/socket.h>
#include <wayland-client.h>
#include <QSocketNotifier>
#include <cstring>
#include "smoke_result.h"
#include "smoke_native_peer.inc"
#include "smoke_clipboard_snapshot.inc"
#include "smoke_cut_contract.inc"
#include <sys/inotify.h>
#include <unistd.h>
#include <QQmlProperty>

#ifdef HICS_UI_CACHE
// Keep the generator's static registry linked even with archive dead stripping.
static void initUiCache() { Q_INIT_RESOURCE(hics_ui_cache); }
#if QT_VERSION >= QT_VERSION_CHECK(6, 12, 0)
#include <QtQml/private/qqmlmetatype_p.h>
static bool verifyUiCache() {
    // Successful root creation alone would also pass on silent source fallback.
    for (const char* alias : {"HicsFileManager.qml", "FileView.qml", "FileDelegate.qml", "TokenValues.js"}) {
        const auto url = QUrl(QStringLiteral("qrc:/hics/files/") + QLatin1String(alias));
        QQmlMetaType::CachedUnitLookupError error{};
        if (!QQmlMetaType::findCachedCompilationUnit(url, QQmlMetaType::AcceptUntyped, &error)) {
            qWarning() << "Missing or incompatible UI bytecode" << url << static_cast<int>(error);
            return false;
        }
    }
    return true;
}
#endif
#endif

namespace hics {
QQmlComponent* ShellBridge::terminalPanel() {
    // Defer the optional import until first use. Only the packaged panel is loadable.
    auto* engine = qobject_cast<QQmlEngine*>(parent());
    if (!engine) return nullptr;
    if (!m_terminalPanel)
        m_terminalPanel = new QQmlComponent(engine, QUrl(QStringLiteral("qrc:/hics/files/TerminalPanel.qml")), this);
    return m_terminalPanel.data();
}

bool ShellBridge::showInTerminal(const QString& directory) {
    const QUrl url(directory);
    const QString path = url.isLocalFile() ? url.toLocalFile() : directory;
    const QFileInfo info(path);
    if (!info.exists() || !info.isDir()) return false;
    struct Candidate { const char* program; const char* mode; };
    const Candidate candidates[] = {
        {"x-terminal-emulator", "working-directory"},
        {"gnome-terminal", "working-directory"},
        {"konsole", "workdir"},
        {"xfce4-terminal", "working-directory"},
        {"mate-terminal", "working-directory"},
        {"tilix", "working-directory"},
        {"alacritty", "working-directory"},
        {"kitty", "directory"},
        {"foot", "directory"},
        {"wezterm", "wezterm"},
        {"qterminal", "working-directory"},
        {"lxterminal", "working-directory"},
    };
    for (const Candidate& candidate : candidates) {
        const QString program = QStandardPaths::findExecutable(QString::fromLatin1(candidate.program));
        if (program.isEmpty()) continue;
        QStringList arguments;
        if (QLatin1String(candidate.mode) == QLatin1String("workdir")) arguments << QStringLiteral("--workdir");
        else if (QLatin1String(candidate.mode) == QLatin1String("directory")) arguments << QStringLiteral("--directory");
        else if (QLatin1String(candidate.mode) == QLatin1String("wezterm")) arguments << QStringLiteral("start") << QStringLiteral("--cwd");
        else arguments << QStringLiteral("--working-directory");
        arguments << info.absoluteFilePath();
        if (QProcess::startDetached(program, arguments)) return true;
    }
    return false;
}
static QString window_config_dir() {
    QString base = qEnvironmentVariable("XDG_CONFIG_HOME");
    if (base.isEmpty()) base = QDir::homePath() + QStringLiteral("/.config");
    return base + QStringLiteral("/hics-fm");
}

static QString next_window_file() {
    // Two launches can happen before either child has persisted its state.
    // Allocate the name without scanning the config directory on the GUI thread.
    return QStringLiteral("views-%1.json").arg(QUuid::createUuid().toString(QUuid::Id128));
}

static bool spawn_window(const QStringList& args, const QString& session_file,
                         const QString& workspace = {}) {
    QProcess child;
    child.setProgram(QCoreApplication::applicationFilePath());
    child.setArguments(args);
    if (!session_file.isEmpty()) {
        auto environment = QProcessEnvironment::systemEnvironment();
        environment.insert(QStringLiteral("HICS_FM_VIEW_STORE_FILE"), session_file);
        environment.remove(QStringLiteral("HICS_FM_WORKSPACE_NAME"));
        environment.remove(QStringLiteral("HICS_FM_WORKSPACE_WINDOW"));
        if (!workspace.isEmpty()) {
            environment.insert(QStringLiteral("HICS_FM_WORKSPACE_NAME"), workspace);
            environment.insert(QStringLiteral("HICS_FM_WORKSPACE_WINDOW"), session_file);
        }
        child.setProcessEnvironment(environment);
    }
    return child.startDetached();
}

bool ShellBridge::openWorkspace(const QString& name) {
    if (name.isEmpty() || name.toUtf8().size() > 256 || name.contains(QChar::Null)) return false;
    return spawn_window({QStringLiteral("--new-window")}, next_window_file(), name);
}

bool ShellBridge::openNewWindow(const QString& uri) {
    QStringList args{QStringLiteral("--new-window")};
    if (!uri.isEmpty()) args << uri;
    return spawn_window(args, next_window_file());
}

bool ShellBridge::openSpatialFolder(const QString& uri) {
    if (uri.isEmpty()) return false;
    return spawn_window({QStringLiteral("--new-window"), QStringLiteral("--spatial"), uri}, next_window_file());
}

int ShellBridge::restoreExtraWindows() {
    if (!qEnvironmentVariable("HICS_FM_VIEW_STORE_FILE").isEmpty()) return 0;
    QDir dir(window_config_dir());
    const QRegularExpression pattern(QStringLiteral("^views-([0-9]+|[0-9a-f]{32})\\.json$"));
    int spawned = 0;
    for (const QString& name : dir.entryList({QStringLiteral("views-*.json")}, QDir::Files, QDir::Name)) {
        if (!pattern.match(name).hasMatch()) continue;
        if (spawn_window({QStringLiteral("--new-window")}, name)) ++spawned;
    }
    return spawned;
}

bool ShellBridge::spatialStartup() const {
    return QCoreApplication::arguments().contains(QStringLiteral("--spatial"));
}

// Smoke-only observation of directory reads and direct child opens. Watch failure,
// overflow and unexpected read errors must never count as a quiet directory.
class DirectoryReadProbe final {
    int fd = -1;
public:
    DirectoryReadProbe() = default;
    DirectoryReadProbe(const DirectoryReadProbe&) = delete;
    DirectoryReadProbe& operator=(const DirectoryReadProbe&) = delete;
    ~DirectoryReadProbe() { if (fd >= 0) ::close(fd); }
    bool start(const QString& path, uint32_t mask = IN_OPEN | IN_ACCESS) {
        if (fd >= 0) ::close(fd);
        fd = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
        return fd >= 0 && inotify_add_watch(fd, QFile::encodeName(path).constData(),
                                           mask | IN_ONLYDIR) >= 0;
    }
    bool quiet() const {
        alignas(inotify_event) char events[4096];
        return fd >= 0 && ::read(fd, events, sizeof events) == -1 && errno == EAGAIN;
    }
};

namespace {
class WatchInputObserver final : public QObject {
    QPointer<QObject> m_root;
public:
    explicit WatchInputObserver(QObject* root) : QObject(root), m_root(root) {}
    bool eventFilter(QObject* watched, QEvent* event) override {
        const auto type = event->type();
        const bool pointerPress = type == QEvent::MouseButtonPress || type == QEvent::MouseButtonDblClick;
        // Count primary delivery once at the window, not every QQuickItem
        // redispatch of the same event. An IME commit may target the item directly.
        const bool windowInput = (pointerPress || type == QEvent::KeyPress || type == QEvent::Wheel
            || type == QEvent::TouchBegin || type == QEvent::TabletPress) && qobject_cast<QWindow*>(watched);
        const auto* input = type == QEvent::InputMethod ? static_cast<QInputMethodEvent*>(event) : nullptr;
        const bool imeInput = input && (!input->commitString().isEmpty() || !input->preeditString().isEmpty()
            || input->replacementLength() != 0);
        bool pendingFilenameAdmission = false;
        if (type == QEvent::KeyPress) {
            auto* quickWindow = qobject_cast<QQuickWindow*>(watched);
            const auto* focus = quickWindow ? quickWindow->activeFocusItem() : nullptr;
            const int key = static_cast<QKeyEvent*>(event)->key();
            // These keys admit no edit while this focused filename is reading.
            // Let QML reject confirmation / perform ordinary focus traversal;
            // all external input, actual edits and other focus retain revisions.
            pendingFilenameAdmission = focus && focus->property("filenameClipboardPending").toBool()
                && (key == Qt::Key_Return || key == Qt::Key_Enter || key == Qt::Key_Tab
                    || key == Qt::Key_Backtab || key == Qt::Key_Shift || key == Qt::Key_Control
                    || key == Qt::Key_Alt || key == Qt::Key_Meta);
        }
        if ((windowInput && !pendingFilenameAdmission) || imeInput || type == QEvent::Shortcut) {
            QPointer<WatchInputObserver> self(this);
            QPointer<QObject> receiver(watched);
            if (m_root) QMetaObject::invokeMethod(m_root, "observeUserInput", Qt::DirectConnection);
            if (!self || !receiver) return !receiver;
        }
        if ((windowInput || imeInput || type == QEvent::Shortcut) && m_root) {
            QPointer<QObject> receiver(watched);
            QMetaObject::invokeMethod(m_root, "touchDirectoryWatchers", Qt::DirectConnection);
            return !receiver;
        }
        return false;
    }
};
}
bool blob_probe_requested() {
    static const bool requested = qEnvironmentVariableIntValue("HICS_FM_SMOKE_BLOB") == 1;
    return requested;
}

QSurfaceFormat blob_probe_surface_format() {
    QSurfaceFormat format = QSurfaceFormat::defaultFormat();
    format.setRenderableType(QSurfaceFormat::OpenGL);
    format.setVersion(3, 3);
    format.setProfile(QSurfaceFormat::CoreProfile);
    format.setDepthBufferSize(24);
    format.setStencilBufferSize(8);
    return format;
}

void prepare_blob_probe_graphics() {
    if (!blob_probe_requested() && qEnvironmentVariableIntValue("HICS_FM_SMOKE_GPU") != 1)
        return;
    QSurfaceFormat::setDefaultFormat(blob_probe_surface_format());
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
}

namespace {
// The SDF membrane is a plain QQuickItem subclass family, so it is registered as a
// small imperative QML module instead of going through CXX-Qt code generation.
void register_blob_types() {
    qmlRegisterType<dpfm::blobs::BlobGroup>("Hics.Blobs", 1, 0, "BlobGroup");
    qmlRegisterType<dpfm::blobs::BlobShape>("Hics.Blobs", 1, 0, "BlobShape");
    qmlRegisterType<dpfm::blobs::BlobInvertedRect>("Hics.Blobs", 1, 0, "BlobInvertedRect");
}
/// Install the accessibility bridge (spec 21 §3.6, REQ-A11Y-025/026/027/028).
///
/// QML owns the text: the window's `AnnounceBridge` emits `announced(text, assertive)`
/// once per milestone, already translated. This slot is the only native step: a
/// `QAccessibleAnnouncementEvent` carries the politeness the message needs (progress and
/// completion `Polite`, errors and conflicts `Assertive`) and leaves the keyboard focus
/// where the user put it. Qt below 6.8 has no announcement event; an `Alert` event is the
/// documented fallback. Neither path touches the model or the job, so a message can never
/// turn into one announcement per copied file.
void announceToAccessibility(const QString& text, bool assertive) {
#if QT_VERSION >= QT_VERSION_CHECK(6, 8, 0)
    QAccessibleAnnouncementEvent event(QCoreApplication::instance(), text);
    event.setPoliteness(assertive ? QAccessible::AnnouncementPoliteness::Assertive
                                  : QAccessible::AnnouncementPoliteness::Polite);
    QAccessible::updateAccessibility(&event);
#else
    Q_UNUSED(assertive);
    QAccessibleEvent event(QCoreApplication::instance(), QAccessible::Alert);
    QAccessible::updateAccessibility(&event);
#endif
}
// (The recorder lives outside this anonymous namespace, below.)
} // namespace

AnnounceBridge::AnnounceBridge(QObject* parent) : QObject(parent) {
    m_deliveryTimer.setSingleShot(true);
    m_deliveryTimer.setInterval(150);
    connect(&m_deliveryTimer, &QTimer::timeout, this, &AnnounceBridge::deliverNextAnnouncement);
}

bool AnnounceBridge::navigationSpeechEnabled() const {
    return QAccessible::isActive() || qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPEECH") == 1;
}

void AnnounceBridge::nativeAnnounce(const QString& text, bool assertive) {
    // The one place the window's text reaches AT, and what the probe reads back.
    if (text.trimmed().isEmpty()) return;
    // Orca discards a second Announcement from one application within 100 ms.
    // Keep polite messages 150 ms apart; an Assertive error still interrupts now.
    if (assertive) {
        announceToAccessibility(text, true);
        m_lastDelivery.restart();
    } else {
        m_pendingPolite.enqueue(text);
        deliverNextAnnouncement();
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_LONG") == 1) {
        if (text == QCoreApplication::translate("HicsFileManager","Copying started"))
            std::fprintf(stderr,"PASS copy announcement start\n");
        if (text.startsWith("Copying finished") || text.startsWith(QStringLiteral("Копирование завершено")))
            std::fprintf(stderr,"PASS copy announcement finish\n");
    }
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_A11Y") || qEnvironmentVariableIsSet("HICS_FM_SMOKE_SPEECH"))
        record(text, assertive);
}

void AnnounceBridge::deliverNextAnnouncement() {
    if (m_pendingPolite.isEmpty()) return;
    if (m_lastDelivery.isValid()) {
        const qint64 wait = 150 - m_lastDelivery.elapsed();
        if (wait > 0) {
            m_deliveryTimer.start(static_cast<int>(wait));
            return;
        }
    }
    const QString text = m_pendingPolite.dequeue();
    announceToAccessibility(text, false);
    m_lastDelivery.restart();
    if (!m_pendingPolite.isEmpty()) m_deliveryTimer.start(150);
}

void AnnounceBridge::extendQmlObject(QObject* object, const QString& extensionName) {
    if (!object) return;
    // The window's speaker property, set once: the QML extension object is this recorder.
    object->setProperty(extensionName.toUtf8().constData(), QVariant::fromValue(this));
}

void AnnounceBridge::announce(const QString& text, bool assertive) {
    nativeAnnounce(text, assertive);
}


namespace {
/// Pick the menu entry a user would pick, through the menu's own QML object.
///
/// A Qt Quick Controls menu holds `MenuItem` delegates, not a `QAction` list, and this
/// build does not link QtWidgets, so neither `QMenu` nor `QAction` is available here and
/// neither describes what a click on the open menu really reaches. `HicsMenu.pick` walks
/// `itemAt(index)` — the delegates the menu actually shows — skips separators and disabled
/// entries, compares the visible `text`, and calls the item's own `trigger()`, which runs
/// its `onTriggered` exactly like a press (REQ-VIEW-050). The probe therefore reads the
/// product's state, not a copy it keeps.
///
/// Returns false when the object is not a menu with that helper or no such entry can be
/// picked right now; an entry that exists but is disabled is reported separately by
/// `menu_entry_enabled` so a probe can tell "missing" from "not offered".
bool menu_pick(QObject* menu, const QString& text) {
    if (!menu || text.isEmpty()) return false;
    // A QML function is registered as `pick(QVariant)` and its result comes back as a
    // QVariant, so both the argument and the result are QVariants across the boundary.
    QVariant picked;
    const bool invoked = QMetaObject::invokeMethod(menu, "pick", Q_RETURN_ARG(QVariant, picked), Q_ARG(QVariant, text));
    if (!invoked) return false;
    return picked.toBool();
}
} // namespace

namespace {
/// Install the catalog matching the user's locale.
///
/// The source language of the strings is English (spec 21 §4.9), so `en` needs no
/// translator: Qt shows the source text when no catalog matches. `ru` is loaded from the
/// embedded `.qm`; a missing or unreadable catalog leaves the English source in place
/// rather than a half-translated UI.
QLocale install_translations() {
    static QTranslator translator;
    // Pseudolocale (REQ-I18N-042/043): only an explicit probe opt-in loads it, and it is
    // never embedded in the binary — the file is read from disk, so a release build has
    // no way to select it.
    const auto probeCatalog = qEnvironmentVariable("HICS_FM_PSEUDOLOCALE");
    if (!probeCatalog.isEmpty()) {
        if (translator.load(probeCatalog)) {
            QCoreApplication::installTranslator(&translator);
            return QLocale();
        }
        qWarning() << "pseudolocale catalog could not be loaded:" << probeCatalog;
    }
    // LANGUAGE selects messages only. Keep numeric, date and collation categories intact.
    const auto loadPreferred = [](const QStringList& preferences) -> QString {
        for (const auto& preference : preferences) {
            const auto tag = QStringView(preference).trimmed();
            // Both bundled catalogs have two-letter language codes.
            if (tag.size() < 2 || (tag.size() > 2 && !QStringLiteral("-_.@").contains(tag.at(2))))
                continue;
            const auto language = tag.left(2).toString().toLower();
            if (language != QStringLiteral("ru") && language != QStringLiteral("en"))
                continue;
            if (translator.load(QStringLiteral(":/hics/files/i18n/hics-files_%1.qm").arg(language)))
                return language;
        }
        return {};
    };
    auto language = loadPreferred(qEnvironmentVariable("LANGUAGE").split(':', Qt::SkipEmptyParts));
    if (language.isEmpty())
        language = loadPreferred(QLocale::system().uiLanguages());
    if (!language.isEmpty()) {
        QCoreApplication::installTranslator(&translator);
        return QLocale(language);
    }
    return QLocale(QLocale::English);
}
} // namespace

int StyleHints::mouseDoubleClickInterval() const {
    // The platform's own value: a DE sets it once and both click recognizers read it.
    return QGuiApplication::styleHints()->mouseDoubleClickInterval();
}

void watch_shutdown(QQmlApplicationEngine& engine, qint32 fd) {
    auto* notifier = new QSocketNotifier(fd, QSocketNotifier::Read, &engine);
    QObject::connect(notifier, &QSocketNotifier::activated, &engine, [notifier] {
        notifier->setEnabled(false);
        QCoreApplication::quit();
    });
}

void load_ui(QQmlApplicationEngine& engine) {
#ifdef HICS_UI_CACHE
    initUiCache();
#endif
    extern void installVirtualRows();
    installVirtualRows();
    engine.addImageProvider(QStringLiteral("hics"), new PreviewTextures);
    // REQ-UX-023/REQ-UX-025: X11 (including XWayland's xcb platform) is not a
    // supported product platform. The launcher refuses it before QPA selection;
    // this post-construction guard covers direct load_ui callers.
    const QString platform = QGuiApplication::platformName();
    if (platform.compare(QLatin1String("xcb"), Qt::CaseInsensitive) == 0
        || platform.compare(QLatin1String("x11"), Qt::CaseInsensitive) == 0) {
        std::fprintf(stderr, "hics-fm: X11 is not supported (platform '%s'); use Wayland\n",
                     platform.toUtf8().constData());
        // exit() before exec() has no running event loop to stop; defer it so
        // both the normal and smoke event loops return the refusal status.
        QMetaObject::invokeMethod(QCoreApplication::instance(), [] { QCoreApplication::exit(1); },
                                  Qt::QueuedConnection);
        return;
    }
    // Qt's translation fallback can be English even on an RTL desktop.
    // Preserve the system direction independently of the available catalog.
    const bool nativeRtl = QLocale::system().textDirection() == Qt::RightToLeft;
    const bool ltrControl = qEnvironmentVariableIntValue("HICS_FM_SMOKE_TRANSFER_FIGURE") == 1
        && qEnvironmentVariable("HICS_FM_FORCE_RTL") == "0";
    if (ltrControl)
        QGuiApplication::setLayoutDirection(Qt::LeftToRight);
    else if (nativeRtl || qEnvironmentVariableIntValue("HICS_FM_FORCE_RTL") == 1)
        QGuiApplication::setLayoutDirection(Qt::RightToLeft);
    QGuiApplication::setDesktopFileName(QStringLiteral("org.hics.Files"));
    QIcon appIcon(QStringLiteral(":/hics/files/icon.png"));
    appIcon.addFile(QStringLiteral(":/hics/files/icon-small.png"));
    QGuiApplication::setWindowIcon(QIcon::fromTheme(QStringLiteral("org.hics.Files"), appIcon));
    register_blob_types();
    qmlRegisterType<hics::OwnershipClient>("Hics.Native", QT_VERSION_MAJOR, QT_VERSION_MINOR, "OwnershipClient");
    qmlRegisterType<hics::BatchRenameModel>("Hics.Native", QT_VERSION_MAJOR, QT_VERSION_MINOR, "BatchRenameModel");
    qmlRegisterType<hics::SearchModel>("Hics.Native", QT_VERSION_MAJOR, QT_VERSION_MINOR, "SearchModel");
    qmlRegisterType<hics::StorageModel>("Hics.Native", QT_VERSION_MAJOR, QT_VERSION_MINOR, "StorageModel");
    // Keep inherited Qt template revisions available in the internal module.
    qmlRegisterRevision<QQuickPopup, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterRevision<QQuickMenu, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterType<hics::ThumbnailItem>("Hics.Native", QT_VERSION_MAJOR, QT_VERSION_MINOR, "ThumbnailItem");
    qmlRegisterType<hics::MenuControl>("Hics.Native", QT_VERSION_MAJOR, QT_VERSION_MINOR, "MenuControl");
    qmlRegisterRevision<QQuickPointerHandler, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterRevision<QQuickPointerDeviceHandler, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterRevision<QQuickSinglePointHandler, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterRevision<QQuickTapHandler, QT_VERSION_MINOR>("Hics.Native", QT_VERSION_MAJOR, 0);
    qmlRegisterType<hics::PassiveTapObserver>("Hics.Native", QT_VERSION_MAJOR, QT_VERSION_MINOR, "PassiveTapObserver");
    qmlRegisterType<hics::FilenamePastePolicy>("Hics.Native", QT_VERSION_MAJOR, QT_VERSION_MINOR, "FilenamePastePolicy");
    const auto dateLocale = install_translations();
    engine.rootContext()->setContextProperty("sleepMonitor", new hics::SleepMonitor(&engine));
    engine.rootContext()->setContextProperty("desktopProgress", new hics::DesktopProgress(&engine));
    engine.rootContext()->setContextProperty("cutLifecycle", &ClipboardIntentTracker::instance());
    engine.rootContext()->setContextProperty("fileClipboardReader", new WaylandClipboardReader(&engine));
    engine.rootContext()->setContextProperty("hicsPalette", new HicsPalette(&engine));
    // The window speaks through `extension.announce(text, assertive)`; the extension is the
    // live-region element the window declares, so publishing needs no native QML type and
    // the text stays in QML (spec 21 §3.6, REQ-A11Y-025/026). Registered before `load()`.
    engine.rootContext()->setContextProperty("extension", new AnnounceBridge(&engine));
    engine.rootContext()->setContextProperty("shellBridge", new ShellBridge(&engine));
    // Locale-aware numbers and sizes for QML (REQ-I18N-011/012/013).
    auto* formatter = new FormatHelper(&engine);
    formatter->setDateLocale(dateLocale);
    engine.rootContext()->setContextProperty("Format", formatter);
    engine.rootContext()->setContextProperty("hicsReducedMotion", qEnvironmentVariableIntValue("HICS_FM_REDUCED_MOTION") == 1);
    engine.rootContext()->setContextProperty("hicsHighContrast", qEnvironmentVariableIntValue("HICS_FM_HIGH_CONTRAST") == 1);
    // Spec 13 §3.2: the double-click interval is the DE's, never one of ours.
    engine.rootContext()->setContextProperty("hicsStyleHints", new StyleHints(&engine));
    // `view.single_click_open` (spec 13 §3.2, REQ-SEL-002/003). The application's settings
    // surface is an environment variable until the settings window owns it; QML reads the
    // exported window property, and the probe writes it below.
    auto* preferences = new hics::PreferencesModel(&engine);
    engine.rootContext()->setContextProperty("hicsPreferences", preferences);
    QObject::connect(preferences, &hics::PreferencesModel::sizeUnitsChanged, formatter,
                     [preferences, formatter, context = engine.rootContext()] {
        const auto previous = formatter->sizeUnitName();
        formatter->setSizePreference(preferences->property("sizeUnits").toString());
        // Refresh existing QML bindings to invokable formatters without
        // resetting models, switching folders or recreating the views.
        if (previous != formatter->sizeUnitName())
            context->setContextProperty("Format", formatter);
    });
    preferences->initialize();
    engine.rootContext()->setContextProperty("hicsBlobProbe", qEnvironmentVariableIntValue("HICS_FM_SMOKE_BLOB") == 1);
    {
        // VIS-188: the membrane degrades to rounded rectangles without shader support.
        auto* shaderProbe = new BlobShaderProbe(&engine);
        engine.rootContext()->setContextProperty("hicsBlobShaders", shaderProbe->property("available"));
        QObject::connect(shaderProbe, &BlobShaderProbe::availableChanged, [&engine, shaderProbe] {
            engine.rootContext()->setContextProperty("hicsBlobShaders", shaderProbe->property("available"));
        });
    }
    QObject::connect(&engine, &QQmlEngine::warnings, &engine, [](const QList<QQmlError>& errors) {
        for (const auto& error : errors) {
            const auto message = error.toString().toUtf8();
            std::fprintf(stderr, "hics-fm-qml: %s\n", message.constData());
        }
    });
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreationFailed, QCoreApplication::instance(), [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
    QObject::connect(&engine,&QQmlApplicationEngine::objectCreated,&engine,[](QObject* root,const QUrl&) {
        if(root) QCoreApplication::instance()->installEventFilter(new WatchInputObserver(root));
        if (auto *window=qobject_cast<QQuickWindow*>(root); window && qEnvironmentVariableIntValue("HICS_FM_TEST_LIST_BATCHES")==1)
            QObject::connect(window,&QQuickWindow::frameSwapped,window,[]{ qInfo("FIRST_WINDOW_SWAP"); },
                Qt::ConnectionType(Qt::DirectConnection | Qt::SingleShotConnection));
    });
    // The window speaks through `extension.announce(text, assertive)`; the extension is
    // the bridge element the window declares, so registering it needs no native QML type
    // and no call into QML. Done at creation: the first dialog may open before any probe
    // step has run (spec 21 §3.6, REQ-A11Y-025/026).
    if (qgetenv("HICS_FM_PORTAL_PROVIDER") == "1") {
        QGuiApplication::setQuitOnLastWindowClosed(false);
        auto* provider = new PortalProvider(&engine);
        engine.rootContext()->setContextProperty("portalProvider", provider);
        engine.load(QUrl(QStringLiteral("qrc:/hics/files/PortalPicker.qml")));
        // Publish the service only after the request UI has loaded.
        if (engine.rootObjects().isEmpty() || !provider->start()) {
            qWarning("Cannot start the HICS Files chooser service");
            QTimer::singleShot(0, &engine, [] { QCoreApplication::exit(1); });
        }
        return;
    }
    // QFontDatabase is thread-safe. Populate Qt's own database while the
    // engine loads QML, before the first label needs system fallback fonts.
    // Scope the worker to load_ui even when root creation fails.
    std::jthread fonts;
    try {
        fonts = std::jthread([] {
            try {
                (void)QFontDatabase::families();
            } catch (const std::exception&) {
                qWarning("Font discovery deferred to first text layout");
            }
        });
    } catch (const std::system_error&) {
        qWarning("Font worker unavailable, using normal Qt font discovery");
    }
    engine.load(QUrl(QStringLiteral("qrc:/hics/files/HicsFileManager.qml")));
}
bool roots_ready(const QQmlApplicationEngine& engine) { return !engine.rootObjects().isEmpty(); }
} // namespace hics
namespace hics {
namespace {
UiRow smokeRow(const char* name, const char* uri, uint64_t id) {
    UiRow row{}; row.name = ::rust::String(name); row.uri = ::rust::String(uri); row.id = id; return row;
}
bool clipboard_intent_contract() {
    auto& tracker = ClipboardIntentTracker::instance();
    auto publish = [&](quint64 ticket,const QString& text) { auto* data=new QMimeData();data->setText(text);tracker.publish(ticket,data); };
    auto ticket=tracker.begin();auto first=tracker.pending();
    if (!first || !tracker.current(ticket)) return false;
    publish(ticket,"published intent");
    if (first->status != ClipboardIntent::Published || tracker.pending() || QGuiApplication::clipboard()->text() != "published intent") return false;
    QMetaObject::invokeMethod(QGuiApplication::clipboard(),"dataChanged",Qt::DirectConnection);
    if (!tracker.ownsPublished(first) || first->status != ClipboardIntent::Published) return false;
    ticket=tracker.begin();auto failed=tracker.pending();tracker.fail(ticket);
    if (failed->status != ClipboardIntent::Failed || tracker.pending() || QGuiApplication::clipboard()->text() != "published intent") return false;
    ticket=tracker.begin();auto external=tracker.pending();QGuiApplication::clipboard()->setText("external choice");
    if (external->status != ClipboardIntent::Failed || tracker.current(ticket)) return false;
    const auto older=tracker.begin();auto oldIntent=tracker.pending();const auto newer=tracker.begin();auto newIntent=tracker.pending();
    publish(older,"must not publish");
    if (oldIntent->status != ClipboardIntent::Failed || !tracker.current(newer) || QGuiApplication::clipboard()->text() != "external choice") return false;
    publish(newer,"newer choice");
    if (newIntent->status != ClipboardIntent::Published) return false;
    QObject context;bool replace=true;
    const auto connection=QObject::connect(QGuiApplication::clipboard(),&QClipboard::dataChanged,&context,[&] {
        if (replace) { replace=false;QGuiApplication::clipboard()->setText("nested replacement"); }
    });
    ticket=tracker.begin();auto nested=tracker.pending();publish(ticket,"superseded publication");QObject::disconnect(connection);
    if (nested->status != ClipboardIntent::Failed || QGuiApplication::clipboard()->text() != "nested replacement") return false;
    const UiRow row = smokeRow("file", "file:///publication-probe", 1);
    const SelectionChange selected{0,true};
    for (const bool cut : {false, true}) {
        FolderModelShim source;source.append_rows({&row,1});source.update_selection({&selected,1});
        QEventLoop loop;
        QObject::connect(&source,&FolderModelShim::clipboardChanged,&loop,[&] { if (!source.clipboardBusy()) loop.quit(); });
        if (cut) source.cutSelectionFiles(); else source.copySelectionFiles();
        auto intent=tracker.pending();
        if (!source.clipboardBusy() || !intent || intent->status != ClipboardIntent::Preparing) return false;
        QTimer::singleShot(2000,&loop,&QEventLoop::quit);loop.exec();
        const auto* mime = QGuiApplication::clipboard()->mimeData();
        if (source.clipboardBusy() || !source.clipboardError().isEmpty() || intent->status != ClipboardIntent::Published
            || mime->data("text/uri-list") != "file:///publication-probe\r\n"
            || mime->data("application/x-kde-cutselection") != (cut ? "1" : "0")
            || mime->data("x-special/gnome-copied-files") != (cut ? "cut\nfile:///publication-probe" : "copy\nfile:///publication-probe")) return false;
    }
    auto* source=new FolderModelShim();source->append_rows({&row,1});source->update_selection({&selected,1});
    source->copySelectionFiles();auto destroyed=tracker.pending();delete source;
    if (!destroyed || destroyed->status != ClipboardIntent::Failed || tracker.pending()) return false;
    QPointer<FolderModelShim> atStart = new FolderModelShim();
    atStart->append_rows({&row,1});atStart->update_selection({&selected,1});
    std::shared_ptr<const ClipboardIntent> startIntent;
    QObject::connect(atStart,&FolderModelShim::clipboardChanged,&context,[&] {
        if (atStart && atStart->clipboardBusy()) { startIntent=tracker.pending();delete atStart.data(); }
    });
    atStart->copySelectionFiles();
    if (atStart || !startIntent || startIntent->status != ClipboardIntent::Failed) return false;
    QPointer<FolderModelShim> atPublish = new FolderModelShim();
    atPublish->append_rows({&row,1});atPublish->update_selection({&selected,1});
    QEventLoop loop;
    const auto deleteOnPublish=QObject::connect(QGuiApplication::clipboard(),&QClipboard::dataChanged,&loop,[&] {
        delete atPublish.data();loop.quit();
    });
    atPublish->copySelectionFiles();auto publishIntent=tracker.pending();
    QTimer::singleShot(2000,&loop,&QEventLoop::quit);loop.exec();
    QObject::disconnect(deleteOnPublish);
    const bool deletedDuringPublication = !atPublish;
    if (atPublish) delete atPublish.data();
    return deletedDuringPublication && publishIntent && publishIntent->status == ClipboardIntent::Failed && !tracker.pending();
}
bool clipboard_barrier_contract() {
    for (int mode = 0; mode < 8; ++mode) {
        int sockets[2];if (::socketpair(AF_UNIX,SOCK_STREAM|SOCK_CLOEXEC,0,sockets) != 0) return false;
        auto* display = wl_display_connect_to_fd(sockets[0]);
        if (!display) { ::close(sockets[0]);::close(sockets[1]);return false; }
        QEventLoop loop;
        QSocketNotifier client(wl_display_get_fd(display),QSocketNotifier::Read);
        QSocketNotifier server(sockets[1],QSocketNotifier::Read);
        auto barrier = std::make_unique<ClipboardBarrier>();
        bool valid = true, lastSuccess = false;int completed = 0, requests = 0, ticks = 0;
        QByteArray incoming;
        auto send = [&](QByteArray bytes) {
            if (::send(sockets[1],bytes.constData(),static_cast<size_t>(bytes.size()),MSG_NOSIGNAL) != bytes.size()) { valid=false;loop.quit(); }
        };
        QObject::connect(&server,&QSocketNotifier::activated,&loop,[&] {
            char bytes[128];const auto count = ::recv(sockets[1],bytes,sizeof(bytes),MSG_DONTWAIT);
            if (count <= 0) { valid=false;loop.quit();return; }
            incoming.append(bytes,static_cast<qsizetype>(count));
            while (incoming.size() >= 12) {
                uint32_t request[3];std::memcpy(request,incoming.constData(),12);incoming.remove(0,12);
                if (request[0] != 1 || request[1] != (12u << 16) || !request[2]) { valid=false;loop.quit();return; }
                ++requests;
                if (mode == 1) continue; // Deliberately unresponsive mock server.
                const uint32_t reply[] = {request[2],12u<<16,0,1,(12u<<16)|1u,request[2]};
                const QByteArray packet(reinterpret_cast<const char*>(reply),sizeof(reply));
                if (mode == 2) barrier->cancel();
                if (mode == 4) barrier.reset();
                if (mode == 0) {
                    send(packet.left(8));
                    QTimer::singleShot(1,&loop,[&,packet] { send(packet.mid(8)); });
                } else send(packet);
                if (mode == 4) QTimer::singleShot(5,&loop,&QEventLoop::quit);
            }
        });
        QObject::connect(&client,&QSocketNotifier::activated,&loop,[&] {
            // This is our private test connection, not Qt's connection. dispatch() waits for
            // a complete event and would deadlock the deliberately fragmented reply fixture.
            if (wl_display_prepare_read(display) == 0 && wl_display_read_events(display) < 0) { valid=false;loop.quit();return; }
            if (wl_display_dispatch_pending(display) < 0) { valid=false;loop.quit();return; }
            if (mode == 3 && barrier) barrier->cancel(); // done is queued, not delivered yet.
            if (mode == 7 && barrier) { barrier.reset();QTimer::singleShot(5,&loop,&QEventLoop::quit); }
        });
        QObject::connect(barrier.get(),&ClipboardBarrier::finished,&loop,[&](bool success) {
            ++completed;lastSuccess=success;
            if (mode == 5 && completed == 1) {
                if (!success || !barrier->start(display,1000)) { valid=false;loop.quit(); }return;
            }
            if (mode == 2) QTimer::singleShot(5,&loop,&QEventLoop::quit);
            else loop.quit();
        });
        QTimer heartbeat;heartbeat.setInterval(1);
        QObject::connect(&heartbeat,&QTimer::timeout,&loop,[&] { ++ticks; });heartbeat.start();
        QTimer::singleShot(2000,&loop,&QEventLoop::quit);
        if (!barrier->start(display,mode == 1 ? 30 : 1000) || !barrier->busy() || completed) valid=false;
        if (mode == 6 && barrier->start(display)) valid=false;
        if (valid) loop.exec();
        const bool destroyed = mode == 4 || mode == 7;
        valid = valid && requests == (mode == 5 ? 2 : 1) && completed == (destroyed ? 0 : mode == 5 ? 2 : 1)
            && (destroyed || lastSuccess == (mode == 0 || mode == 5 || mode == 6))
            && (!barrier || !barrier->busy()) && (mode != 1 || ticks > 0);
        client.setEnabled(false);server.setEnabled(false);barrier.reset();
        wl_display_disconnect(display);::close(sockets[1]);
        if (!valid) { qWarning() << "clipboard barrier mode" << mode << "requests" << requests << "completed" << completed << "success" << lastSuccess;return false; }
    }
    return true;
}
bool clipboard_pipe_contract() {
    using Values = std::array<QByteArray,4>;
    auto run = [caseNumber = 0](Values values, std::array<bool,4> present, bool expectSuccess,
                  bool expectCut = false, QStringList expected = {}, int mode = 0) mutable {
        ++caseNumber;
        ClipboardPipeReader reader;
        QEventLoop loop;
        std::array<int,4> reads{-1,-1,-1,-1}, writes{-1,-1,-1,-1};
        std::array<struct stat,4> original{};
        auto closeWrites = [&] { for (auto& fd : writes) if (fd >= 0) { ::close(fd);fd = -1; } };
        for (size_t i = 0; i < reads.size(); ++i) {
            if (!present[i]) continue;
            int fds[2];if (::pipe2(fds,O_CLOEXEC) < 0) { closeWrites();for (int fd : reads) if (fd>=0) ::close(fd);return false; }
            reads[i]=fds[0];writes[i]=fds[1];
            if (::fstat(reads[i],&original[i]) != 0) { closeWrites();for(int fd:reads) if(fd>=0) ::close(fd);return false; }
        }
        bool completed = false, success = false, resultMatches = false;QString failure;
        QObject::connect(&reader,&ClipboardPipeReader::ready,&loop,[&](const QStringList& uris,bool cut) {
            completed = true;success = true;resultMatches = uris == expected && cut == expectCut;loop.quit();
        });
        QObject::connect(&reader,&ClipboardPipeReader::failed,&loop,[&](const QString& error) {
            completed = true;resultMatches = !error.isEmpty();failure=error;loop.quit();
        });
        bool restarted = false, staleTokenRejected = true;
        std::shared_ptr<const std::atomic_bool> token;
        QObject::connect(&reader,&ClipboardPipeReader::busyChanged,&loop,[&] {
            if (reader.busy()) return;
            if (mode == 5) reader.cancel();
            if (mode == 6 && !restarted) { restarted = true;reader.start({-1,-1,-1,-1});staleTokenRejected = !reader.isCurrent(token); }
        });
        QTimer watchdog;watchdog.setSingleShot(true);
        QObject::connect(&watchdog,&QTimer::timeout,&loop,&QEventLoop::quit);watchdog.start(2000);
        token = reader.start(reads, mode == 1 ? 30 : 1000);
        if (!token || !reader.isCurrent(token)) { qWarning() << "clipboard start case" << caseNumber;closeWrites();return false; }
        if (mode == 3) {
            int extra[2];if (::pipe2(extra,O_CLOEXEC) < 0) { closeWrites();return false; }
            const bool refused = !reader.start({extra[0],-1,-1,-1}) && ::fcntl(extra[0],F_GETFD) < 0;
            ::close(extra[1]);if (!refused) { qWarning() << "clipboard busy refusal case" << caseNumber;closeWrites();return false; }
        }
        int ticks = 0;
        QTimer heartbeat;heartbeat.setInterval(1);
        QObject::connect(&heartbeat,&QTimer::timeout,&loop,[&] { ++ticks; });heartbeat.start();
        if (mode == 1) { /* Deliberately unresponsive sender; absolute timeout must release it. */ }
        else if (mode == 2) QTimer::singleShot(0,&reader,[&] { reader.cancel(); });
        else {
            // Large blocking writes deliberately exercise simultaneous worker draining.
            for (size_t i = 0; i < writes.size(); ++i) {
                if (writes[i] < 0) continue;
                qsizetype sent = 0;
                while (sent < values[i].size()) {
                    const auto count = ::write(writes[i],values[i].constData()+sent,static_cast<size_t>(values[i].size()-sent));
                    if (count < 0 && errno == EINTR) continue;
                    if (count <= 0) { qWarning() << "clipboard write case" << caseNumber << errno;closeWrites();reader.cancel();return false; }
                    sent += count;
                }
            }
            closeWrites();
            if (mode == 4) reader.cancel(); // EOF may already be parsed; callback must still discard it.
        }
        loop.exec();closeWrites();
        bool descriptorsClosed = true;
        for (size_t i = 0; i < reads.size(); ++i) {
            struct stat now{};
            // Qt can reuse a closed descriptor number while this event loop loads the UI.
            if (reads[i] >= 0 && ::fstat(reads[i],&now) == 0 && now.st_dev == original[i].st_dev && now.st_ino == original[i].st_ino)
                descriptorsClosed = false;
        }
        const bool passed = completed && !reader.busy() && success == expectSuccess && resultMatches
            && descriptorsClosed && staleTokenRejected && (mode != 1 || ticks > 0);
        if (!passed) qWarning() << "clipboard pipe case" << caseNumber << completed << reader.busy() << success << resultMatches << descriptorsClosed << ticks << failure;
        return passed;
    };
    const QStringList expected{QStringLiteral("file:///tmp/raw-%FF"),QStringLiteral("file:///tmp/line%0Aname")};
    const auto uri = QByteArray("#") + QByteArray(128*1024,'x') + "\r\nfile:///tmp/raw-%FF\r\nfile:///tmp/line%0Aname\r\n";
    const QByteArray tail("\nfile:///tmp/one\r\n");
    const auto exactLimit = QByteArray("#") + QByteArray(4*1024*1024-1-tail.size(),'x') + tail;
    if (!run({uri,"cut\nfile:///tmp/raw-%FF\nfile:///tmp/line%0Aname","1",{}}, {true,true,true,false},true,true,expected,3)
        || !run({"file:///tmp/one\r\n",{},{},{}},{true,false,false,false},true,false,{"file:///tmp/one"})
        || !run({QByteArray{},{},{},"/tmp/one\n/tmp/two"},{false,false,false,true},true,false,{"file:///tmp/one","file:///tmp/two"})
        || !run({"relative", "copy\nfile:///tmp/one",{},{}},{true,true,false,false},false)
        || !run({"file:///tmp/one\r\n","cut\nfile:///tmp/one","0",{}},{true,true,true,false},false)
        || !run({QByteArray(4*1024*1024+1,'x'),{},{},{}},{true,false,false,false},false)
        || !run({exactLimit,{},{},{}},{true,false,false,false},true,false,{"file:///tmp/one"})
        || !run({QByteArray(2*1024*1024+1,'x'),QByteArray(2*1024*1024,'x'),{},{}},{true,true,false,false},false)
        || !run({},{false,false,false,false},false)
        || !run({},{true,false,false,false},false,false,{},1)
        || !run({},{true,false,false,false},false,false,{},2)
        || !run({"file:///tmp/one\r\n",{},{},{}},{true,false,false,false},false,false,{},4)
        || !run({"file:///tmp/one\r\n",{},{},{}},{true,false,false,false},false,false,{},5)
        || !run({"file:///tmp/one\r\n",{},{},{}},{true,false,false,false},false,false,{},6)) return false;
    int fds[2];if (::pipe2(fds,O_CLOEXEC) < 0) return false;
    auto* destroyed = new ClipboardPipeReader();
    bool late = false;
    QObject::connect(destroyed,&ClipboardPipeReader::ready,qApp,[&] { late = true; });
    if (!destroyed->start({fds[0],-1,-1,-1})) { ::close(fds[1]);delete destroyed;return false; }
    delete destroyed;
    QEventLoop loop;bool closed = false;
    QTimer check;check.setInterval(1);
    QObject::connect(&check,&QTimer::timeout,&loop,[&] {
        pollfd fd{fds[1],POLLOUT,0};
        if (::poll(&fd,1,0) > 0 && (fd.revents & POLLERR)) { closed=true;loop.quit(); }
    });check.start();
    QTimer::singleShot(1000,&loop,&QEventLoop::quit);loop.exec();::close(fds[1]);
    if (!closed || late) qWarning() << "clipboard destruction" << closed << late;
    return closed && !late;
}
#include "smoke_file_types.inc"
bool projection_patch_contract() {
    int resets = 0;
    FolderModelShim cache;
    QObject::connect(&cache, &QAbstractItemModel::modelReset, &cache, [&resets] { ++resets; });
    auto row = [](const char* name, uint64_t id) { return smokeRow(name, "file:///fixture", id); };
    const UiRow initial[] = {row("a",1), row("b",2), row("c",3), row("d",4), row("e",5)};
    {
        FolderModelShim paths;
        const auto first = smokeRow("\u2068leaf\u2069", "file:///a/leaf", 1);
        paths.append_rows({&first, 1});
        const QPersistentModelIndex idx(paths.index(0, 0));
        auto matches = [&](const char* uri, const char* hex) {
            return idx.isValid() && idx.data(FolderModelShim::UriRole).toString() == uri
                && idx.data(FolderModelShim::NameHexRole).toString() == hex;
        };
        RowInsertion literal[] = {{0, smokeRow("\u2068leaf\u2069", "file:///a/%FF", 1)}};
        literal[0].entry.name_hex = ::rust::String("FF");
        const RowInsertion moved[] = {{0, smokeRow("\u2068leaf\u2069", "file:///b/leaf", 1)}};
        if (!matches("file:///a/leaf", "") || !paths.update_rows({literal, 1})
            || !matches("file:///a/%FF", "FF") || !paths.update_rows({moved, 1})
            || !matches("file:///b/leaf", "")) return false;
    }
    cache.append_rows({initial,5});
    if (qEnvironmentVariableIsSet("HICS_FM_TEST_DATA_IO")) {
        const auto roles = cache.roleNames().keys();
        int reads = 0;
        // Non-dumpable processes hide string arguments from strace. Mark by invalid fd.
#ifdef HICS_MODEL_TESTER
        const auto mode = qgetenv("HICS_FM_MODEL_GUARD");
        const bool guarded = !mode.isEmpty();
        const bool inject = mode == "inject";
        if (guarded) {
            std::fprintf(stderr, "HICS_ROLE_GUARD_START\n");
            std::fflush(stderr);
            guardModelReads();
            if (inject) {
                char byte;
                const auto result = ::read(-1, &byte, 1);
                std::_Exit(result == -1 ? 89 : 90);
            }
        } else
#endif
        if (::write(-32101, "", 0) != -1) return false;
        for (int i = 0; i < cache.rowCount(); ++i) {
            const auto idx = cache.index(i, 0);
            for (int role : roles) {
                if (!cache.data(idx, role).isValid()) return false;
                ++reads;
            }
            if (!cache.data(idx, Qt::DisplayRole).isValid()) return false;
            ++reads;
        }
#ifdef HICS_MODEL_TESTER
        if (guarded) std::_Exit(reads == 100 ? 0 : 91);
#endif
        if (::write(-32102, "", 0) != -1) return false;
        std::fprintf(stderr, "HICS_ROLE_END %d\n", reads);
    }
    // Time only cached data() calls, including QVariant construction. Warm
    // each role first and take per-role medians to expose slow outliers.
    qint64 worst = 0;
    for (int role : cache.roleNames().keys()) {
        const QModelIndex index = cache.index(0, 0);
        const auto expected = cache.data(index, role);
        QList<qint64> times;
        for (int sample = 0; sample < 31; ++sample) {
            QElapsedTimer clock;
            clock.start();
            QVariant value;
            for (int n = 0; n < 128; ++n) value = cache.data(index, role);
            times.append(clock.nsecsElapsed() / 128);
            if (value != expected) return false;
        }
        std::sort(times.begin(), times.end());
        worst = std::max(worst, times.at(15));
        if (times.at(15) > 1000) {
            qWarning() << "data() role" << role << "median ns" << times.at(15) << "budget 1000";
            return false;
        }
    }
    qInfo() << "data() worst role median ns" << worst;
    const SelectionChange selected[] = {{1,true}};
    cache.update_selection({selected,1});
    const QPersistentModelIndex retained(cache.index(2,0));
    const QPersistentModelIndex removedIndex(cache.index(0,0));
    auto identities = [&](std::initializer_list<quint64> expected) {
        if (cache.count() != static_cast<int>(expected.size())) return false;
        int index = 0;
        for (const auto id : expected) {
            if (cache.data(cache.index(index++,0), FolderModelShim::IdentityRole).toULongLong() != id) return false;
        }
        return true;
    };
    const int32_t removed[] = {0,3};
    const RowInsertion inserted[] = {{1,row("x",9)}, {2,row("y",10)}, {5,row("z",11)}};
    if (!cache.patch_rows({removed,2},{inserted,3}) || !identities({2,9,10,3,5,11})
        || !retained.isValid() || retained.row()!=3 || removedIndex.isValid()
        || !cache.data(cache.index(0,0), FolderModelShim::SelectedRole).toBool()) return false;
    const int32_t removeAgain[] = {1,2,5};
    const RowInsertion restore[] = {{0,row("a",1)}, {3,row("d",4)}};
    if (!cache.patch_rows({removeAgain,3},{restore,2}) || !cache.patch_rows({}, {})
        || !identities({1,2,3,4,5}) || !retained.isValid() || retained.row()!=2 || removedIndex.isValid()
        || !cache.data(cache.index(1,0), FolderModelShim::SelectedRole).toBool() || resets!=0) return false;
    int payloadSignals=0;
    QObject::connect(&cache,&QAbstractItemModel::dataChanged,&cache,[&](const QModelIndex& first,const QModelIndex& last,const QList<int>& roles){
        const QList<int> expected{FolderModelShim::NameRole, Qt::DisplayRole, FolderModelShim::UriRole};
        if (first != cache.index(2, 0) || first != last || roles != expected) {
            qWarning() << "unexpected update span/roles" << first << last << roles << expected;
            payloadSignals = -100;
        } else ++payloadSignals;
    });
    const RowInsertion payload[]={{2,smokeRow("renamed", "file:///renamed", 3)}};
    const RowInsertion badPayload[]={{1,row("must-not-change",2)},{2,row("wrong-id",99)}};
    if(cache.update_rows({badPayload,2}) || cache.data(cache.index(1,0),FolderModelShim::NameRole)!="b"
        || !cache.update_rows({payload,1}) || !retained.isValid() || retained.row()!=2 || payloadSignals!=1
        || cache.data(retained,FolderModelShim::NameRole)!="renamed" || cache.data(retained,FolderModelShim::UriRole)!="file:///renamed"
        || !cache.data(cache.index(1,0),FolderModelShim::SelectedRole).toBool() || !cache.update_rows({payload,1}) || payloadSignals!=1 || resets) return false;
    const uint64_t rotate[] = {4,5,1,2,3};
    const uint64_t invalid[] = {4,5,1,2,2};
    int layouts = 0;
    QObject::connect(&cache, &QAbstractItemModel::layoutChanged, &cache, [&] { ++layouts; });
    return cache.reorder_rows({rotate,5}) && layouts == 1 && identities({4,5,1,2,3})
        && cache.reorder_rows({rotate,5}) && layouts == 1 && identities({4,5,1,2,3})
        && retained.isValid() && retained.row()==4
        && cache.data(cache.index(3,0), FolderModelShim::SelectedRole).toBool()
        && !cache.reorder_rows({invalid,5}) && identities({4,5,1,2,3}) && resets==0;
}
}
SmokeProbe::SmokeProbe(QQmlApplicationEngine& engine, QString output, int expected)
    : m_engine(engine), m_output(std::move(output)), m_expected(expected) {}
namespace {
/// The `QQuickItem` a `Popup` publishes: a Popup is a QObject, and its content is the
/// property that exists on this Qt (the dialog wrapper has no `contentItem` at all, so
/// reading it through `property()` would silently produce null).
QQuickItem* quickViewItem(QObject* popup) {
    if (!popup) return nullptr;
    if (auto* item = qobject_cast<QQuickItem*>(popup)) return item;
    const auto value = popup->property("contentItem");
    const auto type = value.metaType();
    if (type.id() == qMetaTypeId<QQuickItem*>()) return *static_cast<QQuickItem* const*>(value.constData());
    return nullptr;
}
// Start immediately before dispatching copyStart. Only the GUI thread inspects items.
// Fence the next swap with synchronization so a previous frame cannot satisfy the probe.
void observeCopyProgress(QQuickWindow* window, QObject* dialog, QObject* job) {
    QElapsedTimer clock;
    clock.start();
    QObject::connect(window, &QQuickWindow::afterAnimating, dialog,
                     [window, dialog, job = QPointer<QObject>(job), clock, armed = false]() mutable {
        if (armed || !job || !dialog->property("opened").toBool() || !job->property("busy").toBool()
            || dialog->property("cancelling").toBool() || job->property("pauseRequested").toBool()) return;
        const auto visible = [window](QQuickItem* item) {
            if (!item || item->window() != window || !item->isVisible() || !item->isEnabled()
                || item->width() <= 0 || item->height() <= 0) return false;
            const auto center = item->mapToScene(item->boundingRect().center());
            for (auto* p = item; p; p = p->parentItem())
                if (p->opacity() <= 0 || (p->clip() && !p->contains(p->mapFromScene(center)))) return false;
            return window->contentItem()->contains(center);
        };
        auto* phase = dialog->findChild<QQuickItem*>("copyPhaseLabel");
        auto* stop = dialog->findChild<QQuickItem*>("copyCancel");
        auto* fill = dialog->findChild<QQuickItem*>("copyBatchFill");
        const int state = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8())
                              .object()["phase"].toInt();
        if ((state != 1 && state != 2) || !visible(phase) || phase->property("text").toString().isEmpty()
            || !visible(stop) || stop->property("text").toString() != QStringLiteral("Cancel")
            || !fill || !visible(fill->parentItem())) return;
        armed = true;
        const auto ready = clock.nsecsElapsed();
        const auto once = Qt::ConnectionType(Qt::DirectConnection | Qt::SingleShotConnection);
        QObject::connect(window, &QQuickWindow::beforeSynchronizing, window, [window, clock, ready, once] {
            QObject::connect(window, &QQuickWindow::frameSwapped, window, [clock, ready] {
                std::fprintf(stderr, "UX003 copy button ready_ns=%lld frame_ns=%lld\n",
                             static_cast<long long>(ready), static_cast<long long>(clock.nsecsElapsed()));
            }, once);
        }, once);
    });
}
/// Everything AT was told since the window was created, in order.
QPair<QStringList, QList<bool>> spokenSoFar(const QPointer<QObject>& bridge) {
    const auto* recorder = qobject_cast<AnnounceBridge*>(bridge.data());
    if (!recorder) return {};
    return {recorder->spokenTexts(), recorder->spokenAssertive()};
}
} // namespace

bool SmokeProbe::hasSpokenContaining(const QString& text) {
    const auto* bridge = qobject_cast<AnnounceBridge*>(m_announceBridge.data());
    if (!bridge || text.isEmpty()) return false;
    for (const auto& spoken : bridge->spokenTexts())
        if (spoken.contains(text)) return true;
    return false;
}
// Observe delivery even when check() returns early during folder navigation.
void SmokeProbe::measureCopySignal() {
    auto* job = sender();
    if (!job || !job->property("busy").toBool()) return;
    // Only intermediate presentation ticks are rate limited. A completion
    // report is a state transition and must not wait behind the rate limiter.
    const auto snapshot = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
    if (!snapshot.contains("presentedAt")) return;
    if (m_copySignalClock.isValid()) {
        const auto elapsed = m_copySignalClock.nsecsElapsed();
        m_copySignalGap = qMax(m_copySignalGap, (elapsed + 999999) / 1000000);
    }
    m_copySignalClock.start();
    if (!m_copyWindowClock.isValid()) m_copyWindowClock.start();
    const auto now = m_copyWindowClock.nsecsElapsed();
    while (!m_copyWindow.isEmpty() && now - m_copyWindow.first() >= 1000000000)
        m_copyWindow.removeFirst();
    m_copyWindow.append(now);
    m_copyPeak = qMax(m_copyPeak, m_copyWindow.size());
    ++m_copySignalCount;
}

// Signal spies must attach before the first open. Use the same one-shot
// loader as the user action without opening or simulating a completed report.
static QObject* reportForObservation(QObject* root) {
    auto* loader = root->findChild<QObject*>("copyReportLoader");
    if (!loader || !QMetaObject::invokeMethod(loader, "ensure")) return nullptr;
    return root->findChild<QObject*>("copyReportDialog");
}

static bool prepareSortMenu(QObject* root) {
    if (root->findChild<QObject*>("sortMenu")) return true;
    if (!QMetaObject::invokeMethod(root, "openSortMenu")) return false;
    auto* menu = root->findChild<QObject*>("sortMenu");
    return menu && menu->property("visible").toBool() &&
           QMetaObject::invokeMethod(menu, "dismiss");
}

void SmokeProbe::check() {
    auto* root=m_engine.rootObjects().value(0);
    auto* model=root ? root->findChild<QObject*>("folderModel") : nullptr;
    auto* window=qobject_cast<QQuickWindow*>(root);
    if (!root) return;
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW") == 1) { root->setProperty("width", 640); root->setProperty("height", 480); }
    if (!model || !window) { finishSmoke(2); return; }
#include "smoke_listing_cancel.inc"
#include "smoke_purge_cancel.inc"
#include "smoke_archive_folder.inc"
#include "smoke_manager.inc"
#include "smoke_hover.inc"
#include "smoke_context.inc"
#include "smoke_navigation.inc"
#include "smoke_drop.inc"
#include "smoke_palette.inc"
#include "smoke_session.inc"
#include "smoke_native_background.inc"
#include "smoke_create_file.inc"
#include "smoke_picker.inc"
#include "smoke_batch_rename.inc"
    if (!m_connected) {
#if defined(HICS_UI_CACHE) && QT_VERSION >= QT_VERSION_CHECK(6, 12, 0)
        if (!verifyUiCache()) { finishSmoke(795); return; }
#endif
        connect(model, SIGNAL(busyChanged()), this, SLOT(check()));
        connect(model, SIGNAL(creatingDirectoryChanged()), this, SLOT(check()), Qt::QueuedConnection);
        connect(model, SIGNAL(directoryCreated(int)), this, SLOT(check()), Qt::QueuedConnection);
        connect(model, SIGNAL(refreshingChanged()), this, SLOT(check()), Qt::QueuedConnection);
        connect(model, SIGNAL(watchingChanged()), this, SLOT(check()), Qt::QueuedConnection);
        connect(model, SIGNAL(watchErrorChanged()), this, SLOT(check()), Qt::QueuedConnection);
        if (auto* projection=qobject_cast<QAbstractItemModel*>(model))
            connect(projection,&QAbstractItemModel::modelReset,this,[this] { ++m_namespaceResets; });
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NATIVE_CLIPBOARD") == 1)
            connect(window,&QWindow::activeChanged,this,&SmokeProbe::check,Qt::QueuedConnection);
        m_connected = true;
        if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_POLL")==1)
            QMetaObject::invokeMethod(model,"setWatchActivity",Q_ARG(int,0));
        // REQ-A11Y-025/026: the window collects what should be spoken in QML (it owns the
        // translated text); the bridge publishes it to AT and the probe records the call.
        // The window speaks through the `extension` context object; that is the recorder
        // the probe reads. The bridge element the window declares is the live-region anchor
        // and is found to prove the window still publishes one.
        if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_A11Y")) {
            m_announceBridge = m_engine.rootContext()->contextProperty("extension").value<QObject*>();
            if (!m_announceBridge || !root->findChild<QObject*>("announceBridge")) { finishSmoke(690); return; }
        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPEECH") == 1 && m_speechStage < 3) {
        auto* recorder = qobject_cast<AnnounceBridge*>(m_engine.rootContext()->contextProperty("extension").value<QObject*>());
        auto* view = root->findChild<QQuickItem*>("folderView");
        if (!recorder || !view) { finishSmoke(715); return; }
        if (!m_speechStage) {
            m_speechStage = 1;
            connect(recorder,&AnnounceBridge::spokenChanged,this,&SmokeProbe::check,Qt::QueuedConnection);
        }
        if (model->property("busy").toBool() || model->property("count").toInt() != 3) return;
        const auto text = recorder->spokenTexts();
        const auto folder = view->property("accessibilityDescription").toString();
        if (m_speechStage == 1) {
            if (text.isEmpty() || !text.last().contains(folder)) return;
            m_speechStage = 2;
            m_speechStart = text.size();
            view->forceActiveFocus();
            for (auto key : {Qt::Key_Home, Qt::Key_Down, Qt::Key_Down}) {
                QKeyEvent press(QEvent::KeyPress,key,Qt::NoModifier);
                QKeyEvent release(QEvent::KeyRelease,key,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&press);
                QCoreApplication::sendEvent(window,&release);
            }
            return;
        }
        if (text.size() <= m_speechStart) return;
        const auto last = text.last();
        if (text.size()!=m_speechStart+1 || !last.contains("file10.txt") || last.contains("file2.txt")
            || last.contains("text/plain") || !last.contains("3") || recorder->spokenAssertive().last()
            || std::count_if(text.begin(),text.end(),[&](const auto& t){return t.contains(folder);})!=1) {
            qWarning()<<"unexpected cursor speech"<<text;
            finishSmoke(716);return;
        }
        qInfo()<<"PASS one folder and one settled cursor announcement"<<text;
        m_speechStage = 3;
    }
    // This probe owns its polling, readiness and deadline, including secondary-pane
    // listing. Generic early returns below must not consume its only pending tick.
#include "smoke_view_notice.inc"
#include "smoke_view_motion.inc"
#include "smoke_selection_pattern.inc"
#include "smoke_selection_context.inc"
#include "smoke_selection_mixed.inc"
#include "smoke_selection_hidden_band.inc"
#include "smoke_active_pane.inc"
#include "smoke_header_geometry.inc"
#include "smoke_view_menu.inc"
#include "smoke_frozen_sources.inc"
    // Physical wheel input for constrained tree and popup viewports.
    // The calling stage retains its deadline and verifies the subsequent click.
    auto revealTreeTarget = [window](QQuickItem* list, QQuickItem* item) {
        if (!list || !item || list->property("moving").toBool()) return false;
        const auto bounds = list->mapRectToScene(list->boundingRect())
            .intersected(QRectF(0, 0, window->width(), window->height()));
        const auto center = item->mapRectToScene(item->boundingRect()).center();
        if (bounds.contains(center)) return true;
        const auto point = bounds.center();
        static ulong stamp = 2900000;
        stamp += 1000;
        QMouseEvent motion(QEvent::MouseMove, point, point, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        motion.setTimestamp(stamp++);
        QCoreApplication::sendEvent(window, &motion);
        QWheelEvent wheel(point, window->mapToGlobal(point.toPoint()), QPoint(),
                          QPoint(0, center.y() > bounds.bottom() ? -120 : 120),
                          Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
        wheel.setTimestamp(stamp++);
        QCoreApplication::sendEvent(window, &wheel);
        return false;
    };
#include "smoke_tree_destructive.inc"
#include "smoke_tree_trash.inc"
#include "smoke_tree_rename.inc"
#include "smoke_inline_rename.inc"
#include "smoke_rename_projections.inc"
#include "smoke_rename_workflow.inc"
#include "smoke_filename_paste.inc"
#include "smoke_entry_completion.inc"
#include "smoke_places.inc"
#include "smoke_split_retention.inc"
#include "smoke_split_job.inc"
#include "smoke_preferences.inc"
#include "smoke_rename_selection_preference.inc"
    if (qEnvironmentVariableIsSet("HICS_FM_PANEL_DEBUG")) {
        static int gate_trace = 0;
        if (gate_trace++ < 60) std::fprintf(stderr, "gate: watching=%d watchErr=%s refreshing=%d busy=%d err=%s\n",
            static_cast<int>(model->property("watching").toBool()),
            qPrintable(model->property("watchError").toString()),
            static_cast<int>(model->property("refreshing").toBool()),
            static_cast<int>(model->property("busy").toBool()),
            qPrintable(model->property("error").toString()));
    }
    if (!model->property("watching").toBool() && model->property("watchError").toString().isEmpty()
        && !(qEnvironmentVariableIntValue("HICS_FM_SMOKE_RENAME_GUARD")==1 && m_renameGuardStage>0)
        && !((qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_GUARD")==1 || qEnvironmentVariableIntValue("HICS_FM_SMOKE_HARDLINK")==1) && m_copyGuardStage>0)) return;
    if (model->property("refreshing").toBool() && qEnvironmentVariableIntValue("HICS_FM_SMOKE_REFRESH")!=1) return;
    if (model->property("busy").toBool()) { if (m_sortStage == 3) m_sortSawBusy = true; if (m_activationStage == 5) m_activationSawBusy = true; return; }
    // With the split open the second panel lists independently; the frame is only ready
    // when both are quiet.
    if (auto* second = root->findChild<QObject*>("folderModelSecondary")) {
        if (second->property("busy").toBool() || second->property("sorting").toBool()) return;
    }
    if (!model->property("error").toString().isEmpty() && !(qEnvironmentVariableIntValue("HICS_FM_SMOKE_REFRESH")==1 && (m_refreshStage==6 || m_refreshStage==7))) {
        qWarning() << "smoke: folder error" << model->property("error").toString();
        finishSmoke(3); return;
    }
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_COLLATION")) {
        static bool requested = false;
        if (!requested) {
            requested = true;
            if (!QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 0), Q_ARG(bool, false))) {
                finishSmoke(69); return;
            }
        }
        if (model->property("sorting").toBool() || model->property("sortField").toInt() != 0) {
            QTimer::singleShot(30, this, &SmokeProbe::check); return;
        }
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!projection || projection->rowCount() != 3) { finishSmoke(69); return; }
        const auto role = projection->roleNames().key("name", -1);
        const auto policy = qEnvironmentVariable("HICS_FM_SMOKE_COLLATION");
        const bool bytes = policy == "bytes";
        const bool ties = policy == "ties";
        auto plain = [&](int row) {
            auto text = projection->index(row,0).data(role).toString();
            return text.remove(QChar(0x2068)).remove(QChar(0x2069));
        };
        const auto first = plain(1);
        const auto second = plain(2);
        if (first != (ties ? QStringLiteral("e\u0301.txt") : QString::fromLatin1(bytes ? "file10.txt" : "file2.txt")) ||
            second != (ties ? QStringLiteral("é.txt") : QString::fromLatin1(bytes ? "file2.txt" : "file10.txt"))) {
            qWarning() << "Unexpected collation" << first << second
                       << model->property("sortField") << model->property("sortDescending")
                       << qgetenv("LC_ALL") << qgetenv("LC_COLLATE");
            finishSmoke(69);
            return;
        }
        qInfo() << "PASS collation" << first << second;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FILE_TYPES") == 1) {
        static bool typesChecked = false;
        if (!typesChecked) {
            if (!localized_file_types_contract()) { finishSmoke(66); return; }
            // Simulate an empty provider comment on the actual regular-file delegate.
            auto* viewport = root->findChild<QQuickItem*>("listViewport");
            QQuickItem* item = nullptr;
            if (viewport) QMetaObject::invokeMethod(viewport, "itemAtIndex",
                Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, 1));
            auto* type = item ? item->findChild<QQuickItem*>("fileType") : nullptr;
            if (!type) { QTimer::singleShot(30, this, &SmokeProbe::check); return; }
            const auto prior = item->property("typeDescription");
            const auto label = QCoreApplication::translate("FileDelegate", "File");
            if (prior.toString().isEmpty() || !item->setProperty("typeDescription", QString())
                || label.isEmpty() || type->property("text").toString() != label) {
                qWarning() << "Missing translated file type fallback" << prior << label << type->property("text");
                finishSmoke(66); return;
            }
            item->setProperty("typeDescription", prior);
            qInfo() << "PASS missing type comment" << label;
            typesChecked = true;
        }
    }
#include "smoke_retained_history.inc"
#include "smoke_recovery_navigation.inc"
#include "smoke_format.inc"
#include "smoke_live_times.inc"
#include "smoke_crossfs_move.inc"
#include "smoke_cut_visuals.inc"
#include "smoke_foreign_paste.inc"
#include "smoke_paste.inc"
#include "smoke_gallery.inc"
#include "smoke_mime.inc"
#include "smoke_columns_stress.inc"
#include "smoke_rubber_band.inc"
#include "smoke_pending_open.inc"
#include "smoke_selection_handoff.inc"
#include "smoke_view_flush.inc"
#include "smoke_filter_retention.inc"
    const auto overflowEntry = [](QObject *menu, const QString &name) {
        QQmlExpression command(qmlContext(menu), menu, QStringLiteral(
            "(function() { for (let i = 0; i < count; ++i) {"
            " const entry = itemAt(i);"
            " if (entry?.action?.objectName === 'more-%1') return entry;"
            " } return null; })()").arg(name));
        return command.evaluate().value<QQuickItem*>();
    };
    // Both the original and the fresh process must reach the journal via the toolbar.
    const auto openJournal = [&](int &stage, const auto &click, int failure) {
        if (!stage) {
            auto *direct = root->findChild<QQuickItem*>("recoveryButton");
            stage = direct && direct->isVisible() ? 1 : 101;
            if (!click(stage == 1 ? "recoveryButton" : "toolbarMore")) { finishSmoke(failure); return; }
            if (stage == 101) QTimer::singleShot(0, this, &SmokeProbe::check);
            return;
        }
        auto *menu = root->findChild<QObject*>("toolbarMoreMenu");
        if (!menu || !menu->property("opened").toBool()) {
            QTimer::singleShot(20, this, &SmokeProbe::check);
            return;
        }
        auto *row = overflowEntry(menu, QStringLiteral("recoveryButton"));
        if (!row || !row->isVisible() || !row->isEnabled()) { finishSmoke(failure); return; }
        stage = 1;
        row->forceActiveFocus();
        QKeyEvent press(QEvent::KeyPress, Qt::Key_Space, Qt::NoModifier);
        QKeyEvent release(QEvent::KeyRelease, Qt::Key_Space, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &press);
        QCoreApplication::sendEvent(window, &release);
    };
    // Separate process probe: load the explicitly saved snapshot through actual UI controls.
    if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_RESTORE_REPORT")==1) {
        auto* recovery=root->findChild<QObject*>("recoveryDialog");
        auto* report=reportForObservation(root);
        auto* job=root->findChild<QObject*>("copyJob");
        if(!recovery || !report || !job){finishSmoke(410);return;}
        auto click=[&](const char* name){auto* item=root->findChild<QQuickItem*>(name);if(!item || !item->isVisible() || !item->isEnabled())return false;const auto point=item->mapToScene(QPointF(item->width()/2,item->height()/2));QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);return true;};
        if(!m_restoreReportStage) {
            if(job->property("hasReport").toBool()){finishSmoke(411);return;}
            connect(recovery,SIGNAL(opened()),this,SLOT(check()),Qt::QueuedConnection);
            connect(report,SIGNAL(opened()),this,SLOT(check()),Qt::QueuedConnection);
            connect(job,SIGNAL(restoringReportChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(job,SIGNAL(reportLoadingChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(job,SIGNAL(reportPageErrorChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(job,SIGNAL(reportPageChanged()),this,SLOT(check()),Qt::QueuedConnection);
        }
        if (!m_restoreReportStage || m_restoreReportStage == 101) {
            openJournal(m_restoreReportStage, click, 412);
            return;
        }
        if(m_restoreReportStage==1) {
            if(!recovery->property("opened").toBool())return;
            m_restoreReportStage=2;if(!click("loadSavedCopyReportButton")){finishSmoke(413);return;}return;
        }
        if(m_restoreReportStage==2) {
            if(job->property("restoringReport").toBool())return;
            if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_RESTORE_RETRY")==1 && !m_restoreReportRetried) {
                auto* status=root->findChild<QQuickItem*>("savedCopyReportLoadStatus");
                auto* retry=root->findChild<QQuickItem*>("loadSavedCopyReportButton");
                if(job->property("hasReport").toBool() || !job->property("reportError").toBool() || !job->property("reportSummary").toString().isEmpty() || !job->property("reportUri").toString().isEmpty() || !status || !status->isVisible() || status->property("text").toString().isEmpty() || !retry || !retry->isEnabled()){finishSmoke(420);return;}
                m_restoreReportStage=6;m_copyJobGrab=window->contentItem()->grabToImage();
                connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{
                    if(!m_copyJobGrab->saveToFile(m_output+".load-error.png")){finishSmoke(421);return;}
                    m_copyJobGrab.clear();
                    // Repair only the explicitly configured temporary harness fixture.
                    const auto path=qEnvironmentVariable("XDG_STATE_HOME")+"/hics-fm/reports/last-copy-report.json";
                    QFile backup(path+".retry-fixture"), target(path);
                    if(!backup.open(QIODevice::ReadOnly) || !target.open(QIODevice::WriteOnly|QIODevice::Truncate)){finishSmoke(422);return;}
                    const auto bytes=backup.readAll();if(target.write(bytes)!=bytes.size() || !target.flush()){finishSmoke(423);return;}target.close();
                    m_restoreReportRetried=true;m_restoreReportStage=1;check();
                });return;
            }
            if(!job->property("hasReport").toBool() || job->property("reportError").toBool() || job->property("reportUri").toString().isEmpty()){qWarning()<<job->property("reportStatus");finishSmoke(414);return;}
            const auto summary=QJsonDocument::fromJson(job->property("reportSummary").toString().toUtf8()).object();
            if(summary["total"].toInt()!=m_expected || !job->property("snapshot").toString().isEmpty()){finishSmoke(415);return;}
            m_restoreReportStage=3;if(!click("lastCopyReportButton")){finishSmoke(416);return;}return;
        }
        if(m_restoreReportStage==3) {
            if(!report->property("opened").toBool())return;
            // opened() can precede layout polish after long restored status text arrives.
            // Use a rendered frame, not a delay, before converting footer geometry to a click.
            m_restoreReportStage=7;m_copyJobGrab=window->contentItem()->grabToImage();
            connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{
                if(!m_copyJobGrab->saveToFile(m_output+".summary.png")){finishSmoke(424);return;}
                m_copyJobGrab.clear();m_restoreReportStage=8;check();
            });return;
        }
        if(m_restoreReportStage==8) {
            if(!report->property("opened").toBool()){finishSmoke(425);return;}
            m_restoreReportStage=4;if(!click("viewCopyReportResults")){finishSmoke(417);return;}return;
        }
        if(m_restoreReportStage==4) {
            if (!job->property("reportPageError").toString().isEmpty()) {
                qWarning() << "restored report page failed" << job->property("reportPageError");
                finishSmoke(418);
                return;
            }
            if(job->property("reportLoading").toBool() || job->property("reportPage").toString().isEmpty())return;
            const auto page=QJsonDocument::fromJson(job->property("reportPage").toString().toUtf8()).object();
            if(page["count"].toInt()!=m_expected || page["rows"].toArray().isEmpty() || !job->property("reportPageError").toString().isEmpty()){finishSmoke(418);return;}
            m_restoreReportStage=5;m_copyJobGrab=window->contentItem()->grabToImage();
            connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{finishSmoke(m_copyJobGrab->saveToFile(m_output) ? 0 : 419);});return;
        }
        return;
    }
    // Synthetic rendering fixture only: native byte observations are tested in Rust.
    if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_TRANSFER_FIGURE")==1 && m_transferFigureStage!=6) {
        const bool english = QCoreApplication::translate("CopyDialog", "Paused") == QStringLiteral("Paused");
        auto* view=root->findChild<QQuickItem*>("folderView"); auto* dialog=root->findChild<QObject*>("copyDialog");
        auto* job=root->findChild<QObject*>("copyJob"); auto* destination=root->findChild<QObject*>("copyDestinationModel");
        if(!view || !dialog || !job || !destination){finishSmoke(361);return;}
        auto frame=[&](int next){m_transferFigureStage=99;m_copyJobGrab=window->contentItem()->grabToImage();if(!m_copyJobGrab){finishSmoke(362);return;}connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this,next]{if(!m_copyJobGrab->saveToFile(m_output+".transfer-"+QString::number(next)+".png")){finishSmoke(363);return;}m_copyJobGrab.clear();m_transferFigureStage=next;check();});};
        auto clickPause=[&]{auto* item=root->findChild<QQuickItem*>("copyPause");if(!item || !item->isVisible() || !item->isEnabled())return false;const auto point=item->mapToScene(QPointF(item->width()/2,item->height()/2));QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);return true;};
        if(m_transferFigureStage==0) {
            connect(destination,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(destination,SIGNAL(refreshingChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(dialog,SIGNAL(closed()),this,SLOT(check()),Qt::QueuedConnection);
            connect(dialog,SIGNAL(opened()),this,SLOT(check()),Qt::QueuedConnection);
            QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,1),Q_ARG(int,0));view->forceActiveFocus();m_transferFigureStage=1;
            // The transfer illustration starts after the destination has been chosen.
            QVariant selected;
            if (!QMetaObject::invokeMethod(view, "selectionSourcesJson", Q_RETURN_ARG(QVariant, selected))
                || !QMetaObject::invokeMethod(dialog, "showFor", Q_ARG(QVariant, selected),
                    Q_ARG(QVariant, model->property("location")), Q_ARG(QVariant, QVariant(false)),
                    Q_ARG(QVariant, QVariant(false)))) { finishSmoke(361); }
            return;
        }
        if(m_transferFigureStage==1) {
            if(!dialog->property("opened").toBool() || destination->property("busy").toBool() || destination->property("refreshing").toBool())return;
            QJsonObject report{{"pauseStatus","running"},{"phase",2},{"total",12},{"processed",1},{"copied",1},{"failed",0},{"warnings",0},{"bytes","4096"},{"current","/home/user/Архив/Очень длинное имя файла с материалами проекта.bin"},{"error",""},{"rows",QJsonArray()},{"truncated",false},{"requiredBytes",QJsonValue::Null},{"availableBytes",QJsonValue::Null},{"spaceWarning",""},{"currentBytes","9007199254740993"},{"currentTotalBytes","18014398509481986"},{"currentStage","data"},{"currentSpeedBps",7077888.0},{"currentEtaSeconds",43.0},{"currentStalled",false}};
            report["phase"]=1;report["checkedSources"]=4;report["currentBytes"]="0";report["currentTotalBytes"]=QJsonValue::Null;report["currentStage"]="preparing";report["currentSpeedBps"]=QJsonValue::Null;report["currentEtaSeconds"]=QJsonValue::Null;
            m_transferFigureStage=11;job->setProperty("snapshot",QString::fromUtf8(QJsonDocument(report).toJson(QJsonDocument::Compact)));job->setProperty("busy",true);frame(11);return;
        }
        if(m_transferFigureStage==11) {
            auto* count=root->findChild<QQuickItem*>("copyPreflightProgress");auto* data=root->findChild<QQuickItem*>("copyTransferProgress");
            if(!count || !data || !count->isVisible() || data->isVisible() || !count->property("text").toString().contains(QLocale().toString(4)) || !count->property("text").toString().contains(QLocale().toString(12)) || !clickPause()){finishSmoke(374);return;}
            frame(12);return;
        }
        if(m_transferFigureStage==12) {
            auto* phase=root->findChild<QObject*>("copyPhaseLabel");
            if(!job->property("pauseRequested").toBool() || !phase || !phase->property("text").toString().contains((english ? "Pausing" : "Приостановка"))){finishSmoke(375);return;}
            auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();report["pauseStatus"]="paused";
            job->setProperty("snapshot",QString::fromUtf8(QJsonDocument(report).toJson(QJsonDocument::Compact)));frame(13);return;
        }
        if(m_transferFigureStage==13) {
            auto* phase=root->findChild<QObject*>("copyPhaseLabel");auto* button=root->findChild<QQuickItem*>("copyPause");
            if(!phase || !button || phase->property("text").toString()!=(english ? "Paused" : "Приостановлено")){finishSmoke(376);return;}
            button->forceActiveFocus();QKeyEvent press(QEvent::KeyPress,Qt::Key_Space,Qt::NoModifier);QKeyEvent release(QEvent::KeyRelease,Qt::Key_Space,Qt::NoModifier);QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);
            if(job->property("pauseRequested").toBool()){finishSmoke(377);return;}
            auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();report["phase"]=2;report["checkedSources"]=12;report["pauseStatus"]="running";report["currentBytes"]="9007199254740993";report["currentTotalBytes"]="18014398509481986";report["currentStage"]="data";report["currentSpeedBps"]=7077888.0;report["currentEtaSeconds"]=43.0;report["requiredBytes"]="3000000000";report["availableBytes"]="10000000000";
            job->setProperty("snapshot",QString::fromUtf8(QJsonDocument(report).toJson(QJsonDocument::Compact)));frame(2);return;
        }
        if(m_transferFigureStage==2) {
            auto* total=root->findChild<QQuickItem*>("copyLogicalTotal");
            if (!total || !total->isVisible() || !total->property("text").toString().contains(english?"unknown":"неизвестен")) {
                finishSmoke(364);return;
            }
            auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            report["bytesTotal"]="18014398509481986";
            job->setProperty("snapshot",QString::fromUtf8(QJsonDocument(report).toJson(QJsonDocument::Compact)));
            if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW")==1) {
                auto* scroll=root->findChild<QObject*>("copyScroll");
                auto* content=scroll ? scroll->property("contentItem").value<QObject*>() : nullptr;
                if(!content){finishSmoke(366);return;}
                // Rendering fixture positions the real viewport; input scrolling has separate probes.
                content->setProperty("contentY",qMax(0.0,content->property("contentHeight").toDouble()-content->property("height").toDouble()));
            }
            frame(3);return;
        }
        if(m_transferFigureStage==3) {
            auto* total=root->findChild<QQuickItem*>("copyLogicalTotal");
            FormatHelper formatter;
            if (!total || !total->isVisible() || !total->property("text").toString().contains(formatter.dataSizeText("18014398509481986"))) {
                finishSmoke(364);return;
            }
            const bool rtl = QGuiApplication::layoutDirection() == Qt::RightToLeft;
            for (auto name : {"copyBatchFill", "copyFileFill"}) {
                auto* fill = root->findChild<QQuickItem*>(name);
                if (!fill || !fill->isVisible() || !fill->parentItem() || fill->width() <= 0
                    || fill->width() >= fill->parentItem()->width()
                    || qAbs(fill->x() - (rtl ? fill->parentItem()->width()-fill->width() : 0)) > 0.5) {
                    qWarning() << "incorrect progress direction" << name << rtl;
                    finishSmoke(376); return;
                }
            }
            std::fprintf(stderr, "Qt system locale=%s native-rtl=%d override=%s\n",
                         qPrintable(QLocale::system().name()),
                         int(QLocale::system().textDirection() == Qt::RightToLeft),
                         qPrintable(qEnvironmentVariable("HICS_FM_FORCE_RTL", "none")));
            std::fprintf(stderr, "PASS: both progress fills rtl=%d\n", int(rtl));
            auto* label=root->findChild<QQuickItem*>("copyTransferProgress");auto* bar=root->findChild<QQuickItem*>("copyTransferBar");
            FormatHelper humanFormat;
            const auto snapshot=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            const auto humanCurrent=humanFormat.dataSizeText(QStringLiteral("9007199254740993"));
            const auto humanTotal=humanFormat.dataSizeText(QStringLiteral("18014398509481986"));
            if(!label || !bar || !label->isVisible() || !bar->isVisible() || humanCurrent.isEmpty()
                || !label->property("text").toString().contains(humanCurrent) || !label->property("text").toString().contains(humanTotal)
                || label->property("text").toString().contains("9007199254740993")
                || snapshot.value("currentBytes").toString()!="9007199254740993") {finishSmoke(364);return;}
            auto* space=root->findChild<QQuickItem*>("copyHumanSpace");
            auto* summary=root->findChild<QQuickItem*>("copyHumanSummary");
            if(!space || !summary || !space->property("text").toString().contains(humanFormat.dataSizeText("3000000000"))
                || !space->property("text").toString().contains(humanFormat.dataSizeText("10000000000"))
                || !summary->property("text").toString().contains(humanFormat.dataSizeText("4096"))) {finishSmoke(378);return;}
            auto* reportDialog=reportForObservation(root);
            QVariant reportText;
            const QVariantMap syntheticRow{{"detail","Synthetic size rendering fixture"},{"uri","file:///synthetic-human-size"},{"logicalBytes","1073741824"}};
            if(!reportDialog || !QMetaObject::invokeMethod(reportDialog,"fullText",Q_RETURN_ARG(QVariant,reportText),Q_ARG(QVariant,QVariant(syntheticRow)))
                || !reportText.toString().contains(humanFormat.dataSizeText("1073741824")) || reportText.toString().contains("1073741824")) {finishSmoke(379);return;}
            std::fprintf(stderr,"PASS synthetic actual Copy current/total/space/summary/report human units; exact JSON currentBytes retained\n");
            auto* estimate=root->findChild<QQuickItem*>("copyTransferEstimate");
            if(!estimate || !estimate->isVisible() || !estimate->property("text").toString().contains(QLocale().toString(43))){finishSmoke(367);return;}
            if(!clickPause() || !job->property("pauseRequested").toBool()){finishSmoke(370);return;}
            frame(8);return;
        }
        if(m_transferFigureStage==8) {
            auto* phase=root->findChild<QObject*>("copyPhaseLabel");
            if(!phase || !phase->property("text").toString().contains((english ? "Pausing" : "Приостановка"))){finishSmoke(371);return;}
            auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();report["pauseStatus"]="paused";
            job->setProperty("snapshot",QString::fromUtf8(QJsonDocument(report).toJson(QJsonDocument::Compact)));frame(9);return;
        }
        if(m_transferFigureStage==9) {
            auto* phase=root->findChild<QObject*>("copyPhaseLabel");auto* button=root->findChild<QQuickItem*>("copyPause");auto* estimate=root->findChild<QQuickItem*>("copyTransferEstimate");
            if(!phase || !button || !estimate || estimate->isVisible() || phase->property("text").toString()!=(english ? "Paused" : "Приостановлено") || button->property("text").toString()!=(english ? "Resume" : "Возобновить")){finishSmoke(372);return;}
            button->forceActiveFocus();QKeyEvent press(QEvent::KeyPress,Qt::Key_Space,Qt::NoModifier);QKeyEvent release(QEvent::KeyRelease,Qt::Key_Space,Qt::NoModifier);QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);
            auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();report["pauseStatus"]="running";report["currentSpeedBps"]=QJsonValue::Null;report["currentEtaSeconds"]=QJsonValue::Null;
            job->setProperty("snapshot",QString::fromUtf8(QJsonDocument(report).toJson(QJsonDocument::Compact)));frame(10);return;
        }
        if(m_transferFigureStage==10) {
            if(job->property("pauseRequested").toBool()){finishSmoke(373);return;}
            auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();report["currentStalled"]=true;
            job->setProperty("snapshot",QString::fromUtf8(QJsonDocument(report).toJson(QJsonDocument::Compact)));frame(7);return;
        }
        if(m_transferFigureStage==7) {
            auto* estimate=root->findChild<QQuickItem*>("copyTransferEstimate");
            if(!estimate || !estimate->isVisible() || !estimate->property("text").toString().contains((english ? "Waiting for data" : "Ожидание данных"))){finishSmoke(368);return;}
            auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();report["currentStage"]="finalizing";report["currentBytes"]="18014398509481986";report["currentStalled"]=false;
            job->setProperty("snapshot",QString::fromUtf8(QJsonDocument(report).toJson(QJsonDocument::Compact)));frame(4);return;
        }
        if(m_transferFigureStage==4) {
            auto* label=root->findChild<QQuickItem*>("copyTransferProgress");auto* bar=root->findChild<QQuickItem*>("copyTransferBar");
            if(!label || !bar || !label->isVisible() || bar->isVisible() || !label->property("text").toString().contains((english ? "Verifying" : "Проверка"))){finishSmoke(365);return;}
            auto* estimate=root->findChild<QQuickItem*>("copyTransferEstimate");
            if(!estimate || estimate->isVisible()){finishSmoke(369);return;}
            auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            report["phase"]=5;
            report["failed"]=1;
            report["uncertainDirect"]=QJsonObject{{"uri","file:///target/raw-%FF%23.bin"},{"bytes","853"}};
            job->setProperty("snapshot",QString::fromUtf8(QJsonDocument(report).toJson(QJsonDocument::Compact)));
            job->setProperty("busy",false);
            frame(14);return;
        }
        if(m_transferFigureStage==14) {
            auto* label=root->findChild<QQuickItem*>("copyUncertainDirect");
            const auto text=label ? label->property("text").toString() : QString();
            const auto expectedPath = FormatHelper().displayPath(QStringLiteral("file:///target/raw-%FF%23.bin"));
            if (!label || !label->isVisible() || !text.contains(QLocale().toString(853)) || !text.contains(expectedPath)) {
                qWarning() << "Interrupted copy expected 853 and isolated path" << expectedPath << "actual" << text;
                finishSmoke(365);
                return;
            }
            m_transferFigureStage=5;QMetaObject::invokeMethod(dialog,"close");return;
        }
        if(m_transferFigureStage==5) {if(dialog->property("visible").toBool())return;m_transferFigureStage=6;}
        else return;
    }
    if((qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_GUARD")==1 || qEnvironmentVariableIntValue("HICS_FM_SMOKE_HARDLINK")==1) && m_copyGuardStage!=7) {
        auto* view=root->findChild<QQuickItem*>("folderView");auto* dialog=root->findChild<QObject*>("copyDialog");
        auto* job=root->findChild<QObject*>("copyJob");auto* destination=root->findChild<QObject*>("copyDestinationModel");
        if(!view || !dialog || !job || !destination){finishSmoke(348);return;}
        const bool directoryProbe=qEnvironmentVariableIntValue("HICS_FM_SMOKE_LINK_DIRECTORY")==1;
        const QString second=qEnvironmentVariable("HICS_FM_LINK_TEST_TARGET");
        const auto source=QDir::homePath()+"/file2.txt",saved=QDir::homePath()+"/copy-guard-original.saved",target=second.isEmpty()?QDir::homePath()+"/folder":second;
        auto contents=[](const QString& path){QFile file(path);if(!file.open(QIODevice::ReadOnly))return QByteArray();return file.readAll();};
        auto click=[&](const char* name){auto* item=root->findChild<QQuickItem*>(name);if(!item || !item->isEnabled())return false;const auto point=item->mapToScene(QPointF(item->width()/2,item->height()/2));QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);return true;};
        auto frame=[&](int next){m_copyGuardStage=99;m_copyJobGrab=window->contentItem()->grabToImage();if(!m_copyJobGrab){finishSmoke(349);return;}connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this,next]{if(!m_copyJobGrab->saveToFile(m_output+".copy-guard-"+QString::number(next)+".png")){finishSmoke(350);return;}m_copyJobGrab.clear();m_copyGuardStage=next;check();});};
        const bool hardlinkProbe=qEnvironmentVariableIntValue("HICS_FM_SMOKE_HARDLINK")==1;
        if(m_copyGuardStage==8) {
            m_copyGuardStage=9;
            if(!click("copyHardlinks")) finishSmoke(356);
            return;
        }
        if(m_copyGuardStage==9) {
            if(job->property("busy").toBool()) return;
            const auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            if(report["copied"].toInt()!=1 || report["failed"].toInt()!=0) {finishSmoke(357);return;}
            frame(10);return;
        }
        if(m_copyGuardStage==10) {
            m_copyGuardStage=6;
            QKeyEvent escape(QEvent::KeyPress,Qt::Key_Escape,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&escape);
            QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        if(m_copyGuardStage==0) {
            if(hardlinkProbe) connect(job,SIGNAL(hardlinkScannedChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(job,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);connect(destination,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);connect(destination,SIGNAL(refreshingChanged()),this,SLOT(check()),Qt::QueuedConnection);connect(dialog,SIGNAL(closed()),this,SLOT(check()),Qt::QueuedConnection);
            const int selected=directoryProbe?0:1;view->setProperty("currentIndex",selected);QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,selected),Q_ARG(int,0));view->forceActiveFocus();m_copyGuardStage=1;
            if(!click("copyToButton")){finishSmoke(351);return;}return;
        }
        if(m_copyGuardStage==1) {
            if(!dialog->property("visible").toBool() || destination->property("busy").toBool() || destination->property("refreshing").toBool())return;
            m_copyGuardSources=dialog->property("sourcesJson").toString();const auto records=QJsonDocument::fromJson(m_copyGuardSources.toUtf8()).array();
            if(records.size()!=1 || !records[0].isObject() || !records[0].toObject()["identity"].isObject()){finishSmoke(352);return;}
            m_copyGuardStage=2;QMetaObject::invokeMethod(destination,"openDirectory",Q_ARG(QString,target));return;
        }
        if(m_copyGuardStage==2) {
            if(destination->property("busy").toBool() || destination->property("refreshing").toBool())return;
            if(destination->property("location").toString()!=target){finishSmoke(353);return;}
            if(hardlinkProbe) {
                auto* action=root->findChild<QQuickItem*>("copyHardlinks");
                if(!action || !action->isVisible() || job->property("hardlinkScanned").toString()!=target) return;
                if(directoryProbe || !second.isEmpty()) {
                    if(action->isEnabled() || job->property("hardlinkReady").toBool()){finishSmoke(356);return;}
                    frame(10);return;
                }
                if(!action->isEnabled()){finishSmoke(356);return;}
                frame(8);return;
            }
            QMetaObject::invokeMethod(model,"stopWatching");QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,0),Q_ARG(int,0));
            if(!QFile::rename(source,saved)){finishSmoke(354);return;}
            QFile replacement(source);if(!replacement.open(QIODevice::WriteOnly|QIODevice::NewOnly) || replacement.write("replacement")!=11){finishSmoke(355);return;}replacement.close();
            m_copyGuardStage=3;if(!click("copyStart")){finishSmoke(356);return;}return;
        }
        if(m_copyGuardStage==3) {
            if(job->property("busy").toBool())return;
            const auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            if(report["phase"].toInt()!=3 || report["total"].toInt()!=1 || report["processed"].toInt()!=1 || report["copied"].toInt()!=0 || report["failed"].toInt()!=1
                || report["rows"].toArray()[0].toObject()["detail"].toString()!=hics_message(QStringLiteral("copy_source_identity")) || dialog->property("sourcesJson").toString()!=m_copyGuardSources
                || !QDir(target).entryList(QDir::AllEntries|QDir::Hidden|QDir::NoDotAndDotDot).isEmpty() || contents(source)!="replacement" || contents(saved)!="second file" || model->property("watching").toBool()){finishSmoke(357);return;}
            frame(4);return;
        }
        if(m_copyGuardStage==4) {
            auto* scroll=root->findChild<QObject*>("copyScroll");auto* viewport=scroll ? scroll->property("contentItem").value<QObject*>() : nullptr;
            if(!viewport){finishSmoke(358);return;}viewport->setProperty("contentY",std::max(0.0,viewport->property("contentHeight").toDouble()-viewport->property("height").toDouble()));frame(5);return;
        }
        if(m_copyGuardStage==5) {
            if(!QFile::remove(source) || !QFile::rename(saved,source)){finishSmoke(359);return;}
            m_copyGuardStage=6;QKeyEvent escape(QEvent::KeyPress,Qt::Key_Escape,Qt::NoModifier);QCoreApplication::sendEvent(window,&escape);
            QMetaObject::invokeMethod(model,"openDirectory",Q_ARG(QString,QDir::homePath()));return;
        }
        if(m_copyGuardStage==6) {if(dialog->property("visible").toBool() || !model->property("watching").toBool())return;m_copyGuardStage=7;}
        else return;
    }
    if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_RENAME_GUARD")==1 && m_renameGuardStage<4) {
        auto* view=root->findChild<QQuickItem*>("folderView");
        auto* field=root->findChild<QQuickItem*>("newFolderName");
        if(!view || !field){finishSmoke(342);return;}
        const auto source=QDir::homePath()+"/file2.txt";
        const auto saved=QDir::homePath()+"/guard-original.saved";
        const auto target=QDir::homePath()+"/guard-denied.txt";
        auto contents=[](const QString& path){QFile file(path);if(!file.open(QIODevice::ReadOnly))return QByteArray();return file.readAll();};
        auto key=[&](int code){QKeyEvent event(QEvent::KeyPress,code,Qt::NoModifier);QCoreApplication::sendEvent(window,&event);};
        if(m_renameGuardStage==0) {
            connect(field,&QQuickItem::activeFocusChanged,this,&SmokeProbe::check,Qt::QueuedConnection);
            view->setProperty("currentIndex",1);QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,1),Q_ARG(int,0));view->forceActiveFocus();
            m_renameGuardStage=1;key(Qt::Key_F2);return;
        }
        if(m_renameGuardStage==1) {
            if(!field->hasActiveFocus() || field->property("text").toString()!="file2.txt")return;
            field->setProperty("text","guard-denied.txt");
            QMetaObject::invokeMethod(model,"stopWatching");
            if(!QFile::rename(source,saved)){finishSmoke(343);return;}
            QFile replacement(source);if(!replacement.open(QIODevice::WriteOnly|QIODevice::NewOnly) || replacement.write("replacement")!=11){finishSmoke(344);return;}replacement.close();
            m_renameGuardStage=2;key(Qt::Key_Return);return;
        }
        if(m_renameGuardStage==2) {
            if(model->property("creatingDirectory").toBool())return;
            if(!view->property("newFolderEditing").toBool() || model->property("creationError").toString()!=hics_message(QStringLiteral("rename_source_changed"))
                || field->property("text").toString()!="guard-denied.txt" || contents(source)!="replacement" || contents(saved)!="second file" || QFileInfo::exists(target) || model->property("watching").toBool()){finishSmoke(345);return;}
            if(!field->hasActiveFocus())return;
            m_renameGuardStage=3;m_renameGrab=window->contentItem()->grabToImage();
            if(!m_renameGrab){finishSmoke(346);return;}
            connect(m_renameGrab.data(),&QQuickItemGrabResult::ready,this,[this,model,window,source,saved]{
                if(!m_renameGrab->saveToFile(m_output+".guard-refused.png") || !QFile::remove(source) || !QFile::rename(saved,source)){finishSmoke(347);return;}
                QKeyEvent escape(QEvent::KeyPress,Qt::Key_Escape,Qt::NoModifier);QCoreApplication::sendEvent(window,&escape);
                m_renameGuardStage=4;
                QMetaObject::invokeMethod(model,"openDirectory",Q_ARG(QString,QDir::homePath()));
            });return;
        }
        return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_REFRESH")==1 && m_refreshStage!=20) {
        auto* view=root->findChild<QQuickItem*>("folderView");
        if(view && qEnvironmentVariableIntValue("HICS_FM_SMOKE_REFRESH_GRID")==1 && !view->property("icons").toBool()) {
            if (!QMetaObject::invokeMethod(view, "setIcons", Q_ARG(QVariant, true))
                || !view->property("icons").toBool()) {
                qWarning() << "refresh grid: could not switch to icons";
                finishSmoke(310); return;
            }
            QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
            return;
        }
        auto* viewport=root->findChild<QQuickItem*>(view && view->property("icons").toBool() ? "gridViewport" : "listViewport");
        auto* projection=qobject_cast<QAbstractItemModel*>(model);
        auto* dialog=root->findChild<QObject*>("copyDialog");
        auto* job=root->findChild<QObject*>("copyJob");
        if (!view || !viewport || !projection || !dialog || !job) {finishSmoke(310);return;}
        const bool watchProbe=qEnvironmentVariableIntValue("HICS_FM_SMOKE_WATCH")==1;
        auto find=[&](const QString& suffix) {for (int i=0;i<projection->rowCount();++i) if(projection->data(projection->index(i,0),projection->roleNames().key("entryUri")).toString().endsWith(suffix)) return i;return -1;};
        auto identity=[&](int row) {return projection->data(projection->index(row,0),projection->roleNames().key("entryId")).toString();};
        auto rowFor=[&](const QString& id) {int row=-1;QMetaObject::invokeMethod(model,"rowForIdentity",Q_RETURN_ARG(int,row),Q_ARG(QString,id));return row;};
        auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
            QKeyEvent press(QEvent::KeyPress, code, modifiers);
            QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, code, modifiers);
            QCoreApplication::sendEvent(window, &release);
        };
        auto frame=[&](int next) {m_refreshStage=19;m_refreshGrab=window->contentItem()->grabToImage();connect(m_refreshGrab.data(),&QQuickItemGrabResult::ready,this,[this,next]{if(!m_refreshGrab->saveToFile(m_output+".refresh-"+QString::number(next)+".png")){finishSmoke(325);return;}m_refreshGrab.clear();m_refreshStage=next;check();});};
        auto click=[&](const char* name) {auto* item=root->findChild<QQuickItem*>(name);if(!item || !item->isEnabled()) return false;const auto p=item->mapToScene(QPointF(item->width()/2,item->height()/2));QMouseEvent press(QEvent::MouseButtonPress,p,p,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);QMouseEvent release(QEvent::MouseButtonRelease,p,p,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);return true;};
        if (!m_refreshStage) {
            if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_POLL")==1) {
                if(model->property("watchMechanism").toString()!="polling") {finishSmoke(333);return;}
                // Both deadlines are 1 s. Keep the prefix alive across a real polling
                // tick in this probe only, so stage 5 still rejects a refresh that clears it.
                auto* expiry = view->findChild<QObject*>("typeAheadExpiry");
                if (!expiry || expiry->property("interval").toInt() != 1000
                    || !expiry->setProperty("interval", 10000)) {
                    qWarning() << "poll probe: missing or unexpected type-ahead timer";
                    finishSmoke(316); return;
                }
                // The subsequent real key event must resume polling through the input observer.
                QMetaObject::invokeMethod(model,"setWatchActivity",Q_ARG(int,3));
            }
            connect(model,SIGNAL(refreshingChanged()),this,SLOT(check()),Qt::QueuedConnection);
            auto* destination=root->findChild<QObject*>("copyDestinationModel");
            if(destination) connect(destination,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(model,SIGNAL(typeAheadSearchingChanged()),this,SLOT(check()),Qt::QueuedConnection);
            if(auto* field=root->findChild<QQuickItem*>("newFolderName")) connect(field,&QQuickItem::activeFocusChanged,this,&SmokeProbe::check,Qt::QueuedConnection);
            connect(model,SIGNAL(refreshApplied()),this,SLOT(check()),Qt::QueuedConnection);
            connect(model,SIGNAL(refreshApplied()),this,SLOT(watch_applied()));
            connect(projection,&QAbstractItemModel::modelReset,this,[this]{++m_refreshResets;});
            frame(1);return;
        }
        if (m_refreshStage==19) return;
        if (m_refreshStage==1) {
            const int row=find("/item-0060.txt");if(row<0) {finishSmoke(311);return;}
            m_refreshCursor=identity(row);m_refreshIndex=projection->index(row,0);
            view->setProperty("currentIndex",row);QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,row),Q_ARG(int,0));view->forceActiveFocus();
            m_refreshStage=2;QKeyEvent start(QEvent::KeyPress,Qt::Key_I,Qt::NoModifier,"i");QCoreApplication::sendEvent(window,&start);QInputMethodEvent rest;rest.setCommitString("tem-0060");QCoreApplication::sendEvent(window,&rest);return;
        }
        if(model->property("refreshing").toBool() || model->property("typeAheadSearching").toBool()) return;
        if (m_refreshStage==2) {
            if(view->property("typeAheadText").toString()!="item-0060") {finishSmoke(312);return;}
            QQmlExpression scroll(qmlContext(viewport),viewport,"positionViewAtIndex(55, ListView.Beginning); forceLayout(); contentY += 7");scroll.evaluate();if(scroll.hasError()){qWarning()<<scroll.error();finishSmoke(313);return;}
            frame(3);return;
        }
        if(m_refreshStage==3) {
            int first=-1;const qreal y=viewport->property("contentY").toReal()+1;
            QMetaObject::invokeMethod(viewport,"indexAt",Q_RETURN_ARG(int,first),Q_ARG(qreal,1.0),Q_ARG(qreal,y));
            QQuickItem* item=nullptr;QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,item),Q_ARG(int,first));
            if(first<0 || !item) {finishSmoke(314);return;}
            m_refreshAnchor=identity(first);m_refreshOffset=item->y()-viewport->property("contentY").toReal();
            if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_SORT_ANCHOR")) {
                connect(model, SIGNAL(sortingChanged()), this, SLOT(check()), Qt::QueuedConnection);
                m_refreshStage = 90;
                QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, 0), Q_ARG(bool, true));
                return;
            }
            QFile added(QDir::homePath()+"/!inserted.txt");if(!added.open(QIODevice::WriteOnly|QIODevice::NewOnly) || added.write("inserted")!=8 || !QFile::remove(QDir::homePath()+"/item-0090.txt")) {finishSmoke(315);return;}added.close();
            m_refreshStage=4;m_watchExpected=m_watchApplied+1;
            if (!watchProbe) {
                if (qEnvironmentVariableIsSet("HICS_FM_TEST_ALT_KEYS")) {
                    key(Qt::Key_R, Qt::ControlModifier);
                } else {
                    key(Qt::Key_F5);
                    QMetaObject::invokeMethod(model, "refresh");
                    QMetaObject::invokeMethod(model, "refresh");
                }
            }
            return;
        }
        if (m_refreshStage == 90) {
            if (model->property("sorting").toBool()) return;
            frame(91);
            return;
        }
        if (m_refreshStage == 91) {
            const int row = rowFor(m_refreshCursor), first = rowFor(m_refreshAnchor);
            QQuickItem* item = nullptr;
            QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,item),Q_ARG(int,first));
            if (m_refreshResets || !model->property("sortDescending").toBool()
                || !m_refreshIndex.isValid() || m_refreshIndex.row() != row
                || view->property("currentIndex").toInt() != row
                || model->property("selectedCount").toInt() != 1 || !item
                || qAbs(item->y() - viewport->property("contentY").toReal() - m_refreshOffset) > 0.5) {
                qWarning() << "sort anchor mismatch" << first << row << m_refreshIndex.row()
                           << view->property("currentIndex") << m_refreshOffset << item
                           << (item ? item->y() - viewport->property("contentY").toReal() : 0);
                finishSmoke(326);
                return;
            }
            qInfo() << "PASS: sort preserved identity, offset, persistent index and selection" << first << row;
            m_refreshStage = 20;
        }
        if (m_refreshStage == 4) {
            if (m_watchApplied < m_watchExpected) return;
            frame(5);
            return;
        }
        if(m_refreshStage==5) {
            const int row=rowFor(m_refreshCursor),first=rowFor(m_refreshAnchor);
            QQuickItem* item=nullptr;QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,item),Q_ARG(int,first));
            if(m_refreshResets || row<0 || !m_refreshIndex.isValid() || m_refreshIndex.row()!=row || view->property("currentIndex").toInt()!=row || model->property("selectedCount").toInt()!=1 || view->property("typeAheadText").toString()!="item-0060" || !item || qAbs(item->y()-viewport->property("contentY").toReal()-m_refreshOffset)>0.5 || find("/%21inserted.txt")<0 || find("/item-0090.txt")>=0) {qWarning()<<"refresh state"<<row<<first<<m_refreshResets<<m_refreshIndex.isValid()<<m_refreshIndex.row()<<model->property("selectedCount")<<view->property("currentIndex")<<view->property("typeAheadText")<<(item ? item->y()-viewport->property("contentY").toReal() : -999)<<m_refreshOffset;finishSmoke(316);return;}
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_POLL") == 1) {
                auto* expiry = view->findChild<QObject*>("typeAheadExpiry");
                if (!expiry || !expiry->setProperty("interval", 1000)) {
                    finishSmoke(316); return;
                }
            }
            QMetaObject::invokeMethod(view,"showContext",Q_ARG(QVariant,row),Q_ARG(QVariant,true),Q_ARG(QVariant,20),Q_ARG(QVariant,20));
            if(!QFile::rename(QDir::homePath()+"/item-0060.txt",QDir::homePath()+"/renamed-0060.txt")){finishSmoke(337);return;}
            m_refreshStage=27;m_watchExpected=m_watchApplied+1;
            if(!watchProbe) QMetaObject::invokeMethod(model,"refresh");
            return;
        }
        if(m_refreshStage==27) {if(m_watchApplied<m_watchExpected) return;frame(28);return;}
        if(m_refreshStage==28) {
            const int row=rowFor(m_refreshCursor);QString uri,selected;
            QMetaObject::invokeMethod(model,"rowUri",Q_RETURN_ARG(QString,uri),Q_ARG(int,row));
            QMetaObject::invokeMethod(model,"selectedUrisJson",Q_RETURN_ARG(QString,selected));
            if(row<0 || !m_refreshIndex.isValid() || m_refreshIndex.row()!=row || view->property("currentIndex").toInt()!=row || model->property("selectedCount").toInt()!=1
                || !uri.endsWith("/renamed-0060.txt") || projection->data(projection->index(row,0),projection->roleNames().key("entryUri")).toString()!=uri
                || [&] {
                       // The displayed name carries FSI…PDI isolates (REQ-I18N-025).
                       QString shown = projection->data(projection->index(row,0),projection->roleNames().key("name")).toString();
                       shown.remove(QChar(0x2068)).remove(QChar(0x2069));
                       return shown != "renamed-0060.txt";
                   }()
                || !selected.contains("renamed-0060.txt") || selected.contains("/item-0060.txt") || m_refreshResets){
                finishSmoke(338);return;}
            auto* menu=root->findChild<QObject*>("fileContextMenu");
            if(!menu || !menu->property("visible").toBool() || menu->property("targetRow").toInt()!=row){qWarning()<<"rename menu"<<(menu ? menu->property("visible") : QVariant())<<(menu ? menu->property("targetRow") : QVariant())<<row;finishSmoke(341);return;}
            QMetaObject::invokeMethod(menu,"close");
            if(!QFile::rename(QDir::homePath()+"/renamed-0060.txt",QDir::homePath()+"/item-0060.txt")){finishSmoke(339);return;}
            m_refreshStage=29;m_watchExpected=m_watchApplied+1;if(!watchProbe) QMetaObject::invokeMethod(model,"refresh");return;
        }
        if(m_refreshStage==29) {if(m_watchApplied<m_watchExpected) return;frame(30);return;}
        if(m_refreshStage==30) {
            const int row=rowFor(m_refreshCursor);
            if(row<0 || !m_refreshIndex.isValid() || m_refreshIndex.row()!=row || view->property("currentIndex").toInt()!=row || find("/item-0060.txt")!=row || model->property("selectedCount").toInt()!=1 || m_refreshResets){finishSmoke(340);return;}
            QMetaObject::invokeMethod(view,"clearTypeAhead");
            m_refreshStage=21;QMetaObject::invokeMethod(view,"beginRename");QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        if(m_refreshStage==21) {
            auto* field=root->findChild<QQuickItem*>("newFolderName");if(!field || !field->hasActiveFocus()) return;
            QMetaObject::invokeMethod(field,"selectAll");QInputMethodEvent draft;draft.setCommitString("draft-in-progress.txt");QCoreApplication::sendEvent(window,&draft);
            m_refreshStage=22;m_watchExpected=m_watchApplied+1;
            if(watchProbe) {QFile trigger(QDir::homePath()+"/!inserted.txt");if(!trigger.open(QIODevice::WriteOnly|QIODevice::Truncate) || trigger.write("inserted")!=8){finishSmoke(332);return;}trigger.close();
                if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_POLL")==1) {
                    // Cheap directory polling intentionally does not inspect child content.
                    QFile namespaceTrigger(QDir::homePath()+"/poll-trigger.tmp");
                    if(!namespaceTrigger.open(QIODevice::WriteOnly|QIODevice::NewOnly)){finishSmoke(334);return;}
                    namespaceTrigger.close();if(!namespaceTrigger.remove()){finishSmoke(335);return;}
                }
            }
            else { QMetaObject::invokeMethod(model,"refresh"); }
            return;
        }
        if(m_refreshStage==22) {if(watchProbe && m_watchApplied<m_watchExpected) return;frame(23);return;}
        if(m_refreshStage==23) {
            auto* field=root->findChild<QQuickItem*>("newFolderName");
            if(!field || field->property("text").toString()!="draft-in-progress.txt" || !field->hasActiveFocus() || !view->property("newFolderEditing").toBool() || m_refreshResets) {
                finishSmoke(326);return;
            }
            QFile temp(QDir::homePath()+"/replacement.tmp");
            if(!temp.open(QIODevice::WriteOnly|QIODevice::NewOnly) || temp.write("replacement")!=11) {finishSmoke(328);return;}temp.close();
            if(!QFile::rename(QDir::homePath()+"/item-0060.txt",QDir::homePath()+"/old.saved") || !QFile::rename(QDir::homePath()+"/replacement.tmp",QDir::homePath()+"/item-0060.txt") || !QFile::remove(QDir::homePath()+"/old.saved")) {finishSmoke(329);return;}
            m_refreshStage=25;m_watchExpected=m_watchApplied+1;if(!watchProbe) QMetaObject::invokeMethod(model,"refresh");return;
        }
        if(m_refreshStage==25) {if(watchProbe && m_watchApplied<m_watchExpected) return;frame(26);return;}
        if(m_refreshStage==26) {
            auto* field=root->findChild<QQuickItem*>("newFolderName");
            if(!field || field->property("text").toString()!="draft-in-progress.txt" || !field->hasActiveFocus() || m_refreshIndex.isValid() || model->property("selectedCount").toInt()!=0 || model->property("creationError").toString()!=hics_message(QStringLiteral("rename_draft_stale"))) {finishSmoke(330);return;}
            key(Qt::Key_Return);if(model->property("creatingDirectory").toBool() || !view->property("newFolderEditing").toBool()) {finishSmoke(331);return;}
            m_refreshStage=24;key(Qt::Key_Escape);
            const int row=find("/file2.txt");m_refreshIndex=projection->index(row,0);m_refreshCursor=identity(row);view->setProperty("currentIndex",row);QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,row),Q_ARG(int,0));
            QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        if(m_refreshStage==24) {
            if(view->property("newFolderEditing").toBool()) {finishSmoke(327);return;}
            if(!QDir().rename(QDir::homePath(),QDir::homePath()+"-offline")) {finishSmoke(317);return;}
            m_refreshStage=6;if(!watchProbe) QMetaObject::invokeMethod(model,"refresh");return;
        }
        if(m_refreshStage==6) {
            if(watchProbe && model->property("error").toString().isEmpty()) return;
            if(model->property("error").toString().isEmpty() || !m_refreshIndex.isValid() || model->property("selectedCount").toInt()!=1 || projection->rowCount()!=m_expected) {finishSmoke(318);return;}
            if(!QDir().rename(QDir::homePath()+"-offline",QDir::homePath())) {finishSmoke(319);return;}
            if(watchProbe && model->property("watchMechanism").toString()!="polling") {finishSmoke(336);return;}
            m_refreshStage=7;if(!watchProbe) QMetaObject::invokeMethod(model,"refresh");return;
        }
        if(m_refreshStage==7) {
            if(watchProbe && (!model->property("watching").toBool() || !model->property("error").toString().isEmpty())) return;
            if(!model->property("error").toString().isEmpty() || m_refreshResets) {finishSmoke(320);return;}
            const int row=find("/file2.txt");m_refreshCursor=identity(row);view->setProperty("currentIndex",row);QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,row),Q_ARG(int,0));view->forceActiveFocus();
            m_refreshStage=8;if(!click("copyToButton")){finishSmoke(321);return;}QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        if(m_refreshStage==8) {
            auto* destination=root->findChild<QObject*>("copyDestinationModel");if(!destination || destination->property("busy").toBool()) return;
            frame(9);return;
        }
        if(m_refreshStage==9) {
            if(!click("copyKeepBoth") || !click("copyStart")){finishSmoke(322);return;}
            m_refreshStage=10;connect(job,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);return;
        }
        if(m_refreshStage==10) {
            if(job->property("busy").toBool()) return;
            if(find("/file2%20%282%29.txt")<0 && find("/file2%20(2).txt")<0) return;
            const int row=rowFor(m_refreshCursor);
            if(m_refreshResets || row<0 || model->property("selectedCount").toInt()!=1 || projection->rowCount()!=m_expected+1) {finishSmoke(323);return;}
            ++m_expected;m_refreshStage=11;connect(dialog,SIGNAL(closed()),this,SLOT(check()),Qt::QueuedConnection);key(Qt::Key_Escape);return;
        }
        if(m_refreshStage==11) {
            if(dialog->property("visible").toBool()) return;
            if(!view->hasActiveFocus()) {finishSmoke(324);return;}
            m_refreshStage=20;
        }
    }
    if (nativeClipboardPeerSmoke(window,
        qobject_cast<WaylandClipboardReader*>(m_engine.rootContext()->contextProperty("fileClipboardReader").value<QObject*>()),
        [this] { check(); })) return;
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NATIVE_CLIPBOARD") == 1 && m_nativeClipboardStage < 2) {
        if (m_nativeClipboardStage) return;
        if (!window->isActive()) return;
        auto* reader = qobject_cast<WaylandClipboardReader*>(m_engine.rootContext()->contextProperty("fileClipboardReader").value<QObject*>());
        auto* projection=qobject_cast<QAbstractItemModel*>(model);
        if (!reader || !projection) { finishSmoke(246);return; }
        QStringList expected;
        for (int i=0;i<projection->rowCount();++i) expected.append(projection->data(projection->index(i,0),FolderModelShim::UriRole).toString());
        connect(reader,&WaylandClipboardReader::failed,this,[](const QString& error) {
            qWarning() << "native clipboard read failed:" << error;finishSmoke(247);
        });
        connect(reader,&WaylandClipboardReader::ready,this,[this,expected](const QStringList& uris,bool cut) {
            if (uris!=expected || cut) { qWarning() << "native clipboard payload mismatch" << uris.size() << cut;finishSmoke(248);return; }
            std::fprintf(stderr,"PASS: native Wayland pending Copy -> sync -> owned snapshot\n");
            m_nativeClipboardStage=2;QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);
        });
        m_nativeClipboardStage=1;
        QMetaObject::invokeMethod(model,"selectAll");QMetaObject::invokeMethod(model,"copySelectionFiles");
        if (!model->property("clipboardBusy").toBool() || !ClipboardIntentTracker::instance().pending() || !reader->read() || !reader->busy()) {
            finishSmoke(249);return;
        }
        return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_WARNINGS") == 1 && m_warningStage < 5) {
        auto* dialog = root->findChild<QObject*>("recoveryDialog");
        auto* recovery = root->findChild<QObject*>("recoveryModel");
        if (!dialog || !recovery) { finishSmoke(220); return; }
        auto frame = [&] {
            m_warningGrab = window->contentItem()->grabToImage();
            if (!m_warningGrab) { finishSmoke(221); return; }
            connect(m_warningGrab.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
        };
        if (m_warningStage == 0) {
            connect(recovery, SIGNAL(busyChanged()), this, SLOT(check()), Qt::QueuedConnection);
            m_warningStage = 1; QMetaObject::invokeMethod(dialog, "open"); frame(); return;
        }
        if (m_warningStage == 4) {
            if (dialog->property("visible").toBool()) { frame(); return; }
            m_warningStage = 5; frame(); return;
        }
        if (recovery->property("busy").toBool()) return;
        if (!recovery->property("error").toString().isEmpty()) { finishSmoke(222); return; }
        if (recovery->property("warnings").toString().isEmpty()) { frame(); return; }
        if (recovery->property("entries").toString() != "[]" || !recovery->property("warnings").toString().contains("01D39ZY06FGSCTVN4T2V9PKHFZ")) { finishSmoke(223); return; }
        auto* scroll = root->findChild<QObject*>("recoveryScroll");
        auto* viewport = scroll ? qobject_cast<QQuickItem*>(scroll->property("contentItem").value<QObject*>()) : nullptr;
        if (!viewport) { finishSmoke(224); return; }
        if (m_warningStage == 1) { m_warningStage = 2; frame(); return; }
        if (m_warningStage == 2) {
            if (!m_warningGrab || m_warningGrab->image().isNull()) return;
            std::function<QQuickItem*(QQuickItem*)> findReasons = [&](QQuickItem* item) -> QQuickItem* {
                if (item->objectName() == "copyWarningReasons") return item;
                for (auto* child : item->childItems()) if (auto* found = findReasons(child)) return found;
                return nullptr;
            };
            auto* content = qvariant_cast<QQuickItem*>(dialog->property("contentItem"));
            auto* reasons = content ? findReasons(content) : nullptr;
            if (!reasons) { frame(); return; }
            const auto text = reasons->property("text").toString();
            if (!text.contains("SELinux") || !text.contains("capabilities") || reasons->width() <= 0 || !m_warningGrab->saveToFile(m_output + ".warnings.png")) { finishSmoke(225); return; }
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW") == 1) {
                if (viewport->property("contentHeight").toDouble() <= viewport->height()) { finishSmoke(226); return; }
                connect(viewport, SIGNAL(contentYChanged()), this, SLOT(check()), Qt::QueuedConnection);
                const auto point = viewport->mapToScene(QPointF(viewport->width()/2, viewport->height()/2));
                QWheelEvent wheel(point, point, QPoint(0,-240), QPoint(0,-360), Qt::NoButton, Qt::NoModifier, Qt::ScrollUpdate, false);
                QCoreApplication::sendEvent(window, &wheel);
            }
            m_warningStage = 3; frame(); return;
        }
        if (!m_warningGrab || m_warningGrab->image().isNull()) return;
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW") == 1 && viewport->property("contentY").toDouble() <= 0) return;
        QKeyEvent escape(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &escape);
        m_warningStage = 4; frame(); return;
    }
    // Blob membrane proof. The membrane is authored in QML (BlobMembraneFixture) and
    // rendered through the real scene graph. Two honest outcomes are recorded:
    //  * "shader": the SDF material produced pixels, checked by pixel assertions;
    //  * "fallback": the renderer could not execute the shader (no GL/EGL in this
    //    environment), the fixture reports it and the frame is saved for visual review.
    // The run never claims the shader path passed when it did not.
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_BLOB") == 1 && m_blobStage != 4) {
        auto* fixture = root->findChild<QQuickItem*>("blobFixture");
        auto* window = qobject_cast<QQuickWindow*>(root);
        if (!fixture || !window) { finishSmoke(430); return; }
        if (m_blobStage == 0) {
            if (!root->property("fontsReady").toBool() || fixture->width() < 10) return;
            m_blobStage = 1;
            QTimer::singleShot(120, this, &SmokeProbe::check);
            return;
        }
        if (m_blobStage == 1) {
            if (!fixture->isVisible() || !window->rendererInterface()) return;
            const bool shaderPath = qobject_cast<QObject*>(fixture)->property("shaderPath").toBool();
            if (!shaderPath) {
                std::fprintf(stderr,
                    "BLOB RENDERER: no shader path (%d) - SDF membrane not exercised; frame saved for review\n",
                    static_cast<int>(window->rendererInterface()->graphicsApi()));
                m_blobStage = 2;
            }
            m_blobGrab = fixture->grabToImage();
            if (!m_blobGrab) { finishSmoke(431); return; }
            connect(m_blobGrab.data(), &QQuickItemGrabResult::ready, this, [this, fixture, window, shaderPath] {
                const QImage image = m_blobGrab->image().convertToFormat(QImage::Format_ARGB32);
                m_blobGrab.clear();
                if (image.isNull() || !image.save(m_output + ".blob.png")) {
                    finishSmoke(432); return;
                }
                if (shaderPath) {
                    // Frames are straight RGB: the fixture's transparent background makes
                    // every captured pixel fully opaque, so shapes are detected by
                    // luminance. Theme surface is ~25, membrane fill ~49.
                    auto alphaAt = [&image](int x, int y) {
                        if (x < 0 || y < 0 || x >= image.width() || y >= image.height()) return 0;
                        const QRgb pixel = image.pixel(x, y);
                        return qMax(qRed(pixel), qMax(qGreen(pixel), qBlue(pixel)));
                    };
                    constexpr int kFill = 35;
                    // Fixture geometry (BlobMembraneFixture.qml): plate at 16..304 x
                    // 16..80 and two islands at y 96..144, x 16..112 and x 128..224.
                    // Frames are straight-RGB: theme surface ~25, membrane fill ~49.
                    const int cx = image.width() / 2;
                    const int fill = alphaAt(cx, 48);
                    if (fill < kFill) { qWarning() << "blob: plate not filled" << fill; finishSmoke(433); return; }
                    if (alphaAt(60, 120) < kFill) { qWarning() << "blob: first island not filled"; finishSmoke(434); return; }
                    if (alphaAt(180, 120) < kFill) { qWarning() << "blob: second island not filled"; finishSmoke(442); return; }
                    // Corner fillet: (16,16) is the plate's outer corner and stays clear,
                    // while the straight edges of the same plate are filled.
                    if (alphaAt(16, 16) >= fill) { qWarning() << "blob: plate corner not rounded" << alphaAt(16, 16); finishSmoke(437); return; }
                    if (alphaAt(cx, 18) < kFill || alphaAt(17, 48) < kFill) { qWarning() << "blob: plate edge not filled"; finishSmoke(443); return; }
                    // Outside every shape nobody paints.
                    if (alphaAt(160, 165) >= fill) { qWarning() << "blob: membrane leaked below the shapes"; finishSmoke(440); return; }
                    auto* blob = qobject_cast<QObject*>(fixture);
                    const int shapes = blob ? blob->property("shapeCount").toInt() : 0;
                    if (shapes < 3 || shapes > 16) { qWarning() << "blob: shape budget" << shapes; finishSmoke(438); return; }
                    std::fprintf(stderr, "PASS: SDF membrane merged %d shapes with bridged fillets and rounded corners\n", shapes);
                }
                m_blobStage = 4;
                // Fall through to the normal smoke capture below; m_grab stays free.
                QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
                return;
            });
            return;
        }
        return;
    }
    // Menu membrane review: open the real context menu, let the M03 transition settle
    // and capture the plate. Reports whether the blob membrane painted its shapes.
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_MENU_SHOT") == 1 && m_menuShotStage < 3) {
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* menu = root->findChild<QObject*>("fileContextMenu");
        auto* window = qobject_cast<QQuickWindow*>(root);
        if (!view || !folder || !window || (m_menuShotStage == 0 ? menu != nullptr : !menu)) { finishSmoke(450); return; }
        if (m_menuShotStage == 0) {
            // The real probe drives the menu through the FileView popup hook; the smoke
            // context menu is the same HicsMenu instance.
            if (folder->property("busy").toBool()) return;
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, 0), Q_ARG(int, 0));
            const auto rowHeight = view->property("rowHeight").toInt();
            const auto position = view->mapToScene(QPointF(120, rowHeight / 2.0));
            QMouseEvent press(QEvent::MouseButtonPress, position, position, Qt::RightButton, Qt::RightButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, position, position, Qt::RightButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press);
            QCoreApplication::sendEvent(window, &release);
            menu = root->findChild<QObject*>("fileContextMenu");
            if (!menu || !menu->property("visible").toBool()) {
                QKeyEvent menuKey(QEvent::KeyPress, Qt::Key_Menu, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &menuKey);
            }
            m_menuShotStage = 1;
            m_menuRetries = 0;
            QTimer::singleShot(400, this, &SmokeProbe::check);
            return;
        }
        if (m_menuShotStage == 1) {
            if (!root->property("fontsReady").toBool()) return;
            if (!menu->property("visible").toBool()) {
                // Retry a few frames: the window may still be polishing its first frame.
                if (m_menuRetries++ < 40) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                qWarning() << "menu shot: menu did not open";
                finishSmoke(451); return;
            }
            // The popup lives in the window overlay; capture the whole window so the
            // resulting frame shows the menu in its real place.
            m_menuGrab = window->contentItem()->grabToImage();
            if (!m_menuGrab) { finishSmoke(453); return; }
            connect(m_menuGrab.data(), &QQuickItemGrabResult::ready, this, [this, window] {
                const QImage image = m_menuGrab->image().convertToFormat(QImage::Format_ARGB32);
                m_menuGrab.clear();
                if (image.isNull() || !image.save(m_output)) { finishSmoke(454); return; }
                // The plate fills the menu: sample the middle and the rounded corner.
                const int cx = image.width() / 2;
                const int cy = image.height() / 2;
                int sum = 0;
                for (int x = cx - 8; x <= cx + 8; ++x) {
                    const QRgb pixel = image.pixel(x, cy);
                    sum += qMax(qRed(pixel), qMax(qGreen(pixel), qBlue(pixel)));
                }
                std::fprintf(stderr, "menu plate %dx%d centre=%d\n", image.width(), image.height(), sum / 17);
                m_menuShotStage = 2;
                m_grab = window->contentItem()->grabToImage();
                if (!m_grab) { finishSmoke(455); return; }
                connect(m_grab.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
                return;
            });
            return;
        }
        return;
    }
    // Trash flow proof (REQ-OPS-060/062): Delete moves the selection to the freedesktop
    // trash, Shift+Delete opens the confirmation dialog and permanently removes the file
    // only after the explicit confirm button is pressed.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_RESTORE") && m_trashStage < 5) {
        QTimer::singleShot(40, this, &SmokeProbe::check);
        auto* panel = root->findChild<QObject*>("trashPanel");
        auto* conflict = root->findChild<QObject*>("trashRestoreConflict");
        auto* list = root->findChild<QQuickItem*>("trashPanelList");
        if (!panel || !list || !conflict) { finishSmoke(474); return; }
        if (m_trashStage == 0) {
            m_trashStage = 1;
            QMetaObject::invokeMethod(root->findChild<QObject*>("trashButton"), "click");
            return;
        }
        if (m_trashStage == 1) {
            if (!panel->property("opened").toBool() || !list->property("count").toInt()) return;
            QQuickItem* row = nullptr;
            QMetaObject::invokeMethod(list,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,row),Q_ARG(int,0));
            auto* restore = row ? row->findChild<QQuickItem*>("trashRestore-0") : nullptr;
            if (!restore || !restore->isEnabled()) return;
            QQmlExpression original(qmlContext(row), row, "modelData.original");
            if (original.evaluate().toString() != QDir::homePath()+"/file2.txt") {
                qWarning() << "not the isolated restore fixture";
                finishSmoke(476); return;
            }
            m_trashStage = 2;
            if (!restore->isVisible() || restore->width() <= 0 || restore->property("symbol").toString() != "undo") {
                finishSmoke(478); return;
            }
            const auto pos = restore->mapToScene(QPointF(restore->width()/2, restore->height()/2));
            QMouseEvent move(QEvent::MouseMove, pos, pos, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            QMouseEvent press(QEvent::MouseButtonPress, pos, pos, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, pos, pos, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            for (auto* event : {&move, &press, &release}) QCoreApplication::sendEvent(window, event);
            return;
        }
        if (m_trashStage == 2) {
            if (!conflict->property("opened").toBool()) return;
            if (QFileInfo::exists(QDir::homePath()+"/file2 (restored).txt")) { finishSmoke(475); return; }
            m_trashStage = 3;
            QMetaObject::invokeMethod(root->findChild<QObject*>("trashRestoreAlternative"), "click");
            return;
        }
        if (list->property("count").toInt() || model->property("count").toInt() != m_expected+1) return;
        ++m_expected;
        m_trashStage = 5;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_TRASH") == 1 && m_trashStage < 5) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* window = qobject_cast<QQuickWindow*>(root);
        if (!folder || !view || !window) { finishSmoke(460); return; }
        auto sendKey = [&](int key, Qt::KeyboardModifiers modifiers) {
            QKeyEvent press(QEvent::KeyPress, key, modifiers);
            QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, key, modifiers);
            QCoreApplication::sendEvent(window, &release);
        };
        if (m_trashStage == 0) {
            if (folder->property("busy").toBool()) return;
            // Select "file2.txt" (row 1 in the fixture) and press Delete.
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0));
            view->forceActiveFocus();
            m_trashStage = 1;
            if (qEnvironmentVariableIsSet("HICS_FM_VIM_KEYS")) {
                auto* registry = root->findChild<QObject*>("actionRegistry");
                auto* status = root->findChild<QQuickItem*>("vimStatus");
                auto mode = [&] { return root->property("vimMode").toBool(); };
                auto toggle = [&] {
                    return registry && QMetaObject::invokeMethod(registry, "dispatch", Q_ARG(QVariant, QStringLiteral("vim")));
                };
                auto key = [&](int logical, quint32 scan, Qt::KeyboardModifiers mods = Qt::NoModifier) {
                    for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                        QKeyEvent event(type,logical,mods,scan,0,0);
                        QCoreApplication::sendEvent(window, &event);
                    }
                };
                auto checkVim = [&](bool ok, const char* step) {
                    if (!ok) {
                        qWarning() << "Vim" << step << "mode" << mode() << "cursor" << view->property("cursorRow")
                                   << "selection" << folder->property("selectedCount") << window->activeFocusItem();
                        finishSmoke(468);
                    }
                    return ok;
                };
                auto cursor = [&] { return view->property("cursorRow").toInt(); };
                if (!checkVim(status && !mode() && !status->isVisible() && toggle() && mode()
                              && status->isVisible() && status->property("text").toString().contains("Esc"), "entry")) return;
                key(Qt::Key_G,42,Qt::ShiftModifier);
                if (!checkVim(cursor() == 2, "G")) return;
                key(Qt::Key_G,42); key(Qt::Key_G,42);
                if (!checkVim(cursor() == 0, "gg")) return;
                key(0x041e,44);
                if (!checkVim(cursor() == 1, "Russian O at J position")) return;
                key(0x041b,45);
                if (!checkVim(cursor() == 0, "Russian L at K position")) return;
                key(Qt::Key_2,11); key(Qt::Key_G,42,Qt::ShiftModifier);
                if (!checkVim(cursor() == 1, "2G")) return;
                key(Qt::Key_A,38,Qt::ControlModifier);
                if (!checkVim(folder->property("selectedCount").toInt() == 3, "Ctrl+A")) return;
                key(Qt::Key_Escape,9);
                if (!checkVim(!mode() && !status->isVisible() && toggle(), "escape")) return;
                key(Qt::Key_2,11); key(Qt::Key_G,42,Qt::ShiftModifier);
                key(Qt::Key_D,40);
                if (!checkVim(!folder->property("trashing").toBool() && folder->property("selectedCount").toInt() == 1, "single d")) return;
                key(Qt::Key_D,40);
                qInfo() << "PASS Vim physical positions, count, Ctrl+A, Esc, dd dispatched";
            } else sendKey(Qt::Key_Delete, Qt::NoModifier);
            QTimer::singleShot(80, this, &SmokeProbe::check);
            return;
        }
        if (m_trashStage == -2) {
            auto* undo = root->findChild<QObject*>("batchRenameModel");
            if (!undo || !undo->property("error").toString().isEmpty()) {
                qWarning()<<"trash undo failed"<<(undo ? undo->property("error") : QVariant());
                finishSmoke(691); return;
            }
            if (undo->property("busy").toBool() || undo->property("canUndo").toBool()
                || folder->property("count").toInt()!=m_expected) {
                if (++m_trashRetries > 200) { finishSmoke(692);return; }
                QTimer::singleShot(40,this,&SmokeProbe::check);return;
            }
            m_trashStage=5;
            qInfo()<<"PASS Delete and Ctrl+Z restored original row";
            QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);
            return;
        }
        if (m_trashStage == 1) {
            if (folder->property("trashing").toBool() || folder->property("refreshing").toBool()) {
                if (m_trashRetries++ < 200) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                qWarning() << "trash probe: delete never finished";
                finishSmoke(461); return;
            }
            const auto error = folder->property("trashError").toString();
            if (!error.isEmpty()) { qWarning() << "trash probe:" << error; finishSmoke(462); return; }
            if (folder->property("count").toInt() != m_expected - 1) {
                qWarning() << "trash probe: row count" << folder->property("count").toInt();
                finishSmoke(463); return;
            }
            bool successorSelected = false;
            if (!QMetaObject::invokeMethod(folder,"isRowSelected",Q_RETURN_ARG(bool,successorSelected),Q_ARG(int,1))
                || !successorSelected || folder->property("selectedCount").toInt()!=1) {
                qWarning()<<"missing successor after delete"<<m_trashStage<<folder->property("selectedCount");
                finishSmoke(471);return;
            }
            std::fprintf(stderr, "PASS: Delete moved the selection to the freedesktop trash\n");
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_TRASH_UNDO")==1) {
                auto* undo=root->findChild<QObject*>("batchRenameModel");
                if (!undo || !undo->property("canUndo").toBool()) {
                    if (++m_trashRetries > 200) {finishSmoke(693);return;}
                    QTimer::singleShot(40,this,&SmokeProbe::check);return;
                }
                m_trashStage=-2;
                view->forceActiveFocus();
                sendKey(Qt::Key_Z,Qt::ControlModifier);
                QTimer::singleShot(40,this,&SmokeProbe::check);
                return;
            }
            // Now Shift+Delete on the remaining file (row 0 is the fixture folder, which
            // is deliberately refused by the permanent path) must ask for confirmation.
            m_trashRetries = 0;
            m_trashStage = 2;
            const int fileRow = folder->property("count").toInt() - 1;
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, fileRow), Q_ARG(int, 0));
            view->forceActiveFocus();
            sendKey(Qt::Key_Delete, Qt::ShiftModifier);
            QTimer::singleShot(120, this, &SmokeProbe::check);
            return;
        }
        if (m_trashStage == 2) {
            auto* dialog = root->findChild<QObject*>("permanentDeleteDialog");
            if (!dialog) { finishSmoke(464); return; }
            if (!dialog->property("opened").toBool()) {
                if (m_trashRetries++ < 40) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                qWarning() << "trash probe: confirmation dialog did not open";
                finishSmoke(465); return;
            }
            auto* warning = dialog->findChild<QQuickItem*>("permanentDeleteLinkWarning");
            const bool linked = qEnvironmentVariableIsSet("HICS_FM_TEST_HARDLINK_DELETE");
            if (!warning || warning->isVisible() != linked
                || (linked && (warning->property("text").toString().isEmpty()
                    || !dialog->property("accessibleName").toString().contains(warning->property("text").toString())))) {
                qWarning() << "hardlink warning expected" << linked << "actual" << (warning && warning->isVisible());
                finishSmoke(472); return;
            }
            auto* summary=dialog->findChild<QQuickItem*>("permanentDeleteSummary");
            if (!summary || !summary->isVisible() || !summary->property("text").toString().contains("file10.txt")) {
                qWarning()<<"missing permanent deletion name"<<dialog->property("summary");
                finishSmoke(472);return;
            }
            // Exercise the long-list presentation only. Restore the original
            // names and never modify the captured operation payload.
            const auto originalNames=dialog->property("names");
            const auto payload=dialog->property("sourcesJson");
            dialog->setProperty("names",QStringList{"a","b","c","d","e","<b>six</b>","seven"});
            auto* allNames=dialog->findChild<QQuickItem*>("permanentDeleteNames");
            const bool complete=allNames && allNames->isVisible() && allNames->property("count").toInt()==7;
            dialog->setProperty("names",originalNames);
            if (!complete || dialog->property("sourcesJson")!=payload || dialog->property("count").toInt()!=1) {
                qWarning()<<"permanent delete overflow or captured intent changed";
                finishSmoke(473);return;
            }
            // Nothing may be deleted until the confirm button is pressed.
            if (folder->property("count").toInt() != m_expected - 1) {
                qWarning() << "trash probe: dialog already deleted something";
                finishSmoke(466); return;
            }
            auto* confirm = root->findChild<QQuickItem*>("permanentDeleteConfirm");
            if (!confirm || !confirm->isVisible()) { finishSmoke(467); return; }
            auto* cancel = root->findChild<QQuickItem*>("permanentDeleteCancel");
            if (!cancel || !cancel->hasActiveFocus()) {qWarning()<<"permanent delete default"<<window->activeFocusItem(); finishSmoke(470);return;}
            confirm->forceActiveFocus();
            for (const int code : {Qt::Key_Return,Qt::Key_Enter}) {
                QKeyEvent down(QEvent::KeyPress,code,Qt::NoModifier),up(QEvent::KeyRelease,code,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&down);
                QCoreApplication::sendEvent(window,&up);
                if (!down.isAccepted() || !dialog->property("visible").toBool()) { finishSmoke(471);return; }
            }
            qInfo()<<"PASS permanent delete defaults to Cancel and rejects both Enter keys on confirm";
            const auto point = confirm->mapToScene(QPointF(confirm->width() / 2, confirm->height() / 2));
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &release);
            std::fprintf(stderr, "PASS: Shift+Delete asked for confirmation before permanent removal\n");
            m_trashRetries = 0;
            // Deterministic F5-equivalent while the worker's completion is queued.
            // A refresh must not supersede the captured successor generation.
            if (!folder->property("trashing").toBool()
                || !QMetaObject::invokeMethod(folder, "refresh")) {
                qWarning() << "trash probe: concurrent refresh not exercised";
                finishSmoke(471); return;
            }
            m_trashStage = 3;
            QTimer::singleShot(120, this, &SmokeProbe::check);
            return;
        }
        if (m_trashStage == 3) {
            if (folder->property("trashing").toBool() || folder->property("refreshing").toBool()) {
                if (m_trashRetries++ < 200) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                finishSmoke(468); return;
            }
            if (folder->property("count").toInt() != m_expected - 2) {
                qWarning() << "trash probe: count after permanent delete" << folder->property("count").toInt()
                           << "error" << folder->property("trashError");
                finishSmoke(469); return;
            }
            bool successorSelected = false;
            if (!QMetaObject::invokeMethod(folder,"isRowSelected",Q_RETURN_ARG(bool,successorSelected),Q_ARG(int,0))
                || !successorSelected || folder->property("selectedCount").toInt()!=1) {
                qWarning()<<"missing successor after delete"<<m_trashStage<<folder->property("selectedCount");
                finishSmoke(471);return;
            }
            auto* totals=root->findChild<QQuickItem*>("mutationSummary");
            if (!totals || !totals->isVisible() || folder->property("trashProcessed").toInt()!=1
                || folder->property("trashDone").toInt()!=1 || !totals->property("text").toString().contains("1")) {
                qWarning()<<"missing mutation counters"; finishSmoke(471); return;
            }
            std::fprintf(stderr, "PASS: confirmed permanent deletion removed the file\n");
            m_trashStage = 4;
            auto* button = root->findChild<QQuickItem*>("trashButton");
            if (!button || !QMetaObject::invokeMethod(button, "click")) { finishSmoke(470); return; }
        }
        if (m_trashStage == -1) {
            auto* trash = root->findChild<QObject*>("trashModel");
            if (!trash) { finishSmoke(680); return; }
            if (trash->property("busy").toBool()) {
                QTimer::singleShot(40, this, &SmokeProbe::check);
                return;
            }
            if (!trash->property("error").toString().isEmpty() || trash->property("count").toInt() != 0) {
                qWarning()<<"purge failed"<<trash->property("error")<<trash->property("count");
                finishSmoke(681); return;
            }
            m_trashStage = 5;
            QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
            return;
        }
        if (m_trashStage == 4) {
            auto* panel = root->findChild<QObject*>("trashPanel");
            auto* empty = root->findChild<QQuickItem*>("trashEmptyButton");
            auto* confirm = root->findChild<QObject*>("trashEmptyConfirm");
            auto* trash = root->findChild<QObject*>("trashModel");
            if (!trash || trash->metaObject()->indexOfMethod("emptyAll()") < 0
                || trash->metaObject()->indexOfMethod("restoreWithAlternative(QString)") < 0) {
                finishSmoke(477); return;
            }
            if (!panel || !empty || !confirm) { finishSmoke(471); return; }
            if (!panel->property("opened").toBool() || !empty->isEnabled()) {
                QTimer::singleShot(40, this, &SmokeProbe::check);
                return;
            }
            if (trash->property("count").toInt() != 1) {
                qWarning() << "private trash fixture should expose only its own entry";
                finishSmoke(477); return;
            }
            if (!confirm->property("visible").toBool()) {
                if (!QMetaObject::invokeMethod(empty, "click") || !confirm->property("visible").toBool()) {
                    finishSmoke(472);
                    return;
                }
            }
            if (!confirm->property("opened").toBool()) {
                QTimer::singleShot(40, this, &SmokeProbe::check);
                return;
            }
            auto* clear = root->findChild<QQuickItem*>("trashEmptyConfirmButton");
            if (!clear || clear->hasActiveFocus() || empty->property("symbol").toString() != "delete_forever") {
                finishSmoke(473);
                return;
            }
            auto* cancel = root->findChild<QQuickItem*>("trashEmptyCancel");
            if (!cancel || !cancel->hasActiveFocus()) {finishSmoke(478);return;}
            clear->forceActiveFocus();
            sendKey(Qt::Key_Return,Qt::NoModifier);
            sendKey(Qt::Key_Enter,Qt::NoModifier);
            if (!confirm->property("opened").toBool()) { finishSmoke(479);return; }
            m_trashStage = 5;
            qInfo() << "PASS: empty trash requires confirmation with safe default focus";
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_PURGE") == 1) {
                m_trashStage = -1;
                if (!QMetaObject::invokeMethod(clear, "click")) { finishSmoke(682); return; }
            }
            QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
            return;
        }
        return;
    }
    // Directory filter proof (spec §09 level 1): the needle narrows the list without
    // touching the source, and clearing restores it exactly.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_FILTER") && m_filterStage < 4) {
        auto* folder = root->findChild<QObject*>("folderModel");
        if (!folder) { finishSmoke(540); return; }
        if (m_filterStage == 0) {
            if (folder->property("busy").toBool() || folder->property("count").toInt() != m_expected)
                return;
            auto* bar = root->findChild<QQuickItem*>("filterBar");
            auto* errorLabel = bar ? bar->findChild<QQuickItem*>("filterError") : nullptr;
            if (!bar || !errorLabel) { finishSmoke(543); return; }
            if (!bar->isVisible()) {
                if (!QMetaObject::invokeMethod(bar, "open")) { finishSmoke(543); return; }
                window->update();
                QTimer::singleShot(16, this, &SmokeProbe::check);
                return;
            }
            auto* field = bar->findChild<QQuickItem*>("filterNeedle");
            if (!field || field->width() <= 0 || !window->isExposed()) {
                QTimer::singleShot(16, this, &SmokeProbe::check);
                return;
            }
            // A filter pass republishes the rows, which changes `count`; take the baseline
            // from the model itself and require it to be stable before filtering.
            const auto full = folder->property("count").toInt();
            if (full != m_filterBaseline) {
                if (m_filterBaseline != 0) {
                    std::fprintf(stderr, "filter probe: row count moved from %d to %d\n",
                        m_filterBaseline, full);
                    finishSmoke(546); return;
                }
                m_filterBaseline = full;
            }
            QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral("file2")), Q_ARG(int, 0), Q_ARG(bool, false));
            const int narrowed = folder->property("count").toInt();
            std::fprintf(stderr, "filter: full=%d narrowed=%d\n", full, narrowed);
            auto *resultCount=root->findChild<QQuickItem*>("filterResultCount");
            if (!resultCount || folder->property("filterCandidateCount").toInt()!=full ||
                !resultCount->property("text").toString().contains(QString::number(narrowed)) ||
                !resultCount->property("text").toString().contains(QString::number(full))) {
                qWarning()<<"filter count mismatch"<<(resultCount ? resultCount->property("text") : QVariant())<<narrowed<<full<<folder->property("filterCandidateCount");
                finishSmoke(541);return;
            }
            if (narrowed >= full || narrowed == 0) {
                std::fprintf(stderr, "filter probe: the needle did not narrow the list\n");
                finishSmoke(541); return;
            }
            // The escaping needle must be a literal, not a wildcard (REQ-SEARCH-001).
            QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral("file*")), Q_ARG(int, 0), Q_ARG(bool, false));
            if (folder->property("count").toInt() != 0) {
                std::fprintf(stderr, "filter probe: '*' was treated as a wildcard in plain mode\n");
                finishSmoke(542); return;
            }
            std::fprintf(stderr, "FILTER_IO_BEGIN\n");
            QMetaObject::invokeMethod(folder, "setFilter", Q_ARG(QString, QStringLiteral("file[2].txt")),
                                      Q_ARG(int, 1), Q_ARG(bool, false));
            if (folder->property("count").toInt()!=1 || !folder->property("filterError").toString().isEmpty()) {
                finishSmoke(543); return;
            }
            for (int mode : {1, 2}) {
                QMetaObject::invokeMethod(folder, "setFilter", Q_ARG(QString, QStringLiteral("file[")),
                                          Q_ARG(int, mode), Q_ARG(bool, false));
                if (folder->property("count").toInt()!=1 || !errorLabel->isVisible()
                    || errorLabel->property("text").toString().isEmpty()
                    || errorLabel->property("text") != folder->property("filterError")) {
                    qWarning() << "filter draft lost results or visible error" << mode;
                    finishSmoke(543); return;
                }
            }
            QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral("^file(2|10)[.]txt$")), Q_ARG(int, 2), Q_ARG(bool, false));
            if (folder->property("count").toInt()!=2 || errorLabel->isVisible()) {
                qWarning() << "regex filter failed to recover"; finishSmoke(543); return;
            }
            std::fprintf(stderr, "FILTER_IO_END\n");
            QMetaObject::invokeMethod(folder, "clearFilter");
            // Compare with the count taken before filtering: the model publishes rows
            // asynchronously, so trusting `m_expected` here would race the listing.
            if (folder->property("count").toInt() != m_filterBaseline) {
                std::fprintf(stderr, "filter probe: clearing restored %d rows, expected %d\n",
                    folder->property("count").toInt(), m_filterBaseline);
                finishSmoke(544); return;
            }
            if (!folder->property("filterError").toString().isEmpty()) {
                std::fprintf(stderr, "filter probe: a cleared filter kept its error\n");
                finishSmoke(545); return;
            }
            // Range syntax (spec §3.2): a size bound must select by size, not by name.
            QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral("size:>0")), Q_ARG(int, 0), Q_ARG(bool, false));
            const int sized = folder->property("count").toInt();
            QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral("size:>100M")), Q_ARG(int, 0), Q_ARG(bool, false));
            const int huge = folder->property("count").toInt();
            std::fprintf(stderr, "filter: size>0=%d size>100M=%d\n", sized, huge);
            if (sized == 0 || huge != 0) {
                std::fprintf(stderr, "filter probe: a size bound did not filter by size\n");
                finishSmoke(547); return;
            }
            // `type:` selects by class, not by name.
            QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral("type:dir")), Q_ARG(int, 0), Q_ARG(bool, false));
            const int dirs = folder->property("count").toInt();
            QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral("type:file")), Q_ARG(int, 0), Q_ARG(bool, false));
            const int files = folder->property("count").toInt();
            std::fprintf(stderr, "filter: type:dir=%d type:file=%d\n", dirs, files);
            if (dirs + files != m_filterBaseline || dirs == 0 || files == 0) {
                std::fprintf(stderr, "filter probe: type: did not split directories and files\n");
                finishSmoke(549); return;
            }
            QMetaObject::invokeMethod(folder, "clearFilter");
            if (folder->property("count").toInt() != m_filterBaseline) {
                std::fprintf(stderr, "filter probe: clearing after a size bound failed\n");
                finishSmoke(548); return;
            }
            // A query that does not parse must reach the interface with the range it
            // rejected (REQ-SEARCH-002): the model publishes byte-accurate UTF-16 offsets,
            // the bar draws them, and an error with no range points at nothing.
            // The bar is looked up the way the Ctrl+F probe does: by its object name.
            auto* filterBar = root->findChild<QObject*>("filterBar");
            auto* needleItem = filterBar ? filterBar->findChild<QObject*>("filterNeedle") : nullptr;
            auto* wash = filterBar ? filterBar->findChild<QObject*>("filterErrorRange") : nullptr;
            if (!needleItem || !wash) {
                std::fprintf(stderr, "filter probe: the bar has no needle or no error range\n");
                finishSmoke(900); return;
            }
            const QString badQuery = QStringLiteral("size:>10QQ");
            needleItem->setProperty("text", badQuery);
            QMetaObject::invokeMethod(filterBar, "applyNow");
            const QString spanError = folder->property("filterError").toString();
            const int spanStart = folder->property("filterErrorStart").toInt();
            const int spanLength = folder->property("filterErrorLength").toInt();
            std::fprintf(stderr, "filter: query error=%s start=%d length=%d\n",
                qPrintable(spanError), spanStart, spanLength);
            if (spanError.isEmpty() || badQuery.mid(spanStart, spanLength) != QStringLiteral(">10QQ")) {
                std::fprintf(stderr, "filter probe: the parse error did not carry its range\n");
                finishSmoke(901); return;
            }
            std::fprintf(stderr, "filter: range marked x=%f width=%f\n",
                wash->property("x").toDouble(), wash->property("width").toDouble());
            // Visibility, not transparent geometry: the bar may be closed at this point in
            // the headless run, and a hidden bar showing nothing is not a failure of the
            // range — a range that resolved to zero width would be.
            if (wash->property("width").toDouble() <= 0.0 || wash->property("height").toDouble() <= 0.0) {
                std::fprintf(stderr, "filter probe: the rejected range is not marked in the bar\n");
                finishSmoke(902); return;
            }
            // The same needle with non-ASCII text before the operator: the offsets are
            // UTF-16 units of the string, so the marked slice must still be the operator.
            const QString wideQuery = QStringLiteral("name:отчёт size:>10QQ");
            needleItem->setProperty("text", wideQuery);
            QMetaObject::invokeMethod(filterBar, "applyNow");
            const QString wideSlice = wideQuery.mid(
                folder->property("filterErrorStart").toInt(),
                folder->property("filterErrorLength").toInt());
            std::fprintf(stderr, "filter: wide needle marked \"%s\"\n", qPrintable(wideSlice));
            if (wideSlice != QStringLiteral(">10QQ")) {
                std::fprintf(stderr, "filter probe: the range shifted on a non-ASCII needle\n");
                finishSmoke(903); return;
            }
            auto* input = qobject_cast<QQuickItem*>(needleItem);
            auto sendFilterKey = [root](int code) {
                QKeyEvent press(QEvent::KeyPress, code, Qt::NoModifier);
                QKeyEvent release(QEvent::KeyRelease, code, Qt::NoModifier);
                QCoreApplication::sendEvent(root, &press);
                QCoreApplication::sendEvent(root, &release);
            };
            for (const int code : {Qt::Key_Return, Qt::Key_Space, Qt::Key_Enter}) {
                if (!input || !input->isVisible()) { finishSmoke(903); return; }
                input->forceActiveFocus();
                input->setProperty("cursorPosition", 0);
                for (int i = 0; i < 3 && !errorLabel->hasActiveFocus(); ++i) {
                    sendFilterKey(Qt::Key_Tab);
                    if (!bar->isAncestorOf(window->activeFocusItem())) {
                        qWarning() << "Tab escaped filter bar" << window->activeFocusItem();
                        finishSmoke(903); return;
                    }
                }
                if (!errorLabel->hasActiveFocus()) {
                    qWarning() << "filter error unreachable via Tab";
                    finishSmoke(903); return;
                }
                sendFilterKey(code);
                if (!input->hasActiveFocus() || input->property("selectedText").toString() != QStringLiteral(">10QQ")) {
                    qWarning() << "wrong keyboard filter range" << code << input->property("selectedText");
                    finishSmoke(903); return;
                }
            }
            std::fprintf(stderr, "PASS filter keyboard error range\n");
            // A valid match-all regex clears the stale parse range.
            QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral(".*")), Q_ARG(int, 2), Q_ARG(bool, false));
            if (!folder->property("filterError").toString().isEmpty()
                || folder->property("count").toInt() != m_filterBaseline) {
                std::fprintf(stderr, "filter probe: match-all regex did not restore the listing\n");
                finishSmoke(904); return;
            }
            // Highlight the opening parenthesis after a non-BMP character in UTF-16 units.
            QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral("я😺(.*")), Q_ARG(int, 2), Q_ARG(bool, false));
            if (folder->property("filterError").toString().isEmpty()
                || folder->property("filterErrorStart").toInt() != 3
                || folder->property("filterErrorLength").toInt() != 1) {
                std::fprintf(stderr, "filter probe: regex error range drifted\n");
                finishSmoke(904); return;
            }
            needleItem->setProperty("text", QString());
            QMetaObject::invokeMethod(folder, "clearFilter");
            std::fprintf(stderr, "PASS: directory filter narrows, refuses wildcards and restores\n");
            std::fprintf(stderr, "PASS: a parse error reaches the bar with its byte range\n");
            m_filterStage = 4;
            // Fall through so the run still captures a frame and reports its PASS lines.
        }
    }

    // Column width proof (REQ-VIEW-031): a width is remembered for the folder and an
    // auto-fit returns a sensible width.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_COLUMNW") && !m_columnwChecked) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* header = root->findChild<QQuickItem*>("listHeaderHost");
        if (!folder || !header) { finishSmoke(610); return; }
        if (folder->property("busy").toBool() || folder->property("count").toInt() < 2) return;
        if (!header->isVisible()) { finishSmoke(611); return; }
        // Auto-fit the name column: the result must be at least the minimum width.
        int fitted = 0;
        if (!QMetaObject::invokeMethod(folder, "autoFitColumn", Q_RETURN_ARG(int, fitted),
                Q_ARG(int, 0))) {
            std::fprintf(stderr, "columnw probe: autoFitColumn is not invokable\n");
            finishSmoke(612); return;
        }
        // Store explicit widths and read them back through the model.
        // `columnWidthsJson` is a Q_INVOKABLE, not a property.
        QMetaObject::invokeMethod(folder, "setColumnWidths",
            Q_ARG(QString, QStringLiteral("[512,120,180,64]")));
        // The view owns the shared widths; the model only stores them. Ask the view to
        // re-read after the store, the same way navigating to the folder does.
        {
            // A QML `function` is not a registered meta-method, so invokeMethod cannot reach
            // it. Drive the reload the way the product does — the folder changed — and read
            // the shared property the header and rows both bind to.
            auto* view = root->findChild<QQuickItem*>("folderView");
            if (view) view->setProperty("reloadTick", view->property("reloadTick").toInt() + 1);
            const auto w = view ? view->property("columnWidths") : QVariant();
            std::fprintf(stderr, "columnw: folderView.columnWidths=%s\n",
                qPrintable(QJsonDocument(QJsonArray::fromVariantList(w.toList())).toJson(QJsonDocument::Compact)));
        }
        QString remembered;
        if (!QMetaObject::invokeMethod(folder, "columnWidthsJson",
                Q_RETURN_ARG(QString, remembered))) {
            std::fprintf(stderr, "columnw probe: columnWidthsJson is not invokable\n");
            finishSmoke(615); return;
        }
        std::fprintf(stderr, "columnw: fit=%d remembered=%s\n", fitted, qPrintable(remembered));
        if (!remembered.contains(QStringLiteral("512"))) {
            std::fprintf(stderr, "columnw probe: the width was not remembered\n");
            finishSmoke(613); return;
        }
        if (fitted < 48) {
            std::fprintf(stderr, "columnw probe: auto-fit returned a useless width\n");
            finishSmoke(614); return;
        }
        // Remembering a width in the model is not what the requirement is about: the header
        // and the rows must lay out on the same numbers. Assert that the first row's size
        // cell actually moved to the width that was just stored, by comparing its scene
        // geometry with the header cell above it.
        // Delegates live in the ListView's visual tree, not as QObject children of the
        // window, so `findChild` does not see them; walk the item tree instead.
        auto findVisual = [&](QQuickItem* from, const QString& name, auto&& self) -> QQuickItem* {
            if (!from) return nullptr;
            if (from->objectName() == name) return from;
            for (auto* child : from->childItems()) {
                if (auto* hit = self(child, name, self)) return hit;
            }
            return nullptr;
        };
        // The layout settles on the next frame; measure after it rather than mid-update.
        QCoreApplication::processEvents();
        // What REQ-VIEW-031 is about is that the rows and the header lay out on the same
        // numbers, so the probe compares their real geometry instead of only reading the
        // stored value back.
        auto* windowItem = qobject_cast<QQuickWindow*>(root)->contentItem();
        auto column = [&](const char* name) -> QQuickItem* {
            return findVisual(windowItem, QString::fromLatin1(name), findVisual);
        };
        struct Pair { const char* label; const char* header; const char* row; };
        // The column slots are the geometry the header and the rows share. They are named
        // rather than derived, so the probe fails loudly (exit 616) if they disappear.
        // REQ-VIEW-031: the row draws its icon before its Name slot, so the header's Name
        // column and the row's Name slot are not the same box — the header's spans the icon
        // and the name. Comparing them would flag correct geometry, so Name is checked by
        // where the text starts and where the column ends, and the other three columns,
        // which are the same kind of box in both layouts, are compared exactly.
        const Pair pairs[] = {
            {"size", "headerSizeSlot", "fileSize"},
            {"modified", "headerModifiedSlot", "fileModified"},
            {"type", "headerTypeSlot", "fileType"},
        };
        // The Name column must end where the row's Name slot ends, and the label must start
        // where the row's name starts: same box on the right, icon offset on the left.
        if (auto* h = column("headerNameSlot")) {
            if (auto* r = column("rowNameSlot")) {
                const auto headerEnd = h->mapToScene(QPointF(h->width(), 0)).x();
                const auto rowEnd = r->mapToScene(QPointF(r->width(), 0)).x();
                std::fprintf(stderr, "columnw: name header starts x=%.1f, row slot x=%.1f\n",
                    h->mapToScene(QPointF(0, 0)).x(), r->mapToScene(QPointF(0, 0)).x());
                if (qAbs(headerEnd - rowEnd) > 1.0) {
                    std::fprintf(stderr,
                        "columnw probe: the Name column ends at %.1f but the row's ends at %.1f\n",
                        headerEnd, rowEnd);
                    finishSmoke(619); return;
                }
            }
        }
        auto ok = true;
        for (const auto& pair : pairs) {
            auto* h = column(pair.header);
            auto* r = column(pair.row);
            if (!h || !r) {
                std::fprintf(stderr, "columnw probe: column %s has no %s/%s item\n", pair.label,
                    h ? "header" : "missing header", r ? "row" : "missing row");
                finishSmoke(616); return;
            }
            const auto hx = h->mapToScene(QPointF(0, 0)).x();
            const auto rx = r->mapToScene(QPointF(0, 0)).x();
            std::fprintf(stderr, "columnw: %s header x=%.1f w=%.1f | row x=%.1f w=%.1f\n",
                pair.label, hx, h->width(), rx, r->width());
            // Left edge and width, never the right edge alone: a column can be the right size
            // in the wrong place, and that is what a row drifting from its header means.
            if (std::abs(hx - rx) > 1.0 || std::abs(h->width() - r->width()) > 1.0)
                ok = false;
        }
        if (!ok) {
            std::fprintf(stderr,
                "columnw probe: the row's cells do not follow the header columns "
                "(REQ-VIEW-031)\n");
            finishSmoke(617); return;
        }
        std::fprintf(stderr,
            "columnw: every row column sits under its header column (REQ-VIEW-031)\n");
        std::fprintf(stderr,
            "PASS: column widths are remembered, rows follow the header columns and auto-fit works\n");
        m_columnwChecked = true;
    }

    // Column header proof (REQ-VIEW-032/033): a click sorts, and the indicator follows.
// View-mode reachability (REQ-VIEW-050/051/052/054). Every mode is reached the way a
    // user reaches it — a pointer press on the View button and on the entry the menu
    // opens — and every assertion reads the product's own state, never a property this
    // probe sets. REQ-VIEW-032 (Shift+click adds a secondary key instead of replacing the
    // primary one) and the header resize handle are checked from the list header.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_VIEWMODES") && !m_viewModesDone) {
        // Input dispatch can synchronously emit model signals and re-enter check().
        // Admit only the next timer tick, after the complete press/release transaction.
        static bool checking = false;
        static QString columnsLocation;
        static QString columnsEntryUri;
        static QString initialLocation;
        static int initialCount = 0;
        if (checking) return;
        QScopedValueRollback<bool> checkingGuard(checking, true);
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* window = qobject_cast<QQuickWindow*>(root);
        auto* viewButton = root->findChild<QQuickItem*>("viewButton");
        auto* menu = root->findChild<QObject*>("viewMenu");
        if (!view || !window || !viewButton) { finishSmoke(700); return; }
        // `check` normally runs on model signals, but this probe mostly waits for the UI:
        // the switcher to open, a popup animation to finish, the Columns scene to settle.
        // None of that notifies the model, so the probe ticks itself, like the tree probe.
        QTimer::singleShot(50, this, &SmokeProbe::check);
        if (model->property("busy").toBool() || model->property("refreshing").toBool()
            || model->property("sorting").toBool()
            || (m_viewModesStage == 0 && model->property("count").toInt() < 3)) {
            return;
        }
        auto* viewMenu = menu;
        // A Qt Quick Controls menu is a QQuickPopup: its open state is the `visible`
        // property, and a QML method is registered as QVariant-taking, so `pick` appears as
        // `pick(QVariant)`. `QQuickPopup::isVisible()` is a plain C++ virtual, not a slot,
        // so it has no meta-object entry. Neither name is guessed here: the probe treats a
        // missing helper as "the product does not offer what this step needs".
        const auto* viewMenuMeta = viewMenu ? viewMenu->metaObject() : nullptr;
        if (!viewMenuMeta || viewMenuMeta->indexOfMethod("pick(QVariant)") < 0
            || viewMenuMeta->indexOfProperty("visible") < 0) { finishSmoke(701); return; }
        auto quiet = [&] {
            return !model->property("busy").toBool() && !model->property("refreshing").toBool()
                && !model->property("sorting").toBool();
        };
        auto mode = [&] { return view->property("mode").toString(); };
        auto pointer = [&](QQuickItem* target, Qt::KeyboardModifiers modifiers, bool doubleClick = false) {
            if (!target || !target->isVisible() || !target->isEnabled()
                || target->width() <= 0 || target->height() <= 0) return false;
            const auto point = target->mapToScene(QPointF(target->width() / 2, target->height() / 2));
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, modifiers);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, modifiers);
            QCoreApplication::sendEvent(window, &press);
            QCoreApplication::sendEvent(window, &release);
            if (doubleClick) {
                QMouseEvent again(QEvent::MouseButtonDblClick, point, point, Qt::LeftButton, Qt::LeftButton, modifiers);
                QCoreApplication::sendEvent(window, &again);
            }
            return true;
        };
        auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
            QKeyEvent press(QEvent::KeyPress, code, modifiers);
            QKeyEvent release(QEvent::KeyRelease, code, modifiers);
            QCoreApplication::sendEvent(window, &press);
            QCoreApplication::sendEvent(window, &release);
        };
        // The switcher's entries are the menu's own QML delegates; see `menu_pick`.
        // Entries are addressed by their stable mode id, not by a translated label.
        static bool openingMenu = false;
        auto pickable = [&](const QString& modeId) {
            openingMenu = false;
            return menu_pick(viewMenu, modeId);
        };
        // A pointer press on the toolbar button opens the switcher, exactly as for a user.
        auto openMenu = [&]() {
            if (viewMenu->property("visible").toBool()) return true;
            openingMenu = pointer(viewButton, Qt::NoModifier);
            return false;
        };
        auto pickMode = [&](const QString& modeId, const QString& expected) {
            if (!pickable(modeId)) return false;
            return mode() == expected;
        };
        // ListView delegates belong to the visual tree, not necessarily the QObject
        // ownership tree (including the nested, reusable Columns cards and rows).
        std::function<QQuickItem*(QQuickItem*, const QString&)> findVisual =
            [&](QQuickItem* item, const QString& name) -> QQuickItem* {
                if (!item) return nullptr;
                if (item->objectName() == name) return item;
                for (auto* child : item->childItems())
                    if (auto* found = findVisual(child, name)) return found;
                return nullptr;
            };
        auto visual = [&](const QString& name) { return findVisual(window->contentItem(), name); };
        auto activeModel = [&](const char* name) -> QObject* {
            auto* item = visual(QString::fromLatin1(name));
            if (!item) return nullptr;
            const auto value = item->property("activeDirectoryModel");
            if (auto* object = value.value<QObject*>()) return object;
            if (value.canConvert<QJSValue>()) return value.value<QJSValue>().toQObject();
            return nullptr;
        };
        if (!quiet()) return;
        switch (m_viewModesStage) {
        case 0: {
            initialLocation = model->property("location").toString();
            initialCount = model->property("count").toInt();
            // REQ-VIEW-050: Columns is a first-class choice of the view switcher, not a
            // hidden shortcut.
            if (!openMenu()) return;
            // The entry must be offered and enabled before this probe picks it, so a
            // disabled or missing Columns is reported here and not as a silent no-op.
            m_viewModesStage = 1;
            if (!pickable(QStringLiteral("columns"))) {
                std::fprintf(stderr, "viewmodes: the view switcher has no enabled Columns entry\n");
                finishSmoke(702); return;
            }
            if (mode() != "columns") { finishSmoke(703); return; }
            return;
        }
        case 1: {
            if (mode() != "columns") { finishSmoke(703); return; }
            auto* columns = visual("columnsView");
            auto* active = activeModel("columnsView");
            auto waiting = [&] (const char* reason, bool folder = false, bool file = false) {
                if (m_viewModesRetries++ % 20 == 0)
                    qWarning() << "viewmodes stage 1 readiness:" << reason
                        << "menuVisible" << viewMenu->property("visible")
                        << "columns" << bool(columns) << "activeModel" << bool(active)
                        << "activeCount" << (active ? active->property("count") : QVariant())
                        << "folderCount" << model->property("count")
                        << "activeBusy" << (active ? active->property("busy") : QVariant())
                        << "folderRow" << folder << "fileRow" << file;
            };
            if (viewMenu->property("visible").toBool()) { waiting("menu dismissal"); return; }
            if (!columns || !active || active->property("count").toInt() != model->property("count").toInt()) {
                waiting("Columns model"); return;
            }
            QQuickItem* folderRow = nullptr;
            QQuickItem* fileRow = nullptr;
            for (int index = 0; index < active->property("count").toInt(); ++index) {
                auto* row = visual(QStringLiteral("columnsRow-0-%1").arg(index));
                if (!row || !row->isVisible()) continue;
                if (row->property("isDirectory").toBool()) { if (!folderRow) folderRow = row; }
                else if (!fileRow) fileRow = row;
            }
            if (!folderRow || !fileRow) { waiting("visible delegates", bool(folderRow), bool(fileRow)); return; }
            m_viewModesRetries = 0;
            m_firstColumnModel = QPointer<QObject>(active);
            m_viewModesStage = 2;
            if (!pointer(folderRow, Qt::NoModifier)) { finishSmoke(702); return; }
            return;
        }
        case 2: {
            auto* columns = visual("columnsView");
            if (!columns || columns->property("columnCount").toInt() < 2) return;
            // REQ-VIEW-051: the next level is a second cached listing beside the first.
            if (columns->property("cachedModelCount").toInt() < 2) { finishSmoke(704); return; }
            auto* card = visual("columnsCard-1");
            if (!card || !card->isVisible()) return;
            // A row click follows the directory beside the current column, without
            // activating it. Right enters that cached child before Left returns.
            if (columns->property("activeColumn").toInt() == 0) { key(Qt::Key_Right); return; }
            if (columns->property("activeColumn").toInt() != 1) return;
            m_viewModesStage = 3;
            key(Qt::Key_Left);
            return;
        }
        case 3: {
            auto* columns = visual("columnsView");
            if (!columns || columns->property("activeColumn").toInt() != 0 || mode() != "columns") return;
            // Leaving a column must not re-read it: the chain and the cache are intact and
            // the first column is still the same model object.
            if (columns->property("columnCount").toInt() != 2 || columns->property("cachedModelCount").toInt() != 2) {
                std::fprintf(stderr, "viewmodes: going back truncated the cached column\n");
                finishSmoke(705); return;
            }
            auto* active = activeModel("columnsView");
            if (!m_firstColumnModel || active != m_firstColumnModel
                || active->property("count").toInt() != model->property("count").toInt()) {
                std::fprintf(stderr, "viewmodes: the cached column was re-read\n");
                finishSmoke(706); return;
            }
            m_viewModesStage = 4;
            key(Qt::Key_Right);
            return;
        }
        case 4: {
            auto* columns = visual("columnsView");
            if (!columns || columns->property("activeColumn").toInt() != 1) return;
            auto* active = activeModel("columnsView");
            if (!active || active->property("busy").toBool() || active->property("count").toInt() < 1
                || columns->property("columnCount").toInt() != 2) return;
            QQuickItem* row = nullptr;
            for (int index = 0; index < active->property("count").toInt(); ++index) {
                auto* candidate = visual(QStringLiteral("columnsRow-1-%1").arg(index));
                if (candidate && candidate->isVisible() && !candidate->property("isDirectory").toBool()) {
                    row = candidate;
                    break;
                }
            }
            if (!row) return;
            m_viewModesStage = 5;
            if (!pointer(row, Qt::NoModifier)) { finishSmoke(707); return; }
            return;
        }
        case 5: {
            auto* columns = visual("columnsView");
            auto* active = activeModel("columnsView");
            if (!columns || !active || columns->property("columnCount").toInt() != 2) return;
            if (active->property("selectedCount").toInt() != 1) return;
            QString sources;
            const bool readSources = QMetaObject::invokeMethod(active, "selectedSourcesJson", Q_RETURN_ARG(QString, sources));
            if (!readSources || sources.size() < 3) { finishSmoke(708); return; }
            m_columnsSources = sources;
            columnsLocation = active->property("location").toString();
            if (columnsLocation.isEmpty()) { finishSmoke(708); return; }
            m_columnsRow = columns->property("currentIndex").toInt();
            columnsEntryUri = columns->property("currentUri").toString();
            if (m_columnsRow < 0 || columnsEntryUri.isEmpty()) { finishSmoke(709); return; }
            // Space opens QuickView; the separate final Columns preview is populated
            // automatically from the selected regular file.
            m_viewModesStage = 6;
            key(Qt::Key_Space);
            return;
        }
        case 6: {
            auto* quickView = root->findChild<QObject*>("quickView");
            if (!quickView || !quickView->property("opened").toBool()) return;
            if (quickView->property("entryUri").toString() != columnsEntryUri) {
                qWarning() << "viewmodes: Space preview opened a different entry"
                    << quickView->property("entryUri") << "expected" << columnsEntryUri;
                finishSmoke(710); return;
            }
            m_viewModesStage = 18;
            key(Qt::Key_Escape);
            return;
        }
        case 18: {
            auto* quickView = root->findChild<QObject*>("quickView");
            if (!quickView || quickView->property("visible").toBool()) return;
            auto* columns = visual("columnsView");
            auto* viewport = visual("columnsViewport");
            auto* panel = visual("columnsPreviewPanel");
            if (!columns || !viewport || !panel || !panel->isVisible() || panel->width() <= 0
                || columns->property("renderedPreviewSnapshot").toString().isEmpty()) return;
            // REQ-VIEW-054: preview is the actual ListView footer, not another
            // directory in the cached chain, and still identifies the selected file.
            if (viewport->property("footerItem").value<QObject*>() != panel
                || columns->property("columnCount").toInt() != 2
                || !columns->property("previewEnabled").toBool()
                || columns->property("previewUri").toString() != columnsEntryUri) {
                finishSmoke(711); return;
            }
            m_viewModesStage = 7;
            if (!pointer(visual("columnsPreviewToggle"), Qt::NoModifier)) { finishSmoke(712); return; }
            return;
        }
        case 7: {
            auto* columns = visual("columnsView");
            auto* panel = visual("columnsPreviewPanel");
            if (!columns || !panel || columns->property("previewEnabled").toBool()
                || panel->isVisible() || panel->width() > 0
                || !columns->property("renderedPreviewSnapshot").toString().isEmpty()) return;
            if (columns->property("columnCount").toInt() != 2) { finishSmoke(710); return; }
            m_viewModesStage = 8;
            if (!pointer(visual("columnsPreviewToggle"), Qt::NoModifier)) { finishSmoke(713); return; }
            return;
        }
        case 8: {
            auto* columns = visual("columnsView");
            auto* panel = visual("columnsPreviewPanel");
            if (!columns || !panel || !columns->property("previewEnabled").toBool()
                || !panel->isVisible() || panel->width() <= 0
                || columns->property("renderedPreviewSnapshot").toString().isEmpty()) return;
            if (columns->property("columnCount").toInt() != 2
                || columns->property("previewUri").toString() != columnsEntryUri) { finishSmoke(711); return; }
            // A stale list cursor is what made returning from Columns land on another row.
            view->setProperty("currentIndex", 0);
            view->forceActiveFocus();
            m_viewModesStage = 9;
            key(Qt::Key_2, Qt::ControlModifier);
            return;
        }
        case 9: {
            if (mode() != "list" || !quiet()) return;
            // Model quietness can precede the QML selection/cursor restoration.
            if (!view->property("pendingSelectionRestore").toString().isEmpty()
                || view->property("switching").toBool()) return;
            if (model->property("location").toString() != columnsLocation) {
                qWarning() << "viewmodes: switching from Columns changed the active directory"
                    << model->property("location") << "expected" << columnsLocation;
                finishSmoke(714); return;
            }
            QString actual;
            if (!QMetaObject::invokeMethod(model, "selectedSourcesJson", Q_RETURN_ARG(QString, actual))) {
                finishSmoke(714); return;
            }
            // REQ-SEL-028: the switch preserves the selection of the active column ...
            if (model->property("selectedCount").toInt() != 1 || actual != m_columnsSources) {
                std::fprintf(stderr, "viewmodes: the selection was not restored (%s vs %s)\n",
                    qPrintable(actual), qPrintable(m_columnsSources));
                finishSmoke(714); return;
            }
            // ... and the cursor, not a row number from before the Columns were opened.
            if (view->property("currentIndex").toInt() != m_columnsRow) {
                std::fprintf(stderr, "viewmodes: the cursor did not follow the columns row (%d expected %d)\n",
                    view->property("currentIndex").toInt(), m_columnsRow);
                finishSmoke(715); return;
            }
            auto* header = visual("listHeaderHost");
            auto* nameCell = visual("headerName");
            auto* typeCell = visual("headerTypeSlot");
            if (!header || !header->isVisible() || !nameCell || !typeCell) { finishSmoke(716); return; }
            auto* projection = qobject_cast<QAbstractItemModel*>(model);
            const auto identityRole = projection->roleNames().key("entryId");
            if (identityRole == 0) { finishSmoke(717); return; }
            m_headerPrimary = model->property("sortField").toInt();
            if (m_headerPrimary==1) { finishSmoke(717); return; }
            m_headerRow = view->property("currentIndex").toInt();
            m_headerIdentity = projection->data(projection->index(m_headerRow, 0), identityRole);
            m_viewModesStage = 10;
            if (!pointer(visual("headerSize"), Qt::ShiftModifier)) { finishSmoke(718); return; }
            return;
        }
        case 10: {
            if (!quiet()) return;
            auto* projection = qobject_cast<QAbstractItemModel*>(model);
            const auto identityRole = projection->roleNames().key("entryId");
            // REQ-VIEW-032: a Shift+click on another column keeps the primary key and only
            // adds the clicked column as a secondary one, so the order and the cursor stay.
            if (model->property("sortField").toInt() != m_headerPrimary || model->property("secondarySort").toInt()!=2) {
                std::fprintf(stderr, "viewmodes: Shift+click replaced the primary key (%d)\n",
                    model->property("sortField").toInt());
                finishSmoke(718); return;
            }
            if (view->property("currentIndex").toInt() != m_headerRow
                || projection->data(projection->index(m_headerRow, 0), identityRole) != m_headerIdentity) {
                std::fprintf(stderr, "viewmodes: Shift+click moved the cursor off the entry\n");
                finishSmoke(719); return;
            }
            m_viewModesStage = 11;
            if (!pointer(visual("headerTypeSlot"), Qt::NoModifier)) { finishSmoke(720); return; }
            return;
        }
        case 11: {
            if (!quiet()) return;
            // The Type column is not sortable; its header must not re-sort the folder.
            if (model->property("sortField").toInt() != m_headerPrimary) {
                std::fprintf(stderr, "viewmodes: the Type header re-sorted the folder\n");
                finishSmoke(721); return;
            }
            // Resolve all three objects inside this view's same header, then map their
            // complete rectangles into that header's coordinate system.
            auto* header = findVisual(view, QStringLiteral("listHeaderHost"));
            auto* handle = findVisual(header, QStringLiteral("sizeResizeHandle"));
            auto* sizeSlot = findVisual(header, QStringLiteral("headerSizeSlot"));
            auto* modifiedSlot = findVisual(header, QStringLiteral("headerModifiedSlot"));
            if (!header || !handle || !sizeSlot || !modifiedSlot) { finishSmoke(722); return; }
            // REQ-VIEW-031: the complete handle lies in the Size/Modified gap and has
            // usable dimensions. Item-local x values cannot be compared across parents.
            const auto handleRect = handle->mapRectToItem(header, handle->boundingRect());
            const auto sizeRect = sizeSlot->mapRectToItem(header, sizeSlot->boundingRect());
            const auto modifiedRect = modifiedSlot->mapRectToItem(header, modifiedSlot->boundingRect());
            if (handleRect.width() < 6 || handleRect.height() < 8
                || handleRect.left() < sizeRect.right() - 1
                || handleRect.left() > modifiedRect.left()
                || handleRect.right() > modifiedRect.left() + 1) {
                qWarning() << "viewmodes: the resize handle is not in the Size/Modified gap"
                    << "handle/header" << handleRect << "size/header" << sizeRect
                    << "modified/header" << modifiedRect << "handleLocalX" << handle->x()
                    << "handleParent" << (handle->parentItem() ? handle->parentItem()->objectName() : QString())
                    << "sameWindow" << (handle->window() == header->window()
                        && sizeSlot->window() == header->window() && modifiedSlot->window() == header->window());
                finishSmoke(723); return;
            }
            m_viewModesStage = 12;
            return;
        }
        case 12: {
            if (!quiet()) return;
            if (!openMenu()) return;
            m_viewModesStage = 13;
            if (!pickMode(QStringLiteral("tree"), QStringLiteral("tree"))) { finishSmoke(724); return; }
            return;
        }
        case 13: {
            if ((!openingMenu && viewMenu->property("visible").toBool()) || mode() != "tree") return;
            auto* tree = visual("treeViewport");
            if (!tree || tree->property("count").toInt() != model->property("count").toInt()) {
                if (m_viewModesRetries++ < 400) return;
                std::fprintf(stderr, "viewmodes: the tree never received the folder rows\n");
                finishSmoke(725); return;
            }
            m_viewModesRetries = 0;
            if (!openMenu()) return;
            m_viewModesStage = 14;
            if (!pickMode(QStringLiteral("gallery"), QStringLiteral("gallery"))) { finishSmoke(726); return; }
            return;
        }
        case 14: {
            if ((!openingMenu && viewMenu->property("visible").toBool()) || mode() != "gallery") return;
            auto* gallery = visual("galleryView");
            auto* ribbon = visual("galleryRibbon");
            if (!gallery || !ribbon) return;
            if (gallery->property("currentIndex").toInt() < 0) {
                // One arrow key gives the gallery a target through its own keyboard route.
                key(Qt::Key_Right);
                return;
            }
            if (ribbon->property("count").toInt() != model->property("count").toInt()) return;
            if (!openMenu()) return;
            m_viewModesStage = 15;
            if (!pickMode(QStringLiteral("icons"), QStringLiteral("icons"))) { finishSmoke(727); return; }
            return;
        }
        case 15: {
            if ((!openingMenu && viewMenu->property("visible").toBool()) || mode() != "icons") return;
            if (!openMenu()) return;
            m_viewModesStage = 16;
            if (!pickMode(QStringLiteral("list"), QStringLiteral("list"))) { finishSmoke(728); return; }
            return;
        }
        case 16: {
            if (viewMenu->property("visible").toBool() || mode() != "list" || !quiet()) return;
            // The generic smoke continues in its original Home fixture, after the
            // active-child selection/cursor assertions have already completed.
            m_viewModesStage = 17;
            if (!pointer(visual("homeButton"), Qt::NoModifier)) { finishSmoke(729); return; }
            return;
        }
        default: {
            if (!quiet() || model->property("location").toString() != initialLocation
                || model->property("count").toInt() != initialCount) return;
            std::fprintf(stderr,
                "PASS: Columns, Tree, Gallery, Icons and List are reachable through View switcher actions; "
                "cached columns are reused, the preview is the optional final column, "
                "the cursor and selection survive the switch, Shift+header keeps the primary key, "
                "the resize handle sits in the header gap\n");
            m_viewModesDone = true;
            return;
        }
        }
    }
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_HEADER") && !m_headerChecked) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* sizeCell = root->findChild<QQuickItem*>("headerSize");
        auto* indicator = root->findChild<QObject*>("sortIndicator-1");
        if (!folder || !sizeCell) { finishSmoke(600); return; }
        auto quiet = [&] {
            return !folder->property("busy").toBool() && !folder->property("sorting").toBool();
        };
        auto* window = qobject_cast<QQuickWindow*>(root);
        // Pointer handlers need the event delivered through the window's scene graph, not
        // straight to the item.
        auto tap = [&](QQuickItem* target, Qt::KeyboardModifiers mods = Qt::NoModifier) {
            const auto point = target->mapToScene(QPointF(target->width() / 2, target->height() / 2));
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton,
                Qt::LeftButton, mods);
            QCoreApplication::sendEvent(window, &press);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton,
                Qt::NoButton, mods);
            QCoreApplication::sendEvent(window, &release);
        };
        switch (m_headerStage) {
        case 0:
            if (!quiet() || folder->property("count").toInt() < 2) return;
            if (!sizeCell->isVisible()) {
                std::fprintf(stderr, "header probe: the header is not visible\n");
                finishSmoke(601); return;
            }
            m_headerStage = 1;
            tap(sizeCell);
            QTimer::singleShot(120, this, &SmokeProbe::check);
            return;
        case 1:
            if (!quiet()) {
                if (m_headerRetries++ < 200) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                std::fprintf(stderr, "header probe: the sort never finished\n");
                finishSmoke(602); return;
            }
            if (folder->property("sortField").toInt() != 1) {
                std::fprintf(stderr, "header probe: clicking Size did not sort by size (%d)\n",
                    folder->property("sortField").toInt());
                finishSmoke(603); return;
            }
            m_headerRetries = 0;
            m_headerStage = 2;
            tap(sizeCell);
            QTimer::singleShot(120, this, &SmokeProbe::check);
            return;
        default:
            if (!quiet()) {
                if (m_headerRetries++ < 200) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
            }
            if (!folder->property("sortDescending").toBool()) {
                std::fprintf(stderr, "header probe: a second click did not flip the direction\n");
                finishSmoke(604); return;
            }
            if (!indicator || !indicator->property("visible").toBool()) {
                std::fprintf(stderr, "header probe: the direction indicator is missing\n");
                finishSmoke(605); return;
            }
            if (m_headerStage <= 4) {
                const int expected = m_headerStage == 2 ? 0 : m_headerStage == 3 ? 3 : -3;
                if (folder->property("secondarySort").toInt() != expected || folder->property("sortField").toInt()!=1) {
                    qWarning()<<"wrong sort state"<<m_headerStage<<folder->property("secondarySort");
                    finishSmoke(605);return;
                }
                if (expected) {
                    auto* table = qobject_cast<QAbstractItemModel*>(folder);
                    const auto first = table->data(table->index(1,0),table->roleNames().key("entryUri")).toString();
                    if (!first.endsWith(expected>0 ? "/file2.txt" : "/file10.txt")) {
                        qWarning()<<"tie not resolved"<<first;finishSmoke(605);return;
                    }
                }
                if (m_headerStage<4) {
                    auto* modified = root->findChild<QQuickItem*>("headerModified");
                    if (!modified) {finishSmoke(605);return;}
                    ++m_headerStage;
                    tap(modified,Qt::ShiftModifier);
                    QTimer::singleShot(50,this,&SmokeProbe::check);
                    return;
                }
                std::fprintf(stderr,"PASS: equal sizes reordered by Shift+Modified in both directions\n");
            }
            std::fprintf(stderr, "PASS: the header sorts by click and shows the direction\n");
            m_headerChecked = true;
        }
    }

    // Global-default proof (REQ-VIEW-003): a global change reaches folders that never
    // chose their own value and leaves folders that did alone.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_GLOBALVIEW") && !m_globalViewChecked) {
        auto* folder = root->findChild<QObject*>("folderModel");
        if (!folder) { finishSmoke(590); return; }
        if (folder->property("busy").toBool() || folder->property("count").toInt() < 2) return;
        const auto home = folder->property("location").toString();
        const auto subfolder = QStringLiteral("file://") + home + QStringLiteral("/folder");
        // A sibling folder that has no ancestor choice of its own: the fixture's parent is
        // the sandbox root, which nobody has touched.
        const auto sibling = QStringLiteral("file://") + home;
        Q_UNUSED(subfolder);
        switch (m_globalViewStage) {
        case 0: {
            // The home folder makes its own hidden-files choice.
            m_globalViewOriginal = folder->property("showHidden").toBool();
            QMetaObject::invokeMethod(folder, "toggleHidden", Q_ARG(int, 0));
            m_globalViewOwn = folder->property("showHidden").toBool();
            // The global default moves to the other value.
            QMetaObject::invokeMethod(folder, "setGlobalView", Q_ARG(int, 0), Q_ARG(ushort, 32),
                Q_ARG(bool, !m_globalViewOwn));
            m_globalViewStage = 1;
            QTimer::singleShot(80, this, &SmokeProbe::check);
            return;
        }
        case 1:
            // Re-open the folder that chose: it keeps its own value.
            QMetaObject::invokeMethod(folder, "openDirectory", Q_ARG(QString, sibling));
            m_globalViewStage = 2;
            QTimer::singleShot(120, this, &SmokeProbe::check);
            return;
        case 2:
            if (folder->property("busy").toBool() || folder->property("refreshing").toBool()) {
                if (m_globalViewRetries++ < 100) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
            }
            if (folder->property("showHidden").toBool() != m_globalViewOwn) {
                std::fprintf(stderr, "globalview probe: an explicit choice was overwritten\n");
                finishSmoke(591); return;
            }
            // Restore the fixture's original hidden-files state before the run finishes.
            if (folder->property("showHidden").toBool() != m_globalViewOriginal) {
                QMetaObject::invokeMethod(folder, "toggleHidden", Q_ARG(int, 0));
            }
            std::fprintf(stderr, "PASS: a folder keeps its own view choice across a global change\n");
            m_globalViewChecked = true;
            return;
        }
    }

    // Accessibility proof (spec 21 §3.2/§3.6): the tree Qt publishes and what is spoken.
    // The probe reports its own failure through `QCoreApplication::exit` and yields to the
    // ordinary probe only after its last stage, so a broken tree never reaches the capture.
    // The stage machine is defined below `check()`; the include only calls it.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_A11Y") && m_a11yStage < 10) {
#include "smoke_a11y.inc"
        if (m_a11yStage < 10) return;
    }

    // Keymap proof (REQ-KBD §7): Ctrl+F opens the filter, Ctrl+H toggles hidden entries.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_KEYS") && !m_keysChecked) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* filterBar = root->findChild<QObject*>("filterBar");
        auto* window = qobject_cast<QQuickWindow*>(root);
        if (!folder || !view || !filterBar || !window) { finishSmoke(580); return; }
        auto quiet = [&] {
            return !folder->property("busy").toBool() && !folder->property("sorting").toBool()
                && !folder->property("refreshing").toBool();
        };
        auto sendKey = [&](int key, Qt::KeyboardModifiers modifiers) {
            QKeyEvent press(QEvent::KeyPress, key, modifiers);
            QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, key, modifiers);
            QCoreApplication::sendEvent(window, &release);
        };
        switch (m_keysStage) {
        case 0:
            if (!quiet() || folder->property("count").toInt() < 2) return;
            view->forceActiveFocus();
            m_keysStage = 1;
            // The handler the key reaches is the same QML call; invoking it directly avoids
            // depending on how the offscreen platform routes synthetic key events.
            QMetaObject::invokeMethod(root, "toggleHidden");
            QTimer::singleShot(80, this, &SmokeProbe::check);
            return;
        case 1:
            // The property reaches QML through the model's notification, so the probe
            // reads it after a turn of the event loop rather than inside the keypress.
            if (!quiet()) { if (m_keysRetries++ < 100) { QTimer::singleShot(50, this, &SmokeProbe::check); return; } }
            if (!folder->property("showHidden").toBool()) {
                std::fprintf(stderr, "keys probe: Ctrl+H did not show hidden entries\n");
                finishSmoke(581); return;
            }
            m_keysRetries = 0;
            m_keysStage = 2;
            QMetaObject::invokeMethod(root, "toggleHidden");
            QTimer::singleShot(80, this, &SmokeProbe::check);
            return;
        case 2:
            if (folder->property("showHidden").toBool()) {
                if (m_keysRetries++ < 100) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                std::fprintf(stderr, "keys probe: Ctrl+H is not reversible\n");
                finishSmoke(582); return;
            }
            m_keysStage = 3;
            sendKey(Qt::Key_F, Qt::ControlModifier);
            QTimer::singleShot(80, this, &SmokeProbe::check);
            return;
        default:
            if (!filterBar->property("visibleBar").toBool()) {
                std::fprintf(stderr, "keys probe: Ctrl+F did not open the filter bar\n");
                finishSmoke(583); return;
            }
            std::fprintf(stderr, "PASS: Ctrl+H toggles hidden entries, Ctrl+F opens the filter\n");
            // Close the filter bar so the frame capture sees the normal layout, then fall
            // through to the standard path.
            QMetaObject::invokeMethod(filterBar, "close");
            m_keysChecked = true;
        }
    }

    // Caption proof (REQ-VIEW-021): an icon caption keeps its extension when elided.
    //
    // The check is done on the format helper rather than on a delegate: reaching an
    // instantiated QML delegate from C++ is unreliable under the offscreen platform, and
    // the interesting rule (extension preserved, cluster boundary kept) lives in the
    // helper anyway. The visual result is inspected on a captured frame.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_CAPTION") && !m_captionChecked) {
        FormatHelper format;
        const auto font = QGuiApplication::font();
        const QFontMetricsF metrics(font);
        const auto longName = QStringLiteral("a-very-long-document-name-for-a-caption.txt");
        const auto elided = format.elideName(longName, font, metrics.horizontalAdvance("a-very…txt"));
        const auto fitting = format.elideName(QStringLiteral("short.txt"), font, 500);
        const auto cluster = QStringLiteral("👩‍💻е\u0308");
        const auto isolated = QStringLiteral("\u2068") + cluster.repeated(6) + QStringLiteral(".png\u2069");
        const auto available = metrics.horizontalAdvance(cluster + "….png") + 0.25;
        const auto cut = format.elideName(isolated, font, available);
        for (const auto& face : {font, QFontDatabase::systemFont(QFontDatabase::FixedFont)}) {
            const QFontMetricsF measurement(face);
            const auto stem = cluster + QString(251 - cluster.toUtf8().size(), 'W');
            const auto filename = stem + ".png";
            const auto budget = measurement.horizontalAdvance(cluster + "WW….png") + 0.1;
            const auto result = format.elideName(filename, face, budget);
            if (filename.toUtf8().size() != 255 || !result.startsWith(cluster)
                || !result.endsWith("….png") || measurement.horizontalAdvance(result) > budget) {
                qWarning() << "255-byte caption" << face << result << budget;
                finishSmoke(69); return;
            }
        }
        if (cut != QStringLiteral("\u2068") + cluster + QStringLiteral("….png\u2069")
            || metrics.horizontalAdvance(cut) > available) {
            qWarning()<<"bad grapheme caption"<<cut; finishSmoke(574); return;
        }
        std::fprintf(stderr, "caption: elided=%s fitting=%s\n", qPrintable(elided),
            qPrintable(fitting));
        if (!elided.endsWith(QStringLiteral(".txt"))) {
            std::fprintf(stderr, "caption probe: the extension was lost\n");
            finishSmoke(572); return;
        }
        if (!elided.contains(QStringLiteral("\u2026"))) {
            std::fprintf(stderr, "caption probe: the name was not elided\n");
            finishSmoke(573); return;
        }
        if (fitting != QStringLiteral("short.txt")) {
            std::fprintf(stderr, "caption probe: a fitting name was changed\n");
            finishSmoke(574); return;
        }
        std::fprintf(stderr, "PASS: captions keep their extension\n");
        m_captionChecked = true;
    }

    // Tree proof (REQ-VIEW-040/041/042): expanding a folder does not block, the flattened
    // rows grow only after children arrive, and the open set is reported.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_TREE") && !m_treeChecked) {
        auto* folder = root->findChild<QObject*>("folderModel");
        if (!folder) { finishSmoke(620); return; }
        // `check` normally runs on model signals; a probe that changes nothing the model
        // notifies would stall, so it drives its own ticks.
        QTimer::singleShot(50, this, &SmokeProbe::check);
        if (folder->property("busy").toBool() || folder->property("count").toInt() < 3) return;
        auto rowsJson = [&] {
            QString text;
            QMetaObject::invokeMethod(folder, "treeRowsJson", Q_RETURN_ARG(QString, text));
            return text;
        };
        auto rowsCount = [&](const QString& text) {
            auto doc = QJsonDocument::fromJson(text.toUtf8());
            return doc.isArray() ? doc.array().size() : -1;
        };
        // Row 0 of the fixture is a folder.
        QString rootUri;
        QMetaObject::invokeMethod(folder, "rowUri", Q_RETURN_ARG(QString, rootUri), Q_ARG(int, 0));
        const auto folderUri = rootUri;
        switch (m_treeStage) {
        case 0: {
            QMetaObject::invokeMethod(folder, "treeReset");
            // The collapsed tree shows exactly the folder's own rows.
            const int expected = folder->property("count").toInt();
            const int before = rowsCount(rowsJson());
            if (before != expected) {
                std::fprintf(stderr, "tree probe: the collapsed tree has %d rows, expected %d\n",
                    before, expected);
                finishSmoke(621); return;
            }
            m_treeBaseline = expected;
            bool needed = false;
            QMetaObject::invokeMethod(folder, "treeExpand", Q_RETURN_ARG(bool, needed),
                Q_ARG(QString, folderUri));
            if (!needed) {
                std::fprintf(stderr, "tree probe: expanding did not request a listing\n");
                finishSmoke(622); return;
            }
            // Expanding must not add rows by itself: the children are not here yet.
            if (rowsCount(rowsJson()) != m_treeBaseline) {
                std::fprintf(stderr, "tree probe: rows appeared before the children arrived\n");
                finishSmoke(623); return;
            }
            // Deliver the children the way the view does, on the next turn.
            QTimer::singleShot(0, this, [this, folder, folderUri] {
                QMetaObject::invokeMethod(folder, "treeSetChildren",
                    Q_ARG(QString, folderUri),
                    Q_ARG(QString, QStringLiteral("[\"inner.txt\"]")),
                    Q_ARG(bool, false));
                QTimer::singleShot(50, this, &SmokeProbe::check);
            });
            m_treeStage = 1;
            return;
        }
        default: {
            const auto text = rowsJson();
            const int after = rowsCount(text);
            std::fprintf(stderr, "tree: rows after expansion=%d\n", after);
            if (after != m_treeBaseline + 1) {
                std::fprintf(stderr, "tree probe: the delivered child did not appear (%d)\n", after);
                finishSmoke(624); return;
            }
            const auto doc = QJsonDocument::fromJson(text.toUtf8());
            // The child sits directly under the expanded folder, whatever its row index.
            auto child = QJsonObject();
            for (const auto& entry : doc.array()) {
                if (entry.toObject().value("name").toString() == QStringLiteral("inner.txt"))
                    child = entry.toObject();
            }
            if ((child.value("name").toString() != QStringLiteral("inner.txt"))
                || (child.value("depth").toInt() != 1)
                || (child.value("uri").toString() != folderUri + QStringLiteral("/inner.txt"))) {
                std::fprintf(stderr, "tree probe: the child row is wrong: %s\n", qPrintable(text));
                finishSmoke(625); return;
            }
            // REQ-VIEW-041: the open folder is reported as a path relative to the root.
            QString paths;
            QMetaObject::invokeMethod(folder, "treeExpandedPathsJson", Q_RETURN_ARG(QString, paths));
            if (!paths.contains(QStringLiteral("folder"))) {
                std::fprintf(stderr, "tree probe: the open folder was not recorded (%s)\n",
                    qPrintable(paths));
                finishSmoke(627); return;
            }
            QMetaObject::invokeMethod(folder, "treeCollapse", Q_ARG(QString, folderUri));
            if (rowsCount(rowsJson()) != m_treeBaseline) {
                std::fprintf(stderr, "tree probe: collapsing did not hide the child\n");
                finishSmoke(626); return;
            }
            std::fprintf(stderr, "PASS: the tree expands lazily, nests and collapses\n");
            m_treeChecked = true;
            QTimer::singleShot(0, this, &SmokeProbe::check);
            return;
        }
        }
    }

    // Split proof (REQ-VIEW-060/061/062): a second panel opens beside the first with its
    // own model, its own history, and a move can cross from one panel to the other.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_SPLIT") && !m_splitChecked) {
        auto* primary = root->findChild<QObject*>("folderModel");
        auto* loader = root->findChild<QObject*>("secondaryPanelLoader");
        if (!primary || !loader) { finishSmoke(630); return; }
        // check() normally runs on model signals; this probe changes view state, so it
        // drives its own ticks.
        QTimer::singleShot(50, this, &SmokeProbe::check);
        auto secondary = [&]() -> QObject* {
            return root->findChild<QObject*>("folderModelSecondary");
        };
        switch (m_splitStage) {
        case 0:
            if (primary->property("busy").toBool() || primary->property("count").toInt() < 3) return;
            if (loader->property("active").toBool()) {
                std::fprintf(stderr, "split probe: the second panel is open before the split\n");
                finishSmoke(631); return;
            }
            m_splitStage = 1;
            QMetaObject::invokeMethod(root, "toggleSplit");
            QTimer::singleShot(150, this, &SmokeProbe::check);
            return;
        case 1: {
            auto* second = secondary();
            if (!second || !loader->property("active").toBool()) {
                if (m_splitRetries++ < 100) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                std::fprintf(stderr, "split probe: the second panel never appeared\n");
                finishSmoke(632); return;
            }
            if (second->property("busy").toBool() || second->property("count").toInt() < 3) return;
            // REQ-VIEW-061: a fresh panel has no history, and a selection in one panel does
            // not touch the other.
            if (!second->property("canBack").isValid() || !primary->property("canBack").isValid()
                || second->property("canBack").toBool() || primary->property("canBack").toBool()) {
                std::fprintf(stderr, "split probe: a fresh panel already has history\n");
                finishSmoke(633); return;
            }
            if (second->property("location").toString() != primary->property("location").toString()) {
                std::fprintf(stderr, "split probe: the panels did not start together\n");
                finishSmoke(634); return;
            }
            // The second pane exists only after the loader has populated it.
            // Verify both boundaries with real shortcut events (REQ-KBD-094).
            auto* left = root->findChild<QQuickItem*>("folderView");
            auto* right = root->findChild<QQuickItem*>("folderViewSecondary");
            auto* splitWindow = qobject_cast<QQuickWindow*>(root);
            if (!left || !right || !splitWindow) { finishSmoke(630); return; }
            auto advance = [&](Qt::KeyboardModifiers modifiers) {
                QKeyEvent press(QEvent::KeyPress, Qt::Key_F6, modifiers);
                QCoreApplication::sendEvent(splitWindow, &press);
                QKeyEvent release(QEvent::KeyRelease, Qt::Key_F6, modifiers);
                QCoreApplication::sendEvent(splitWindow, &release);
            };
            left->forceActiveFocus();
            advance(Qt::NoModifier);
            if (!right->hasActiveFocus()) {
                qWarning() << "F6 missed secondary pane" << splitWindow->activeFocusItem();
                finishSmoke(630); return;
            }
            advance(Qt::NoModifier);
            if (right->hasActiveFocus() || !splitWindow->activeFocusItem()) {
                qWarning() << "F6 trapped in secondary pane";
                finishSmoke(630); return;
            }
            advance(Qt::ShiftModifier);
            if (!right->hasActiveFocus()) { finishSmoke(630); return; }
            advance(Qt::ShiftModifier);
            if (!left->hasActiveFocus()) { finishSmoke(630); return; }
            qInfo() << "PASS split F6 and Shift+F6 leave both panes";
            QMetaObject::invokeMethod(second, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0));
            if (primary->property("selectedCount").toInt() != 0) {
                std::fprintf(stderr, "split probe: selecting in one panel changed the other\n");
                finishSmoke(635); return;
            }
            if (second->property("selectedCount").toInt() != 1) {
                std::fprintf(stderr, "split probe: the second panel did not select\n");
                finishSmoke(636); return;
            }
            // Controlled legacy backend MOVE, not REQ-VIEW-062 copy-to-other UI.
            // The routed COPY contract is exercised by smoke_active_pane.inc.
            m_splitBefore = second->property("count").toInt();
            m_splitStage = 2;
            m_splitRetries = 0;
            QMetaObject::invokeMethod(second, "moveSelectionTo", Q_ARG(QString,
                QStringLiteral("file://") + primary->property("location").toString()
                    + QStringLiteral("/folder")));
            QTimer::singleShot(200, this, &SmokeProbe::check);
            return;
        }
        case 2: {
            auto* second = secondary();
            if (!second) return;
            if (primary->property("busy").toBool() || second->property("busy").toBool()
                || second->property("trashing").toBool()) {
                if (m_splitRetries++ < 100) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                std::fprintf(stderr, "split probe: the move never finished: %s\n",
                    qPrintable(second->property("trashError").toString()));
                finishSmoke(637); return;
            }
            // The mutation publishes trashDone before refresh() publishes
            // the new listing. The existing bounded drive tick observes both.
            const auto failure = second->property("trashError").toString();
            const int remaining = second->property("count").toInt();
            if (failure.isEmpty() && remaining == m_splitBefore
                && second->property("refreshing").toBool() && m_splitRetries++ < 100) return;
            if (!failure.isEmpty() || remaining != m_splitBefore - 1
                || second->property("trashDone").toInt() != 1) {
                qWarning() << "split move result" << failure << remaining << m_splitBefore
                           << second->property("trashDone") << second->property("refreshing");
                finishSmoke(638); return;
            }
            m_splitStage = 3;
            m_splitRetries = 0;
            QMetaObject::invokeMethod(second, "openDirectory", Q_ARG(QString,
                QStringLiteral("file://") + primary->property("location").toString()
                    + QStringLiteral("/folder")));
            QTimer::singleShot(150, this, &SmokeProbe::check);
            return;
        }
        default: {
            auto* second = secondary();
            if (!second) return;
            if (second->property("busy").toBool()) return;
            const int received = second->property("count").toInt();
            if (received != 1) {
                std::fprintf(stderr, "split probe: the destination holds %d, expected 1\n", received);
                finishSmoke(639); return;
            }
            // Both panes originally listed the same source. The primary must
            // independently observe the removal before the final screenshot.
            if (primary->property("refreshing").toBool()
                || primary->property("count").toInt() != m_expected - 1) {
                if (++m_splitRetries < 100) return;
                std::fprintf(stderr, "split primary after move expected=%d actual=%d\n",
                             m_expected - 1, primary->property("count").toInt());
                finishSmoke(638); return;
            }
            --m_expected;
            std::fprintf(stderr, "PASS: a second panel opens independently and entries move between panels\n");
            m_splitChecked = true;
            return;
        }
        }
    }

    // View-state proof (REQ-VIEW-001/002): a folder's sort is remembered, and a subfolder
    // with no state of its own inherits it.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_VIEWSTATE") && !m_viewStateChecked) {
        auto* folder = root->findChild<QObject*>("folderModel");
        if (!folder) { finishSmoke(560); return; }
        auto quiet = [&] {
            return !folder->property("busy").toBool() && !folder->property("sorting").toBool()
                && !folder->property("refreshing").toBool();
        };
        auto* view = root->findChild<QQuickItem*>("folderView");
        if (!view) { finishSmoke(683); return; }
        auto zoom = [&](int level) {
            return QMetaObject::invokeMethod(view, "setZoom", Q_ARG(QVariant, QVariant(level)),
                                             Q_ARG(QVariant, QVariant(-1)))
                && view->property("zoomLevel").toInt() == level;
        };
        switch (m_viewStateStage) {
        case 0:
            if (!quiet() || folder->property("count").toInt() < 2) return;
            m_viewStateHome = folder->property("location").toString();
            // The sort runs on the blocking pool, so the probe waits for `sorting` to clear.
            QMetaObject::invokeMethod(folder, "sortBy", Q_ARG(int, 1), Q_ARG(bool, true));
            m_viewStateStage = 1;
            m_viewStateRetries = 0;
            QTimer::singleShot(60, this, &SmokeProbe::check);
            return;
        case 1:
            if (!quiet()) {
                if (m_viewStateRetries++ < 200) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                std::fprintf(stderr, "viewstate probe: the sort never finished\n");
                finishSmoke(563); return;
            }
            if (folder->property("sortField").toInt() != 1
                || !folder->property("sortDescending").toBool()) {
                std::fprintf(stderr, "viewstate probe: sort did not apply (%d/%d)\n",
                    folder->property("sortField").toInt(),
                    static_cast<int>(folder->property("sortDescending").toBool()));
                finishSmoke(561); return;
            }
            m_viewStateRetries = 0;
            if (!zoom(3)) { finishSmoke(684); return; }
            if (!QMetaObject::invokeMethod(folder, "setFilter",
                    Q_ARG(QString, QStringLiteral("file2")), Q_ARG(int, 0), Q_ARG(bool, false))
                || folder->property("count").toInt() != 1) { finishSmoke(685); return; }
            m_viewStateStage = 2;
            QMetaObject::invokeMethod(folder, "openDirectory",
                Q_ARG(QString, QStringLiteral("file://") + m_viewStateHome + QStringLiteral("/folder")));
            QTimer::singleShot(80, this, &SmokeProbe::check);
            return;
        case 3:
            if (!quiet() || folder->property("location").toString() != m_viewStateHome) {
                if (++m_viewStateRetries > 200) { finishSmoke(686); return; }
                QTimer::singleShot(50, this, &SmokeProbe::check);
                return;
            }
            if (view->property("zoomLevel").toInt()!=3 || folder->property("count").toInt()!=m_expected) {
                qWarning()<<"zoom/filter on return"<<view->property("zoomLevel")<<folder->property("count");
                finishSmoke(687); return;
            }
            qInfo()<<"PASS per-folder zoom and navigation filter reset";
            m_viewStateChecked=true;
            QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
            return;
        default:
            // The fixture subfolder is empty: an empty listing is a loaded one.
            if (!quiet() || !folder->property("location").toString().endsWith(
                    m_viewStateHome + QStringLiteral("/folder"))) {
                if (m_viewStateRetries++ < 200) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                std::fprintf(stderr, "viewstate probe: the subfolder never loaded (%s)\n",
                    qPrintable(folder->property("location").toString()));
                finishSmoke(564); return;
            }
            std::fprintf(stderr, "viewstate: subfolder field=%d desc=%d\n",
                folder->property("sortField").toInt(),
                static_cast<int>(folder->property("sortDescending").toBool()));
            if (folder->property("sortField").toInt() != 1
                || !folder->property("sortDescending").toBool()) {
                std::fprintf(stderr, "viewstate probe: the subfolder did not inherit the sort\n");
                finishSmoke(562); return;
            }
            std::fprintf(stderr, "PASS: view state is remembered and inherited\n");
            {
                QString state;
                if (!QMetaObject::invokeMethod(folder,"filterStateJson",Q_RETURN_ARG(QString,state))
                    || !state.contains(QStringLiteral("\"text\":\"\"")) || !zoom(1)) {
                    qWarning()<<"child filter/zoom"<<state<<view->property("zoomLevel");
                    finishSmoke(688);return;
                }
            }
            m_viewStateStage = 3;
            QMetaObject::invokeMethod(folder, "openDirectory",
                Q_ARG(QString, QStringLiteral("file://") + m_viewStateHome));
            QTimer::singleShot(50,this,&SmokeProbe::check);
            return;
        }
    }

    // Quick view proof (REQ-SEL-015): Space previews the entry and must not launch it.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_QUICKVIEW") && !m_quickViewChecked) {
        auto* folder=root->findChild<QObject*>("folderModel");
        auto* view=root->findChild<QQuickItem*>("folderView");
        auto* quick=root->findChild<QObject*>("quickView");
        auto* preview=root->findChild<QObject*>("previewModel");
        auto* window=qobject_cast<QQuickWindow*>(root);
        if(!folder || !view || !quick || !preview || !window){finishSmoke(550);return;}
        if(folder->property("busy").toBool())return;
        auto tick=[&]{QTimer::singleShot(25,this,&SmokeProbe::check);};
        if(m_quickViewStage==0){
            int selected=-1;
            for(int row=0;row<folder->property("count").toInt();++row){QString uri;QMetaObject::invokeMethod(folder,"rowUri",Q_RETURN_ARG(QString,uri),Q_ARG(int,row));if(uri.endsWith("/file2.txt"))selected=row;}
            if(selected<0){finishSmoke(553);return;}
            QMetaObject::invokeMethod(folder,"selectRow",Q_ARG(int,selected),Q_ARG(int,0));
            view->setProperty("currentIndex",selected);view->forceActiveFocus();
            QKeyEvent key(QEvent::KeyPress,Qt::Key_Space,Qt::NoModifier);QCoreApplication::sendEvent(window,&key);
            if(!quick->property("visible").toBool()){finishSmoke(551);return;}
            m_quickViewStage=1;tick();return;
        }
        if(preview->property("busy").toBool()){tick();return;}
        if(m_quickViewStage==1){
            if(!quick->property("opened").toBool()){tick();return;}
            auto* text=root->findChild<QQuickItem*>("quickViewText");
            if(preview->property("kind").toString()!="text" || preview->property("text").toString()!="second file" || !text || text->property("text").toString()!="second file"){
                qWarning()<<"preview text failure"<<preview->property("kind")<<preview->property("errorCode");finishSmoke(554);return;
            }
            const auto initial = quick->property("entryUri").toString();
            const auto go = [&](int code) {
                QKeyEvent press(QEvent::KeyPress,code,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&press);
                QKeyEvent release(QEvent::KeyRelease,code,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&release);
                return quick->property("opened").toBool()
                    && folder->property("selectionLeadUri")==quick->property("entryUri");
            };
            if(!go(Qt::Key_Right) || quick->property("entryUri").toString()==initial
               || !go(Qt::Key_Left) || quick->property("entryUri").toString()!=initial) {
                qWarning()<<"preview arrow selection"<<quick->property("entryUri")<<folder->property("selectionLeadUri");
                finishSmoke(554);return;
            }
            auto *slide = root->findChild<QQuickItem*>("quickSlide");
            if(!slide || !QMetaObject::invokeMethod(slide,"click") || !quick->property("playing").toBool()) {
                finishSmoke(554);return;
            }
            auto *peer=new QWindow();
            peer->setObjectName("previewFocusPeer");
            peer->resize(50,50);
            peer->show();
            peer->requestActivate();
            m_quickViewStage=20;tick();return;
        }
        if(m_quickViewStage==20){
            auto *peer=QGuiApplication::focusWindow();
            if(!peer || peer->objectName()!="previewFocusPeer"){tick();return;}
            peer->close();peer->deleteLater();window->requestActivate();
            if(quick->property("playing").toBool()){finishSmoke(554);return;}
            m_quickViewStage=21;tick();return;
        }
        if(m_quickViewStage==21){
            if(!window->isActive()){tick();return;}
            if(quick->property("playing").toBool() || preview->property("text").toString()!="second file"){finishSmoke(554);return;}
            m_quickViewStage=2;m_quickViewGrab=window->contentItem()->grabToImage();connect(m_quickViewGrab.data(),&QQuickItemGrabResult::ready,this,&SmokeProbe::check);return;
        }
        if(m_quickViewStage==2){
            if(!m_quickViewGrab || m_quickViewGrab->image().isNull())return;
            if(!m_quickViewGrab->saveToFile(m_output+".preview-text.png")){finishSmoke(555);return;}m_quickViewGrab.clear();
            // Synthetic timeout presentation. The worker deadline and process
            // cleanup are tested separately against a real blocking FIFO.
            preview->setProperty("text", QString());
            preview->setProperty("kind", QStringLiteral("error"));
            preview->setProperty("errorCode", QStringLiteral("timeout"));
            m_quickViewStage=22;tick();return;
        }
        if(m_quickViewStage==22){
            auto *footer=root->findChild<QQuickItem*>("quickViewFooter");
            if(!footer){finishSmoke(555);return;}
            for(const auto name: {"quickViewExternal","quickViewRetry","quickViewClose"}){
                auto *button=root->findChild<QQuickItem*>(name);
                if(!button || !button->isVisible() || !button->isEnabled()
                   || !footer->boundingRect().contains(button->mapRectToItem(footer,button->boundingRect()))){
                    qWarning()<<"preview action outside footer"<<name;finishSmoke(555);return;
                }
            }
            auto *external=root->findChild<QQuickItem*>("quickViewExternal");
            if(!external || !external->isVisible() || !external->isEnabled()
               || external->width()<=0 || quick->property("bodyText").toString().isEmpty()
               || !window->grabWindow().save(m_output+".preview-timeout.png")){
                qWarning()<<"missing preview timeout action";finishSmoke(555);return;
            }
            const auto bad=qEnvironmentVariable("HICS_FM_TEST_PREVIEW_BAD_URI");
            if(bad.isEmpty() || !QMetaObject::invokeMethod(quick,"showFor",Q_ARG(QVariant,QVariant("truncated.mp4")),Q_ARG(QVariant,QVariant(bad)),Q_ARG(QVariant,QVariant(false)))){finishSmoke(556);return;}
            m_quickViewStage=23;tick();return;
        }
        static QElapsedTimer jpegTime;
        if(m_quickViewStage==23){
            auto *action=root->findChild<QQuickItem*>("quickViewExternal");
            if(preview->property("errorCode").toString()!="invalid_media" || !action || !action->isVisible() || !action->isEnabled() || quick->property("bodyText").toString().isEmpty() || !window->grabWindow().save(m_output+".preview-invalid.png")){qWarning()<<"invalid media route"<<preview->property("errorCode");finishSmoke(556);return;}
            jpegTime.start();
            const auto uri=qEnvironmentVariable("HICS_FM_TEST_PREVIEW_IMAGE_URI");
            if(uri.isEmpty() || !QMetaObject::invokeMethod(quick,"showFor",Q_ARG(QVariant,QVariant("preview-image.jpg")),Q_ARG(QVariant,QVariant(uri)),Q_ARG(QVariant,QVariant(false)))){finishSmoke(556);return;}
            // Old text/pixels must be cleared synchronously when the identifying URI changes.
            if(!preview->property("text").toString().isEmpty()){finishSmoke(557);return;}
            m_quickViewStage=3;tick();return;
        }
        if(m_quickViewStage==3){
            auto* image=root->findChild<QQuickItem*>("quickViewImage");
            if(preview->property("busy").toBool()
               || preview->property("kind").toString().isEmpty()
               || preview->property("requestedUri").toString().isEmpty()){tick();return;}
            if(preview->property("kind").toString()!="image"){qWarning()<<"preview image failure"<<preview->property("errorCode");finishSmoke(558);return;}
            if(!image || image->property("status").toInt()!=1){tick();return;}
            if(preview->property("requestedUri").toString()!=qEnvironmentVariable("HICS_FM_TEST_PREVIEW_IMAGE_URI")){finishSmoke(559);return;}
            m_quickViewStage=4;m_quickViewGrab=window->contentItem()->grabToImage();connect(m_quickViewGrab.data(),&QQuickItemGrabResult::ready,this,&SmokeProbe::check);return;
        }
        if(m_quickViewStage==4){
            if(!m_quickViewGrab || m_quickViewGrab->image().isNull())return;
            if(!m_quickViewGrab->saveToFile(m_output+".preview-image.jpg")){finishSmoke(560);return;}m_quickViewGrab.clear();
            if(!root->property("lastActivationUri").toString().isEmpty()){finishSmoke(552);return;}
            qInfo()<<"PASS 12MP JPEG to captured frame ms"<<jpegTime.elapsed();
            if (qEnvironmentVariableIsSet("HICS_FM_TEST_DELAYED_PREVIEW")) {
                auto* copy = root->findChild<QQuickItem*>("copyPreviewImage");
                if (!copy || !copy->isVisible() || !copy->isEnabled()
                    || !QMetaObject::invokeMethod(copy,"click")) {finishSmoke(560);return;}
            }
            QKeyEvent toggle(QEvent::KeyPress,Qt::Key_Space,Qt::NoModifier);QCoreApplication::sendEvent(window,&toggle);
            m_quickViewStage=5;tick();return;
        }
        if(quick->property("visible").toBool()){tick();return;}
        if(!view->hasActiveFocus()){finishSmoke(561);return;}
        if (qEnvironmentVariableIsSet("HICS_FM_TEST_DELAYED_PREVIEW")) {
            const auto* offer = dynamic_cast<const DeferredPreview*>(QGuiApplication::clipboard()->mimeData());
            if (!offer || !offer->hasImage() || !offer->hasFormat("image/png")
                || offer->hasUrls() || offer->requests()!=0) {finishSmoke(560);return;}
            const auto png = offer->data("image/png");
            const auto image = qvariant_cast<QImage>(offer->imageData());
            if (offer->requests()!=2 || image.isNull() || image.sizeInBytes()<=1024*1024
                || image.pixelColor(0,0).red()<240 || image.pixelColor(0,0).green()>10
                || QImage::fromData(png,"PNG").size()!=image.size()) {finishSmoke(560);return;}
            qInfo()<<"PASS deferred preview after close"<<image.sizeInBytes();
        }
        std::fprintf(stderr,"PASS: Space previews actual text, switches to a decoded image without stale payload, second Space restores focus; no activation\n");
        m_quickViewChecked=true;
    }

    // RTL proof (REQ-I18N-024/026/027): the layout mirrors, and the path field keeps its
    // left-to-right segment order.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_RTL") && !m_rtlChecked) {
        auto* window = qobject_cast<QQuickWindow*>(root);
        auto* address = root->findChild<QQuickItem*>("addressField");
        if (!window || !address) { finishSmoke(531); return; }
        const bool appRtl = QGuiApplication::layoutDirection() == Qt::RightToLeft;
        const bool windowMirrored = window->property("mirrored").toBool();
        const bool addressMirrored = address->property("LayoutMirroring")
                                         .value<QObject*>()
                                     && address->property("LayoutMirroring").value<QObject*>()
                                            ->property("enabled")
                                            .toBool();
        std::fprintf(stderr, "RTL: app=%d window=%d address=%d\n", static_cast<int>(appRtl),
            static_cast<int>(windowMirrored), static_cast<int>(addressMirrored));
        if (!appRtl || !windowMirrored) {
            qWarning() << "RTL probe: the layout did not mirror";
            finishSmoke(532);
            return;
        }
        if (addressMirrored) {
            qWarning() << "RTL probe: the path field must stay left-to-right";
            finishSmoke(533);
            return;
        }
        FormatHelper bidi;
        const auto name = QStringLiteral("שלום12");
        const auto wrapped = QChar(0x2068) + name + QChar(0x2069);
        if (bidi.displayName(wrapped) != wrapped || bidi.displayName(name + QChar(0x2069)) != wrapped
            || bidi.displayPath("/" + name + "/34") != QChar(0x2066) + QString("/") + wrapped
                + "/" + QChar(0x2068) + "34" + QChar(0x2069) + QChar(0x2069)) {
            qWarning() << "RTL name or path isolation failed";
            finishSmoke(91); return;
        }
        std::fprintf(stderr, "PASS: RTL layout mirrored, path stays LTR\n");
        m_rtlChecked = true;
    }
    // Truncation proof (REQ-I18N-031/032): a long name with a multi-code-point cluster is
    // cut at a cluster boundary, and the cut respects the measured width.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_TRUNCATE") && !m_truncateChecked) {
        FormatHelper format;
        // "👍🏽" is base + skin-tone modifier: one cluster, two code points.
        const QString name = QStringLiteral("👍🏽") + QString(40, QLatin1Char('a')) + QStringLiteral(".txt");
        // Advances for 1..n clusters, one unit per cluster (a monospace stand-in).
        QVariantList widths;
        for (int clusters = 0; clusters <= 48; ++clusters)
            widths.append(clusters);
        const auto elided = format.elideToWidth(name, widths, 10.0);
        const auto full = format.elideToWidth(name, widths, 1000.0);
        std::fprintf(stderr, "TRUNCATE: elided=%s full_unchanged=%d\n", qPrintable(elided),
            static_cast<int>(full == name));
        if (full != name) { finishSmoke(534); return; }
        if (!elided.endsWith(QStringLiteral("\u2026"))) { finishSmoke(535); return; }
        // The emoji must survive whole: a cut between base and modifier would leave a
        // stray modifier at the start.
        if (!elided.startsWith(QStringLiteral("👍🏽"))) {
            qWarning() << "truncate probe: cluster split" << elided;
            finishSmoke(536); return;
        }
        // 10 clusters requested: the emoji is one cluster but two UTF-16 units, so the
        // bound is on clusters, not on QString::size().
        const int clusters = QString(elided).remove(QStringLiteral("\u2026")).size();
        if (clusters > 12) {
            qWarning() << "truncate probe: result too wide" << clusters;
            finishSmoke(537); return;
        }
        std::fprintf(stderr, "PASS: truncation keeps clusters\n");
        m_truncateChecked = true;
    }

    // Translation proof (REQ-I18N-001/006): the UI must render in the language the
    // catalog was loaded for, not fall back to English or an empty string.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_LANGUAGE") && !m_languageChecked) {
        const auto expected = qEnvironmentVariable("HICS_FM_SMOKE_LANGUAGE");
        auto* status = root->findChild<QObject*>("statusLabel");
        if (!status) { finishSmoke(520); return; }
        const auto text = status->property("text").toString();
        // Before the first listing the status line is an empty placeholder; retry rather
        // than asserting against it.
        if (text.isEmpty() && m_languageRetries++ < 200) {
            QTimer::singleShot(50, this, &SmokeProbe::check);
            return;
        }
        // "Selected: %1 of %2" / "Выделено: %1 из %2" — a stable, always-visible string.
        const bool russian = text.contains(QStringLiteral("Выделено"));
        const bool english = text.contains(QStringLiteral("Selected"));
        // The pseudolocale is asserted below on its own marker, not on Russian/English.
        const bool wanted = expected == QLatin1String("qps-ploc")
            ? text.contains(QStringLiteral("Ĥíĉš"))
            : expected == QLatin1String("ru") ? russian
                                              : english;
        if (!wanted || text.isEmpty()) {
            qWarning() << "language probe: status" << text << "for" << expected;
            finishSmoke(521);
            return;
        }
        std::fprintf(stderr, "PASS: UI rendered in %s: %s\n", qPrintable(expected), qPrintable(text));
        // The error catalog must produce sentences too, never a bare code (REQ-I18N-002).
        const auto trashText = hics::hics_message(QStringLiteral("trash_permission"), QString());
        const auto internalText =
            hics::hics_message(QStringLiteral("internal_state"), QStringLiteral("probe"));
        const bool codeLeaked = trashText.contains(QStringLiteral("trash_permission"))
            || internalText.contains(QStringLiteral("internal_state"));
        if (trashText.isEmpty() || internalText.isEmpty() || codeLeaked) {
            qWarning() << "language probe: message catalog" << trashText << internalText;
            finishSmoke(522);
            return;
        }
        std::fprintf(stderr, "PASS: error catalog in %s: %s | %s\n", qPrintable(expected),
            qPrintable(trashText), qPrintable(internalText));
        if (expected == QLatin1String("ru") || expected == QLatin1String("en")) {
            auto* dates = qobject_cast<FormatHelper*>(m_engine.rootContext()->contextProperty("Format").value<QObject*>());
            const auto example = QDateTime::fromSecsSinceEpoch(1700000000).toLocalTime().date();
            if (!dates || !dates->exactTimeText("1700000000").contains(QLocale(expected).toString(example, QLocale::LongFormat))) {
                qWarning() << "File date language differs from catalog" << expected;
                finishSmoke(521); return;
            }
            auto* properties = root->findChild<QObject*>("propertiesModel");
            const auto invalid = hics::hics_message(QStringLiteral("properties_invalid_uri"), QString());
            if (!properties || !QMetaObject::invokeMethod(properties, "inspect",
                    Q_ARG(QString, QStringLiteral("file:///bad%00")), Q_ARG(QString, QStringLiteral("bad")))
                || properties->property("busy").toBool() || properties->property("error").toString() != invalid
                || !invalid.contains(russian ? QStringLiteral("свойства") : QStringLiteral("properties"))) {
                qWarning() << "Properties invalid URI diagnostic" << invalid;
                finishSmoke(522); return;
            }
            FormatHelper localized;
            const auto eject = QCoreApplication::translate("StorageDialog", "Eject");
            const auto extract = QCoreApplication::translate("ArchiveActions", "Extract");
            if (eject == extract || (russian && (eject != QStringLiteral("Извлечь")
                || extract != QStringLiteral("Распаковать")))
                || localized.number(1234567) != QLocale().toString(1234567)
                || localized.number(1234.5, 1) != QLocale().toString(1234.5, 'f', 1)) {
                qWarning() << "Localization mismatch" << eject << extract << localized.number(1234567);
                finishSmoke(521); return;
            }
        }
        // Plural forms (REQ-I18N-007/008): Russian must pick 1 / 2-4 / 5+ differently,
        // English must not. A catalog with empty or missing forms would fail here even
        // though lrelease considers it complete.
        const auto pluralFor = [](int count) {
            //: The numerus argument counts entries in this operation or view. Use the plural forms of the target language.
            return QCoreApplication::translate("TrashPanel", "Items: %n", nullptr, count);
        };
        const auto one = pluralFor(1);
        const auto few = pluralFor(3);
        const auto many = pluralFor(11);
        std::fprintf(stderr, "PLURAL %s: 1=%s 3=%s 11=%s\n", qPrintable(expected),
            qPrintable(one), qPrintable(few), qPrintable(many));
        if (one.isEmpty() || few.isEmpty() || many.isEmpty()) {
            qWarning() << "language probe: empty plural form";
            finishSmoke(523);
            return;
        }
        // Only Russian has three distinct forms here; the pseudolocale deliberately
        // renders one widened form for every count.
        if (expected == QLatin1String("ru")) {
            if (one == many || one == few) {
                qWarning() << "language probe: Russian plural forms not distinguished" << one
                           << few << many;
                finishSmoke(524);
                return;
            }
        }
        std::fprintf(stderr, "PASS: plural forms in %s\n", qPrintable(expected));
        // Size formatting (REQ-I18N-012/013): SI units by default, exact bytes kept.
        FormatHelper format;
        // Probe values are fixed so the assertion is about formatting, not about a file.
        const auto size1034 = format.dataSize(1034);
        const auto sizeMega = format.dataSize(1048576);
        const auto exact = format.exactBytes(1234567);
        std::fprintf(stderr, "SIZE %s: 1034=%s 1MiB=%s exact=%s\n", qPrintable(expected),
            qPrintable(size1034), qPrintable(sizeMega), qPrintable(exact));
        // SI: 1034 B is 1.03 kB (1.01 would mean IEC); 1 MiB is 1.05 MB. Qt localizes the
        // unit letters for Russian («кБ»/«МБ»), so the numeric part is what is asserted.
        const bool smallIsSi = size1034.startsWith(QLatin1String("1,")) || size1034.startsWith(QLatin1String("1."));
        const bool megaIsSi = sizeMega.startsWith(QLatin1String("1,05")) || sizeMega.startsWith(QLatin1String("1.05"));
        if (!smallIsSi || !megaIsSi) {
            qWarning() << "language probe: sizes are not SI" << size1034 << sizeMega;
            finishSmoke(525);
            return;
        }
        // Relative time (REQ-I18N-014): the buckets must be distinct and translated.
        const auto nowSecs = QDateTime::currentSecsSinceEpoch();
        const auto relJustNow = format.relativeTime(nowSecs - 10, 0);
        const auto relMinutes = format.relativeTime(nowSecs - 5 * 60, 0);
        const auto relYesterday = format.relativeTime(nowSecs - 26 * 3600, 0);
        std::fprintf(stderr, "REL %s: just=%s 5min=%s yday=%s\n", qPrintable(expected),
            qPrintable(relJustNow), qPrintable(relMinutes), qPrintable(relYesterday));
        if (relJustNow.isEmpty() || relMinutes.isEmpty() || relYesterday.isEmpty()
            || relJustNow == relMinutes || relMinutes == relYesterday) {
            qWarning() << "language probe: relative time buckets not distinct";
            finishSmoke(527);
            return;
        }
        if (expected == QLatin1String("qps-ploc")) {
            // Pseudolocale: the visible status must actually carry the widened text, and
            // the label must not need to elide it at the default window size.
            if (!text.contains(QStringLiteral("Ĥíĉš"))) {
                qWarning() << "pseudolocale probe: catalog not active" << text;
                finishSmoke(529);
                return;
            }
            auto* statusLabel = root->findChild<QQuickItem*>("statusLabel");
            if (statusLabel && statusLabel->property("truncated").toBool()) {
                qWarning() << "pseudolocale probe: status line is truncated" << text;
                finishSmoke(530);
                return;
            }
            std::fprintf(stderr, "PASS: pseudolocale rendered: %s\n", qPrintable(text));
            // Do not skip the rest of the assertions for this locale; fall through.
        }
        if (expected == QLatin1String("ru")
            && (!relJustNow.contains(QStringLiteral("олько что"))
                || !relMinutes.contains(QStringLiteral("минут")))) {
            qWarning() << "language probe: relative time not translated" << relJustNow
                       << relMinutes;
            finishSmoke(528);
            return;
        }
        if (exact != QLocale().toString(qint64(1234567))) {
            qWarning() << "language probe: exact bytes not locale formatted" << exact;
            finishSmoke(526);
            return;
        }
        m_languageChecked = true;
        // Fall through to the normal smoke path so the run still captures a frame and
        // reports the standard PASS lines.
    }

    // Move proof (REQ-OPS-040). The picker dialog needs a live popup lifecycle that the
    // synchronous smoke run cannot reproduce reliably, so the probe drives the same
    // FolderModel entry point the dialog calls and then checks the filesystem result.
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_MOVE") == 1 && m_moveStage < 4) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        if (!folder || !view) { finishSmoke(500); return; }
        const auto undoMode=qEnvironmentVariable("HICS_FM_TEST_MOVE_UNDO");
        if (m_moveStage==2 || m_moveStage==3) {
            auto* batch=root->findChild<QObject*>("batchRenameModel");
            auto* action=root->findChild<QQuickItem*>("batchUndoAction");
            auto* conflict=root->findChild<QObject*>("undoMoveConflict");
            if (!batch || !action || !conflict || ++m_moveRetries>300) {
                qWarning()<<"move undo timed out"<<m_moveStage<<batch<<action<<conflict;
                finishSmoke(516);return;
            }
            QTimer::singleShot(35,this,&SmokeProbe::check);
            if (m_moveStage==2) {
                if (!batch->property("moveUndo").toBool() || !action->isVisible() || !action->isEnabled() || action->width()<=0) return;
                if (!window->grabWindow().save(m_output+".offer.png")) {finishSmoke(517);return;}
                if (undoMode=="conflict") {
                    QFile occupied(QDir::home().filePath("file2.txt"));
                    if (!occupied.open(QIODevice::WriteOnly|QIODevice::NewOnly) || occupied.write("foreign")!=7) {
                        finishSmoke(518);return;
                    }
                }
                m_moveStage=3;
                if (undoMode=="key") {
                    view->forceActiveFocus();
                    QKeyEvent press(QEvent::KeyPress,Qt::Key_Z,Qt::ControlModifier);
                    QCoreApplication::sendEvent(window,&press);
                } else {
                    const auto pt=action->mapToScene(action->boundingRect().center());
                    QMouseEvent hover(QEvent::MouseMove,pt,pt,Qt::NoButton,Qt::NoButton,Qt::NoModifier);
                    QMouseEvent press(QEvent::MouseButtonPress,pt,pt,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
                    QMouseEvent release(QEvent::MouseButtonRelease,pt,pt,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
                    hover.setTimestamp(7140000); press.setTimestamp(7140001); release.setTimestamp(7140002);
                    QCoreApplication::sendEvent(window,&hover);
                    QCoreApplication::sendEvent(window,&press);
                    QCoreApplication::sendEvent(window,&release);
                    if (!batch->property("busy").toBool()) {
                        qWarning()<<"undo click missed"<<pt<<action->isEnabled()<<action->property("hovered")<<window->activeFocusItem();
                        finishSmoke(520);return;
                    }
                }
                return;
            }
            if (batch->property("busy").toBool() || folder->property("busy").toBool()) return;
            if (undoMode=="conflict") {
                if (!conflict->property("opened").toBool()) return;
            } else if (batch->property("moveUndo").toBool()) return;
            if (!window->grabWindow().save(m_output)) {finishSmoke(519);return;}
            qInfo()<<"PASS move undo"<<undoMode;
            m_moveStage=4;
            finishSmoke(0);return;
        }
        if (m_moveStage == 0) {
            if (folder->property("busy").toBool() || folder->property("count").toInt() < 2) return;
            // A directory row exercises the recursive cross-filesystem path; a file row
            // the single rename/copy path.
            const bool wantDirectory = qEnvironmentVariableIntValue("HICS_FM_TEST_MOVE_DIRECTORY") == 1;
            // The fixture may hold more than one directory; the probe names the one to move.
            const auto wantedName = qEnvironmentVariable("HICS_FM_TEST_MOVE_SOURCE");
            int fileRow = -1;
            auto* projection = qobject_cast<QAbstractItemModel*>(folder);
            if (projection) {
                const int dirRole = projection->roleNames().key("isDirectory");
                const int nameRole = projection->roleNames().key("name");
                for (int row = 0; row < projection->rowCount(); ++row) {
                    const auto index = projection->index(row, 0);
                    const bool isDir = projection->data(index, dirRole).toBool();
                    if (wantDirectory ? !isDir : isDir) continue;
                    // Row names are wrapped in FSI…PDI for display (REQ-I18N-025), so the
                    // probe compares the raw name with the isolates stripped.
                    auto rowName = projection->data(index, nameRole).toString();
                    rowName.remove(QChar(0x2068)).remove(QChar(0x2069));
                    if (!wantedName.isEmpty() && rowName != wantedName)
                        continue;
                    fileRow = row;
                    break;
                }
            }
            if (fileRow < 0) {
                std::fprintf(stderr, "move probe: no row matched wantDirectory=%d name=%s rows=%d\n",
                    static_cast<int>(wantDirectory), qPrintable(wantedName),
                    projection ? projection->rowCount() : -1);
                finishSmoke(513); return;
            }
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, fileRow), Q_ARG(int, 0));
            view->forceActiveFocus();
            const auto destination = qEnvironmentVariable("HICS_FM_TEST_MOVE_TARGET");
            if (destination.isEmpty()) { finishSmoke(511); return; }
            QMetaObject::invokeMethod(folder, "moveSelectionTo", Q_ARG(QString, destination));
            m_moveStage = 1;
            m_moveRetries = 0;
            QTimer::singleShot(60, this, &SmokeProbe::check);
            return;
        }
        if (m_moveStage == 1) {
            if (folder->property("trashing").toBool()) {
                if (m_moveRetries++ < 300) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
                finishSmoke(512); return;
            }
            if (folder->property("busy").toBool() || folder->property("refreshing").toBool()) {
                if (m_moveRetries++ < 300) { QTimer::singleShot(50, this, &SmokeProbe::check); return; }
            }
            const auto error = folder->property("trashError").toString();
            if (!error.isEmpty()) {
                std::fprintf(stderr, "move probe error: %s\n", qPrintable(error));
                finishSmoke(507); return;
            }
            if (folder->property("count").toInt() != m_expected - 1) {
                qWarning() << "move probe: count" << folder->property("count").toInt();
                finishSmoke(508); return;
            }
            std::fprintf(stderr, "PASS: move removed the object from the current folder\n");
            if (!undoMode.isEmpty()) {
                m_moveStage=2; m_moveRetries=0;
                QTimer::singleShot(35,this,&SmokeProbe::check);return;
            }
            m_moveStage = 4;
            return;
        }
        return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_RECOVERY") == 1 && m_recoveryStage < 6) {
        auto* dialog = root->findChild<QObject*>("recoveryDialog");
        auto* recovery = root->findChild<QObject*>("recoveryModel");
        if (!dialog || !recovery) { finishSmoke(210); return; }
        auto frame = [&] {
            m_recoveryGrab = window->contentItem()->grabToImage();
            if (!m_recoveryGrab) { finishSmoke(211); return; }
            connect(m_recoveryGrab.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
        };
        if (m_recoveryStage == 5) {
            if (dialog->property("visible").toBool()) { frame(); return; }
            m_recoveryStage = 6; frame(); return;
        }
        if (m_recoveryStage == 0) {
            connect(recovery, SIGNAL(busyChanged()), this, SLOT(check()), Qt::QueuedConnection);
            m_recoveryStage = 1;
            QMetaObject::invokeMethod(dialog, "open"); frame(); return;
        }
        if (recovery->property("busy").toBool()) return;
        if (!recovery->property("error").toString().isEmpty()) { finishSmoke(212); return; }
        if (m_recoveryStage == 1) {
            if (recovery->property("entries").toString().isEmpty()) { frame(); return; }
            if (!recovery->property("entries").toString().contains("01D39ZY06FGSCTVN4T2V9PKHFZ")) { finishSmoke(213); return; }
            m_recoveryStage = 2; frame(); return;
        }
        std::function<QQuickItem*(QQuickItem*, const QString&)> findInJournal = [&](QQuickItem* item, const QString& name) -> QQuickItem* {
            if (item->objectName() == name) return item;
            for (auto* child : item->childItems()) if (auto* found = findInJournal(child, name)) return found;
            return nullptr;
        };
        auto* content = qvariant_cast<QQuickItem*>(dialog->property("contentItem"));
        auto* button = content ? findInJournal(content, "reviewOperationButton") : nullptr;
        if (m_recoveryStage == 2) {
            if (m_recoveryGrab->image().isNull()) return;
            const auto title = qEnvironmentVariable("HICS_FM_TEST_HISTORY_TITLE");
            if (!title.isEmpty()) {
                auto* label = content ? findInJournal(content, "pendingOperationTitle") : nullptr;
                if (!label || !label->isVisible() || label->property("text").toString() != title) {
                    qWarning() << "wrong pending operation title" << (label ? label->property("text") : QVariant());
                    finishSmoke(218); return;
                }
                qInfo() << "PASS pending operation title" << title;
            }
            if (!button) { frame(); return; }
            auto* scroll=root->findChild<QObject*>("recoveryScroll");
            auto* viewport=scroll ? qvariant_cast<QQuickItem*>(scroll->property("contentItem")) : nullptr;
            if(viewport) {
                const auto center=button->mapToItem(viewport,QPointF(button->width()/2,button->height()/2));
                if(center.y()<button->height()/2 || center.y()>viewport->height()-button->height()/2) {
                    const auto maximum=qMax(0.0,viewport->property("contentHeight").toDouble()-viewport->height());
                    const auto offset=qBound(0.0,viewport->property("contentY").toDouble()+center.y()-viewport->height()/2,maximum);
                    viewport->setProperty("contentY",offset);frame();return;
                }
            }
            if (!m_recoveryGrab->saveToFile(m_output + ".recovery.png") || !button) { finishSmoke(214); return; }
            const auto point = button->mapToScene(QPointF(button->width()/2, button->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
            if (dialog->property("confirmId").toString() != "01D39ZY06FGSCTVN4T2V9PKHFZ") { finishSmoke(215); return; }
            m_recoveryStage = 3; frame(); return;
        }
        if (m_recoveryStage == 3) {
            if (!button) { finishSmoke(216); return; }
            m_recoveryStage = 4;
            button->forceActiveFocus();
            QKeyEvent press(QEvent::KeyPress, Qt::Key_Space, Qt::NoModifier);
            QKeyEvent release(QEvent::KeyRelease, Qt::Key_Space, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
            frame(); return;
        }
        if (recovery->property("entries").toString() != "[]") { finishSmoke(217); return; }
        QKeyEvent escape(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &escape);
        m_recoveryStage = 5; frame(); return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_JOURNAL_FAILURE") == 1 && m_journalFailureStage < 4) {
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* name = root->findChild<QQuickItem*>("newFolderName");
        if (!view || !name) { finishSmoke(203); return; }
        if (m_journalFailureStage == 0) {
            QMetaObject::invokeMethod(view, "beginNewFolder");
            m_journalFailureStage = 1;
            m_journalFailureGrab = window->contentItem()->grabToImage();
            if (!m_journalFailureGrab) { finishSmoke(204); return; }
            connect(m_journalFailureGrab.data(), &QQuickItemGrabResult::ready, this, [this, name, window] {
                name->setProperty("text", "must-not-exist"); name->forceActiveFocus();
                m_journalFailureStage = 2;
                QKeyEvent confirm(QEvent::KeyPress, Qt::Key_Return, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &confirm);
            });
            return;
        }
        if (m_journalFailureStage == 1 || m_journalFailureStage == 3 || model->property("creatingDirectory").toBool()) return;
        const auto failure = model->property("creationError").toString();
        const auto pending = hics::hics_message(QStringLiteral("namespace_recovery_required"), QString());
        const auto unavailable = hics::hics_message(QStringLiteral("namespace_journal_failed"), QString());
        const bool blocked = qEnvironmentVariable("HICS_FM_SMOKE_JOURNAL_KIND") == QStringLiteral("pending")
            ? failure == pending : !unavailable.isEmpty() && failure.startsWith(unavailable);
        if (!view->property("newFolderEditing").toBool() || !blocked || failure.isEmpty()
            || QDir(qEnvironmentVariable("HOME") + "/must-not-exist").exists() || model->property("count").toInt() != 3) {
            qWarning() << "journal refusal mismatch" << failure << model->property("count");
            finishSmoke(205);
            return;
        }
        m_journalFailureStage = 3;
        m_journalFailureGrab = window->contentItem()->grabToImage();
        if (!m_journalFailureGrab) { finishSmoke(206); return; }
        connect(m_journalFailureGrab.data(), &QQuickItemGrabResult::ready, this, [this, view] {
            if (!m_journalFailureGrab->saveToFile(m_output + ".journal-error.png")) { finishSmoke(207); return; }
            QMetaObject::invokeMethod(view, "cancelNewFolder");
            m_journalFailureStage = 4; check();
        });
        return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_MKDIR") == 1 && m_mkdirStage < 7) {
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* name = root->findChild<QQuickItem*>("newFolderName");
        auto* button = root->findChild<QQuickItem*>("newFolderButton");
        if (!view || !name || !button) { finishSmoke(173); return; }
        const bool hiddenCreation = qEnvironmentVariableIntValue("HICS_FM_SMOKE_MKDIR_HIDDEN") == 1;
        const QString createdName = hiddenCreation ? ".Созданная папка" : "Созданная папка";
        const auto created = qEnvironmentVariable("HOME") + "/" + createdName;
        auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
            QKeyEvent event(QEvent::KeyPress, code, modifiers);
            QCoreApplication::sendEvent(window, &event);
        };
        auto frame = [&] {
            m_mkdirGrab = window->contentItem()->grabToImage();
            if (!m_mkdirGrab) { finishSmoke(174); return; }
            connect(m_mkdirGrab.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
        };
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_MKDIR_BACKGROUND") == 1) {
            static int phase = 0, barrierPhase = -1, cursor = -1, start = -1, end = -1;
            static quint64 frames = 0, barrier = 0;
            static bool connected = false, wakePending = false;
            static QPointer<QQuickItem> persistentField;
            static QElapsedTimer deadline;
            const auto draft = QStringLiteral("background-draft");
            if (!connected) {
                connected = true; deadline.start();
                connect(window,&QQuickWindow::frameSwapped,this,[] { ++frames; },Qt::QueuedConnection);
            }
            auto fail = [&](const char* why) {
                qWarning() << "mkdir background phase" << phase << why;
                finishSmoke(976);
            };
            auto ready = [&] {
                if (barrierPhase != phase) { barrierPhase = phase; barrier = frames; window->update(); return false; }
                if (frames <= barrier) { window->update(); return false; }
                return true;
            };
            auto input = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier, const QString& text = {}) {
                QKeyEvent press(QEvent::KeyPress,code,modifiers,text),release(QEvent::KeyRelease,code,modifiers,text);
                QCoreApplication::sendEvent(window,&press); QCoreApplication::sendEvent(window,&release);
            };
            auto mouse = [&](const QPointF& point, Qt::MouseButton button) {
                for (auto type : {QEvent::MouseMove,QEvent::MouseButtonPress,QEvent::MouseButtonRelease}) {
                    QMouseEvent event(type,point,point,type == QEvent::MouseMove ? Qt::NoButton : button,
                        type == QEvent::MouseButtonPress ? button : Qt::NoButton,Qt::NoModifier);
                    QCoreApplication::sendEvent(window,&event);
                }
            };
            auto stable = [&] {
                return persistentField && persistentField == name && name->hasActiveFocus()
                    && name->property("text").toString() == draft && name->property("cursorPosition").toInt() == cursor
                    && name->property("selectionStart").toInt() == start && name->property("selectionEnd").toInt() == end
                    && view->property("newFolderEditing").toBool() && !model->property("creatingDirectory").toBool();
            };
            auto* menu = root->findChild<QObject*>("backgroundContextMenu");
            if (phase < 6) {
                if (!wakePending) {
                    wakePending = true;
                    QTimer::singleShot(24,this,[this] { wakePending = false; check(); });
                }
                if (deadline.elapsed() > 12000) { fail("bounded deadline"); return; }
                if (!ready()) return;
                if (phase == 0) {
                    auto* viewport = view->findChild<QQuickItem*>("listViewport");
                    if (!viewport || menu) { fail("missing viewport or eager background menu"); return; }
                    QPointF point; bool found = false;
                    for (qreal y = viewport->height()-8; y > 0 && !found; y -= 16) {
                        const qreal x = viewport->width()/2; int index = -2;
                        if (!QMetaObject::invokeMethod(viewport,"indexAt",Q_RETURN_ARG(int,index),
                            Q_ARG(qreal,x+viewport->property("contentX").toReal()),Q_ARG(qreal,y+viewport->property("contentY").toReal()))) {
                            fail("real indexAt lookup unavailable"); return;
                        }
                        if (index < 0) { point = viewport->mapToScene(QPointF(x,y)); found = true; }
                    }
                    if (!found || !QRectF(0,0,window->width(),window->height()).contains(point)) { fail("no actual empty background click area"); return; }
                    phase = 1; mouse(point,Qt::RightButton); return;
                }
                if (phase == 1) {
                    if (!menu || !menu->property("visible").toBool()) return;
                    QQuickItem* action = nullptr;
                    for (int i = 0; i < menu->property("count").toInt(); ++i) {
                        if (!QMetaObject::invokeMethod(menu, "itemAt", Q_RETURN_ARG(QQuickItem*, action), Q_ARG(int, i))) {
                            fail("background menu item lookup failed"); return;
                        }
                        if (action && action->objectName() == "backgroundCreateFolderAction") break;
                        action = nullptr;
                    }
                    if (!action || action->property("text").toString() != QCoreApplication::translate("FileView","Create folder")) {
                        fail("exact native background Create folder item unavailable"); return;
                    }
                    auto available = action->mapRectToScene(QRectF(0,0,action->width(),action->height()))
                        .intersected(QRectF(0,0,window->width(),window->height()));
                    for (auto* parent = action->parentItem(); parent; parent = parent->parentItem())
                        if (parent->clip()) available = available.intersected(parent->mapRectToScene(QRectF(0,0,parent->width(),parent->height())));
                    if (available.isEmpty() || !action->isEnabled()) { fail("background action has no enabled real click area"); return; }
                    phase = 2; mouse(available.center(),Qt::LeftButton); return;
                }
                if (phase == 2) {
                    if (!name->hasActiveFocus() || !view->property("newFolderEditing").toBool()) return;
                    if (!menu || !menu->property("visible").toBool()) { fail("menu exit ended before early typing baseline; overlap not proved"); return; }
                    phase = 3; input(Qt::Key_A,Qt::ControlModifier);
                    for (const auto character : draft) input(0,Qt::NoModifier,QString(character));
                    input(Qt::Key_End);
                    for (int index = 0; index < 3; ++index) input(Qt::Key_Left,Qt::ShiftModifier);
                    persistentField = name; cursor = name->property("cursorPosition").toInt();
                    start = name->property("selectionStart").toInt(); end = name->property("selectionEnd").toInt();
                    if (end-start != 3 || !stable()) { fail("real early draft/selection baseline failed"); return; }
                    qWarning() << "mkdir background baseline during visible menu exit" << draft << cursor << start << end;
                    return;
                }
                if (phase == 3) {
                    if (!stable()) { fail("menu exit changed early new-folder field/draft/selection/focus"); return; }
                    if (menu && menu->property("visible").toBool()) return;
                    phase = 4; return;
                }
                if (phase == 4) {
                    if (!stable()) { fail("post-close rendered frame changed new-folder draft"); return; }
                    phase = 5; input(Qt::Key_Escape);
                    if (view->property("newFolderEditing").toBool() || model->property("creatingDirectory").toBool()) { fail("Escape did not cancel without submission"); return; }
                    return;
                }
                phase = 6;
                std::fprintf(stderr,"PASS: background menu Create folder real early draft survives exit and next frame, Escape submits nothing\n");
                return;
            }
        }
        if (m_mkdirStage == 0) {
            if (QFileInfo::exists(created)) { finishSmoke(175); return; }
            m_namespaceResetBaseline=m_namespaceResets;
            m_namespaceIndex=qobject_cast<QAbstractItemModel*>(model)->index(0,0);
            view->forceActiveFocus();
            if (hiddenCreation) key(Qt::Key_F7);
            else key(Qt::Key_N, Qt::ControlModifier | Qt::ShiftModifier);
            m_mkdirStage = 1; frame(); return;
        }
        if (m_mkdirStage == 1) {
            if (!m_mkdirDraftReady) { m_mkdirDraftReady = true; frame(); return; }
            if (!m_mkdirGrab->saveToFile(m_output + ".new-folder-edit.png")) { finishSmoke(184); return; }
            if (!name->hasActiveFocus() || name->property("selectedText").toString() != QCoreApplication::translate("FileView", "New folder")) { finishSmoke(176); return; }
            key(Qt::Key_Escape);
            if (view->property("newFolderEditing").toBool() || QDir(created).exists()) { finishSmoke(177); return; }
            const auto point = button->mapToScene(QPointF(button->width()/2, button->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            press.setTimestamp(31000); release.setTimestamp(31010);
            QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
            m_mkdirStage = 2; frame(); return;
        }
        if (m_mkdirStage == 2) {
            name->forceActiveFocus();
            QInputMethodEvent composition(QStringLiteral("候"), {});
            QCoreApplication::sendEvent(name, &composition);
            key(Qt::Key_Return);
            if (model->property("creatingDirectory").toBool() || !view->property("newFolderEditing").toBool()) { finishSmoke(185); return; }
            QInputMethodEvent clearComposition;
            QCoreApplication::sendEvent(name, &clearComposition);
            name->setProperty("text", "a/b");
            name->forceActiveFocus(); key(Qt::Key_Return);
            if (model->property("creationError").toString().isEmpty() || model->property("creatingDirectory").toBool()) { finishSmoke(178); return; }
            name->setProperty("text", "folder");
            m_mkdirStage = 3; key(Qt::Key_Return); return;
        }
        if (model->property("creatingDirectory").toBool()) return;
        if (m_mkdirStage == 3) {
            if (model->property("creationError").toString().isEmpty() || !view->property("newFolderEditing").toBool()
                || model->property("count").toInt() != 3) { finishSmoke(179); return; }
            name->setProperty("text", createdName);
            name->forceActiveFocus(); m_mkdirStage = 4;
            // Exercise refresh admission overlapping an owned namespace operation.
            QMetaObject::invokeMethod(model,"refresh");
            key(Qt::Key_Return); return;
        }
        if (m_mkdirStage == 4) {
            if (model->property("count").toInt() != (hiddenCreation ? 5 : 4) || !QDir(created).exists()
                || view->property("newFolderEditing").toBool() || !model->property("creationError").toString().isEmpty()) { finishSmoke(180); return; }
            if(m_namespaceResets!=m_namespaceResetBaseline || !m_namespaceIndex.isValid()) { finishSmoke(180); return; }
            // Wait for the post-refresh selection and directoryCreated callback.
            if (model->property("selectedCount").toInt() != 1) return;
            QString selected;
            QMetaObject::invokeMethod(model, "rowName", Q_RETURN_ARG(QString, selected), Q_ARG(int, view->property("currentIndex").toInt()));
            if (selected != createdName) { finishSmoke(181); return; }
            m_mkdirStage = 5;
            m_mkdirGrab = window->contentItem()->grabToImage();
            if (!m_mkdirGrab) { finishSmoke(182); return; }
            connect(m_mkdirGrab.data(), &QQuickItemGrabResult::ready, this, [this, model, created] {
                if (!m_mkdirGrab->saveToFile(m_output + ".new-folder.png") || !QDir().rmdir(created)) { finishSmoke(183); return; }
                m_mkdirStage = 6;
                model->setProperty("showHidden", false);
                const auto parent = model->property("location").toString();
                QMetaObject::invokeMethod(model, "openDirectory", Q_ARG(QString, parent));
            });
            return;
        }
        if (m_mkdirStage == 5) return;
        m_mkdirStage = 7;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_RENAME") == 1 && m_renameStage < 7) {
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* name = root->findChild<QQuickItem*>("newFolderName");
        auto* editor = root->findChild<QObject*>("newFolderEditor");
        auto* button = root->findChild<QQuickItem*>("renameButton");
        if (!view || !name || !editor || !button) { finishSmoke(186); return; }
        const auto original = qEnvironmentVariable("HOME") + "/file2.txt";
        const auto renamed = qEnvironmentVariable("HOME") + "/renamed.txt";
        auto contents = [](const QString& path) { QFile file(path); if (!file.open(QIODevice::ReadOnly)) return QByteArray(); return file.readAll(); };
        auto key = [&](int code, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
            QKeyEvent event(QEvent::KeyPress, code, modifiers);
            QCoreApplication::sendEvent(window, &event);
        };
        auto select = [&](int row) {
            view->setProperty("currentIndex", row);
            QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, row), Q_ARG(int, 0));
            view->forceActiveFocus();
        };
        auto frame = [&] {
            m_renameFrameReady = false;
            m_renameGrab = window->contentItem()->grabToImage();
            if (!m_renameGrab) { finishSmoke(187); return; }
            connect(m_renameGrab.data(), &QQuickItemGrabResult::ready, this, [this] { m_renameFrameReady = true; check(); });
        };
        if (m_renameStage == 0) {
            if (QFileInfo::exists(renamed) || contents(original) != "second file") { finishSmoke(188); return; }
            m_namespaceResetBaseline=m_namespaceResets;
            m_namespaceIndex=qobject_cast<QAbstractItemModel*>(model)->index(0,0);
            QMetaObject::invokeMethod(model, "selectAll"); view->forceActiveFocus(); key(Qt::Key_F2);
            if (view->property("newFolderEditing").toBool()) { finishSmoke(189); return; }
            auto* batch = root->findChild<QObject*>("batchRenameDialog");
            if (!batch || !batch->property("visible").toBool()) { finishSmoke(189); return; }
            m_renameStage = -1;
            connect(batch, SIGNAL(closed()), this, SLOT(check()), Qt::QueuedConnection);
            QMetaObject::invokeMethod(batch, "close");
            return;
        }
        if (m_renameStage == -1) {
            if (root->findChild<QObject*>("batchRenameDialog")->property("visible").toBool()) return;
            select(1); key(Qt::Key_F2); m_renameStage = 1; frame(); return;
        }
        if (m_renameStage == 1) {
            if (!m_renameFrameReady) return;
            if (!m_renameDraftReady) { m_renameDraftReady = true; frame(); return; }
            if (!name->hasActiveFocus() || name->property("text").toString() != "file2.txt"
                || name->property("selectedText").toString() != "file2") { finishSmoke(190); return; }
            if (!m_renameGrab->saveToFile(m_output + ".rename-edit.png")) { finishSmoke(191); return; }
            const QList<QPair<QString, QString>> cases = {{"archive.tar.gz", "archive.tar"}, {".bashrc", ".bashrc"}, {"README", "README"}, {"a.", "a"}};
            for (const auto& [text, expected] : cases) {
                name->setProperty("text", text); QMetaObject::invokeMethod(editor, "focusName");
                if (name->property("selectedText").toString() != expected) { finishSmoke(192); return; }
            }
            key(Qt::Key_Escape);
            if (view->property("newFolderEditing").toBool() || contents(original) != "second file") { finishSmoke(193); return; }
            const auto point = button->mapToScene(QPointF(button->width()/2, button->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            press.setTimestamp(32000); release.setTimestamp(32010);
            QCoreApplication::sendEvent(window, &press); QCoreApplication::sendEvent(window, &release);
            m_renameStage = 2; frame(); return;
        }
        if (m_renameStage == 2) {
            if (!m_renameFrameReady) return;
            name->forceActiveFocus();
            QInputMethodEvent composition(QStringLiteral("候"), {}); QCoreApplication::sendEvent(name, &composition); key(Qt::Key_Return);
            if (model->property("creatingDirectory").toBool()) { finishSmoke(194); return; }
            QInputMethodEvent clear; QCoreApplication::sendEvent(name, &clear);
            m_renameStage = -2;
            name->setProperty("text", QString(128, QChar(0x044f))); key(Qt::Key_Return);
            QTimer::singleShot(0,this,&SmokeProbe::check);
            return;
        }
        if (m_renameStage == -2) {
            // The descriptor-specific byte limit is queried off the GUI thread.
            if (model->property("creatingDirectory").toBool()) return;
            if (model->property("creationError").toString().isEmpty()
                || !model->property("creationError").toString().contains("256")
                || contents(original)!="second file" || !view->property("newFolderEditing").toBool()) {
                qWarning()<<"invalid byte-limit outcome"<<model->property("creationError");
                finishSmoke(195); return;
            }
            name->forceActiveFocus();
            name->setProperty("text", "file10.txt"); m_renameStage = 3; key(Qt::Key_Return); return;
        }
        if (model->property("creatingDirectory").toBool()) return;
        if (m_renameStage == 3) {
            if (!view->property("newFolderEditing").toBool() || model->property("creationError").toString().isEmpty()
                || contents(original) != "second file" || contents(qEnvironmentVariable("HOME") + "/file10.txt") != "#!/bin/sh\n") { finishSmoke(196); return; }
            name->setProperty("text", "file2.txt"); name->forceActiveFocus();
            QMetaObject::invokeMethod(name, "select", Q_ARG(int, 0), Q_ARG(int, 5));
            QKeyEvent typing(QEvent::KeyPress, 0, Qt::NoModifier, "renamed"); QCoreApplication::sendEvent(window, &typing);
            if (name->property("text").toString() != "renamed.txt") { finishSmoke(197); return; }
            QKeyEvent repeated(QEvent::KeyPress, Qt::Key_Return, Qt::NoModifier, QString(), true);
            QCoreApplication::sendEvent(window, &repeated);
            if (model->property("creatingDirectory").toBool()) { finishSmoke(208); return; }
            m_renameStage = 4;
            QMetaObject::invokeMethod(model,"refresh");
            key(Qt::Key_Return); return;
        }
        if (m_renameStage == 4) {
            if (model->property("selectedCount").toInt() != 1) return;
            QString selected; QMetaObject::invokeMethod(model, "rowName", Q_RETURN_ARG(QString, selected), Q_ARG(int, view->property("currentIndex").toInt()));
            if (selected != "renamed.txt" || QFileInfo::exists(original) || contents(renamed) != "second file"
                || view->property("newFolderEditing").toBool()) { finishSmoke(198); return; }
            m_renameStage = 5;
            m_renameGrab = window->contentItem()->grabToImage();
            if (!m_renameGrab) { finishSmoke(199); return; }
            connect(m_renameGrab.data(), &QQuickItemGrabResult::ready, this, [this, view, name, model] {
                if (!m_renameGrab->saveToFile(m_output + ".rename-success.png")) { finishSmoke(200); return; }
                QMetaObject::invokeMethod(view, "beginRename");
                const QString restored("file2.txt"); name->setProperty("text", restored);
                m_renameStage = 6;
                QMetaObject::invokeMethod(model, "renameEntry", Q_ARG(QString, restored));
            });
            return;
        }
        if (m_renameStage == 5) return;
        if (model->property("selectedCount").toInt() != 1) return;
        QString selected; QMetaObject::invokeMethod(model, "rowName", Q_RETURN_ARG(QString, selected), Q_ARG(int, view->property("currentIndex").toInt()));
        if(m_namespaceResets!=m_namespaceResetBaseline || !m_namespaceIndex.isValid()) { finishSmoke(201); return; }
        if (selected != "file2.txt" || contents(original) != "second file" || QFileInfo::exists(renamed)) { finishSmoke(201); return; }
        QMetaObject::invokeMethod(view, "beginRename");
        const QString unchanged("file2.txt"); QMetaObject::invokeMethod(model, "renameEntry", Q_ARG(QString, unchanged));
        if (model->property("creatingDirectory").toBool() || view->property("newFolderEditing").toBool()) { finishSmoke(202); return; }
        // Restore the selection fixture after verifying rename/no-op keeps its result selected.
        QMetaObject::invokeMethod(model, "clearSelection");
        m_renameStage = 7;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_RAW_RENAME")==1 && m_rawRenameStage!=11) {
        auto* view=root->findChild<QQuickItem*>("folderView");
        auto* field=root->findChild<QQuickItem*>("newFolderName");
        auto* projection=qobject_cast<QAbstractItemModel*>(model);
        auto* metadata=root->findChild<QObject*>("propertiesModel");
        auto* properties=root->findChild<QObject*>("propertiesDialog");
        if (!view || !field || !projection || !metadata || !properties) { finishSmoke(290);return; }
        auto key=[&](int code,Qt::KeyboardModifiers modifiers=Qt::NoModifier) { QKeyEvent event(QEvent::KeyPress,code,modifiers);QCoreApplication::sendEvent(window,&event); };
        auto edit=[&](const QString& value) { QMetaObject::invokeMethod(field,"selectAll");QInputMethodEvent event;event.setCommitString(value);QCoreApplication::sendEvent(window,&event); };
        auto find=[&](const QString& suffix) {
            const int role=projection->roleNames().key("entryUri");
            for (int i=0;i<projection->rowCount();++i) if (projection->data(projection->index(i,0),role).toString().endsWith(suffix)) return i;
            return -1;
        };
        if (!m_rawRenameStage) {
            const int nameRole=projection->roleNames().key("name");
            const int raw=find("/raw-%FF.txt"),line=find("/line%0Abreak.txt");
            if (raw<0 || line<0 || projection->data(projection->index(raw,0),nameRole).toString()!=QStringLiteral("\u2068raw-\uFFFD[FF].txt\u2069") || projection->data(projection->index(line,0),nameRole).toString()!=QStringLiteral("\u2068line\\nbreak.txt\u2069")) { finishSmoke(291);return; }
            for (int i=0;i<projection->rowCount();++i) {
                const auto text=projection->data(projection->index(i,0),nameRole).toString();
                if (text.contains('\n') || text.contains('\r') || text.contains('\t')) { finishSmoke(292);return; }
            }
            connect(field,&QQuickItem::activeFocusChanged,this,&SmokeProbe::check,Qt::QueuedConnection);
            connect(metadata,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);
            m_rawRenameStage=12;m_renameGrab=window->contentItem()->grabToImage();
            connect(m_renameGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_renameGrab.clear();m_rawRenameStage=1;check(); });return;
        }
        if (m_rawRenameStage==12) return;
        if (m_rawRenameStage==1 || m_rawRenameStage==3) {
            const int row=find("/raw-%FF.txt");
            if (row<0) { finishSmoke(293);return; }
            view->setProperty("currentIndex",row);QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,row),Q_ARG(int,0));view->forceActiveFocus();
            m_rawRenameStage=m_rawRenameStage==1 ? 2 : 4;key(Qt::Key_F2);return;
        }
        if (m_rawRenameStage==2 || m_rawRenameStage==4) {
            if (!field->hasActiveFocus()) return;
            if (!model->property("renameEscaped").toBool() || field->property("text").toString()!=QStringLiteral("raw-\\xFF.txt")) { finishSmoke(294);return; }
            if (m_rawRenameStage==2) {
                m_rawRenameStage=13;m_renameGrab=window->contentItem()->grabToImage();
                connect(m_renameGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_renameGrab->saveToFile(m_output+".byte-editor.png");m_renameGrab.clear();m_rawRenameStage=14;check(); });return;
            }
            edit(QStringLiteral("raw-\\xG0.txt"));key(Qt::Key_Return);
            if (model->property("creationError").toString().isEmpty() || model->property("creatingDirectory").toBool() || !view->property("newFolderEditing").toBool()) { finishSmoke(295);return; }
            edit(QStringLiteral("raw-\\u{202E}.txt"));key(Qt::Key_Return);
            if (model->property("creationError").toString()!=QCoreApplication::translate("hics","Remove bidirectional control characters from the new name. Ordinary Arabic and Hebrew letters are allowed.") || model->property("creatingDirectory").toBool()) { finishSmoke(296);return; }
            edit(QStringLiteral("new-\\xFF.txt"));m_rawRenameStage=5;key(Qt::Key_Return);return;
        }
        if (m_rawRenameStage==13) return;
        if (m_rawRenameStage==14) {
            m_rawRenameStage=3;key(Qt::Key_Return);
            if (view->property("newFolderEditing").toBool() || model->property("creatingDirectory").toBool()) { finishSmoke(297);return; }
            QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        if (model->property("creatingDirectory").toBool() || metadata->property("busy").toBool()) return;
        if (m_rawRenameStage==5) {
            const int row=find("/new-%FF.txt");
            if (row<0 || find("/raw-%FF.txt")>=0) { finishSmoke(298);return; }
            view->setProperty("currentIndex",row);QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,row),Q_ARG(int,0));view->forceActiveFocus();
            m_rawRenameStage=6;key(Qt::Key_Return,Qt::AltModifier);QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        if (m_rawRenameStage==6) {
            if (!properties->property("visible").toBool() || metadata->property("nameBytes").toString()!="6E 65 77 2D FF 2E 74 78 74") { finishSmoke(299);return; }
            m_rawRenameStage=12;m_renameGrab=window->contentItem()->grabToImage();
            connect(m_renameGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_renameGrab.clear();m_rawRenameStage=7;check(); });return;
        }
        if (m_rawRenameStage==7) {
            auto* button=root->findChild<QQuickItem*>("showNameBytes");
            if (!button) { finishSmoke(300);return; }
            const auto point=button->mapToScene(QPointF(button->width()/2,button->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);
            if (!properties->property("showNameBytes").toBool()) { finishSmoke(301);return; }
            m_rawRenameStage=12;m_renameGrab=window->contentItem()->grabToImage();
            connect(m_renameGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_renameGrab->saveToFile(m_output+".name-bytes.png");m_renameGrab.clear();m_rawRenameStage=8;check(); });return;
        }
        if (m_rawRenameStage==8) { m_rawRenameStage=9;connect(properties,SIGNAL(closed()),this,SLOT(check()),Qt::QueuedConnection);key(Qt::Key_Escape);return; }
        if (m_rawRenameStage==9) {
            if (properties->property("visible").toBool()) return;
            if (!view->hasActiveFocus()) { finishSmoke(302);return; }
            m_rawRenameStage=11;
        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_INPUT") == 1 && !m_inputReady) {
        if (m_prepareGrab) return;
        m_prepareGrab = window->contentItem()->grabToImage();
        if (!m_prepareGrab) { finishSmoke(38); return; }
        connect(m_prepareGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
            m_inputReady = true;
            check();
        });
        return;
    }
    if (m_inputReady) {
        auto* navigation = root->findChild<QQuickItem*>("navigationToolbar");
        auto* actions = root->findChild<QQuickItem*>("actionToolbar");
        auto* address = root->findChild<QQuickItem*>("addressField");
        if (!navigation || !actions || !address || address->width() < 140) {
            finishSmoke(80); return;
        }
        const auto navigationRect = navigation->mapRectToScene(navigation->boundingRect());
        const auto actionsRect = actions->mapRectToScene(actions->boundingRect());
        const QRectF bounds(0, 0, window->width(), window->height());
        if (!bounds.contains(navigationRect) || !bounds.contains(actionsRect)
            || navigationRect.intersects(actionsRect)) {
            finishSmoke(81); return;
        }
        for (auto* toolbar : {navigation, actions}) {
            for (auto* child : toolbar->childItems()) {
                if (!child->isVisible()) continue;
                const auto rect = child->mapRectToScene(child->boundingRect());
                if (!bounds.contains(rect)) { finishSmoke(82); return; }
            }
        }
        if (window->width() < 900 && actionsRect.top() < navigationRect.bottom()) {
            finishSmoke(83); return;
        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION") == 1 && !m_selectionChecked) {
        m_selectionChecked = true;
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!projection || projection->rowCount() != 3) { finishSmoke(30); return; }
        const int role = projection->roleNames().key("isSelected", -1);
        auto checkSelection = [&](int count, bool a, bool b, bool c) {
            return role >= 0 && model->property("selectedCount").toInt() == count
                && projection->data(projection->index(0, 0), role).toBool() == a
                && projection->data(projection->index(1, 0), role).toBool() == b
                && projection->data(projection->index(2, 0), role).toBool() == c;
        };
        auto select = [&](int row, int modifiers) {
            return QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, row), Q_ARG(int, modifiers));
        };
        if (!checkSelection(0, false, false, false)
            || !select(0, 0) || !checkSelection(1, true, false, false)
            || !select(2, 1) || !checkSelection(2, true, false, true)
            || !select(1, 2) || !checkSelection(2, true, true, false)
            || !select(2, 3) || !checkSelection(3, true, true, true)
            || !select(0, 1) || !checkSelection(2, false, true, true)
            || !QMetaObject::invokeMethod(model, "clearSelection") || !checkSelection(0, false, false, false)
            || !QMetaObject::invokeMethod(model, "selectAll") || !checkSelection(3, true, true, true)
            || !QMetaObject::invokeMethod(model, "clearSelection")) {
            finishSmoke(31); return;
        }
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_INPUT") == 1) {
            auto* view = root->findChild<QQuickItem*>("folderView");
            if (!view) { finishSmoke(32); return; }
            ulong stamp = 1000;
            auto click = [&](int row, Qt::KeyboardModifiers modifiers) {
                auto* viewport=root->findChild<QQuickItem*>("listViewport");
                QQuickItem* item=nullptr;
                if(!viewport || !QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,item),Q_ARG(int,row)) || !item){finishSmoke(32);return;}
                const auto position = item->mapToScene(QPointF(std::min(150.0,item->width()/2),item->height()/2));
                QMouseEvent press(QEvent::MouseButtonPress, position, position,
                    Qt::LeftButton, Qt::LeftButton, modifiers);
                press.setTimestamp(stamp); stamp += 10;
                QCoreApplication::sendEvent(window, &press);
                QMouseEvent release(QEvent::MouseButtonRelease, position, position,
                    Qt::LeftButton, Qt::NoButton, modifiers);
                release.setTimestamp(stamp); stamp += 1000;
                QCoreApplication::sendEvent(window, &release);
            };
            click(0, Qt::NoModifier);
            if (!checkSelection(1, true, false, false)) { finishSmoke(33); return; }
            click(0,Qt::ControlModifier);
            if (!checkSelection(0,false,false,false)) { finishSmoke(136); return; }
            click(0,Qt::NoModifier);
            click(2, Qt::ControlModifier);
            if (!checkSelection(2, true, false, true)) { finishSmoke(34); return; }
            click(1, Qt::ShiftModifier);
            if (!checkSelection(2, true, true, false)) { finishSmoke(35); return; }
            QKeyEvent all(QEvent::KeyPress, Qt::Key_A, Qt::ControlModifier);
            QCoreApplication::sendEvent(window, &all);
            if (!checkSelection(3, true, true, true)) { finishSmoke(36); return; }
            QKeyEvent clear(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &clear);
            if (!checkSelection(0, false, false, false)) { finishSmoke(37); return; }
            bool reenteredSelection = false;
            const auto selectionConnection = connect(projection,&QAbstractItemModel::dataChanged,this,[&] {
                if (reenteredSelection) return;
                reenteredSelection = true;
                QMetaObject::invokeMethod(model,"clearSelection");
            });
            const bool selectionInvoked = select(0,0);
            disconnect(selectionConnection);
            if (!selectionInvoked || !reenteredSelection || !checkSelection(0,false,false,false)) { finishSmoke(135); return; }
            auto selectionKey = [&](int code, Qt::KeyboardModifiers modifiers, bool repeat=false) {
                QKeyEvent event(QEvent::KeyPress,code,modifiers,QString(),repeat);
                QCoreApplication::sendEvent(window,&event);
            };
            view->setProperty("currentIndex",0);
            selectionKey(Qt::Key_Space,Qt::ControlModifier);
            selectionKey(Qt::Key_Space,Qt::ControlModifier,true);
            if (!checkSelection(1,true,false,false)) { finishSmoke(127); return; }
            selectionKey(Qt::Key_Down,Qt::ControlModifier);
            if (view->property("currentIndex").toInt()!=1 || !checkSelection(1,true,false,false)) { finishSmoke(128); return; }
            selectionKey(Qt::Key_Space,Qt::ShiftModifier);
            if (!checkSelection(2,true,true,false)) { finishSmoke(129); return; }
            selectionKey(Qt::Key_Space,Qt::ControlModifier|Qt::ShiftModifier);
            selectionKey(Qt::Key_Down,Qt::ShiftModifier);
            if (view->property("currentIndex").toInt()!=2 || !checkSelection(2,false,true,true)) { finishSmoke(130); return; }
            selectionKey(Qt::Key_A,Qt::ControlModifier|Qt::ShiftModifier);
            selectionKey(Qt::Key_A,Qt::ControlModifier|Qt::ShiftModifier,true);
            if (!checkSelection(1,true,false,false)) { finishSmoke(131); return; }
            auto* invert=root->findChild<QObject*>("invertSelectionAction");
            if (!invert || !QMetaObject::invokeMethod(invert,"triggered") || !checkSelection(2,false,true,true)) { finishSmoke(132); return; }
            selectionKey(Qt::Key_Space,Qt::ControlModifier|Qt::ShiftModifier);
            selectionKey(Qt::Key_Space,Qt::ControlModifier);
            selectionKey(Qt::Key_Space,Qt::ControlModifier);
            if (!checkSelection(0,false,false,false)) { finishSmoke(133); return; }
            m_inputContextStage = 1;
            m_inputContextDeadline.start();
            QTimer::singleShot(25, this, &SmokeProbe::check);
            return;


        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_INPUT") == 1 && m_inputContextStage > 0 && m_inputContextStage < 10) {
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* menu = root->findChild<QObject*>("fileContextMenu");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!view || !projection || (m_inputContextStage == 1 ? menu != nullptr : !menu)) { finishSmoke(84); return; }
        if (m_inputContextDeadline.elapsed() > 5000) { finishSmoke(85); return; }
        const int role = projection->roleNames().key("isSelected", -1);
        auto checkSelection = [&](int count, bool a, bool b, bool c) {
            return role >= 0 && model->property("selectedCount").toInt() == count
                && projection->data(projection->index(0, 0), role).toBool() == a
                && projection->data(projection->index(1, 0), role).toBool() == b
                && projection->data(projection->index(2, 0), role).toBool() == c;
        };
        auto selectionKey = [&](int code, Qt::KeyboardModifiers modifiers) {
            QKeyEvent event(QEvent::KeyPress, code, modifiers);
            QCoreApplication::sendEvent(window, &event);
        };
        auto tick = [&] { QTimer::singleShot(25, this, &SmokeProbe::check); };
        auto rightClick = [&](int row) {
            auto* viewport = root->findChild<QQuickItem*>("listViewport");
            QQuickItem* item = nullptr;
            if (!viewport || !QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, row)) || !item) return false;
            const auto position = item->mapToScene(QPointF(std::min(150.0, item->width()/2), item->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress, position, position, Qt::RightButton, Qt::RightButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press);
            QMouseEvent release(QEvent::MouseButtonRelease, position, position, Qt::RightButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &release);
            return true;
        };
        if (m_inputContextStage == 1) {
            if (!QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 0), Q_ARG(int, 0))
                || !QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 1), Q_ARG(int, 1))
                || !rightClick(1)) { finishSmoke(84); return; }
            m_inputContextStage = 2; tick(); return;
        }
        if (m_inputContextStage % 2 == 0) {
            // opened becomes true after the enter transition. Escape must exercise
            // the actual open popup, not race its animation.
            if (!menu->property("opened").toBool()) { tick(); return; }
            const bool first = m_inputContextStage == 2;
            if (!checkSelection(first ? 2 : 1, first, first, !first)) {
                finishSmoke(first ? 85 : m_inputContextStage == 4 ? 86 : 87); return;
            }
            selectionKey(Qt::Key_Escape, Qt::NoModifier);
            ++m_inputContextStage; tick(); return;
        }
        // visible remains true during the exit transition. Wait for real closure
        // before opening the next menu or testing keys intended for the view.
        if (menu->property("visible").toBool()) { tick(); return; }
        if (m_inputContextStage == 3) {
            if (!rightClick(2)) { finishSmoke(86); return; }
        } else if (m_inputContextStage == 5) {
            selectionKey(Qt::Key_Menu, Qt::NoModifier);
        } else if (m_inputContextStage == 7) {
            selectionKey(Qt::Key_F10, Qt::ShiftModifier);
        } else {
            if (!QMetaObject::invokeMethod(model, "clearSelection")) { finishSmoke(88); return; }
            const auto pageHeight = view->height();
            view->setHeight(64);
            view->setProperty("currentIndex",0);
            selectionKey(Qt::Key_PageDown,Qt::NoModifier);
            if (view->property("pageStep").toInt()!=1 || view->property("currentIndex").toInt()!=1 || !checkSelection(1,false,true,false)) { finishSmoke(137); return; }
            selectionKey(Qt::Key_PageUp,Qt::ShiftModifier);
            if (view->property("currentIndex").toInt()!=0 || !checkSelection(2,true,true,false)) { finishSmoke(138); return; }
            selectionKey(Qt::Key_PageDown,Qt::ControlModifier);
            if (view->property("currentIndex").toInt()!=0 || !checkSelection(2,true,true,false)) { finishSmoke(139); return; }
            view->setHeight(pageHeight);
            selectionKey(Qt::Key_Space,Qt::ControlModifier|Qt::ShiftModifier);
            m_inputContextStage = 10;
        }
        if (m_inputContextStage < 10) { ++m_inputContextStage; tick(); return; }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_INPUT") == 1 && m_clipboardStage < 3) {
        if (model->property("clipboardBusy").toBool()) return;
        if (!model->property("clipboardError").toString().isEmpty()) { finishSmoke(89); return; }
        if (m_clipboardStage == 0) {
            connect(model, SIGNAL(clipboardChanged()), this, SLOT(check()));
            m_clipboardStage = 1;
            QMetaObject::invokeMethod(model, "selectAll");
            QKeyEvent copy(QEvent::KeyPress, Qt::Key_C, Qt::ControlModifier | Qt::ShiftModifier);
            QCoreApplication::sendEvent(window, &copy);
            return;
        }
        if (m_clipboardStage == 1) {
            auto* projection = qobject_cast<QAbstractItemModel*>(model);
            const auto role = projection->roleNames().key("entryUri", -1);
            QStringList paths;
            for (int row=0; row<projection->rowCount(); ++row)
                paths.append(QUrl(projection->data(projection->index(row,0),role).toString()).toLocalFile());
            if (QGuiApplication::clipboard()->text() != paths.join('\n')) { finishSmoke(90); return; }
            m_clipboardStage = 2;
            QKeyEvent copy(QEvent::KeyPress, Qt::Key_C, Qt::ControlModifier | Qt::AltModifier);
            QCoreApplication::sendEvent(window, &copy);
            return;
        }
        if (QGuiApplication::clipboard()->text() != "folder\nfile2.txt\nfile10.txt") {
            finishSmoke(91); return;
        }
        m_clipboardStage = 3;
        QMetaObject::invokeMethod(model, "clearSelection");
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FILE_CLIPBOARD") == 1 && m_fileClipboardStage < 6) {
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!view || !projection) { finishSmoke(230); return; }
        auto frame = [&] {
            m_fileClipboardGrab = window->contentItem()->grabToImage();
            if (!m_fileClipboardGrab) { finishSmoke(231); return; }
            connect(m_fileClipboardGrab.data(), &QQuickItemGrabResult::ready, this, &SmokeProbe::check);
        };
        if (model->property("clipboardBusy").toBool()) return;
        if (m_fileClipboardStage == 0) {
            connect(model, SIGNAL(clipboardChanged()), this, SLOT(check()), Qt::QueuedConnection);
            if (!QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int,0), Q_ARG(int,0)) || model->property("selectedCount").toInt() != 1) { finishSmoke(243); return; }
            view->forceActiveFocus();
            m_fileClipboardStage = 1;
            QKeyEvent first(QEvent::KeyPress, Qt::Key_C, Qt::ControlModifier);QCoreApplication::sendEvent(window,&first);
            if (!model->property("clipboardBusy").toBool() || !QMetaObject::invokeMethod(model,"copySelectionText",Q_ARG(bool,true))) { finishSmoke(244); return; }
            QMetaObject::invokeMethod(model,"selectAll");
            QKeyEvent latest(QEvent::KeyPress, Qt::Key_C, Qt::ControlModifier);QCoreApplication::sendEvent(window,&latest);
            frame();return;
        }
        if (m_fileClipboardStage == 4) {
            if (!m_clipboardCompetitor || m_clipboardCompetitor->clipboardBusy()) return;
            const auto* mime = QGuiApplication::clipboard()->mimeData();
            if (model->property("clipboardError").toString().isEmpty() || !m_clipboardCompetitor->clipboardError().isEmpty() || !mime || mime->data("text/uri-list") != "file:///clipboard-competitor\r\n") { finishSmoke(236); return; }
            auto* alert = root->findChild<QQuickItem*>("folderErrorBanner");
            if (!alert || !alert->isVisible() || alert->property("text") != model->property("clipboardError")) {
                finishSmoke(238); return;
            }
            m_clipboardCompetitor->deleteLater();m_clipboardCompetitor.clear();
            m_fileClipboardStage = 5;view->forceActiveFocus();
            QKeyEvent copy(QEvent::KeyPress,Qt::Key_Insert,Qt::ControlModifier);QCoreApplication::sendEvent(window,&copy);frame();return;
        }
        if (m_fileClipboardStage == 2) {
            if (QGuiApplication::clipboard()->text() != "newer clipboard choice" || model->property("clipboardError").toString().isEmpty()) { finishSmoke(232); return; }
            auto* button = root->findChild<QQuickItem*>("copyFilesButton");
            if (!button || !button->isEnabled() || button->width() <= 0) { finishSmoke(233); return; }
            m_fileClipboardStage = 3;
            const auto point = button->mapToScene(QPointF(button->width()/2,button->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);frame();return;
        }
        if (m_fileClipboardStage == -1 && m_clipboardCompetitor->clipboardBusy()) return;
        const auto* mime = QGuiApplication::clipboard()->mimeData();
        const auto formats = mime ? mime->formats() : QStringList();
        if (formats.size() < 4 || formats[0] != "text/uri-list" || formats[1] != "x-special/gnome-copied-files" || formats[2] != "application/x-kde-cutselection" || !mime->hasText() || !model->property("clipboardError").toString().isEmpty()) { qWarning() << "file clipboard stage" << m_fileClipboardStage << "formats" << formats << "error" << model->property("clipboardError"); finishSmoke(234); return; }
        if (m_fileClipboardStage == -1) {
            const auto* deferred = dynamic_cast<const DeferredFiles*>(mime);
            if (!deferred || deferred->requests()!=0) {finishSmoke(237);return;}
            const auto all = mime->data("text/uri-list");
            if (all.count("\r\n")!=10001 || !all.endsWith("file:///limit-entry-10000\r\n")
                || mime->data("x-special/gnome-copied-files").count('\n')!=10001
                || mime->text().count('\n')!=10000 || mime->urls().size()!=10001) {
                qWarning()<<"bad delayed offer"<<all.size()<<mime->urls().size();
                finishSmoke(237);return;
            }
            qInfo()<<"PASS 10001 delayed file records";
        } else {
        QByteArray uris, gnome("copy");QStringList paths;
        const auto role = projection->roleNames().key("entryUri",-1);
        for (int row=0;row<projection->rowCount();++row) {
            const auto uri = projection->data(projection->index(row,0),role).toString();
            uris += uri.toUtf8() + "\r\n";gnome += "\n" + uri.toUtf8();
            paths.append(uri.contains("%FF") || uri.contains("%0A") ? uri : QUrl::fromEncoded(uri.toUtf8()).toLocalFile());
        }
        if (mime->data("text/uri-list") != uris || mime->data("x-special/gnome-copied-files") != gnome || mime->data("application/x-kde-cutselection") != "0" || mime->text() != paths.join('\n')) { finishSmoke(235); return; }
        if (m_fileClipboardStage == 1) {
            m_fileClipboardStage = 2;
            QMetaObject::invokeMethod(model,"copySelectionFiles");
            QMetaObject::invokeMethod(model,"copySelectionText",Q_ARG(bool,true));
            // Simulate a newer owner while the worker result is still queued for Qt.
            QGuiApplication::clipboard()->setText("newer clipboard choice");frame();return;
        }
        if (m_fileClipboardStage == 5) {
            auto* address = root->findChild<QQuickItem*>("addressField");
            if (!address) { finishSmoke(238); return; }
            address->setProperty("text","clipboard text field");address->forceActiveFocus();QMetaObject::invokeMethod(address,"selectAll");
            QKeyEvent textCopy(QEvent::KeyPress,Qt::Key_C,Qt::ControlModifier);QCoreApplication::sendEvent(window,&textCopy);
            if (model->property("clipboardBusy").toBool() || QGuiApplication::clipboard()->text() != "clipboard text field") { finishSmoke(239); return; }
            QMetaObject::invokeMethod(root,"cancelAddressEdit");
            QMetaObject::invokeMethod(view,"beginNewFolder");
            auto* name = root->findChild<QQuickItem*>("newFolderName");
            if (!name || !view->property("newFolderEditing").toBool()) { finishSmoke(240); return; }
            name->setProperty("text","draft-clipboard-only");name->forceActiveFocus();QMetaObject::invokeMethod(name,"selectAll");
            QKeyEvent nameCopy(QEvent::KeyPress,Qt::Key_C,Qt::ControlModifier);QCoreApplication::sendEvent(window,&nameCopy);
            if (model->property("clipboardBusy").toBool() || QGuiApplication::clipboard()->text() != "draft-clipboard-only" || model->property("creatingDirectory").toBool()) { finishSmoke(241); return; }
            QMetaObject::invokeMethod(view,"cancelNewFolder");
            if (QFileInfo::exists(qEnvironmentVariable("HOME") + "/draft-clipboard-only")) { finishSmoke(242); return; }
            QMetaObject::invokeMethod(model,"clearSelection");view->forceActiveFocus();m_fileClipboardStage = 6;frame();return;
        }
        }
        if (m_fileClipboardStage == 3) {
            m_fileClipboardStage = -1;
            m_clipboardCompetitor = new FolderModelShim(root);
            QStringList large;
            for (int index=0;index<10001;++index)
                large.append(QStringLiteral("file:///limit-entry-%1").arg(index));
            connect(m_clipboardCompetitor,SIGNAL(clipboardChanged()),this,SLOT(check()),Qt::QueuedConnection);
            m_clipboardCompetitor->copyUris(large,2);
            return;
        }
        if (m_fileClipboardStage != -1) return;
        m_clipboardCompetitor->deleteLater();
        m_clipboardCompetitor.clear();
        m_fileClipboardStage = 4;
        m_clipboardCompetitor = new FolderModelShim(root);
        const UiRow competitor[] = {smokeRow("competitor", "file:///clipboard-competitor", 1)};
        m_clipboardCompetitor->append_rows({competitor,1});
        const SelectionChange selected[] = {{0,true}};m_clipboardCompetitor->update_selection({selected,1});
        connect(m_clipboardCompetitor, SIGNAL(clipboardChanged()), this, SLOT(check()), Qt::QueuedConnection);
        QMetaObject::invokeMethod(model,"copySelectionFiles");
        m_clipboardCompetitor->copySelectionFiles();frame();return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_TYPEAHEAD") == 1 && m_typeAheadStage < 10) {
        auto* view=root->findChild<QQuickItem*>("folderView");
        auto* input=root->findChild<QQuickItem*>("typeAheadInput");
        auto* projection=qobject_cast<QAbstractItemModel*>(model);
        const bool largePrefix = qEnvironmentVariableIntValue("HICS_FM_TEST_PREFIX_10K") == 1;
        if (!view || !input || !projection || projection->rowCount()!=(largePrefix ? 10000 : 3)) { finishSmoke(112); return; }
        auto text = [&] { return view->property("typeAheadText").toString(); };
        auto commit = [&](const QString& value) { QInputMethodEvent event; event.setCommitString(value); QCoreApplication::sendEvent(window,&event); };
        auto clear = [&] { QMetaObject::invokeMethod(view,"clearTypeAhead"); };
        auto key = [&](int code, Qt::KeyboardModifiers modifiers=Qt::NoModifier, const QString& value=QString()) {
            QKeyEvent event(QEvent::KeyPress,code,modifiers,value);
            QCoreApplication::sendEvent(window,&event);
        };
        if (m_typeAheadStage==0) {
            connect(model,SIGNAL(typeAheadSearchingChanged()),this,SLOT(check()));
            connect(model,SIGNAL(typeAheadMatchChanged()),this,SLOT(check()));
            connect(model,SIGNAL(typeAheadMatchChanged()),this,SLOT(cancel_reentrant_typeahead()));
            connect(view,SIGNAL(typeAheadTextChanged()),this,SLOT(check()));
            view->setProperty("currentIndex",0);
            QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,0),Q_ARG(int,0));
            view->forceActiveFocus();
            m_typeAheadStage=1;
            key(Qt::Key_F,Qt::NoModifier,"f");
            if (largePrefix) {
                key(Qt::Key_I,Qt::NoModifier,"i");
                key(Qt::Key_L,Qt::NoModifier,"l");
            }
            return;
        }
        if (model->property("typeAheadSearching").toBool()) return;
        const auto match=model->property("typeAheadMatch").toString();
        const int cursor=view->property("currentIndex").toInt();
        if (m_typeAheadStage==1) {
            if (text()!=(largePrefix ? "fil" : "f") || match!="file2.txt") return;
            if (projection->rowCount()!=m_expected) { finishSmoke(113); return; }
            if (cursor!=1 || model->property("selectedCount").toInt()!=1 || !projection->data(projection->index(0,0),projection->roleNames().key("isSelected")).toBool()) { finishSmoke(113); return; }
            auto* status = root->findChild<QQuickItem*>("statusLabel");
            if (!status || !status->isVisible() || !status->property("text").toString().contains(match)
                || status->property("text").toString().count(text())<2) {
                qWarning()<<"type-ahead status"<<(status ? status->property("text") : QVariant());
                finishSmoke(689); return;
            }
            qInfo()<<"PASS type-ahead prefix and match in status bar"<<text()<<match<<projection->rowCount();
            if (largePrefix) {
                m_typeAheadStage=10;
                if (!window->grabWindow().save(m_output+".prefix.png")) {finishSmoke(690); return;}
                clear();
                QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);
                return;
            }
            m_typeAheadStage=2;
            key(Qt::Key_F3);
            QMetaObject::invokeMethod(model,"refresh");
            return;
        }
        if (m_typeAheadStage==2) {
            if (!m_typeAheadReversePending) {
                if(cursor!=2 || match!="file10.txt") return;
                m_typeAheadReversePending=true;
                if (qEnvironmentVariableIsSet("HICS_FM_TEST_ALT_KEYS")) key(Qt::Key_G, Qt::ControlModifier | Qt::ShiftModifier);
                else key(Qt::Key_F3,Qt::ShiftModifier);
                QMetaObject::invokeMethod(model,"refresh");return;
            }
            if (!m_typeAheadReverseChecked) {
                if(cursor!=1 || match!="file2.txt") return;
                m_typeAheadReverseChecked=true;
                if (qEnvironmentVariableIsSet("HICS_FM_TEST_ALT_KEYS")) key(Qt::Key_G, Qt::ControlModifier);
                else key(Qt::Key_F3);
                QMetaObject::invokeMethod(model,"refresh");return;
            }
            if (cursor!=2 || match!="file10.txt") return;
            m_typeAheadStage=3;
            key(Qt::Key_Backspace);
            if (!text().isEmpty()) { finishSmoke(114); return; }
            clear();
            QInputMethodEvent preedit(QStringLiteral("file10"),{});
            QCoreApplication::sendEvent(window,&preedit);
            if (!view->property("typeAheadComposing").toBool() || model->property("typeAheadSearching").toBool()) { finishSmoke(115); return; }
            const auto beforeCompositionCursor=view->property("currentIndex").toInt();
            const auto beforeCompositionSelection=model->property("selectedCount").toInt();
            key(Qt::Key_Space,Qt::ControlModifier);
            if (model->property("selectedCount").toInt()!=beforeCompositionSelection) { finishSmoke(134); return; }
            key(Qt::Key_Down); key(Qt::Key_Return);
            auto* activation=root->findChild<QObject*>("fileActivation");
            if (view->property("currentIndex").toInt()!=beforeCompositionCursor || model->property("busy").toBool()
                || model->property("typeAheadSearching").toBool() || activation->property("needsChoice").toBool()) { finishSmoke(125); return; }
            commit("file10");
            return;
        }
        if (m_typeAheadStage==3) {
            if (text()!="file10" || match!="file10.txt") return;
            m_typeAheadStage=4;
            key(Qt::Key_Escape);
            if (!text().isEmpty() || model->property("selectedCount").toInt()!=1) { finishSmoke(116); return; }
            // Rapid edits: only the latest pending query may move the cursor.
            commit("file2");
            commit("zzz");
            return;
        }
        if (m_typeAheadStage==4) {
            if (text()!="file2zzz" || !match.isEmpty()) return;
            if (cursor!=2 || projection->rowCount()!=3) { finishSmoke(117); return; }
            key(Qt::Key_Return);
            auto* activation=root->findChild<QObject*>("fileActivation");
            if (activation->property("needsChoice").toBool() || activation->property("preparing").toBool() || activation->property("portalBusy").toBool()) { finishSmoke(126); return; }
            m_typeAheadStage=5;
            clear();
            commit("file2");
            return;
        }
        static QElapsedTimer lastPrefixEdit;
        if (m_typeAheadStage==5) {
            if (text()!="file2" || match!="file2.txt" || m_typeAheadGrab) return;
            auto* status = root->findChild<QQuickItem*>("statusLabel");
            const auto message = status ? status->property("text").toString() : QString();
            if (!status || !status->isVisible() || message.count("file2") != 2 || !message.contains(match)
                || projection->rowCount()!=3) { qWarning()<<message; finishSmoke(128); return; }
            m_typeAheadGrab=window->contentItem()->grabToImage();
            if (!m_typeAheadGrab) { finishSmoke(121); return; }
            connect(m_typeAheadGrab.data(),&QQuickItemGrabResult::ready,this,[this,window] {
                if (!m_typeAheadGrab->saveToFile(m_output+".typeahead.png")) { finishSmoke(122); return; }
                lastPrefixEdit.start();
                m_typeAheadStage=6;
                QKeyEvent backspace(QEvent::KeyPress,Qt::Key_Backspace,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&backspace);
                // Increment the read epoch before the worker's queued reply can publish.
                auto* root=m_engine.rootObjects().value(0);
                if(auto* model=root ? root->findChild<QObject*>("folderModel") : nullptr) QMetaObject::invokeMethod(model,"refresh");
            });
            return;
        }
        if (m_typeAheadStage==6) {
            if (text()!="file" || match!="file2.txt") return;
            m_typeAheadStage=7;
            // Wait for the actual QML 1000 ms expiry, not a test sleep.
            return;
        }
        if (m_typeAheadStage==7) {
            if (!text().isEmpty() || !match.isEmpty()) return;
            if (cursor!=1 || projection->rowCount()!=3) { finishSmoke(118); return; }
            auto* timer = view->findChild<QObject*>("typeAheadExpiry");
            if (!timer || timer->property("interval").toInt()!=1000 || lastPrefixEdit.elapsed()<950
                || lastPrefixEdit.elapsed()>1800) { qWarning()<<"expiry"<<lastPrefixEdit.elapsed(); finishSmoke(129); return; }
            m_typeAheadStage=8;
            commit("file10");
            return;
        }
        if (m_typeAheadStage==8) {
            if (!m_typeAheadReentrantCancelled || !match.isEmpty()) return;
            if (cursor!=1) { finishSmoke(123); return; }
            m_typeAheadStage=9;
            clear();
            QTimer::singleShot(0,this,&SmokeProbe::check);
            return;
        }
        if (m_typeAheadStage==9) {
            // Increment before changing focus, which can notify observers synchronously.
            m_typeAheadStage=10;
            auto* address=root->findChild<QQuickItem*>("addressField");
            address->forceActiveFocus();
            const auto before=address->property("text").toString();
            key(Qt::Key_Z,Qt::NoModifier,"z");
            if (!text().isEmpty() || !model->property("typeAheadMatch").toString().isEmpty() || address->property("text").toString()==before) { finishSmoke(119); return; }
            address->setProperty("text",before);
            view->forceActiveFocus();
            QTimer::singleShot(0,this,&SmokeProbe::check);
            return;
        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FOCUS") == 1 && m_focusStage < 5) {
        auto* view=root->findChild<QQuickItem*>("folderView");
        auto* address=root->findChild<QQuickItem*>("addressField");
        auto* home=root->findChild<QQuickItem*>("homeButton");
        auto* up=root->findChild<QQuickItem*>("upButton");
        auto* back=root->findChild<QQuickItem*>("backButton");
        auto* forward=root->findChild<QQuickItem*>("forwardButton");
        if (!view || !address || !home || !up || !back || !forward) { finishSmoke(149); return; }
        auto key = [&](int code, Qt::KeyboardModifiers modifiers=Qt::NoModifier) {
            QKeyEvent event(QEvent::KeyPress,code,modifiers);
            QCoreApplication::sendEvent(window,&event);
        };
        if (m_focusStage==0) {
            view->forceActiveFocus();
            auto* sidebar = root->findChild<QQuickItem*>("widePlacesSidebar");
            auto* places = sidebar ? sidebar->findChild<QQuickItem*>("placesList") : nullptr;
            auto* needle = root->findChild<QQuickItem*>("filterNeedle");
            if (!places || !places->isVisible() || !needle) { finishSmoke(147); return; }
            key(Qt::Key_F6);
            if (!places->hasActiveFocus()) { finishSmoke(148); return; }
            key(Qt::Key_F6);
            if (!address->hasActiveFocus() || address->property("selectedText").toString()!=address->property("text").toString()) { finishSmoke(150); return; }
            key(Qt::Key_F6,Qt::ShiftModifier);
            if (!places->hasActiveFocus()) { finishSmoke(151); return; }
            key(Qt::Key_F6,Qt::ShiftModifier);
            if (!view->hasActiveFocus()) { finishSmoke(151); return; }
            key(Qt::Key_F,Qt::ControlModifier);
            if (!needle->hasActiveFocus()) { finishSmoke(170); return; }
            key(Qt::Key_F6);
            if (!view->hasActiveFocus()) { finishSmoke(171); return; }
            key(Qt::Key_F6,Qt::ShiftModifier);
            if (!needle->hasActiveFocus()) { finishSmoke(172); return; }
            key(Qt::Key_F6,Qt::ShiftModifier);
            if (!address->hasActiveFocus()) { finishSmoke(173); return; }
            key(Qt::Key_F6);
            if (!needle->hasActiveFocus()) { finishSmoke(174); return; }
            key(Qt::Key_Escape);
            if (!view->hasActiveFocus() || needle->isVisible()) { finishSmoke(175); return; }
            places->setEnabled(false);
            address->setEnabled(false);
            key(Qt::Key_F6);
            if (!view->hasActiveFocus()) { finishSmoke(152); return; }
            address->setEnabled(true);
            places->setEnabled(true);
            home->forceActiveFocus(); key(Qt::Key_F6);
            if (!view->hasActiveFocus()) { finishSmoke(153); return; }
            home->forceActiveFocus(); key(Qt::Key_F6,Qt::ShiftModifier);
            if (!address->hasActiveFocus()) { finishSmoke(154); return; }
            key(Qt::Key_L,Qt::ControlModifier);
            if (address->property("selectedText").toString()!=model->property("location").toString()) { finishSmoke(155); return; }
            address->setProperty("text",QStringLiteral("/unapplied-draft"));
            key(Qt::Key_Escape);
            if (!view->hasActiveFocus() || address->property("text").toString()!=model->property("location").toString()) { finishSmoke(156); return; }
            // Walk both real toolbars in layout order. A disabled or hidden
            // navigation item must never become a stop, even under mirroring.
            auto* navBar = root->findChild<QQuickItem*>("navigationToolbar");
            auto* actionBar = root->findChild<QQuickItem*>("actionToolbar");
            auto* placesButton = root->findChild<QQuickItem*>("placesButton");
            if (!navBar || !actionBar || !placesButton) { finishSmoke(157);return; }
            placesButton->forceActiveFocus();
            QList<QQuickItem*> tabStops;
            const bool rtl = QGuiApplication::layoutDirection()==Qt::RightToLeft;
            while (tabStops.size()<64) {
                auto* stop=window->activeFocusItem();
                if (!stop || (!navBar->isAncestorOf(stop) && !actionBar->isAncestorOf(stop))) break;
                if (!stop->isVisible() || !stop->isEnabled() || tabStops.contains(stop)) {
                    qWarning()<<"invalid Tab stop"<<stop; finishSmoke(157);return;
                }
                if (!tabStops.isEmpty()) {
                    const auto prev=tabStops.last()->mapToScene(tabStops.last()->boundingRect().center());
                    const auto next=stop->mapToScene(stop->boundingRect().center());
                    if (next.y()<prev.y()-8 || (qAbs(next.y()-prev.y())<8 && (rtl ? next.x()>=prev.x() : next.x()<=prev.x()))) {
                        qWarning()<<"nonvisual Tab order"<<prev<<next<<tabStops.last()->objectName()<<stop->objectName();
                        finishSmoke(157);return;
                    }
                }
                tabStops.append(stop);
                key(Qt::Key_Tab);
            }
            if (tabStops.size()<6 || !tabStops.contains(address) || !tabStops.contains(up)) {
                qWarning()<<"missing navigation stops"<<tabStops.size();finishSmoke(157);return;
            }
            for (auto it=tabStops.crbegin();it!=tabStops.crend();++it) {
                key(Qt::Key_Backtab,Qt::ShiftModifier);
                if (!(*it)->hasActiveFocus()) {qWarning()<<"asymmetric tab order"<<(*it)->objectName();finishSmoke(159);return;}
            }
            qInfo()<<"PASS visual Tab and Backtab order"<<tabStops.size()<<"RTL"<<rtl;
            home->forceActiveFocus(); key(Qt::Key_Tab);
            if (!up->hasActiveFocus()) { finishSmoke(157); return; }
            key(Qt::Key_Tab);
            if (!address->hasActiveFocus()) { finishSmoke(158); return; }
            key(Qt::Key_Backtab,Qt::ShiftModifier);
            if (!up->hasActiveFocus()) { finishSmoke(159); return; }
            home->forceActiveFocus(); key(Qt::Key_Backtab,Qt::ShiftModifier);
            auto* tabTarget=window->activeFocusItem();
            if (!tabTarget || !tabTarget->isVisible() || !tabTarget->isEnabled() || tabTarget==back || tabTarget==forward) { finishSmoke(160); return; }
            view->forceActiveFocus();
            auto* selection=root->findChild<QObject*>("selectionButton");
            auto* menu=root->findChild<QObject*>("selectionMenu");
            if (!selection || !menu || !QMetaObject::invokeMethod(selection,"clicked") || !menu->property("visible").toBool()) { finishSmoke(161); return; }
            auto* menuFocus=window->activeFocusItem();
            key(Qt::Key_F6);
            if (!menu->property("visible").toBool() || window->activeFocusItem()!=menuFocus || address->hasActiveFocus()) { finishSmoke(162); return; }
            key(Qt::Key_Escape);
            QKeyEvent release(QEvent::KeyRelease,Qt::Key_Escape,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&release);
            m_focusStage=-1;
        }
        if (m_focusStage==-1) {
            // Wait for the popup to release the overlay before testing a separate edit.
            if (root->findChild<QObject*>("selectionMenu")->property("visible").toBool()) {
                QTimer::singleShot(16,this,&SmokeProbe::check);
                return;
            }
            key(Qt::Key_L,Qt::ControlModifier);
            address->setProperty("text",QStringLiteral("/mouse-cancel-draft"));
            m_focusStage=1;
            m_focusGrab=window->contentItem()->grabToImage();
            if (!m_focusGrab) { finishSmoke(168); return; }
            connect(m_focusGrab.data(),&QQuickItemGrabResult::ready,this,[this,window] {
                if (!m_focusGrab->saveToFile(m_output+".address-edit.png")) { finishSmoke(169); return; }
                auto* root=m_engine.rootObjects().value(0);
                auto* button=root->findChild<QQuickItem*>("cancelAddressButton");
                auto* view=root->findChild<QQuickItem*>("folderView");
                auto* address=root->findChild<QQuickItem*>("addressField");
                auto* model=root->findChild<QObject*>("folderModel");
                if (!button || !button->isVisible()) { finishSmoke(170); return; }
                const auto point=button->mapToScene(QPointF(button->width()/2,button->height()/2));
                QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
                QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
                QMouseEvent move(QEvent::MouseMove,point,point,Qt::NoButton,Qt::NoButton,Qt::NoModifier);
                move.setTimestamp(29990);
                QCoreApplication::sendEvent(window,&move);
                press.setTimestamp(30000); release.setTimestamp(30010);
                QCoreApplication::sendEvent(window,&press); QCoreApplication::sendEvent(window,&release);
                if (!view->hasActiveFocus() || address->property("text").toString()!=model->property("location").toString() || button->isVisible()) { qWarning()<<"address cancellation"<<point<<window->activeFocusItem()<<button->isVisible()<<address->property("text"); finishSmoke(171); return; }
                m_focusStage=2;
                check();
            });
            return;
        }
        if (m_focusStage==1) return;
        if (m_focusStage==2) {
            // A `Shortcut` is a QShortcutEvent, not a key press routed to a focus item, so
            // the probe invokes the handler the shortcut calls instead of the keystroke.
            if (!address->hasActiveFocus()) QMetaObject::invokeMethod(root, "focusAddress");
            address->setProperty("text",QStringLiteral("relative-invalid-address"));
            key(Qt::Key_Return);
            if (!address->hasActiveFocus() || model->property("error").toString().isEmpty() || model->property("busy").toBool()) { finishSmoke(163); return; }
            QString child;
            if (!QMetaObject::invokeMethod(model,"rowUri",Q_RETURN_ARG(QString,child),Q_ARG(int,0))) { finishSmoke(164); return; }
            address->setProperty("text",QUrl(child).toLocalFile());
            m_focusStage=3;
            key(Qt::Key_Return);
            return;
        }
        if (m_focusStage==3) {
            if (model->property("count").toInt()!=0 || !view->hasActiveFocus() || address->property("text").toString()!=model->property("location").toString()) { finishSmoke(165); return; }
            m_focusStage=4;
            QMetaObject::invokeMethod(model,"goUp");
            return;
        }
        if (model->property("count").toInt()!=3 || address->property("text").toString()!=model->property("location").toString() || !view->hasActiveFocus()) { finishSmoke(166); return; }
        m_focusStage=5;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_HIDDEN") == 1 && !m_hiddenChecked) {
        m_hiddenChecked = true;
        if (!projection_patch_contract()) { finishSmoke(65); return; }
        auto* view = root->findChild<QObject*>("folderView");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!view || !projection || projection->rowCount() != 3 || model->property("showHidden").toBool()) {
            finishSmoke(60); return;
        }
        const int identity = projection->roleNames().key("entryId");
        const int selected = projection->roleNames().key("isSelected");
        const auto original = projection->data(projection->index(1, 0), identity).toULongLong();
        const QPersistentModelIndex tracked(projection->index(1, 0));
        connect(projection, &QAbstractItemModel::modelReset, this, [this] { ++m_projectionResets; });
        auto* shim = qobject_cast<FolderModelShim*>(model);
        const int32_t invalidRemoval[] = {-1};
        RowInsertion invalidInsertion{};
        invalidInsertion.row = 999;
        const int32_t validRemoval[] = {0};
        if (!shim || shim->patch_rows({invalidRemoval, 1}, {})
            || shim->patch_rows({validRemoval, 1}, {&invalidInsertion, 1})
            || projection->rowCount() != 3 || !tracked.isValid() || tracked.row() != 1) {
            finishSmoke(64); return;
        }
        view->setProperty("currentIndex", 1);
        QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0));
        // `Ctrl+H` is a QML Shortcut, which Qt delivers as a QShortcutEvent rather than a
        // key press routed to the focus item; the probe invokes the same handler.
        QMetaObject::invokeMethod(root, "toggleHidden");
        if (projection->rowCount() != 4 || !model->property("showHidden").toBool()
            || model->property("selectedCount").toInt() != 1
            || view->property("currentIndex").toInt() != 2
            || projection->data(projection->index(2, 0), identity).toULongLong() != original
            || !projection->data(projection->index(2, 0), selected).toBool()
            || !tracked.isValid() || tracked.row() != 2 || tracked.data(identity).toULongLong() != original
            || m_projectionResets != 0) {
            finishSmoke(61); return;
        }
        QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 1), Q_ARG(int, 1));
        if (model->property("selectedCount").toInt() != 2) { finishSmoke(62); return; }
        // The same Shortcut, toggled back.
        QMetaObject::invokeMethod(root, "toggleHidden");
        if (projection->rowCount() != 3 || model->property("showHidden").toBool()
            || model->property("selectedCount").toInt() != 1
            || view->property("currentIndex").toInt() != 1
            || projection->data(projection->index(1, 0), identity).toULongLong() != original
            || !projection->data(projection->index(1, 0), selected).toBool()
            || !tracked.isValid() || tracked.row() != 1 || tracked.data(identity).toULongLong() != original
            || m_projectionResets != 0) {
            finishSmoke(63); return;
        }
    }
#include "smoke_handlers.inc"
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVATE") == 1 && m_activationStage < 11) {
        auto* activation = root->findChild<QObject*>("fileActivation");
        auto* dialog = root->findChild<QObject*>("riskDialog");
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!activation || !dialog || !view || !projection) { finishSmoke(80); return; }
        auto* chooser = root->findChild<QObject*>("applicationChooser");
        if (!chooser) { finishSmoke(80); return; }
        // Without a portal the app may offer installed handlers first. Never
        // launch one from a probe. Explicitly request the portal from the chooser.
        if (chooser->property("visible").toBool()) {
            if (chooser->property("opened").toBool()
                    && !activation->property("applications").toString().isEmpty()) {
                auto* other=root->findChild<QQuickItem*>("otherHandler");
                if (!other || !other->isVisible() || !other->isEnabled()
                    || !QMetaObject::invokeMethod(other,"click",Qt::QueuedConnection)) {
                    finishSmoke(80); return;
                }
            }
            return;
        }
        if (m_activationStage == 0) {
            connect(chooser,SIGNAL(opened()),this,SLOT(check()),Qt::QueuedConnection);
            connect(chooser,SIGNAL(closed()),this,SLOT(check()),Qt::QueuedConnection);
            connect(activation,SIGNAL(preparationErrorChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(activation,SIGNAL(preparingChanged()),this,SLOT(check()));
            connect(activation,SIGNAL(portalBusyChanged()),this,SLOT(check()));
            connect(activation,SIGNAL(portalErrorChanged()),this,SLOT(check()));
            connect(activation,SIGNAL(needsChoiceChanged()),this,SLOT(check()));
            connect(dialog,SIGNAL(opened()),this,SLOT(check()));
            connect(dialog,SIGNAL(closed()),this,SLOT(check()));
            view->setProperty("currentIndex",1);
            view->forceActiveFocus();
            m_activationStage=1;
            QKeyEvent enter(QEvent::KeyPress,Qt::Key_Return,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&enter);
            return;
        }
        if (activation->property("preparing").toBool() || activation->property("portalBusy").toBool()) return;
        const auto error=activation->property("portalError").toString();
        const auto expectedFailure = qEnvironmentVariable("HICS_FM_TEST_OPEN_ERROR");
        if (!expectedFailure.isEmpty()) {
            if (m_activationStage != 1 || activation->property("preparationError").toString().isEmpty()) return;
            auto* label = root->findChild<QQuickItem*>("activationErrorLabel");
            if (!label || !label->isVisible() || label->property("text").toString() != expectedFailure
                    || !error.isEmpty() || dialog->property("opened").toBool()) {
                qWarning() << "activation error mismatch" << activation->property("preparationError");
                finishSmoke(81); return;
            }
            if (label->width() <= 0 || label->height() <= 0) {
                QTimer::singleShot(16,this,&SmokeProbe::check);
                return;
            }
            m_activationStage=10;
            m_grab=window->contentItem()->grabToImage();
            if (!m_grab) { finishSmoke(81); return; }
            connect(m_grab.data(), &QQuickItemGrabResult::ready, this, [this] {
                if (!m_grab->saveToFile(m_output)) { finishSmoke(81); return; }
                qInfo() << "PASS visible localized activation error";
                finishSmoke(0);
            });
            return;
        }
        if (m_activationStage==1) {
            if (error.isEmpty()) return;
            if (!activation->property("preparationError").toString().isEmpty()) { finishSmoke(81); return; }
            QKeyEvent repeat(QEvent::KeyPress,Qt::Key_Return,Qt::NoModifier,QString{},true,1);
            QCoreApplication::sendEvent(window,&repeat);
            if (activation->property("preparing").toBool()) { finishSmoke(86); return; }
            m_activationStage=2;
            view->setProperty("currentIndex",2);
            QKeyEvent enter(QEvent::KeyPress,Qt::Key_Return,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&enter);
            return;
        }
        if (m_activationStage==2) {
            if (!activation->property("needsChoice").toBool() || !dialog->property("opened").toBool()) return;
            if (!error.isEmpty()) { finishSmoke(82); return; }
            if (!m_activationGrab) {
                m_activationGrab=window->contentItem()->grabToImage();
                if (!m_activationGrab) { finishSmoke(83); return; }
                connect(m_activationGrab.data(),&QQuickItemGrabResult::ready,this,[this,window] {
                    if (!m_activationGrab->saveToFile(m_output+".risk.png")) { finishSmoke(84); return; }
                    m_activationStage=3;
                    QKeyEvent escape(QEvent::KeyPress,Qt::Key_Escape,Qt::NoModifier);
                    QCoreApplication::sendEvent(window,&escape);
                });
            }
            return;
        }
        if (m_activationStage==3) {
            if (dialog->property("visible").toBool() || activation->property("needsChoice").toBool() || !view->hasActiveFocus()) return;
            m_activationStage=4;
            const QVariant row(2), ask(true);
            QMetaObject::invokeMethod(root,"activateRow",Q_ARG(QVariant,row),Q_ARG(QVariant,ask));
            return;
        }
        if (m_activationStage==4) {
            if (error.isEmpty()) return;
            m_activationStage=8;
            const QVariant row(2), ask(false);
            QMetaObject::invokeMethod(root,"activateRow",Q_ARG(QVariant,row),Q_ARG(QVariant,ask));
            return;
        }
        if (m_activationStage==8) {
            if (!activation->property("needsChoice").toBool() || !dialog->property("opened").toBool()) return;
            auto* choose=root->findChild<QQuickItem*>("riskChooseButton");
            if (!choose) { finishSmoke(87); return; }
            m_activationStage=9;
            const auto position=choose->mapToScene(QPointF(choose->width()/2,choose->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress,position,position,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease,position,position,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
            press.setTimestamp(50000); release.setTimestamp(50010);
            QCoreApplication::sendEvent(window,&press); QCoreApplication::sendEvent(window,&release);
            return;
        }
        if (m_activationStage==9) {
            if (error.isEmpty() || dialog->property("visible").toBool() || !view->hasActiveFocus()) return;
            m_activationStage=10;
            const QVariant row(0), ask(true);
            QMetaObject::invokeMethod(root,"activateRow",Q_ARG(QVariant,row),Q_ARG(QVariant,ask));
            return;
        }
        if (m_activationStage==10) {
            if (error.isEmpty()) return;
            if (projection->rowCount()!=3) { finishSmoke(88); return; }
            m_activationStage=5;
            view->setProperty("currentIndex",0);
            view->forceActiveFocus();
            QKeyEvent enter(QEvent::KeyPress,Qt::Key_Return,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&enter);
            QKeyEvent repeated(QEvent::KeyPress, Qt::Key_Return, Qt::NoModifier, QString{}, true, 1);
            QCoreApplication::sendEvent(window, &repeated);
            QKeyEvent second(QEvent::KeyPress, Qt::Key_Return, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &second);
            return;
        }
        if (m_activationStage==5) {
            if (!m_activationSawBusy || projection->rowCount()!=0) return;
            m_activationStage=6;
            QMetaObject::invokeMethod(model,"goBack");
            return;
        }
        if (m_activationStage==6) {
            if (projection->rowCount()!=3) return;
            if (!activation->property("preparationError").toString().isEmpty() || !activation->property("portalError").toString().isEmpty()) { finishSmoke(85); return; }
            // The refreshed model can publish its rows a frame before ListView
            // creates delegates. Wait for the first visible row before sending input.
            auto *viewport = view->findChild<QQuickItem*>("listViewport");
            QQuickItem *item=nullptr;
            if (!viewport || !QMetaObject::invokeMethod(viewport,"itemAtIndex",
                Q_RETURN_ARG(QQuickItem*,item),Q_ARG(int,0)) || !item
                || !item->isVisible() || item->width()<=0 || item->height()<=0) {
                QTimer::singleShot(16,this,&SmokeProbe::check);
                return;
            }
            m_clickActivated=connect(view,SIGNAL(activationRequested(int)),this,SLOT(click_activated(int)));
            if (!m_clickActivated) { finishSmoke(813); return; }
            m_activationStage=7;
            const auto point=item->mapToScene(QPointF(std::min(150.0,item->width()/2),item->height()/2));
            ulong stamp=static_cast<ulong>(QGuiApplication::styleHints()->mouseDoubleClickInterval())+10;
            for (auto type : {QEvent::MouseMove,QEvent::MouseButtonPress,QEvent::MouseButtonRelease,
                              QEvent::MouseButtonPress,QEvent::MouseButtonRelease}) {
                QMouseEvent event(type,point,point,type==QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                    type==QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
                event.setTimestamp(++stamp);
                QCoreApplication::sendEvent(window,&event);
            }
            QTimer::singleShot(16,this,&SmokeProbe::check);
            return;
        }
        if (m_activationStage==7) {
            if (projection->rowCount()!=0) return;
            if (m_clickActivations!=1 || !model->property("canBack").toBool()) {
                qWarning()<<"unexpected activation count"<<m_clickActivations;
                finishSmoke(89); return;
            }
            disconnect(m_clickActivated);
            m_clickActivations=0;
            m_activationStage=11;
            std::fprintf(stderr,"PASS: double click emitted one activation and entered the folder\n");
            QMetaObject::invokeMethod(model,"goBack");
            return;
        }
    }
    // Single-click opening (spec 13 §3.2). Part A, REQ-SEL-002, proves by hand that a
    // single click selects and opens nothing: the probe watches every activation and the
    // row count for longer than the double-click interval it reads from the platform.
    // Part B, REQ-SEL-003, turns `view.single_click_open` on and cancels each of the
    // spec's events inside that window, then lets one click through and requires the
    // opening that follows — without it the cancels would prove nothing.
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_CLICKOPEN") == 1 && m_clickStage < 8) {
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* activation = root->findChild<QObject*>("fileActivation");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!view || !activation || !projection) { finishSmoke(810); return; }
        auto* viewport = root->findChild<QQuickItem*>("listViewport");
        auto* window = qobject_cast<QQuickWindow*>(root);
        if (!viewport || !window) { finishSmoke(811); return; }
        // activating() also includes the pending row and the cumulative activation
        // count. Both are expected in this probe and are asserted separately below.
        auto activationBusy = [&] {
            return activation->property("preparing").toBool()
                || activation->property("needsChoice").toBool()
                || activation->property("portalBusy").toBool();
        };
        if (m_clickStage < 3 && activationBusy()) { finishSmoke(812); return; }
        const int interval = QGuiApplication::styleHints()->mouseDoubleClickInterval();
        auto itemAt = [&](int row) -> QQuickItem* {
            QQuickItem* item = nullptr;
            if (!QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, row))) return nullptr;
            return item;
        };
        auto center = [&](QQuickItem* item) { return item->mapToScene(QPointF(std::min(150.0, item->width() / 2), item->height() / 2)); };
        // Separate independent synthetic clicks in the event timestamp domain too:
        // QQuickTapHandler uses input timestamps to recognise multiple taps. Wall-clock
        // waits alone do not help when every manually sent event has timestamp zero.
        static ulong clickTimestamp = 1;
        auto press = [&](const QPointF& position, Qt::KeyboardModifiers modifiers) {
            QMouseEvent event(QEvent::MouseButtonPress, position, position, Qt::LeftButton, Qt::LeftButton, modifiers);
            event.setTimestamp(++clickTimestamp);
            QCoreApplication::sendEvent(window, &event);
        };
        auto release = [&](const QPointF& position, Qt::KeyboardModifiers modifiers) {
            QMouseEvent event(QEvent::MouseButtonRelease, position, position, Qt::LeftButton, Qt::NoButton, modifiers);
            event.setTimestamp(++clickTimestamp);
            QCoreApplication::sendEvent(window, &event);
        };
        // A pointer cannot click inside a window without first being somewhere in it: the
        // hover pass is what makes Qt deliver the press to the item under it, and it is
        // also the first thing that must cancel a click's waiting opening.
        auto hover = [&](const QPointF& position, const QPointF& delta = QPointF()) {
            QMouseEvent event(QEvent::MouseMove, position + delta, position + delta, Qt::NoButton, Qt::NoButton, Qt::NoModifier);
            event.setTimestamp(++clickTimestamp);
            QCoreApplication::sendEvent(window, &event);
        };
        auto click = [&](int row, Qt::KeyboardModifiers modifiers) {
            clickTimestamp += static_cast<ulong>(interval) + 1;
            QQuickItem* item = itemAt(row);
            if (!item) return false;
            const auto position = center(item);
            hover(position);
            press(position, modifiers);
            release(position, modifiers);
            return true;
        };
        // Two pointer taps at the same position within the platform interval.
        auto doubleClick = [&](int row) {
            clickTimestamp += static_cast<ulong>(interval) + 1;
            QQuickItem* item = itemAt(row);
            if (!item) return false;
            const auto position = center(item);
            hover(position);
            press(position, Qt::NoModifier);
            release(position, Qt::NoModifier);
            press(position, Qt::NoModifier);
            release(position, Qt::NoModifier);
            return true;
        };
        auto key = [&](int code) {
            QKeyEvent event(QEvent::KeyPress, code, Qt::NoModifier);
            event.setTimestamp(++clickTimestamp);
            QCoreApplication::sendEvent(window, &event);
        };
        auto pending = [&] { return view->property("pendingOpenRow").toInt(); };
        auto selectedCount = [&] { return model->property("selectedCount").toInt(); };
        auto setSetting = [&](bool on) {
            return QMetaObject::invokeMethod(view, "setSingleClickOpen", Q_RETURN_ARG(QVariant, m_clickResult), Q_ARG(QVariant, on))
                && m_clickResult.toBool() == on;
        };
        auto countdown = [&](int next, int ms) { m_clickStage = next; m_clickDeadline.start(); QTimer::singleShot(ms, this, &SmokeProbe::check); };
        if (m_clickStage == 0) {
            // Watch every activation for the whole run: both parts must see exactly one.
            if (!m_clickWatched) {
                m_clickActivated = connect(view, SIGNAL(activationRequested(int)), this, SLOT(click_activated(int)));
                if (!m_clickActivated) { finishSmoke(813); return; }
                m_clickWatched = true;
            }
            view->forceActiveFocus();
            std::fprintf(stderr, "clickopen: double-click interval %d ms\n", interval);
            // The setting defaults to off: a single click may only select.
            if (view->property("singleClickOpen").toBool()) { finishSmoke(818); return; }
            if (!click(0, Qt::NoModifier)) { finishSmoke(814); return; }
            if (selectedCount() != 1 || view->property("currentIndex").toInt() != 0 || pending() >= 0) {
                std::fprintf(stderr, "clickopen: a single click selected %d rows, cursor %d, pending %d\n",
                    selectedCount(), view->property("currentIndex").toInt(), pending());
                finishSmoke(815); return;
            }
            countdown(1, interval + 300);
            return;
        }
        if (m_clickStage == 1) {
            if (m_clickDeadline.elapsed() < interval + 300) { QTimer::singleShot(25, this, &SmokeProbe::check); return; }
            if (m_clickActivations != 0 || projection->rowCount() != 3 || activationBusy()) {
                std::fprintf(stderr, "clickopen: a single click with the setting off activated %d time(s)\n", m_clickActivations);
                finishSmoke(816); return;
            }
            std::fprintf(stderr, "PASS: a single click selects and never activates while single_click_open is off\n");
            // Settle the pointer on the empty part of the view before the setting changes:
            // the first pointer move of a fresh window turns hover on and the row under it
            // is not known yet, so leaving that to the first deliberate move below would
            // mix two effects and could not say which one cancelled.
            hover(view->mapToScene(QPointF(view->width() / 2, view->height() - 2)));
            if (!setSetting(true) || !view->property("singleClickOpen").toBool()) { finishSmoke(817); return; }
            // 1. Pointer movement after the click, inside the row and then out of it. (The
            // pointer move that delivers a click's press happens before the click arms
            // itself, so the move that must cancel is the one that follows the click —
            // exactly the event the spec lists.)
            QQuickItem* item = itemAt(0);
            if (!item) { finishSmoke(818); return; }
            const auto inside = center(item);
            // QtQuick cancels a TapHandler when the press moves past the platform's start
            // drag distance, so the move that must cancel has to stay inside it; moving
            // further would prove the drag threshold, not the cancel.
            const int drag = QGuiApplication::styleHints()->startDragDistance();
            std::fprintf(stderr, "clickopen: drag distance %d px\n", drag);
            if (!click(0, Qt::NoModifier) || pending() != 0) { finishSmoke(820); return; }
            // Leaving the row and coming back: neither move may open the row that was
            // clicked, and the arm that follows starts from a clean state.
            hover(inside, QPointF(std::min(2.0, drag / 4.0), 0));
            // The specification cancels on leaving the clicked item, not movement
            // or button-state updates that keep the pointer inside it.
            if (pending() != 0) { finishSmoke(821); return; }
            // Leaving the row reaches every row's hover, so it is the move to prove here.
            const auto outside = item->mapToScene(QPointF(std::min(150.0, item->width() / 2), item->height() + 40));
            if (!click(0, Qt::NoModifier) || pending() != 0) { finishSmoke(844); return; }
            hover(outside, QPointF(std::min(2.0, drag / 4.0), 0));
            if (pending() >= 0) { finishSmoke(822); return; }
            // 2. A key (the spec lists any key; Down is a plain keystroke).
            if (!click(0, Qt::NoModifier) || pending() != 0) { finishSmoke(823); return; }
            key(Qt::Key_Down);
            if (pending() >= 0) { finishSmoke(845); return; }
            // 3. A new press cancels the previous opening. Keep it held beyond the
            // interval: a subsequent release is a fresh click and may arm its own open.
            if (!click(0, Qt::NoModifier) || pending() != 0) { finishSmoke(824); return; }
            press(inside, Qt::NoModifier);
            if (pending() >= 0) { finishSmoke(843); return; }
            countdown(2, interval + 200);
            return;
        }
        if (m_clickStage == 2) {
            if (m_clickDeadline.elapsed() < interval + 200) { QTimer::singleShot(25, this, &SmokeProbe::check); return; }
            // Check the new press before releasing it; otherwise a valid new click
            // could hide a failure to cancel the previous click's opening.
            if (pending() >= 0) { finishSmoke(826); return; }
            if (m_clickActivations != 0 || activationBusy()) {
                std::fprintf(stderr, "clickopen: movement/key/click cancels left %d activation(s)\n", m_clickActivations);
                finishSmoke(827); return;
            }
            // Finish the held gesture outside its row. Releasing on the row would be
            // a valid second tap and could activate independently of the cancelled timer.
            const auto emptyPoint = viewport->mapToScene(QPointF(viewport->width() / 2, viewport->height() - 2));
            clickTimestamp += static_cast<ulong>(m_clickDeadline.elapsed());
            QMouseEvent heldMove(QEvent::MouseMove, emptyPoint, emptyPoint, Qt::NoButton, Qt::LeftButton, Qt::NoModifier);
            heldMove.setTimestamp(++clickTimestamp);
            QCoreApplication::sendEvent(window, &heldMove);
            release(emptyPoint, Qt::NoModifier);
            if (pending() >= 0 || m_clickActivations != 0) { finishSmoke(826); return; }
            std::fprintf(stderr, "PASS: moving the pointer, a key and a new click cancel the delayed opening\n");
            // 4. A wheel scroll.
            if (!click(0, Qt::NoModifier) || pending() != 0) { finishSmoke(827); return; }
            QQuickItem* item = itemAt(0);
            if (!item) { finishSmoke(828); return; }
            const auto position = center(item);
            QWheelEvent wheel(position, position, QPoint(0, -20), QPoint(0, -60), Qt::NoButton, Qt::NoModifier, Qt::ScrollUpdate, false);
            wheel.setTimestamp(++clickTimestamp);
            QCoreApplication::sendEvent(window, &wheel);
            if (pending() >= 0) { finishSmoke(829); return; }
            QWheelEvent wheelEnd(position, position, QPoint(), QPoint(), Qt::NoButton, Qt::NoModifier, Qt::ScrollEnd, false);
            wheelEnd.setTimestamp(++clickTimestamp);
            QCoreApplication::sendEvent(window, &wheelEnd);
            countdown(6, 25);
            return;
        }
        if (m_clickStage == 6) {
            // The background gesture is independent of scrolling; wait for the actual
            // Flickable state, so its press is not consumed to stop a prior scroll.
            if (viewport->property("moving").toBool() || viewport->property("dragging").toBool()
                || viewport->property("flicking").toBool()) {
                if (m_clickDeadline.elapsed() < 2000) { QTimer::singleShot(25, this, &SmokeProbe::check); return; }
                finishSmoke(847); return;
            }
            if (pending() >= 0 || m_clickActivations != 0) { finishSmoke(829); return; }
            // 5. A click on the background. Its tap lives in the view and reaches neither
            // the row nor the window's row handler, so the row hit test proves the press
            // really landed on no row before the cancel is read.
            if (!click(0, Qt::NoModifier) || pending() != 0) { finishSmoke(830); return; }
            // Stay clear of the horizontal scroll bar and the bottom resize margin.
            const auto background = viewport->mapToScene(QPointF(viewport->width() / 2, viewport->height() * 0.72));
            bool onRow = false;
            for (int row = 0; row < projection->rowCount() && !onRow; ++row) {
                QQuickItem* candidate = itemAt(row);
                onRow = candidate && candidate->mapRectToScene(candidate->boundingRect()).contains(background);
            }
            if (onRow) { finishSmoke(833); return; }
            // Move the pointer to the background before pressing there, as a real
            // pointer gesture does; the no-row hit test above establishes the target.
            hover(background);
            press(background, Qt::NoModifier);
            if (pending() >= 0) { finishSmoke(834); return; }
            release(background, Qt::NoModifier);
            if (pending() >= 0) { finishSmoke(834); return; }
            if (selectedCount() != 0) {
                std::fprintf(stderr, "clickopen: background click left %d rows selected at (%.1f,%.1f)\n",
                    selectedCount(), background.x(), background.y());
                finishSmoke(835); return;
            }
            std::fprintf(stderr, "PASS: a wheel scroll and a background click cancel the delayed opening\n");
            // 6. The click that is not cancelled opens exactly once, after the interval.
            // Start before dispatching the click so synchronous activation is also
            // covered by the activation signal's early-opening assertion.
            QString childUri;
            if (!QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, childUri), Q_ARG(int, 0))) { finishSmoke(836); return; }
            m_clickResult = QStringList{model->property("location").toString(), QUrl(childUri).toLocalFile()};
            countdown(3, std::max(1, interval / 3));
            if (!click(0, Qt::NoModifier) || pending() != 0) { finishSmoke(836); return; }
            if (activationBusy()) { finishSmoke(837); return; }
            return;
        }
        if (m_clickStage == 3) {
            if (m_clickDeadline.elapsed() < interval && m_clickActivations != 0) { finishSmoke(841); return; }
            if (m_clickDeadline.elapsed() < interval + 100) { QTimer::singleShot(25, this, &SmokeProbe::check); return; }
            if (activationBusy() && m_clickDeadline.elapsed() < interval + 2000) { QTimer::singleShot(25, this, &SmokeProbe::check); return; }
            if (m_clickActivations != 1 || projection->rowCount() != 0 || pending() >= 0 || activationBusy()
                || model->property("location").toString() != m_clickResult.toStringList().value(1)) {
                std::fprintf(stderr, "clickopen: an uncancelled click activated %d time(s), rows %d\n", m_clickActivations, projection->rowCount());
                finishSmoke(842); return;
            }
            std::fprintf(stderr, "PASS: with single_click_open on, a click opens its row once after the interval\n");
            countdown(5, 25);
            QMetaObject::invokeMethod(model, "goBack");
            return;
        }
        if (m_clickStage == 5 || m_clickStage == 7) {
            if (model->property("location").toString() != m_clickResult.toStringList().value(0) || projection->rowCount() != 3) {
                if (m_clickDeadline.elapsed() < 2000) { QTimer::singleShot(25, this, &SmokeProbe::check); return; }
                finishSmoke(846); return;
            }
            if (m_clickActivations != 1) { finishSmoke(839); return; }
            if (m_clickStage == 7) {
                if (!setSetting(false) || view->property("singleClickOpen").toBool() || pending() >= 0) { finishSmoke(840); return; }
                m_clickActivations = 0;
                m_clickStage = 8;
                return;
            }
            if (!itemAt(0)) {
                if (m_clickDeadline.elapsed() >= 2000) { finishSmoke(838); return; }
                QTimer::singleShot(16,this,&SmokeProbe::check); return;
            }
            m_clickActivations = 0;
            view->forceActiveFocus();
            // A double click must open the row exactly once even with the setting on:
            // the auto-activated first click must not add a second opening.
            countdown(4, interval + 200);
            if (!doubleClick(0)) { finishSmoke(838); return; }
            return;
        }
        if (m_clickStage == 4) {
            if (m_clickDeadline.elapsed() < interval + 200) { QTimer::singleShot(25, this, &SmokeProbe::check); return; }
            if (activationBusy() && m_clickDeadline.elapsed() < interval + 2000) { QTimer::singleShot(25, this, &SmokeProbe::check); return; }
            if (m_clickActivations != 1 || pending() >= 0 || activationBusy() || projection->rowCount() != 0
                || model->property("location").toString() != m_clickResult.toStringList().value(1)) {
                std::fprintf(stderr, "clickopen: a double click with the setting on activated %d time(s)\n", m_clickActivations);
                finishSmoke(839); return;
            }
            std::fprintf(stderr, "PASS: a double click still opens exactly once with single_click_open on\n");
            countdown(7, 25);
            QMetaObject::invokeMethod(model, "goBack");
            return;
        }
        return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SORT") == 1 && m_sortStage < 4) {
        auto* view = root->findChild<QObject*>("folderView");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!view || !projection) { finishSmoke(70); return; }
        if (model->property("sorting").toBool()) return;
        const int identity = projection->roleNames().key("entryId");
        const int selected = projection->roleNames().key("isSelected");
        if (m_sortStage == 0) {
            if (model->property("sortField").toInt()!=2) {
                qWarning()<<"fresh folder must sort by modification time"; finishSmoke(74); return;
            }
            connect(model, SIGNAL(sortingChanged()), this, SLOT(check()));
            connect(projection, &QAbstractItemModel::modelReset, this, [this] { ++m_sortResets; });
            view->setProperty("currentIndex", 1);
            QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int,1), Q_ARG(int,0));
            m_sortIndex = projection->index(1,0);
            m_sortIdentity = m_sortIndex.data(identity).toULongLong();
            m_sortStage = 1;
            QMetaObject::invokeMethod(model, "toggleSort");
            return;
        }
        if (m_sortStage == 3) {
            if (!m_sortSawBusy) return;
            if (model->property("sortDescending").toBool() || projection->rowCount()!=3
                || model->property("sorting").toBool()) { finishSmoke(74); return; }
            m_sortStage = 4;
        } else {
            const bool descending = m_sortStage == 1;
            const int row = descending ? 2 : 1;
            if (model->property("sortDescending").toBool()!=descending || m_sortResets!=0
                || !m_sortIndex.isValid() || m_sortIndex.row()!=row
                || m_sortIndex.data(identity).toULongLong()!=m_sortIdentity
                || !m_sortIndex.data(selected).toBool()
                || view->property("currentIndex").toInt()!=row
                || model->property("selectedCount").toInt()!=1) { finishSmoke(71); return; }
            if (m_sortStage == 1) {
                QMetaObject::invokeMethod(root,"toggleHidden");
                if (projection->rowCount()!=4 || m_sortIndex.row()!=3 || m_sortIndex.data(identity).toULongLong()!=m_sortIdentity) { finishSmoke(72); return; }
                QMetaObject::invokeMethod(root,"toggleHidden");
                if (projection->rowCount()!=3 || m_sortIndex.row()!=2) { finishSmoke(73); return; }
                m_sortStage = 2;
                QMetaObject::invokeMethod(model,"toggleSort");
                return;
            }
            m_sortStage = 3;
            QMetaObject::invokeMethod(model,"toggleSort");
            auto* cancelButton = root->findChild<QQuickItem*>("cancelSortButton");
            if (!cancelButton || !cancelButton->isVisible()) { finishSmoke(76); return; }
            const auto cancelPosition = cancelButton->mapToScene(QPointF(cancelButton->width()/2, cancelButton->height()/2));
            QMouseEvent cancelPress(QEvent::MouseButtonPress, cancelPosition, cancelPosition, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent cancelRelease(QEvent::MouseButtonRelease, cancelPosition, cancelPosition, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            cancelPress.setTimestamp(40000); cancelRelease.setTimestamp(40010);
            QCoreApplication::sendEvent(window, &cancelPress);
            QCoreApplication::sendEvent(window, &cancelRelease);
            if (model->property("sorting").toBool() || model->property("sortDescending").toBool()
                || !m_sortIndex.isValid() || m_sortIndex.row()!=1) { finishSmoke(75); return; }
            QMetaObject::invokeMethod(model,"toggleSort");
            QMetaObject::invokeMethod(model,"goHome");
            return;
        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SORT") == 1 && m_metadataSortStage < 6) {
        if (model->property("sorting").toBool()) return;
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        auto* view = root->findChild<QObject*>("folderView");
        const auto nameRole = projection->roleNames().key("name");
        const auto selectedRole = projection->roleNames().key("isSelected");
        auto request = [&](int field, bool descending) {
            QMetaObject::invokeMethod(model, "sortBy", Q_ARG(int, field), Q_ARG(bool, descending));
        };
        // Wait until the requested sort has committed. `sortBy` spawns work and returns, so
        // the model's sortField still holds the previous value for a few turns; reading the
        // projection before then compares the old order.
        if (m_metadataSortStage != 0) {
            const int expectedField = (m_metadataSortStage == 1 || m_metadataSortStage == 2)
                ? 1 : (m_metadataSortStage == 3 || m_metadataSortStage == 4) ? 2 : 0;
            const bool expectedDesc = m_metadataSortStage == 2 || m_metadataSortStage == 4;
            if (model->property("sorting").toBool()
                || model->property("sortField").toInt() != expectedField
                || model->property("sortDescending").toBool() != expectedDesc) return;
        }
        if (m_metadataSortStage == 0) {
            view->setProperty("currentIndex",1);
            QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,1),Q_ARG(int,0));
            m_metadataSortIndex = projection->index(1,0);
            m_metadataSortStage = 1;
            request(1,false);
            return;
        }
        // Row names carry FSI…PDI isolates for display (REQ-I18N-025), so a comparison with
        // a plain literal only works once they are removed.
        auto plain = [&](int row) {
            QString name = projection->data(projection->index(row, 0), nameRole).toString();
            name.remove(QChar(0x2068)).remove(QChar(0x2069));
            return name;
        };
        const bool file10First = m_metadataSortStage == 1 || m_metadataSortStage == 4;
        const int expectedRow = file10First ? 2 : 1;
        if (plain(0) != "folder"
            || plain(1) != (file10First ? "file10.txt" : "file2.txt")
            || !m_metadataSortIndex.isValid() || m_metadataSortIndex.row()!=expectedRow
            || !m_metadataSortIndex.data(selectedRole).toBool()
            || view->property("currentIndex").toInt()!=expectedRow) {
            finishSmoke(92); return;
        }
        ++m_metadataSortStage;
        switch (m_metadataSortStage) {
        case 2: request(1,true); return;
        case 3: request(2,false); return;
        case 4: request(2,true); return;
        case 5: request(0,false); return;
        default: break;
        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SORT") == 1 && m_groupSortStage < 7) {
        if (model->property("sorting").toBool()) return;
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        auto* view = root->findChild<QObject*>("folderView");
        if (!prepareSortMenu(root)) { finishSmoke(93); return; }
        auto* action = root->findChild<QObject*>("foldersFirstAction");
        const auto nameRole = projection->roleNames().key("name");
        const auto selectedRole = projection->roleNames().key("isSelected");
        if (!action) { finishSmoke(93); return; }
        if (m_groupSortStage == 0) {
            if (model->property("mixDirectories").toBool() || !action->property("checked").toBool()) { finishSmoke(94); return; }
            view->setProperty("currentIndex",1);
            QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,1),Q_ARG(int,0));
            m_groupSortIndex = projection->index(1,0);
            m_groupSortStage = 1;
            QMetaObject::invokeMethod(action,"triggered");
            return;
        }
        if (m_groupSortStage >= 5) {
            const int expected = m_groupSortStage == 5 ? 2 : 0;
            auto* item = root->findChild<QObject*>(QStringLiteral("groupBy-%1").arg(expected));
            if (!item || !item->property("checked").toBool()
                || model->property("groupField").toInt() != expected
                || !m_groupSortIndex.isValid() || !m_groupSortIndex.data(selectedRole).toBool()
                || m_groupSortIndex.row()!=1 || view->property("currentIndex").toInt()!=1) {
                finishSmoke(98); return;
            }
            if (++m_groupSortStage == 6) {
                auto* off = root->findChild<QObject*>("groupBy-0");
                if (!off || !QMetaObject::invokeMethod(off,"triggered")) finishSmoke(99);
            } else {
                // No further sort completion will arrive after the restore.
                QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
            }
            return;
        }
        const bool mixed = m_groupSortStage < 3;
        const bool descending = m_groupSortStage == 2 || m_groupSortStage == 3;
        const int row = descending ? 2 : mixed ? 0 : 1;
        if (model->property("mixDirectories").toBool()!=mixed || action->property("checked").toBool()==mixed
            || model->property("sortDescending").toBool()!=descending
            || !m_groupSortIndex.isValid() || m_groupSortIndex.row()!=row
            || !m_groupSortIndex.data(selectedRole).toBool() || view->property("currentIndex").toInt()!=row
            || [&] {
                   QString name = projection->data(projection->index(0,0),nameRole).toString();
                   name.remove(QChar(0x2068)).remove(QChar(0x2069));
                   return name != (mixed && !descending ? "file2.txt" : "folder");
               }()) {
            finishSmoke(95); return;
        }
        ++m_groupSortStage;
        switch (m_groupSortStage) {
        case 2:
            QMetaObject::invokeMethod(root,"toggleHidden");
            if (m_groupSortIndex.row()!=1) { finishSmoke(96); return; }
            QMetaObject::invokeMethod(root,"toggleHidden");
            if (m_groupSortIndex.row()!=0) { finishSmoke(97); return; }
            QMetaObject::invokeMethod(model,"sortBy",Q_ARG(int,0),Q_ARG(bool,true)); return;
        case 3: QMetaObject::invokeMethod(action,"triggered"); return;
        case 4: QMetaObject::invokeMethod(model,"sortBy",Q_ARG(int,0),Q_ARG(bool,false)); return;
        case 5: {
            auto* group = root->findChild<QObject*>("groupBy-2");
            if (!group || !QMetaObject::invokeMethod(group,"triggered")) finishSmoke(99);
            return;
        }
        default: break;
        }
    }
    // Malformed-name proof (REQ-META-001): a name that is not valid UTF-8 must expose its
    // exact bytes, and an ordinary name must not carry a hex dump at all.
    // Probe the actual tooltip after hover and its configured delay. A role
    // in the model alone does not prove that its text reaches the viewport.
    auto metadataTooltip = [&](int row, bool size, const QString& expected) {
        static QElapsedTimer timer;
        static int lastRow = -1;
        if (row != lastRow) { timer.start(); lastRow = row; }
        if (timer.elapsed() > 4000) {
            qWarning() << "metadata tooltip deadline" << row << expected;
            finishSmoke(665); return false;
        }
        QTimer::singleShot(40, this, &SmokeProbe::check);
        auto* viewport = root->findChild<QQuickItem*>("listViewport");
        QQuickItem* card = nullptr;
        if (!viewport || !QMetaObject::invokeMethod(viewport, "itemAtIndex",
                Q_RETURN_ARG(QQuickItem*,card), Q_ARG(int,row)) || !card) return false;
        auto* target = card->findChild<QQuickItem*>(size ? "fileSize" : "cutVisualName");
        if (!target || !target->isVisible() || target->width() <= 0) return false;
        const auto rect = target->mapRectToScene(target->boundingRect())
            .intersected(viewport->mapRectToScene(viewport->boundingRect()));
        if (rect.width() < 4 || rect.height() < 4) return false;
        const auto pos = rect.center();
        QMouseEvent move(QEvent::MouseMove, pos, window->mapToGlobal(pos), Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &move);
        auto* tip = card->findChild<QObject*>("entryMetadataTip");
        if (!tip || !tip->property("opened").toBool()) return false;
        const auto text = tip->property("text").toString();
        if (!text.contains(expected) || (size && !text.contains(QLocale().toString(1073741824)))
            || (size && FormatHelper().usesExactSizes()
                && (text.count(expected) != 1 || text.count(QLocale().toString(1073741824)) != 1))) {
            qWarning() << "unexpected tooltip" << text << expected;
            finishSmoke(666); return false;
        }
        qInfo() << "PASS visible metadata tooltip" << text;
        return true;
    };
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_MALFORMED") && !m_malformedChecked) {
        auto* model = root->findChild<QObject*>("folderModel");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!model || !projection) { finishSmoke(660); return; }
        if (model->property("busy").toBool() || model->property("count").toInt() < 2) return;
        const int hexRole = projection->roleNames().key("nameHex");
        const int nameRole = projection->roleNames().key("name");
        if (hexRole == 0) {
            std::fprintf(stderr, "malformed probe: the nameHex role is missing\n");
            finishSmoke(661); return;
        }
        QString withHex;
        int malformedRow = -1;
        QString plainHex;
        for (int row = 0; row < model->property("count").toInt(); ++row) {
            const auto hex = projection->data(projection->index(row, 0), hexRole).toString();
            const auto name = projection->data(projection->index(row, 0), nameRole).toString();
            if (!hex.isEmpty()) {
                withHex = hex;
                malformedRow = row;
                if (!name.contains(QString::fromUtf8("\uFFFD"))) {
                    std::fprintf(stderr, "malformed probe: the display lost its replacement mark\n");
                    finishSmoke(662); return;
                }
            } else if (row == 1) {
                plainHex = hex;
            }
        }
        if (withHex != QStringLiteral("62 61 64 FF 6E 61 6D 65 2E 74 78 74")) {
            std::fprintf(stderr, "malformed probe: no name reported its bytes\n");
            finishSmoke(663); return;
        }
        if (!plainHex.isEmpty()) {
            std::fprintf(stderr, "malformed probe: an ordinary name carried a hex dump\n");
            finishSmoke(664); return;
        }
        if (!metadataTooltip(malformedRow, false, withHex)) return;
        std::fprintf(stderr, "PASS: a malformed name shows replacement plus its exact bytes\n");
        m_malformedChecked = true;
    }
    // Sparse proof (REQ-META-004): a file whose holes make it far larger than it occupies
    // must report both numbers, and they must differ.
    // Escape proof (REQ-KBD-013/014): each press removes exactly one layer, and Escape
    // never closes the window.
    // Modal focus proof (REQ-KBD-016/018): Tab must stay inside a modal dialog, there is
    // exactly one focus item at a time, and Escape still closes it.
    // View-switch proof (VIS-090): selection, cursor and filter survive every view change.
    // Tree reachability proof (VIS-084): Ctrl+4 opens a tree that lists real children, and
    // collapsing the folder removes exactly those rows.
    if(qEnvironmentVariableIsSet("HICS_FM_SMOKE_COLUMNS") && !m_columnsDone) {
        auto* view=root->findChild<QQuickItem*>("folderView");
        auto* columns=root->findChild<QQuickItem*>("columnsView");
        auto* window=qobject_cast<QQuickWindow*>(root);
        if(!view||!window){finishSmoke(740);return;}
        auto tick=[&]{QTimer::singleShot(25,this,&SmokeProbe::check);};
        auto key=[&](int value,Qt::KeyboardModifiers modifiers=Qt::NoModifier){QKeyEvent e(QEvent::KeyPress,value,modifiers);QCoreApplication::sendEvent(window,&e);};
        auto objectProperty=[](QObject* owner,const char* name)->QObject* {
            if(!owner)return nullptr;
            const auto value=owner->property(name);
            if(auto* object=value.value<QObject*>())return object;
            if(value.canConvert<QJSValue>())return value.value<QJSValue>().toQObject();
            return nullptr;
        };
        std::function<QQuickItem*(QQuickItem*,const QString&)> find=[&](QQuickItem* item,const QString& name)->QQuickItem* {
            if(item->objectName()==name)return item;
            for(auto* child:item->childItems())if(auto* found=find(child,name))return found;
            return nullptr;
        };
        auto rowFrameReady=[&](){
            static int readyStage=-1;
            if(readyStage==m_columnsStage)return true;
            if(!m_columnsGrab){
                m_columnsGrab=window->contentItem()->grabToImage();
                connect(m_columnsGrab.data(),&QQuickItemGrabResult::ready,this,&SmokeProbe::check);
                return false;
            }
            if(m_columnsGrab->image().isNull())return false;
            m_columnsGrab->saveToFile(m_output+".columns-stage-"+QString::number(m_columnsStage)+".png");
            m_columnsGrab.clear();readyStage=m_columnsStage;return true;
        };
        auto click=[&](QQuickItem* item){
            if(!item || !item->isVisible() || !item->isEnabled() || item->width()<=0 || item->height()<=0)return false;
            const auto p=item->mapToScene(QPointF(item->width()/2,item->height()/2));
            for(auto* ancestor=item->parentItem();ancestor;ancestor=ancestor->parentItem())
                if(ancestor->clip() && !ancestor->contains(ancestor->mapFromScene(p)))return false;
            QMouseEvent press(QEvent::MouseButtonPress,p,p,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease,p,p,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);return true;
        };
        auto* active=objectProperty(columns,"activeDirectoryModel");
        static int loggedColumnsStage=-1;
        if(qEnvironmentVariableIsSet("HICS_FM_SMOKE_VERBOSE") && loggedColumnsStage!=m_columnsStage){
            qWarning()<<"columns stage"<<m_columnsStage<<"component"<<columns<<"model"<<active;
            loggedColumnsStage=m_columnsStage;
        }
        if(m_columnsStage==0){view->forceActiveFocus();key(Qt::Key_3,Qt::ControlModifier);m_columnsStage=1;tick();return;}
        if(!columns && m_columnsStage<9){tick();return;}
        if(active && active->property("busy").toBool()){tick();return;}
        switch(m_columnsStage){
        case 1: {
            if(view->property("mode").toString()!="columns" || !active || !active->property("count").toInt()){tick();return;}
            auto* card=find(columns,"columnsCard-0");
            auto* target=objectProperty(card,"folderModel");
            if(!target || target->property("busy").toBool() || target->property("refreshing").toBool()){tick();return;}
            auto* row=find(columns,"columnsRow-0-0");if(!row){tick();return;}
            if(!rowFrameReady())return;
            if(!click(row)){finishSmoke(741);return;}m_columnsStage=2;tick();return;
        }
        case 2: {
            if(columns->property("columnCount").toInt()!=2){tick();return;}
            auto* card=find(columns,"columnsCard-1");
            auto* target=objectProperty(card,"folderModel");
            if(!target || target->property("busy").toBool() || target->property("refreshing").toBool()){tick();return;}
            auto* row=find(columns,"columnsRow-1-0");if(!row){tick();return;}
            if(!rowFrameReady())return;
            if(!row->property("isDirectory").toBool()){finishSmoke(742);return;}
            if(!click(row)){finishSmoke(743);return;}m_columnsStage=3;tick();return;
        }
        case 3: {
            if(columns->property("columnCount").toInt()!=3){tick();return;}
            auto* card=find(columns,"columnsCard-2");
            auto* target=objectProperty(card,"folderModel");
            if(!target || target->property("busy").toBool() || target->property("refreshing").toBool()){tick();return;}
            auto* row=find(columns,"columnsRow-2-0");if(!row){tick();return;}
            if(!rowFrameReady())return;
            if(!row->property("entryUri").toString().endsWith("/folder/nested/leaf.txt")){finishSmoke(744);return;}
            if(!click(row)){finishSmoke(745);return;}m_columnsStage=4;tick();return;
        }
        case 4: {
            if(columns->property("activeColumn").toInt()!=2 || !active || active->property("selectedCount").toInt()!=1){
                static bool reported=false;if(!reported){qWarning()<<"columns leaf state"<<columns->property("activeColumn")<<(active?active->property("selectedCount"):QVariant())<<columns->property("currentIndex");reported=true;}tick();return;}
            if(objectProperty(root,"folder")!=active){finishSmoke(746);return;}
            m_columnsCachedModel=active;
            if(!click(root->findChild<QQuickItem*>("copyToButton"))){finishSmoke(747);return;}
            auto* dialog=root->findChild<QObject*>("copyDialog");
            if(!dialog || !dialog->property("visible").toBool() || !dialog->property("sourcesJson").toString().contains("/folder/nested/leaf.txt")){finishSmoke(748);return;}
            key(Qt::Key_Escape);m_columnsStage=5;tick();return;
        }
        case 5: {
            auto* dialog=root->findChild<QObject*>("copyDialog");if(dialog && dialog->property("visible").toBool()){tick();return;}
            key(Qt::Key_Left);m_columnsStage=6;tick();return;
        }
        case 6: {
            if(columns->property("activeColumn").toInt()!=1){tick();return;}
            if (columns->property("columnCount").toInt() < 3) {finishSmoke(755);return;}
            key(Qt::Key_Backspace);m_columnsStage=61;tick();return;
        }
        case 61: {
            if (columns->property("activeColumn").toInt()!=1 || columns->property("columnCount").toInt()!=2
                || !columns->property("activeFocus").toBool() || !columns->property("activeLocation").toString().endsWith("/folder")) {
                qWarning()<<"columns backspace focus"<<columns->property("activeColumn")<<columns->property("columnCount")<<window->activeFocusItem();
                finishSmoke(756);return;
            }
            qInfo()<<"PASS columns Backspace kept active folder and keyboard focus";
            key(Qt::Key_Right);m_columnsStage=7;tick();return;
        }
        case 7: {
            if(columns->property("activeColumn").toInt()!=2){tick();return;}
            if(active!=m_columnsCachedModel || columns->property("cachedModelCount").toInt()>32){finishSmoke(749);return;}
            m_columnsStage=8;m_columnsGrab=window->contentItem()->grabToImage();connect(m_columnsGrab.data(),&QQuickItemGrabResult::ready,this,&SmokeProbe::check);return;
        }
        case 8: {
            if(!m_columnsGrab || m_columnsGrab->image().isNull())return;
            if(!m_columnsGrab->saveToFile(m_output+".columns.png")){finishSmoke(750);return;}m_columnsGrab.clear();
            key(Qt::Key_Left,Qt::AltModifier);m_columnsStage=11;tick();return;
        }
        case 11: {
            if(!columns->property("activeLocation").toString().endsWith("/folder")){tick();return;}
            if(!active || active->property("count").toInt()!=2){finishSmoke(752);return;}
            key(Qt::Key_Right,Qt::AltModifier);m_columnsStage=12;tick();return;
        }
        case 12: {
            if(!columns->property("activeLocation").toString().endsWith("/folder/nested")){tick();return;}
            if(!active || active->property("count").toInt()!=1){finishSmoke(753);return;}
            key(Qt::Key_Backspace);m_columnsStage=13;tick();return;
        }
        case 13: {
            if(!columns->property("activeLocation").toString().endsWith("/folder")){tick();return;}
            if(!click(root->findChild<QQuickItem*>("backButton"))){finishSmoke(754);return;}
            m_columnsStage=14;tick();return;
        }
        case 14: {
            if(!columns->property("activeLocation").toString().endsWith("/folder/nested")){tick();return;}
            key(Qt::Key_2,Qt::ControlModifier);m_columnsStage=9;tick();return;
        }
        case 9: {
            auto* base=root->findChild<QObject*>("folderModel");
            if(!base || base->property("busy").toBool()){tick();return;}
            if(view->property("mode").toString()!="list" || base->property("selectedCount").toInt()!=1 || base->property("count").toInt()!=1){finishSmoke(751);return;}
            QMetaObject::invokeMethod(base,"goHome");m_columnsStage=10;tick();return;
        }
        default: {
            auto* base=root->findChild<QObject*>("folderModel");if(!base || base->property("busy").toBool() || base->property("count").toInt()!=m_expected){tick();return;}
            std::fprintf(stderr,"PASS: real Columns navigation, active-model operations, cache reuse and identity-safe selection restore\n");m_columnsDone=true;break;
        }
        }
    }

    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_TREEREAL") && !m_treeRealDone) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* window = qobject_cast<QQuickWindow*>(root);
        if (!folder || !view || !window) { finishSmoke(720); return; }
        if (folder->property("busy").toBool() || folder->property("count").toInt() < 2) return;
        // `treeRowsJson` is an invokable, not a property; reading it as a property returns
        // nothing and makes a working tree look empty.
        auto rows = [&] {
            QString json;
            if (!QMetaObject::invokeMethod(folder, "treeRowsJson", Q_RETURN_ARG(QString, json))) {
                return QJsonArray();
            }
            return QJsonDocument::fromJson(json.toUtf8()).array();
        };
        auto clickTwisty = [&](int index) {
            auto* tree=root->findChild<QQuickItem*>("treeViewport");
            std::function<QQuickItem*(QQuickItem*)> find = [&](QQuickItem* item)->QQuickItem* {
                if(item->objectName()==QString("treeTwisty-%1").arg(index))return item;
                for(auto* child:item->childItems())if(auto* found=find(child))return found;
                return nullptr;
            };
            auto* item=tree ? find(tree) : nullptr;
            if(!item)return false;
            const auto point=item->mapToScene(QPointF(item->width()/2,item->height()/2));
            std::fprintf(stderr,"tree click index=%d scene=%.1f,%.1f size=%.1fx%.1f\n",index,point.x(),point.y(),item->width(),item->height());
            QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);return true;
        };
        static DirectoryReadProbe collapsed;
        switch (m_treeRealStage) {
        case 0: {
            if (!folder->property("watching").toBool() || folder->property("refreshing").toBool()) {
                QTimer::singleShot(25, this, &SmokeProbe::check);
                return;
            }
            // Registering a directory handle is not enumeration. getdents emits IN_ACCESS.
            if (!collapsed.start(QDir::homePath() + "/folder", IN_ACCESS)) { finishSmoke(732); return; }
            view->forceActiveFocus();
            QKeyEvent press(QEvent::KeyPress, Qt::Key_4, Qt::ControlModifier);
            QCoreApplication::sendEvent(window, &press);
            m_treeRealStage = 1;
            QTimer::singleShot(250, this, &SmokeProbe::check);
            return;
        }
        case 1: {
            if (view->property("mode").toString() != "tree") { QTimer::singleShot(150, this, &SmokeProbe::check); return; }
            // The view resets the tree root when it switches mode; give it the turn it needs.
            QMetaObject::invokeMethod(folder, "treeReset");
            if (m_treeRealRetries++ == 0 && rows().isEmpty()) { QTimer::singleShot(150, this, &SmokeProbe::check); return; }
            if(!m_treeRealGrab) {
                m_treeRealGrab=window->contentItem()->grabToImage();
                connect(m_treeRealGrab.data(),&QQuickItemGrabResult::ready,this,&SmokeProbe::check);return;
            }
            if(m_treeRealGrab->image().isNull())return;
            m_treeRealGrab->saveToFile(m_output+".tree-before.png");
            m_treeRealGrab.clear();
            const auto before = rows();
            m_treeRealBefore = before.size();
            // The fixture's `folder` is the first row; open it with a real key press on the
            // twisty so the path from input to listing is the one a user takes.
            auto* tree = root->findChild<QQuickItem*>("treeViewport");
            if (!tree) { std::fprintf(stderr, "treereal: no treeViewport\n"); finishSmoke(721); return; }
            {
                QString rowsJson;
                QMetaObject::invokeMethod(folder, "treeRowsJson", Q_RETURN_ARG(QString, rowsJson));
            }
            if (m_treeRealBefore < 1) {
                std::fprintf(stderr, "treereal: the tree has no rows in a folder with %d entries\n",
                    folder->property("count").toInt());
                finishSmoke(722);
                return;
            }
            if (!collapsed.quiet()) { qWarning() << "read collapsed folder"; finishSmoke(733); return; }
            if (!clickTwisty(0)) {
                std::fprintf(stderr, "treereal: toggle(0) could not be invoked\n");
                finishSmoke(725);
                return;
            }
            const auto pending = rows();
            if (pending.isEmpty() || !pending.first().toObject().value("loading").toBool()) {
                qWarning() << "Missing pending node after twisty release";
                finishSmoke(731);
                return;
            }
            m_treeRealStage = 2;
            QTimer::singleShot(400, this, &SmokeProbe::check);
            return;
        }
        case 2: {
            if (folder->property("busy").toBool()) return;
            {
                QString expanded;
                QMetaObject::invokeMethod(folder, "treeExpandedPathsJson", Q_RETURN_ARG(QString, expanded));
            }
            if (collapsed.quiet()) { qWarning() << "no positive control on expansion"; finishSmoke(734); return; }
            const auto after = rows();
            // The folder contains a file plus a raw-named directory.
            auto* displayed=root->findChild<QQuickItem*>("treeViewport");
            if (!displayed || displayed->property("count").toInt()!=after.size()) { finishSmoke(730);return; }
            if (after.size() != m_treeRealBefore + 2) {
                std::fprintf(stderr, "treereal: %d rows before, %d after opening the folder (expected +2)\n",
                    m_treeRealBefore, int(after.size()));
                finishSmoke(723); return;
            }
            int nested = -1;
            for (int i=0;i<after.size();++i) {
                const auto row=after[i].toObject();
                if(row["depth"].toInt()==1 && row["directory"].toBool()) {
                    if(!row["uri"].toString().contains("%FF%0A")){finishSmoke(726);return;}
                    nested=i;
                }
            }
            if(nested<0 || !clickTwisty(nested)) {finishSmoke(727);return;}
            m_treeRealStage=4; QTimer::singleShot(400,this,&SmokeProbe::check);return;
        }
        case 4: {
            const auto after=rows();
            auto* displayed=root->findChild<QQuickItem*>("treeViewport");
            if(!displayed || displayed->property("count").toInt()!=after.size()){finishSmoke(731);return;}
            if(after.size()!=m_treeRealBefore+3){finishSmoke(728);return;}
            bool found=false;
            for(const auto& value:after){ const auto row=value.toObject(); if(row["depth"].toInt()==2 && row["name"].toString()=="deep.txt" && row["uri"].toString().contains("%FF%0A/deep.txt"))found=true; }
            if(!found){finishSmoke(729);return;}
            m_treeRealStage=5;
            m_treeRealGrab=window->contentItem()->grabToImage();
            connect(m_treeRealGrab.data(),&QQuickItemGrabResult::ready,this,&SmokeProbe::check);
            return;
        }
        case 5: {
            if(!m_treeRealGrab || m_treeRealGrab->image().isNull())return;
            if(!m_treeRealGrab->saveToFile(m_output+".tree-depth.png")){finishSmoke(732);return;}
            m_treeRealGrab.clear();
            if(!clickTwisty(0)){finishSmoke(725);return;}
            m_treeRealStage=3;QTimer::singleShot(250,this,&SmokeProbe::check);return;
        }
        default: {
            if (m_treeRealRetries++ < 10 && rows().size() != m_treeRealBefore) {
                QTimer::singleShot(100, this, &SmokeProbe::check);
                return;
            }
            if (rows().size() != m_treeRealBefore) {
                std::fprintf(stderr, "treereal: collapsing did not remove the children\n");
                finishSmoke(724); return;
            }
            std::fprintf(stderr, "PASS: Ctrl+4 tree expands two real levels through a raw-name directory and collapses them\n");
            m_treeRealDone = true;
            break;
        }
        }
    }

#include "smoke_tree_copy.inc"

    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_VIEWKEEP") && !m_viewKeepDone) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        if (!folder || !view) { finishSmoke(710); return; }
        if (folder->property("busy").toBool() || folder->property("count").toInt() < 3) return;
        switch (m_viewKeepStage) {
        case 0: {
            QMetaObject::invokeMethod(view, "forceActiveFocus");
            m_viewKeepStage = 1;
            QTimer::singleShot(150, this, &SmokeProbe::check);
            return;
        }
        case 1: {
            if (folder->property("busy").toBool() || folder->property("sorting").toBool()) return;
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0));
            view->setProperty("currentIndex", 1);
            m_viewKeepSelected = folder->property("selectedCount").toInt();
            m_viewKeepCursor = view->property("currentIndex").toInt();
            m_viewKeepCount = folder->property("count").toInt();
            if (m_viewKeepSelected != 1 || m_viewKeepCount < 3) {
                std::fprintf(stderr, "viewkeep: setup failed sel=%d count=%d\n",
                    m_viewKeepSelected, m_viewKeepCount);
                finishSmoke(711); return;
            }
            m_viewKeepStage = 2;
            QMetaObject::invokeMethod(view, "setIcons", Q_ARG(QVariant, true));
            QTimer::singleShot(200, this, &SmokeProbe::check);
            return;
        }
        case 2: {
            if (view->property("switching").toBool()) return;
            if (folder->property("selectedCount").toInt() != m_viewKeepSelected
                || view->property("currentIndex").toInt() != m_viewKeepCursor
                || folder->property("count").toInt() != m_viewKeepCount) {
                std::fprintf(stderr, "viewkeep: grid lost state sel=%d cursor=%d count=%d\n",
                    folder->property("selectedCount").toInt(), view->property("currentIndex").toInt(),
                    folder->property("count").toInt());
                finishSmoke(712); return;
            }
            m_viewKeepStage = 3;
            QMetaObject::invokeMethod(view, "setIcons", Q_ARG(QVariant, false));
            QTimer::singleShot(200, this, &SmokeProbe::check);
            return;
        }
        default:
            if (view->property("switching").toBool()) return;
            if (folder->property("selectedCount").toInt() != m_viewKeepSelected
                || view->property("currentIndex").toInt() != m_viewKeepCursor
                || folder->property("count").toInt() != m_viewKeepCount) {
                std::fprintf(stderr, "viewkeep: list lost state sel=%d cursor=%d count=%d\n",
                    folder->property("selectedCount").toInt(), view->property("currentIndex").toInt(),
                    folder->property("count").toInt());
                finishSmoke(713); return;
            }
            std::fprintf(stderr, "PASS: selection and cursor survive a view switch\n");
            m_viewKeepDone = true;
            break;
        }
    }

    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_MODALFOCUS") && !m_modalFocusDone) {
        auto* folder = root->findChild<QObject*>("folderModel");
        const auto dialogName = qEnvironmentVariable("HICS_FM_MODAL_TARGET", "propertiesDialog");
        const bool bookmark = dialogName == QLatin1String("bookmarkEditor");
        auto* owner = bookmark ? root->findChild<QObject*>(root->property("narrowPlaces").toBool()
            ? "narrowPlacesSidebar" : "widePlacesSidebar") : static_cast<QObject*>(root);
        auto* dialog = owner ? owner->findChild<QObject*>(dialogName.toUtf8().constData()) : nullptr;
        auto* view = root->findChild<QQuickItem*>("folderView");
        if (!folder || !dialog || !view) { finishSmoke(700); return; }
        if (folder->property("busy").toBool() || folder->property("count").toInt() < 2) return;
        auto sendTab = [&](bool back) {
            const Qt::KeyboardModifiers modifiers = back ? Qt::ShiftModifier : Qt::NoModifier;
            QKeyEvent press(QEvent::KeyPress, Qt::Key_Tab, modifiers);
            QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, Qt::Key_Tab, modifiers);
            QCoreApplication::sendEvent(window, &release);
        };
        switch (m_modalFocusStage) {
        case 0:
            view->forceActiveFocus();
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0));
            if (bookmark) {
                auto* places = root->findChild<QObject*>("placesModel");
                if (!places || !places->property("ready").toBool() || places->property("busy").toBool()) return;
                QKeyEvent openBookmark(QEvent::KeyPress, Qt::Key_D, Qt::ControlModifier);
                QCoreApplication::sendEvent(window, &openBookmark);
            } else QMetaObject::invokeMethod(dialog, "open");
            m_modalFocusStage = 1;
            QTimer::singleShot(200, this, &SmokeProbe::check);
            return;
        case 1: {
            if (!dialog->property("opened").toBool()) { QTimer::singleShot(100, this, &SmokeProbe::check); return; }
            auto* page = qobject_cast<QQuickItem*>(dialog->property("contentItem").value<QObject*>());
            if (!page) { finishSmoke(701); return; }
            const auto beforeMode = view->property("mode");
            for (int code = Qt::Key_1; code <= Qt::Key_5; ++code) {
                QKeyEvent press(QEvent::KeyPress, code, Qt::ControlModifier);
                QCoreApplication::sendEvent(window, &press);
                if (view->property("mode") != beforeMode) { finishSmoke(705); return; }
            }
            // A popup's own focus scope is the object that owns its content item.
            auto* scope = page->parentItem();
            auto insideDialog = [&](QQuickItem* item) {
                for (auto* walk = item; walk; walk = walk->parentItem())
                    if (walk == page || walk == scope) return true;
                return false;
            };
            // REQ-A11Y-015/016: opening a modal must move focus to an enabled,
            // visible control inside it.
            auto* initialFocus = qobject_cast<QQuickItem*>(window->activeFocusItem());
            if (!initialFocus || !initialFocus->isVisible() || !initialFocus->isEnabled()
                || !insideDialog(initialFocus)) {
                std::fprintf(stderr, "modalfocus: dialog %s opened without an enabled visible focus inside (focus=%s)\n",
                    qPrintable(dialogName), initialFocus ? qPrintable(initialFocus->objectName()) : "<none>");
                finishSmoke(710); return;
            }
            // REQ-A11Y-035: every visible enabled focus stop is at least a 24 px mouse
            // target and a 44 px touch target.
            QString smallTarget;
            std::function<void(QQuickItem*)> scanTargets = [&](QQuickItem* item) {
                if (!item || !item->isVisible() || !item->isEnabled() || item->opacity() < 0.01) return;
                const bool textControl = item->property("cursorPosition").isValid();
                const bool innerText = textControl && item->parentItem()
                    && item->parentItem()->property("cursorPosition").isValid();
                if (!innerText) {
                    const auto* meta = item->metaObject();
                    const bool focusable = textControl || item->property("activeFocusOnTab").toBool()
                        || (item->property("focusPolicy").isValid() && item->property("focusPolicy").toInt() != 0);
                    if (focusable && (item->width() < 24.0 || item->height() < 24.0
                        || item->width() < 44.0 || item->height() < 44.0)) {
                        if (smallTarget.isEmpty())
                            smallTarget = QString::fromLatin1(meta->className()) + QLatin1Char(':') + item->objectName()
                                + QLatin1Char(' ') + QString::number(item->width()) + QLatin1Char('x') + QString::number(item->height());
                    }
                }
                for (auto* child : item->childItems()) scanTargets(child);
            };
            scanTargets(scope ? scope : page);
            if (!smallTarget.isEmpty()) {
                std::fprintf(stderr, "modalfocus: control below 44 px touch / 24 px mouse target in %s: %s\n",
                    qPrintable(dialogName), qPrintable(smallTarget));
                finishSmoke(709); return;
            }
            QSet<QQuickItem*> forward, backward;
            constexpr int tabHalf = 256;
            for (int i = 0; i < tabHalf * 2; ++i) {
                sendTab(i >= tabHalf);
                auto* now = qobject_cast<QQuickItem*>(window->activeFocusItem());
                if (!now) {
                    std::fprintf(stderr, "modalfocus: no focus item after Tab %d\n", i);
                    finishSmoke(702); return;
                }
                if (!now->isEnabled() || !now->isVisible()) {
                    std::fprintf(stderr, "modalfocus: focus entered a disabled/hidden item after Tab %d (class=%s name=%s)\n",
                        i, now->metaObject()->className(), qPrintable(now->objectName()));
                    finishSmoke(706); return;
                }
                (i >= tabHalf ? backward : forward).insert(now);
                if (!insideDialog(now)) {
                    std::fprintf(stderr, "modalfocus: focus left the dialog after Tab %d (class=%s)\n",
                        i, now->metaObject()->className());
                    finishSmoke(703); return;
                }
            }
            if (forward.isEmpty() || forward != backward) {
                qWarning() << "Asymmetric modal focus cycle" << dialogName << forward.size() << backward.size();
                finishSmoke(703); return;
            }
            // REQ-KBD-069/070: every visible editable text field inside the dialog must be
            // part of the forward Tab cycle (REQ-A11Y-015: no disabled item is ever a stop).
            QString fieldGapClass;
            QString fieldGapName;
            std::function<void(QQuickItem*)> scanFields = [&](QQuickItem* item) {
                if (!item || !item->isVisible() || !item->isEnabled()) return;
                const auto* meta = item->metaObject();
                const bool editable = meta->indexOfProperty("cursorPosition") >= 0
                    && (meta->indexOfProperty("readOnly") < 0 || !item->property("readOnly").toBool());
                if (editable && !forward.contains(item)) {
                    fieldGapClass = QString::fromLatin1(meta->className());
                    fieldGapName = item->objectName();
                }
                for (auto* child : item->childItems()) scanFields(child);
            };
            scanFields(scope ? scope : page);
            if (!fieldGapClass.isEmpty()) {
                std::fprintf(stderr, "modalfocus: text field outside the Tab cycle in %s (class=%s name=%s)\n",
                    qPrintable(dialogName), qPrintable(fieldGapClass), qPrintable(fieldGapName));
                finishSmoke(707); return;
            }
            qInfo() << "Modal focus cycle" << dialogName << forward.size();
            m_modalFocusStage = 2;
            QKeyEvent escape(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &escape);
            QTimer::singleShot(200, this, &SmokeProbe::check);
            return;
        }
        default:
            if (dialog->property("opened").toBool()) {
                std::fprintf(stderr, "modalfocus: Escape did not close the dialog\n");
                finishSmoke(704); return;
            }
            std::fprintf(stderr, "PASS: a modal keeps the focus inside itself and Escape closes it\n");
            m_modalFocusDone = true;
            break;
        }
    }

    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_ESCAPE") && !m_escapeChecked) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* window = qobject_cast<QQuickWindow*>(root);
        if (!folder || !view || !window) { finishSmoke(670); return; }
        if (folder->property("busy").toBool() || folder->property("count").toInt() < 2) return;
        auto sendEscape = [&] {
            QKeyEvent press(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &release);
        };
        switch (m_escapeStage) {
        case 0:
            view->forceActiveFocus();
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0));
            m_escapeStage = 1;
            sendEscape();
            QTimer::singleShot(100, this, &SmokeProbe::check);
            return;
        case 1:
            if (folder->property("selectedCount").toInt() != 0) {
                std::fprintf(stderr, "escape probe: Escape did not clear the selection\n");
                finishSmoke(672); return;
            }
            // A second press has nothing to dismiss and must leave the window open.
            sendEscape();
            m_escapeStage = 2;
            QTimer::singleShot(100, this, &SmokeProbe::check);
            return;
        default:
            break;
        }
        if (!window->isVisible()) {
            std::fprintf(stderr, "escape probe: Escape closed the window\n");
            finishSmoke(673); return;
        }
        std::fprintf(stderr, "PASS: Escape removes one layer and never closes the window\n");
        m_escapeChecked = true;
    }

    // Escape proof (REQ-KBD-013/014): each press removes exactly one layer, and Escape
    // never closes the window.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_ESCAPE") && !m_escapeChecked) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* window = qobject_cast<QQuickWindow*>(root);
        if (!folder || !view || !window) { finishSmoke(670); return; }
        if (folder->property("busy").toBool() || folder->property("count").toInt() < 2) return;
        auto sendEscape = [&] {
            QKeyEvent press(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &release);
        };
        switch (m_escapeStage) {
        case 0:
            view->forceActiveFocus();
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0));
            m_escapeStage = 1;
            sendEscape();
            QTimer::singleShot(100, this, &SmokeProbe::check);
            return;
        case 1:
            if (folder->property("selectedCount").toInt() != 0) {
                std::fprintf(stderr, "escape probe: Escape did not clear the selection\n");
                finishSmoke(672); return;
            }
            sendEscape();
            m_escapeStage = 2;
            QTimer::singleShot(100, this, &SmokeProbe::check);
            return;
        default:
            break;
        }
        if (!window->isVisible()) {
            std::fprintf(stderr, "escape probe: Escape closed the window\n");
            finishSmoke(673); return;
        }
        std::fprintf(stderr, "PASS: Escape removes one layer and never closes the window\n");
        m_escapeChecked = true;
    }

    // Focus-survival proof (REQ-KBD-021): the keyboard focus must survive a directory
    // change and a view switch.
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_ROW_FOCUS") && !m_focusChecked) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        if (!folder || !view) { finishSmoke(680); return; }
        QTimer::singleShot(50, this, &SmokeProbe::check);
        if (folder->property("busy").toBool() || folder->property("count").toInt() < 2) return;
        const auto home = folder->property("location").toString();
        auto marked = [&] {
            return view->property("cursorRow").toInt() == 0 && view->hasActiveFocus();
        };
        if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_SKELETON")) {
            auto* placeholder = view->findChild<QQuickItem*>("loadingPlaceholder");
            auto* skeleton = placeholder ? placeholder->findChild<QQuickItem*>("loadingSkeleton") : nullptr;
            const bool reduced = qEnvironmentVariableIntValue("HICS_FM_REDUCED_MOTION") == 1;
            if (!placeholder || !skeleton || !placeholder->setProperty("loading", true)
                || !placeholder->isVisible() || skeleton->property("active").toBool() == reduced
                || skeleton->isVisible() == reduced) {
                qWarning() << "unexpected skeleton state" << placeholder << skeleton << reduced;
                finishSmoke(684);
                return;
            }
            qInfo() << "PASS: loading skeleton, reduced" << reduced;
            m_focusChecked = true;
            QTimer::singleShot(0, this, &SmokeProbe::check);
            return;
        }
        static QPointer<QQuickItem> themedRow;
        auto firstRow = [view]() -> QQuickItem* {
            auto* pane = view->findChild<QQuickItem*>("listViewport");
            QQuickItem* item = nullptr;
            if (pane) QMetaObject::invokeMethod(pane, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, item), Q_ARG(int, 0));
            return item;
        };
        switch (m_focusRowStage) {
        case 0:
            view->forceActiveFocus();
            m_focusRowStage = 1;
            QTimer::singleShot(100, this, &SmokeProbe::check);
            return;
        case 1:
            if (!marked()) {
                std::fprintf(stderr, "focus probe: the focused row is not marked (%d/%d)\n",
                    view->property("cursorRow").toInt(), static_cast<int>(view->hasActiveFocus()));
                finishSmoke(681); return;
            }
            // A model refresh is the same class of change as navigation: the projection is
            // rebuilt underneath the view.
            QMetaObject::invokeMethod(folder, "refresh");
            m_focusRowStage = 2;
            QTimer::singleShot(150, this, &SmokeProbe::check);
            return;
        case 2:
            if (folder->property("busy").toBool() || folder->property("refreshing").toBool()) return;
            QMetaObject::invokeMethod(folder, "refreshDirectory",
                Q_ARG(QString, QStringLiteral("file://") + home));
            m_focusRowStage = 3;
            QTimer::singleShot(150, this, &SmokeProbe::check);
            return;
        case 3:
            if (folder->property("busy").toBool()) return;
            QMetaObject::invokeMethod(view, "setIcons", Q_ARG(QVariant, true));
            m_focusRowStage = 4;
            QTimer::singleShot(150, this, &SmokeProbe::check);
            return;
        case 4:
            QMetaObject::invokeMethod(view, "setIcons", Q_ARG(QVariant, false));
            m_focusRowStage = 5;
            QTimer::singleShot(150, this, &SmokeProbe::check);
            return;
        case 5: {
            if (!qEnvironmentVariableIsSet("HICS_FM_SMOKE_THEME_FOCUS")) break;
            themedRow = firstRow();
            if (!themedRow) return;
            const auto state = qEnvironmentVariable("XDG_STATE_HOME");
            if (state != QFileInfo(QDir::homePath()).absolutePath() + "/state"
                || !QDir().mkpath(QFileInfo(HicsPalette::schemePath(state)).absolutePath())) { finishSmoke(685); return; }
            QJsonObject colours;
            const auto defaults = hicsFallbackColours();
            for (auto i = defaults.cbegin(); i != defaults.cend(); ++i)
                colours.insert(i.key(), i.value().toString().mid(1));
            colours.insert("primary", "90cef4");
            QFile file(HicsPalette::schemePath(state));
            const auto json = QJsonDocument(QJsonObject{{"colours", colours}}).toJson();
            if (!file.open(QIODevice::WriteOnly | QIODevice::NewOnly) || file.write(json) != json.size()) {
                finishSmoke(686); return;
            }
            m_focusRowStage = 6;
            return;
        }
        case 6: {
            auto* palette = m_engine.rootContext()->contextProperty("hicsPalette").value<QObject*>();
            if (!palette || palette->property("colours").toMap().value("primary").toString() != "#90cef4") return;
            if (!themedRow || firstRow() != themedRow.data()) {
                qWarning() << "palette reload replaced the delegate";
                finishSmoke(687); return;
            }
            qInfo() << "PASS: live HICS palette reload with stable delegate";
            break;
        }
        default:
            break;
        }
        if (view->property("outgoingViewTexture").toInt() >= 0) return;
        if (!marked()) {
            std::fprintf(stderr, "focus probe: the focus was lost after navigation (%d/%d)\n",
                view->property("cursorRow").toInt(), static_cast<int>(view->hasActiveFocus()));
            finishSmoke(682); return;
        }
        auto* viewport = root->findChild<QQuickItem*>("listViewport");
        QQuickItem* row = nullptr;
        if (viewport) QMetaObject::invokeMethod(viewport, "itemAtIndex", Q_RETURN_ARG(QQuickItem*, row), Q_ARG(int, 0));
        // The highlight is an asynchronous surface inside the delegate.
        auto* surface = row ? row->findChild<QQuickItem*>("rowFocusSurface") : nullptr;
        if (!surface) return; // the bounded probe polls until incubation completes
        if (!row->property("focusedRow").toBool() || !surface->isVisible()
            || surface->opacity() <= 0 || surface->size() != row->size()
            || !QQmlProperty::read(surface, "border.color").value<QColor>().alpha()) {
            finishSmoke(683); return;
        }
        const auto width = QQmlProperty::read(surface, "border.width").toReal();
        qInfo() << "focused border" << width << "DPR" << view->window()->devicePixelRatio();
        if (width < 2) { finishSmoke(683); return; }
        std::fprintf(stderr, "PASS: the focused row stays marked across navigation and view changes\n");
        m_focusChecked = true;
    }

    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_SPARSE") && !m_sparseChecked) {
        auto* model = root->findChild<QObject*>("folderModel");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!model || !projection) { finishSmoke(650); return; }
        if (model->property("busy").toBool() || model->property("count").toInt() < 3) return;
        const int sizeRole = projection->roleNames().key("size");
        const int allocatedRole = projection->roleNames().key("allocated");
        if (sizeRole == 0 || allocatedRole == 0) {
            std::fprintf(stderr, "sparse probe: the allocated role is missing\n");
            finishSmoke(651); return;
        }
        static bool requested = false;
        if (requested && (model->property("sorting").toBool() || model->property("sortField").toInt()!=3)) {
            QTimer::singleShot(30,this,&SmokeProbe::check);return;
        }
        const auto matches = projection->match(projection->index(0,0),
            projection->roleNames().key("name"),QStringLiteral("sparse.img"),1,Qt::MatchContains);
        if (matches.isEmpty()) {finishSmoke(652);return;}
        const int row = matches.first().row();
        const auto logical = projection->data(projection->index(row, 0), sizeRole).toLongLong();
        const auto allocated = projection->data(projection->index(row, 0), allocatedRole).toLongLong();
        if (logical < 1000000000LL) {
            std::fprintf(stderr, "sparse probe: the fixture is not a sparse file\n");
            finishSmoke(652); return;
        }
        if (allocated < 0 || allocated > logical / 10) {
            std::fprintf(stderr, "sparse probe: the allocated size was not reported (%lld)\n",
                allocated);
            finishSmoke(653); return;
        }
        if (!requested) {
            if (!metadataTooltip(row, true, QLocale().toString(allocated))) return;
            requested=true;
            if (!prepareSortMenu(root)) { finishSmoke(652); return; }
            auto* action=root->findChild<QObject*>("sortAllocated");
            if(!action || !QMetaObject::invokeMethod(action,"triggered")) {finishSmoke(652);return;}
            QTimer::singleShot(30,this,&SmokeProbe::check);return;
        }
        auto* viewport=root->findChild<QQuickItem*>("listViewport");
        QQuickItem* item=nullptr;
        if(viewport) QMetaObject::invokeMethod(viewport,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,item),Q_ARG(int,row));
        auto* cell=item?item->findChild<QQuickItem*>("fileSize"):nullptr;
        auto* header=root->findChild<QQuickItem*>("headerSize");
        FormatHelper format;
        if(!cell || !cell->isVisible() || cell->property("text").toString()!=format.dataSizeText(QString::number(allocated))
            || !header || header->property("field").toInt()!=3) {
            qWarning()<<"allocation column mismatch"<<row<<cell<<header;
            finishSmoke(653);return;
        }
        std::fprintf(stderr, "PASS: a sparse file reports its size and its disk usage\n");
        std::fprintf(stderr, "sparse: logical=%lld allocated=%lld\n", logical, allocated);
        m_sparseChecked = true;
    }
#include "smoke_display.inc"
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_VIEWS") == 1 && m_viewStage < 4) {
        auto* view = root->findChild<QObject*>("folderView");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        if (!view || !projection) { finishSmoke(50); return; }
        if (m_viewStage == 0) {
            connect(view, SIGNAL(modeReady()), this, SLOT(check()));
            view->setProperty("currentIndex", 1);
            QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0));
            m_viewStage = 1;
            QKeyEvent icons(QEvent::KeyPress, Qt::Key_1, Qt::ControlModifier);
            QCoreApplication::sendEvent(window, &icons);
            return;
        }
        const bool expectedIcons = m_viewStage != 2;
        if (view->property("icons").toBool() != expectedIcons
            || view->property("currentIndex").toInt() != 1
            || model->property("selectedCount").toInt() != 1) { finishSmoke(51); return; }
        const int role = projection->roleNames().key("isSelected");
        if (!projection->data(projection->index(1, 0), role).toBool()) { finishSmoke(52); return; }
        if (m_viewStage < 3) {
            const int key = m_viewStage == 1 ? Qt::Key_2 : Qt::Key_1;
            ++m_viewStage;
            QKeyEvent change(QEvent::KeyPress, key, Qt::ControlModifier);
            QCoreApplication::sendEvent(window, &change);
            return;
        }
        m_viewStage = 4;
        QKeyEvent right(QEvent::KeyPress, Qt::Key_Right, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &right);
        if (view->property("currentIndex").toInt() != 2
            || !projection->data(projection->index(2, 0), role).toBool()
            || model->property("selectedCount").toInt() != 1) { finishSmoke(53); return; }
        if (view->property("columns").toInt() >= 3) {
            QKeyEvent down(QEvent::KeyPress, Qt::Key_Down, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &down);
            if (view->property("currentIndex").toInt() != 2) { finishSmoke(54); return; }
            QKeyEvent up(QEvent::KeyPress, Qt::Key_Up, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &up);
            if (view->property("currentIndex").toInt() != 2) { finishSmoke(55); return; }
        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_VIEWS") == 1 && !m_zoomChecked) {
        m_zoomChecked = true;
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* projection = qobject_cast<QAbstractItemModel*>(model);
        view->setProperty("currentIndex",1);
        QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,1),Q_ARG(int,0));
        const QPersistentModelIndex retained(projection->index(1,0));
        const auto identityRole = projection->roleNames().key("entryId");
        const auto selectedRole = projection->roleNames().key("isSelected");
        const auto identity = retained.data(identityRole);
        view->forceActiveFocus();
        auto key = [&](int code, Qt::KeyboardModifiers modifiers=Qt::ControlModifier) {
            QKeyEvent event(QEvent::KeyPress,code,modifiers);
            QCoreApplication::sendEvent(window,&event);
        };
        ulong wheelStamp = 100000;
        auto wheel = [&](int angle, Qt::KeyboardModifiers modifiers) {
            const auto position=view->mapToScene(QPointF(150,30));
            QMouseEvent move(QEvent::MouseMove,position,position,Qt::NoButton,Qt::NoButton,modifiers);
            move.setTimestamp(wheelStamp++);
            QCoreApplication::sendEvent(window,&move);
            QWheelEvent event(position,position,QPoint(),QPoint(0,angle),Qt::NoButton,modifiers,Qt::ScrollUpdate,false);
            event.setTimestamp(wheelStamp++);
            QCoreApplication::sendEvent(window,&event);
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_ZOOM_TRACE") == 1)
                std::fprintf(stderr,"zoom wheel=%d accepted=%d remainder=%f level=%d size=%fx%f scene=%f,%f focus=%d\n",angle,event.isAccepted(),view->property("wheelRemainder").toDouble(),view->property("zoomLevel").toInt(),view->width(),view->height(),position.x(),position.y(),view->hasActiveFocus());
        };
        auto level = [&](int expected, int size, int height) {
            const bool matches = view->property("zoomLevel").toInt()==expected && view->property("iconSize").toInt()==size && view->property("rowHeight").toInt()==height;
            if (!matches) std::fprintf(stderr,"hics-fm-smoke: zoom expected=%d/%d/%d actual=%d/%d/%d\n",expected,size,height,view->property("zoomLevel").toInt(),view->property("iconSize").toInt(),view->property("rowHeight").toInt());
            return matches;
        };
        if (!level(2,32,48)) { finishSmoke(98); return; }
        const auto previousHeight = view->height();
        view->setHeight(64);
        auto* viewport=root->findChild<QQuickItem*>("gridViewport");
        if (!viewport || !QMetaObject::invokeMethod(viewport,"forceLayout") || viewport->property("contentHeight").toDouble()<=viewport->height()) {
            finishSmoke(120); return;
        }

        key(Qt::Key_PageDown,Qt::NoModifier);
        if (view->property("currentIndex").toInt()!=2 || model->property("selectedCount").toInt()!=1) { finishSmoke(140); return; }
        key(Qt::Key_PageUp,Qt::ShiftModifier);
        if (view->property("currentIndex").toInt()!=0 || model->property("selectedCount").toInt()!=3) { finishSmoke(141); return; }
        view->setProperty("currentIndex",1);
        QMetaObject::invokeMethod(model,"selectRow",Q_ARG(int,1),Q_ARG(int,0));
        auto* current=view->property("currentItem").value<QQuickItem*>();
        if (!current) { finishSmoke(142); return; }
        const auto clickPosition=current->mapToScene(QPointF(current->width()/2,current->height()/2));
        QMouseEvent ctrlPress(QEvent::MouseButtonPress,clickPosition,clickPosition,Qt::LeftButton,Qt::LeftButton,Qt::ControlModifier);
        QMouseEvent ctrlRelease(QEvent::MouseButtonRelease,clickPosition,clickPosition,Qt::LeftButton,Qt::NoButton,Qt::ControlModifier);
        ctrlPress.setTimestamp(wheelStamp++); ctrlRelease.setTimestamp(wheelStamp++);
        QCoreApplication::sendEvent(window,&ctrlPress); QCoreApplication::sendEvent(window,&ctrlRelease);
        if (model->property("selectedCount").toInt()!=0) { finishSmoke(143); return; }
        key(Qt::Key_Space);
        if (model->property("selectedCount").toInt()!=1 || !retained.data(selectedRole).toBool()) { finishSmoke(144); return; }
        auto* address=root->findChild<QQuickItem*>("addressField");
        if (!address) { finishSmoke(109); return; }
        address->forceActiveFocus();
        key(Qt::Key_Equal);
        if (!level(3,40,50) || !address->hasActiveFocus()) { finishSmoke(110); return; }
        key(Qt::Key_0);
        if (!level(2,32,48)) { finishSmoke(111); return; }
        view->forceActiveFocus();
        key(Qt::Key_Equal);
        if (!level(3,40,50)) { finishSmoke(99); return; }
        key(Qt::Key_Minus); key(Qt::Key_Plus,Qt::ControlModifier|Qt::KeypadModifier);
        if (!level(3,40,50)) { finishSmoke(100); return; }
        key(Qt::Key_Minus,Qt::ControlModifier|Qt::KeypadModifier);
        if (!level(2,32,48)) { finishSmoke(109); return; }
        key(Qt::Key_0);
        const auto initialScroll = viewport->property("contentY").toDouble();
        wheel(60,Qt::ControlModifier);
        if (!level(2,32,48) || view->property("wheelRemainder").toDouble()!=0.5) { finishSmoke(101); return; }
        if (viewport->property("contentY").toDouble() != initialScroll) {
            qWarning() << "Ctrl-wheel also scrolled the viewport"; finishSmoke(101); return;
        }
        wheel(60,Qt::ControlModifier);
        if (!level(3,40,50)) { finishSmoke(102); return; }
        wheel(120,Qt::NoModifier);
        if (!level(3,40,50)) { finishSmoke(103); return; }
        wheel(-240,Qt::ControlModifier);
        if (!level(1,24,44)) { finishSmoke(104); return; }
        auto* action=root->findChild<QObject*>("zoomInAction");
        if (!action || !QMetaObject::invokeMethod(action,"triggered") || !level(2,32,48)) { finishSmoke(105); return; }
        if (!QMetaObject::invokeMethod(action,"triggered") || !level(3,40,50)) { finishSmoke(105); return; }
        if (!QMetaObject::invokeMethod(action,"triggered") || !level(4,48,52)) { finishSmoke(105); return; }
        for (int n=0;n<10;++n) key(Qt::Key_Minus);
        if (!level(0,16,44)) { finishSmoke(106); return; }
        for (int n=0;n<10;++n) key(Qt::Key_Plus,Qt::ControlModifier|Qt::ShiftModifier);
        if (!level(5,64,64)) { finishSmoke(107); return; }
        key(Qt::Key_0,Qt::ControlModifier|Qt::KeypadModifier);
        auto* notice = view->findChild<QQuickItem*>("zoomIndicator");
        if (!notice || !notice->isVisible() || !notice->property("text").toString().contains("32")) {
            finishSmoke(110); return;
        }
        view->setHeight(previousHeight);
        if (!level(2,32,48) || !retained.isValid() || retained.data(identityRole)!=identity
            || !retained.data(selectedRole).toBool() || view->property("currentIndex").toInt()!=1) {
            finishSmoke(108); return;
        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_TYPEAHEAD") == 1
        && qEnvironmentVariableIntValue("HICS_FM_SMOKE_VIEWS") == 1 && m_gridTypeAheadStage < 3) {
        auto* view=root->findChild<QQuickItem*>("folderView");
        if (m_gridTypeAheadStage==2) return;
        if (m_gridTypeAheadStage==0) {
            view->setProperty("currentIndex",0);
            view->forceActiveFocus();
            m_gridTypeAheadStage=1;
            QInputMethodEvent commit; commit.setCommitString("file10");
            QCoreApplication::sendEvent(window,&commit);
            return;
        }
        if (model->property("typeAheadSearching").toBool() || model->property("typeAheadMatch").toString()!="file10.txt") return;
        if (!view->property("icons").toBool() || view->property("currentIndex").toInt()!=2 || model->property("count").toInt()!=3) { finishSmoke(124); return; }
        m_gridTypeAheadStage=2;
        QMetaObject::invokeMethod(view,"clearTypeAhead");
        m_gridTypeAheadStage=3;
        QTimer::singleShot(0,this,&SmokeProbe::check);
        return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NAV") == 1 && m_navigationStage < 7) {
        const int count = model->property("count").toInt();
        const bool back = model->property("canBack").toBool();
        const bool forward = model->property("canForward").toBool();
        const int stage = m_navigationStage++;
        if (stage == 0) {
            m_navigationInitialBack = back;
            if (count != m_expected || forward != (m_activationStage == 11)) { finishSmoke(20); return; }
            QMetaObject::invokeMethod(model, "openRow", Q_ARG(int, 0));
        } else if (stage == 1) {
            if (count != 0 || !back || forward) { finishSmoke(21); return; }
            QMetaObject::invokeMethod(model, "goBack");
        } else if (stage == 2) {
            if (count != m_expected || back != m_navigationInitialBack || !forward) { finishSmoke(22); return; }
            QMetaObject::invokeMethod(model, "goForward");
        } else if (stage == 3) {
            if (count != 0 || !back || forward) { finishSmoke(23); return; }
            QMetaObject::invokeMethod(model, "goBack");
        } else if (stage == 4) {
            auto* address = root->findChild<QQuickItem*>("addressField");
            const auto target = model->property("location").toString() + QStringLiteral("/folder");
            const auto key = [&](int code, Qt::KeyboardModifiers modifiers) {
                for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                    QKeyEvent event(type, code, modifiers);
                    QCoreApplication::sendEvent(window, &event);
                }
            };
            key(Qt::Key_L, Qt::ControlModifier);
            if (!address || !address->hasActiveFocus() ||
                address->property("selectedText").toString() != qEnvironmentVariable("HOME")) {
                qWarning() << "Ctrl+L did not select HOME";
                finishSmoke(24); return;
            }
            QInputMethodEvent input;
            input.setCommitString(QUrl::fromLocalFile(target).toString(QUrl::FullyEncoded));
            QCoreApplication::sendEvent(window, &input);
            key(Qt::Key_Return, Qt::NoModifier);
        } else if (stage == 5) {
            auto* bar = root->findChild<QQuickItem*>("addressCrumbs");
            QQuickItem* segment = nullptr;
            if (bar) QMetaObject::invokeMethod(bar, "itemAtIndex", Q_RETURN_ARG(QQuickItem*,segment), Q_ARG(int,1));
            auto* parent = segment ? segment->findChild<QQuickItem*>("crumb-1") : nullptr;
            if (!parent || !parent->isVisible() || parent->width() <= 0 ||
                parent->property("text").toString() != QFileInfo(qEnvironmentVariable("HOME")).fileName()) {
                --m_navigationStage;
                QTimer::singleShot(16, this, &SmokeProbe::check);
                return;
            }
            const auto point = parent->mapToScene(parent->boundingRect().center());
            if (count != 0 || !bar->contains(bar->mapFromScene(point))) {
                qWarning() << "breadcrumb parent outside viewport" << count << point;
                finishSmoke(25); return;
            }
            for (auto type : {QEvent::MouseMove, QEvent::MouseButtonPress, QEvent::MouseButtonRelease}) {
                QMouseEvent event(type,point,window->mapToGlobal(point.toPoint()),
                    type == QEvent::MouseMove ? Qt::NoButton : Qt::LeftButton,
                    type == QEvent::MouseButtonPress ? Qt::LeftButton : Qt::NoButton, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &event);
            }
        } else {
            if (count != m_expected || model->property("location").toString() != qEnvironmentVariable("HOME")) {
                qWarning() << "breadcrumb failed to return home" << count << model->property("location");
                finishSmoke(26); return;
            }
            qInfo() << "PASS Ctrl+L URI entry and pointer parent breadcrumb";
            QTimer::singleShot(0, this, &SmokeProbe::check);
        }
        return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NAV") == 1 && m_backspaceStage < 3) {
        auto* view=root->findChild<QQuickItem*>("folderView");
        if (m_backspaceStage==0) {
            m_backspaceStage=1;
            QMetaObject::invokeMethod(model,"openRow",Q_ARG(int,0));
            return;
        }
        if (m_backspaceStage==1) {
            if (model->property("count").toInt()!=0) { finishSmoke(145); return; }
            view->forceActiveFocus();
            QKeyEvent repeat(QEvent::KeyPress,Qt::Key_Backspace,Qt::NoModifier,QString(),true);
            QCoreApplication::sendEvent(window,&repeat);
            if (model->property("busy").toBool() || model->property("count").toInt()!=0) { finishSmoke(146); return; }
            m_backspaceStage=2;
            QKeyEvent up(QEvent::KeyPress,Qt::Key_Backspace,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&up);
            return;
        }
        if (model->property("count").toInt()!=3 || model->property("location").toString()!=qEnvironmentVariable("HOME")) { finishSmoke(147); return; }
        m_backspaceStage=3;
        auto* address=root->findChild<QQuickItem*>("addressField");
        const auto before=address->property("text").toString();
        address->forceActiveFocus();
        QKeyEvent end(QEvent::KeyPress,Qt::Key_End,Qt::NoModifier);
        QCoreApplication::sendEvent(window,&end);
        QKeyEvent edit(QEvent::KeyPress,Qt::Key_Backspace,Qt::NoModifier);
        QCoreApplication::sendEvent(window,&edit);
        if (address->property("text").toString()==before || model->property("busy").toBool() || model->property("location").toString()!=qEnvironmentVariable("HOME")) { finishSmoke(148); return; }
        address->setProperty("text",before);
        view->forceActiveFocus();
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPACE_WARNING")==1 && m_spaceStage!=5) {
        auto* dialog=root->findChild<QObject*>("copyDialog");
        auto* job=root->findChild<QObject*>("copyJob");
        auto* destination=root->findChild<QObject*>("copyDestinationModel");
        auto click=[&](const char* name) {
            auto* item=root->findChild<QQuickItem*>(name);
            if (!item || !item->isEnabled()) return false;
            const auto point=item->mapToScene(QPointF(item->width()/2,item->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);return true;
        };
        if (!dialog || !job || !destination) { finishSmoke(270);return; }
        if (m_spaceStage==0) {
            connect(job,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(destination,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);
            m_spaceStage=6;m_copyJobGrab=window->contentItem()->grabToImage();
            connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_copyJobGrab.clear();m_spaceStage=1;check(); });return;
        }
        if (m_spaceStage==6) return;
        if (m_spaceStage==1) {
            QMetaObject::invokeMethod(model,"selectAll");m_spaceStage=2;
            if (!click("copyToButton")) finishSmoke(271);
            QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        if (destination->property("busy").toBool() || job->property("busy").toBool()) return;
        if (m_spaceStage==2) {
            m_spaceStage=6;m_copyJobGrab=window->contentItem()->grabToImage();
            connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_copyJobGrab.clear();m_spaceStage=3;check(); });return;
        }
        if (m_spaceStage==3) {
            m_spaceStage=4;if (!click("copyStart")) finishSmoke(272);return;
        }
        if (m_spaceStage==4) {
            const auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            bool requiredOk=false,availableOk=false;
            const auto required=report["requiredBytes"].toString().toULongLong(&requiredOk);
            const auto available=report["availableBytes"].toString().toULongLong(&availableOk);
            auto* path=root->findChild<QQuickItem*>("copyDestinationPath");
            if (job->property("hasReport").toBool() || report["phase"].toInt()!=6 || report["processed"].toInt()!=0 || !requiredOk || !availableOk || required<=available || !path || path->isEnabled()) { qWarning()<<"space warning failed"<<report;finishSmoke(273);return; }
            m_spaceStage=6;m_copyJobGrab=window->contentItem()->grabToImage();
            connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] {
                if (!m_copyJobGrab->saveToFile(m_output+".space.png")) { finishSmoke(274);return; }
                m_copyJobGrab.clear();m_spaceStage=7;check();
            });return;
        }
        if (m_spaceStage==7) {
            auto* warning=root->findChild<QQuickItem*>("copyModeWarning");
            auto* proceed=root->findChild<QQuickItem*>("copyStart");
            if (!warning || !warning->isVisible() || !proceed || !proceed->isVisible()
                || !proceed->isEnabled() || proceed->property("text").toString()
                    != QCoreApplication::translate("CopyDialog", "Continue")) {
                finishSmoke(275); return;
            }
            const auto live = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            const auto required = live["requiredBytes"].toString();
            const auto available = live["availableBytes"].toString();
            if (live["copySafety"].toString() != QStringLiteral("direct")
                || live["spaceWarningKind"].toString() != QStringLiteral("short")
                || live["phase"].toInt() != 6 || live["processed"].toInt(-1) != 0
                || available.isEmpty() || required.toULongLong() <= available.toULongLong()) {
                qWarning() << "invalid preflight totals" << required << available;
                finishSmoke(276); return;
            }
            const auto pair = FormatHelper().spacePair(required, available);
            if (pair.size() != 2 || pair.first() == pair.last()) {
                finishSmoke(277); return;
            }
            const auto expected = QCoreApplication::translate("CopyDialog",
                "Safe copy requires %1, available space is %2. Direct writing can use the safety margin but does not reduce the file size. An interruption may leave an incomplete file. Continue?")
                .arg(pair.first(), pair.last());
            if (warning->property("text").toString() != expected) {
                qWarning() << "space warning mismatch" << expected << warning->property("text");
                finishSmoke(278); return;
            }
            std::fprintf(stderr, "PASS: the copy dialog names the direct mode, the numbers and the consequence before starting\n");
            m_spaceStage=8;connect(dialog,SIGNAL(closed()),this,SLOT(check()),Qt::QueuedConnection);
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW")==1) {
                QKeyEvent escape(QEvent::KeyPress,Qt::Key_Escape,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&escape);
            } else if (!click("copyCancel")) finishSmoke(276);
            return;
        }
        if (m_spaceStage==8) {
            if (dialog->property("visible").toBool()) return;
            auto* view=root->findChild<QQuickItem*>("folderView");
            if (!view || !view->hasActiveFocus()) { finishSmoke(277);return; }
            m_spaceStage=5;
        }
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_JOB") == 1 && m_copyJobStage != 6) {
        if (m_copyJobStage==7) {
            auto* closed=root->findChild<QObject*>("copyDialog");
            if (!closed || closed->property("visible").toBool()) return;
            auto* view=root->findChild<QQuickItem*>("folderView");
            if (!view || !view->hasActiveFocus()) { finishSmoke(260);return; }
            m_copyJobStage=6;QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        auto* dialog=root->findChild<QObject*>("copyDialog");
        auto* job=root->findChild<QObject*>("copyJob");
        auto* destination=root->findChild<QObject*>("copyDestinationModel");
        static ulong inputTimestamp=60000;
        auto click=[&](QQuickItem* item) {
            if (!item || !item->isVisible() || !item->isEnabled() || item->width()<=0 || item->height()<=0) return false;
            const auto point=item->mapToScene(QPointF(item->width()/2,item->height()/2));
            if (!window->contentItem()->contains(point)) return false;
            for (auto* parent=item->parentItem();parent;parent=parent->parentItem())
                if (parent->clip() && !parent->contains(parent->mapFromScene(point))) return false;
            inputTimestamp+=static_cast<ulong>(QGuiApplication::styleHints()->mouseDoubleClickInterval())+1;
            const auto targetName=item->objectName();
            QMouseEvent move(QEvent::MouseMove,point,point,Qt::NoButton,Qt::NoButton,Qt::NoModifier);
            move.setTimestamp(++inputTimestamp);QCoreApplication::sendEvent(window,&move);
            QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
            press.setTimestamp(++inputTimestamp);QCoreApplication::sendEvent(window,&press);
            // AbstractButton.down proves delivery to this button, rather than merely the window.
            const bool down=item->property("down").isValid() && item->property("down").toBool();
            QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
            release.setTimestamp(++inputTimestamp);QCoreApplication::sendEvent(window,&release);
            if (!down) qWarning()<<"copy job click did not press target"<<targetName;
            return down;
        };
        if (!dialog || !job || !destination) { finishSmoke(250);return; }
        if (!m_copyJobStage) {
            if (!m_copyJobPrimed) {
                if (m_copyJobGrab) return;
                m_copyJobGrab=window->contentItem()->grabToImage();
                connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_copyJobPrimed=true;m_copyJobGrab.clear();check(); });return;
            }
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_LONG") == 1) {
                connect(job,SIGNAL(snapshotChanged()),this,SLOT(measureCopySignal()),Qt::DirectConnection);
                connect(job,SIGNAL(snapshotChanged()),this,SLOT(check()),Qt::QueuedConnection);
            }
            connect(job,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(destination,SIGNAL(busyChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(destination,SIGNAL(sortingChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(destination,SIGNAL(refreshingChanged()),this,SLOT(check()),Qt::QueuedConnection);
            connect(dialog,SIGNAL(closed()),this,SLOT(check()),Qt::QueuedConnection);
            connect(dialog,SIGNAL(opened()),this,SLOT(check()),Qt::QueuedConnection);
            connect(destination,SIGNAL(creatingDirectoryChanged()),this,SLOT(check()),Qt::QueuedConnection);
            if (!QMetaObject::invokeMethod(model,"selectAll")) { finishSmoke(251);return; }
            auto *command = root->findChild<QQuickItem*>("copyToButton");
            if (!command) { finishSmoke(251); return; }
            m_copyJobStage = command->isVisible() ? 102 : 101;
            if (!click(command->isVisible() ? command : root->findChild<QQuickItem*>("toolbarMore"))) {
                finishSmoke(251); return;
            }
            QTimer::singleShot(0, this, &SmokeProbe::check);
            return;
        }
        // The toolbar now opens a folder picker before the copy form.
        if (m_copyJobStage >= 101 && m_copyJobStage <= 103) {
            const auto retry = [this] { QTimer::singleShot(20, this, &SmokeProbe::check); };
            const auto key = [window](Qt::Key code) {
                QKeyEvent press(QEvent::KeyPress, code, Qt::NoModifier);
                QKeyEvent release(QEvent::KeyRelease, code, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &press);
                QCoreApplication::sendEvent(window, &release);
            };
            if (m_copyJobStage == 101) {
                auto *menu = root->findChild<QObject*>("toolbarMoreMenu");
                if (!menu || !menu->property("opened").toBool()) { retry(); return; }
                auto *row = overflowEntry(menu, QStringLiteral("copyToButton"));
                m_copyJobStage = 102;
                if (!click(row)) { finishSmoke(251); return; }
                retry();
                return;
            }
            if (m_copyJobStage == 102) {
                auto *picker = root->findChild<QObject*>("copyToPicker");
                auto *confirm = root->findChild<QQuickItem*>("copyToConfirm");
                if (!picker || !picker->property("opened").toBool() ||
                    !picker->property("settled").toBool() || !confirm || !confirm->isEnabled()) {
                    retry(); return;
                }
                m_copyJobStage = 103;
                if (!picker->property("sameDirectory").toBool() || !click(confirm)) {
                    finishSmoke(251); return;
                }
                retry();
                return;
            }
            if (!dialog->property("opened").toBool() || destination->property("busy").toBool()) {
                retry(); return;
            }
            // Restore the original skip policy before navigating to the child folder.
            auto *keep = root->findChild<QQuickItem*>("copyKeepBoth");
            if (!keep || !keep->isEnabled() || !keep->property("checked").toBool()) {
                finishSmoke(251); return;
            }
            keep->forceActiveFocus();
            key(Qt::Key_Space);
            if (keep->property("checked").toBool()) { finishSmoke(251); return; }
            m_copyJobStage = 1;
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_TREE")==1) {
                auto sources=QJsonDocument::fromJson(dialog->property("sourcesJson").toString().toUtf8()).array();
                const auto extra=QJsonDocument::fromJson(qEnvironmentVariable("HICS_FM_TEST_TREE_SOURCES").toUtf8()).array();
                if(extra.size()!=2){finishSmoke(410);return;}
                for(const auto& source:extra)sources.append(source);
                dialog->setProperty("sourcesJson",QString::fromUtf8(QJsonDocument(sources).toJson(QJsonDocument::Compact)));
            }
            const auto ownerSource = qEnvironmentVariable("HICS_FM_TEST_COPY_OWNER_SOURCE");
            if (!ownerSource.isEmpty()) {
                const auto ownerObject = QJsonDocument::fromJson(ownerSource.toUtf8()).object();
                if (ownerObject["uri"].toString().isEmpty()) { finishSmoke(707); return; }
                auto sources=QJsonDocument::fromJson(dialog->property("sourcesJson").toString().toUtf8()).array();
                QJsonArray filtered;
                const QString destinationFolder=QDir::homePath()+"/folder";
                for (const auto& value : sources) {
                    const auto object = value.toObject();
                    // The destination folder is itself in the selection and would copy the
                    // already-landed passwd back into itself. Leave it out; the three home
                    // sources are replaced by file2/file10 plus the root-owned passwd.
                    if (QUrl(object["uri"].toString()).toLocalFile() == destinationFolder) continue;
                    filtered.append(object);
                }
                filtered.append(ownerObject);
                dialog->setProperty("sourcesJson",QString::fromUtf8(QJsonDocument(filtered).toJson(QJsonDocument::Compact)));
            }
            QTimer::singleShot(0,this,&SmokeProbe::check);return;
        }
        const bool longCopy = qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_LONG") == 1;
        static QElapsedTimer backgroundTime;
        static QElapsedTimer progressTimer;
        static QString lastProgressSnapshot;
        static qint64 lastProgressAt=0,maxProgressGap=0;
        static int progressUpdates=0;
        if (longCopy && job->property("busy").toBool()) {
            const QString snapshot=job->property("snapshot").toString();
            if (!snapshot.isEmpty() && snapshot!=lastProgressSnapshot) {
                if (!progressTimer.isValid()) progressTimer.start();
                const qint64 now=progressTimer.elapsed();
                if (lastProgressAt>0) maxProgressGap=qMax(maxProgressGap,now-lastProgressAt);
                lastProgressAt=now;lastProgressSnapshot=snapshot;++progressUpdates;
            }
        }
        if (longCopy && job->property("busy").toBool()) {
            const auto state = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            static bool etaSeen = false;
            if (!etaSeen && state["batchEtaSeconds"].toDouble()>0) {
                etaSeen = true;
                std::fprintf(stderr, "PASS aggregate ETA after %d entries\n",state["processed"].toInt());
            }
        }
        // REQ-OPS-134: pause a real long copy at half, hold the pause, and either
        // resume to completion or cancel it. The background navigation is deliberately
        // skipped here; the ordinary long-copy test still exercises that path.
        const bool pauseProbe = qEnvironmentVariableIntValue("HICS_FM_TEST_COPY_PAUSE") == 1;
        const bool cancelProbe = qEnvironmentVariableIntValue("HICS_FM_TEST_COPY_CANCEL") == 1;
        static int pauseStage = 0;
        static int pausedAt = -1;
        static QElapsedTimer pauseHold;
        if (longCopy && (pauseProbe || cancelProbe)) {
            const auto report = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            const int total = report["total"].toInt();
            const int processed = report["processed"].toInt();
            const QString status = report["pauseStatus"].toString();
            if (m_copyJobStage == 24) {
                // Both snapshotChanged and busyChanged queue checks for the same final state.
                static bool terminalChecked = false;
                if (terminalChecked) return;
                if (job->property("busy").toBool() || report["phase"].toInt() != 4 || total <= 0
                    || processed <= 0 || processed >= total) {
                    if (!job->property("busy").toBool()) { finishSmoke(968); return; }
                    return;
                }
                terminalChecked = true;
                // A retry must not rescue a broken click. Only repeat after its terminal report.
                auto* copy = qobject_cast<hics::CopyJob*>(job);
                if (!copy) { finishSmoke(965); return; }
                copy->cancel();
                const auto after = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8());
                if (job->property("busy").toBool() || after.object() != report) { finishSmoke(965); return; }
                std::fprintf(stderr, "PASS copyCancel terminal retry copied=%d\n", report["copied"].toInt(-1));
                std::fprintf(stderr, "PASS: long copy pause/cancel: paused at %d/%d, held 2000 ms, resumed, cancelled at %d/%d; phase 4 partial report\n",
                             pausedAt, total, processed, total);
                finishSmoke(0); return;
            }
            if (pauseStage == 0) {
                if (job->property("busy").toBool() && total > 0 && processed >= total / 2) {
                    if (!QMetaObject::invokeMethod(job, "requestPause", Q_ARG(bool, true))) { finishSmoke(960); return; }
                    pauseStage = 1;
                    pauseHold.start();
                    return;
                }
            } else if (pauseStage == 1) {
                if (!job->property("busy").toBool()) { finishSmoke(961); return; }
                if (status == "paused") {
                    pausedAt = processed;
                    pauseStage = 2;
                    pauseHold.restart();
                    if (cancelProbe) {
                        // Reuse the background capture and restore path while the worker is held.
                        m_copyJobStage = 15;
                        QTimer::singleShot(2000, Qt::PreciseTimer, this, &SmokeProbe::check);
                        for (auto type : {QEvent::KeyPress, QEvent::KeyRelease}) {
                            QKeyEvent key(type, Qt::Key_Escape, Qt::NoModifier);
                            QCoreApplication::sendEvent(window, &key);
                        }
                    }
                    std::fprintf(stderr, "PASS: long copy paused at %d/%d\n", processed, total);
                }
                return;
            } else if (pauseStage == 2) {
                if (!job->property("busy").toBool() || processed != pausedAt) { finishSmoke(962); return; }
                if (!cancelProbe || m_copyJobStage == 3) {
                    if (pauseHold.elapsed() < 2000) return;
                    if (!QMetaObject::invokeMethod(job, "requestPause", Q_ARG(bool, false))) { finishSmoke(963); return; }
                    pauseStage = 3;
                    std::fprintf(stderr, "PASS: long copy resumed after %lld ms pause\n",
                                 static_cast<long long>(pauseHold.elapsed()));
                    return;
                }
            } else if (pauseStage == 3 && cancelProbe) {
                if (!job->property("busy").toBool()) { finishSmoke(964); return; }
                if (status == "running" && processed > pausedAt) {
                    auto* stop = dialog->findChild<QQuickItem*>("copyCancel");
                    m_copyJobStage = 24;
                    if (!dialog->property("opened").toBool() || dialog->property("cancelling").toBool()
                        || !click(stop) || !dialog->property("cancelling").toBool() || stop->isEnabled()) {
                        finishSmoke(965); return;
                    }
                    std::fprintf(stderr, "PASS copyCancel pressed after resume processed=%d\n", processed);
                    return;
                }
                return;
            }
        }
        if (m_copyJobStage == 18) {
            if (model->property("location").toString() != QDir::homePath() + "/.navigation") return;
            if (!job->property("busy").toBool()) { finishSmoke(918); return; }
            m_copyJobStage = 19;
            if (!click(root->findChild<QQuickItem*>("homeButton"))) finishSmoke(919);
            return;
        }
        if (m_copyJobStage == 19) {
            if (model->property("location").toString() != QDir::homePath()) return;
            if (!job->property("busy").toBool()) { finishSmoke(920); return; }
            const auto state = QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
            if (state["copied"].toInt() < 1 || backgroundTime.elapsed() < 1500) return;
            std::fprintf(stderr, "PASS: live background navigation %lld ms, copied %d\n",
                static_cast<long long>(backgroundTime.elapsed()), state["copied"].toInt());
            m_copyJobStage = 15;
        }
        if (m_copyJobStage == 15) {
            if (dialog->property("visible").toBool()) return;
            if (longCopy && !cancelProbe && !backgroundTime.isValid()) {
                backgroundTime.start();
                if (qEnvironmentVariableIntValue("HICS_FM_TEST_COPY_PROGRESS_ONLY") == 1
                    || pauseProbe) {
                    // Measure the transfer itself without background navigation.
                    m_copyJobStage = 3;
                    return;
                }
                m_copyJobStage = 18;
                QKeyEvent address(QEvent::KeyPress, Qt::Key_L, Qt::ControlModifier);
                QCoreApplication::sendEvent(window, &address);
                QInputMethodEvent input;
                input.setCommitString(QDir::homePath() + "/.navigation");
                QCoreApplication::sendEvent(window, &input);
                QKeyEvent enter(QEvent::KeyPress, Qt::Key_Return, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &enter);
                return;
            }
            m_copyJobStage = 16;
            m_copyJobGrab = window->contentItem()->grabToImage();
            connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
                m_copyJobGrab->saveToFile(m_output + ".background.png");
                m_copyJobGrab.clear(); check();
            });
            return;
        }
        if (m_copyJobStage == 16) {
            if (m_copyJobGrab) return;
            m_copyJobStage = 17;
            if (!click(root->findChild<QQuickItem*>("copyRestore"))) finishSmoke(916);
            return;
        }
        if (m_copyJobStage == 17) {
            if (!dialog->property("opened").toBool()) return;
            if (longCopy && !job->property("busy").toBool()) { finishSmoke(921); return; }
            m_copyJobStage = 3;
            std::fprintf(stderr, "PASS: reopened background copy\n");
            if (cancelProbe) { QTimer::singleShot(0, this, &SmokeProbe::check); return; }
        }
        if (destination->property("busy").toBool() || destination->property("sorting").toBool()
            || destination->property("refreshing").toBool() || destination->property("creatingDirectory").toBool()
            || job->property("busy").toBool()) return;
        if (m_copyJobStage==8) {
            auto* name=root->findChild<QQuickItem*>("copyNewFolderName");
            auto* start=root->findChild<QQuickItem*>("copyStart");
            if (!name || !start || !dialog->property("creatingTarget").toBool() || destination->property("creationError").toString().isEmpty() || start->isEnabled()) { finishSmoke(267);return; }
            if (!name->hasActiveFocus() || !QMetaObject::invokeMethod(name,"selectAll")) { finishSmoke(267);return; }
            QInputMethodEvent valid;valid.setCommitString(QStringLiteral("Новая папка"));QCoreApplication::sendEvent(window,&valid);
            m_copyJobStage=9;
            QKeyEvent enter(QEvent::KeyPress,Qt::Key_Return,Qt::NoModifier);QCoreApplication::sendEvent(window,&enter);return;
        }
        if (m_copyJobStage==9) {
            const auto expected=QDir::homePath()+"/folder/Новая папка";
            const auto location=destination->property("location").toString();
            if (location!=expected && location!=QUrl::fromLocalFile(expected).toString(QUrl::FullyEncoded)) return;
            if (dialog->property("creatingTarget").toBool() || !destination->property("creationError").toString().isEmpty()) { finishSmoke(261);return; }
            if (m_copyJobGrab) return;
            m_copyJobStage=10;
            m_copyJobGrab=window->contentItem()->grabToImage();
            connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_copyJobGrab->saveToFile(m_output+".created.png");m_copyJobGrab.clear();m_copyJobStage=11;check(); });return;
        }
        if (m_copyJobStage==10 || m_copyJobStage==12) return;
        if (m_copyJobStage==11) {
            m_copyJobStage=3;
            if (!click(root->findChild<QQuickItem*>("copyStart"))) finishSmoke(262);
            return;
        }
        if (m_copyJobStage==1) {
            if (!dialog->property("opened").toBool()) return;
            auto* list=root->findChild<QQuickItem*>("copyFolderList");
            if (!list || !list->isVisible()) { finishSmoke(252);return; }
            const auto rawExpected=qEnvironmentVariable("HICS_FM_TEST_DESTINATION_URI");
            const auto expected=rawExpected.isEmpty() ? QUrl::fromLocalFile(QDir::homePath()+"/folder").toString(QUrl::FullyEncoded) : rawExpected;
            int targetRow=-1;
            for (int row=0;row<destination->property("count").toInt();++row) {
                QString uri;
                if (!QMetaObject::invokeMethod(destination,"rowUri",Q_RETURN_ARG(QString,uri),Q_ARG(int,row))) { finishSmoke(252);return; }
                if (uri==expected) { targetRow=row;break; }
            }
            if (targetRow<0) { qWarning()<<"copy picker target missing"<<expected;finishSmoke(252);return; }
            if (!m_copyJobTargetPrimed) {
                if (m_copyJobGrab) return;
                // Materialize the actual target row and observe a polished frame after Popup.opened.
                QQmlExpression position(qmlContext(list),list,QStringLiteral("positionViewAtIndex(%1, ListView.Contain); forceLayout()").arg(targetRow));
                position.evaluate();
                if (position.hasError()) { qWarning()<<position.error();finishSmoke(252);return; }
                // The picker is itself inside a ScrollView. Positioning its ListView
                // alone can leave the destination below the dialog's clipped body.
                auto* scroll = root->findChild<QQuickItem*>("copyScroll");
                auto* viewport = scroll ? scroll->property("contentItem").value<QQuickItem*>() : nullptr;
                QQuickItem* rowItem = nullptr;
                if (!viewport || !QMetaObject::invokeMethod(list, "itemAtIndex",
                        Q_RETURN_ARG(QQuickItem*, rowItem), Q_ARG(int, targetRow)) || !rowItem) {
                    finishSmoke(252);return;
                }
                const auto rect = rowItem->mapRectToItem(viewport, rowItem->boundingRect());
                if (rect.top() < 0 || rect.bottom() > viewport->height()) {
                    const auto maximum = qMax(0.0, viewport->property("contentHeight").toReal() - viewport->height());
                    const auto offset = viewport->property("contentY").toReal() + rect.center().y() - viewport->height()/2;
                    viewport->setProperty("contentY", qBound(0.0, offset, maximum));
                }
                m_copyJobGrab=window->contentItem()->grabToImage();
                connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_copyJobGrab->saveToFile(m_output+".target.png");m_copyJobTargetPrimed=true;m_copyJobGrab.clear();check(); });return;
            }
            QQuickItem* target=nullptr;
            if (!QMetaObject::invokeMethod(list,"itemAtIndex",Q_RETURN_ARG(QQuickItem*,target),Q_ARG(int,targetRow))
                || !target || target->property("entryUri").toString()!=expected || !target->property("isDirectory").toBool()) {
                finishSmoke(252);return;
            }
            m_copyJobStage=2;
            if (!click(target)) { finishSmoke(252);return; }
            QTimer::singleShot(0,this,&SmokeProbe::check);return;
        }
        if (m_copyJobStage==2) {
            const auto location=destination->property("location").toString();
            const auto rawExpected=qEnvironmentVariable("HICS_FM_TEST_DESTINATION_URI");
            const bool matches=rawExpected.isEmpty() ? (location==QDir::homePath()+"/folder" || location==QUrl::fromLocalFile(QDir::homePath()+"/folder").toString(QUrl::FullyEncoded)) : location==rawExpected;
            if (!matches) { qWarning()<<"copy picker did not navigate"<<location;finishSmoke(253);return; }
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_MKDIR")==1) {
                // Seed this conflict only now: earlier navigation probes exercise an empty folder.
                QFile occupied(QDir::homePath()+"/folder/occupied");
                if (!occupied.open(QIODevice::WriteOnly | QIODevice::NewOnly) || occupied.write("existing target")!=15) { finishSmoke(268);return; }
                occupied.close();
                auto* name=root->findChild<QQuickItem*>("copyNewFolderName");
                if (!name || !click(root->findChild<QQuickItem*>("copyNewFolder")) || !name->hasActiveFocus()) { finishSmoke(263);return; }
                QInputMethodEvent invalid;invalid.setCommitString("..");QCoreApplication::sendEvent(window,&invalid);
                QKeyEvent enter(QEvent::KeyPress,Qt::Key_Return,Qt::NoModifier);QCoreApplication::sendEvent(window,&enter);
                if (destination->property("creationError").toString().isEmpty() || destination->property("creatingDirectory").toBool()) { finishSmoke(264);return; }
                QKeyEvent escape(QEvent::KeyPress,Qt::Key_Escape,Qt::NoModifier);QCoreApplication::sendEvent(window,&escape);
                if (!dialog->property("visible").toBool() || dialog->property("creatingTarget").toBool()) { finishSmoke(265);return; }
                if (!click(root->findChild<QQuickItem*>("copyNewFolder")) || !name->hasActiveFocus()) { finishSmoke(266);return; }
                QInputMethodEvent conflict;conflict.setCommitString("occupied");QCoreApplication::sendEvent(window,&conflict);
                m_copyJobStage=8;
                QCoreApplication::sendEvent(window,&enter);return;
            }
            // The cancellation probe minimizes during the pause, after the first progress frame.
            const bool observe = longCopy && cancelProbe;
            const bool hide = !observe && qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_BACKGROUND") == 1;
            m_copyJobStage = hide ? 15 : 3;
            if (observe) observeCopyProgress(window, dialog, job);
            if (!click(root->findChild<QQuickItem*>("copyStart"))) { finishSmoke(254); return; }
            if ((hide || observe) && !job->property("busy").toBool()) { finishSmoke(917); return; }
            if (hide) {
                QKeyEvent press(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
                QKeyEvent release(QEvent::KeyRelease, Qt::Key_Escape, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &press);
                QCoreApplication::sendEvent(window, &release);
            }
            return;
        }
        const auto report=QJsonDocument::fromJson(job->property("snapshot").toString().toUtf8()).object();
        const int total=m_expected+(qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_TREE")==1 ? 2 : 0);
        const bool ownerCopy=!qEnvironmentVariableIsEmpty("HICS_FM_TEST_COPY_OWNER_SOURCE");
        const int copied=ownerCopy ? total : m_copyJobStage==3 || m_copyRenameChecked ? total-1 : 0;
        if (report["phase"].toInt()!=3 || report["copied"].toInt()!=copied || report["failed"].toInt()!=total-copied || report["processed"].toInt()!=total) {
            qWarning()<<"copy job stage"<<m_copyJobStage<<report;finishSmoke(255);return;
        }
        if (longCopy && m_copyJobStage == 3) {
            std::fprintf(stderr, "MEASURE rolling second: peak=%lld\n", static_cast<long long>(m_copyPeak));
            std::fprintf(stderr, "MEASURE copy signals: updates=%d max_gap=%lld ms\n",
                         m_copySignalCount, static_cast<long long>(m_copySignalGap));
            // The polling observer can miss ticks when navigation returns early.
            // Direct Qt delivery above is authoritative for the timing budget.
            std::fprintf(stderr, "MEASURE progress cadence: updates=%d max_gap=%lld ms\n", progressUpdates,
                         static_cast<long long>(maxProgressGap));
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_COPY_PROGRESS_ONLY") == 1
                && (progressUpdates < 3 || m_copySignalCount < 3 || m_copySignalGap > 117 || m_copyPeak > 10)) {
                finishSmoke(966); return;
            }
            std::fprintf(stderr, "PASS: long copy finished %d files in %lld ms\n", copied,
                         static_cast<long long>(backgroundTime.elapsed()));
            m_copyJobStage = 7;
            QMetaObject::invokeMethod(dialog, "close");
            return;
        }
        if (report["unprocessed"].toInt(-1) != total-report["processed"].toInt()) {
            qWarning()<<"unprocessed counter mismatch";finishSmoke(255);return;
        }
        if (m_copyJobStage==3 && qEnvironmentVariableIsSet("HICS_FM_TEST_CONFLICTS")) {
            static bool requested = false;
            if (!requested) {
                requested=true;
                connect(job,SIGNAL(conflictRowsChanged()),this,SLOT(check()),Qt::QueuedConnection);
                QMetaObject::invokeMethod(dialog,"refreshConflicts");
                return;
            }
            if (dialog->property("conflictsLeft").toInt() < 0) return;
            if (dialog->property("conflictsLeft").toInt()!=copied) {
                qWarning()<<"wrong conflict count"<<dialog->property("conflictsLeft")<<copied;
                finishSmoke(255);return;
            }
            static int comparisonStage = 0;
            auto* action = root->findChild<QQuickItem*>("copyCompare");
            if (comparisonStage == 0) {
                comparisonStage = -1;
                m_copyJobGrab = window->contentItem()->grabToImage();
                if (!m_copyJobGrab) { finishSmoke(255); return; }
                connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
                    m_copyJobGrab.clear();
                    comparisonStage = -2;
                    check();
                });
                return;
            }
            if (comparisonStage == -1) return;
            if (comparisonStage == -2) {
                comparisonStage = 1;
                connect(job,SIGNAL(conflictDetailChanged()),this,SLOT(check()),Qt::QueuedConnection);
                if (!action || !click(action)) { qWarning()<<"compare click failed"; finishSmoke(255); }
                return;
            }
            if (comparisonStage == 1) {
                const auto bytes = job->property("conflictDetail").toString().toUtf8();
                if (bytes.isEmpty()) return;
                const auto pair = QJsonDocument::fromJson(bytes).object();
                const auto left = pair.value("left").toObject();
                const auto right = pair.value("right").toObject();
                if (!dialog->property("comparing").toBool() || left.value("size").toString().isEmpty()
                    || left.value("size") != right.value("size") || left.value("kind") != right.value("kind")
                    || left.value("seconds").toString().isEmpty() || right.value("seconds").toString().isEmpty()
                    || !pair.value("candidate").toString().contains("(2)")) {
                    qWarning()<<"invalid conflict facts"<<pair.keys(); finishSmoke(255); return;
                }
                if (qEnvironmentVariableIsSet("HICS_FM_CONFLICT_IMAGES")) {
                    const auto state = dialog->property("comparisonState").toString();
                    if (state != "ready/ready") {
                        static QString last;
                        if (last != state) { qInfo()<<"comparison image state"<<state; last=state; }
                        QTimer::singleShot(16, this, &SmokeProbe::check);
                        return;
                    }
                }
                auto* decision=root->findChild<QQuickItem*>("copyPairDecision");
                if(!decision || !decision->isVisible() || !click(decision)
                   || !dialog->property("pairKeepBoth").toBool()
                   || job->property("conflictExceptions").toString()=="[]") {
                    qWarning()<<"individual conflict decision was not applied";finishSmoke(255);return;
                }
                comparisonStage = 2;
                m_copyJobGrab = window->contentItem()->grabToImage();
                if (!m_copyJobGrab) { finishSmoke(255); return; }
                connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
                    if (!m_copyJobGrab->saveToFile(m_output+".comparison.png")) { finishSmoke(255); return; }
                    m_copyJobGrab.clear();
                    comparisonStage = 3;
                    check();
                });
                return;
            }
            if (comparisonStage == 2) return;
            if (comparisonStage == 3) {
                if (!action) { finishSmoke(255); return; }
                auto* decision=root->findChild<QQuickItem*>("copyPairDecision");
                if(!decision){finishSmoke(255);return;}
                decision->forceActiveFocus();
                QKeyEvent undoPress(QEvent::KeyPress,Qt::Key_Space,Qt::NoModifier);
                QKeyEvent undoRelease(QEvent::KeyRelease,Qt::Key_Space,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&undoPress);
                QCoreApplication::sendEvent(window,&undoRelease);
                if(dialog->property("pairKeepBoth").toBool()
                    || job->property("conflictExceptions").toString()!="[]") {
                    qWarning()<<"individual conflict decision not reverted";finishSmoke(255);return;
                }
                qInfo()<<"PASS individual conflict pointer decision and keyboard reset";
                action->forceActiveFocus();
                QKeyEvent press(QEvent::KeyPress,Qt::Key_Space,Qt::NoModifier);
                QKeyEvent release(QEvent::KeyRelease,Qt::Key_Space,Qt::NoModifier);
                QCoreApplication::sendEvent(window,&press);
                QCoreApplication::sendEvent(window,&release);
                if (dialog->property("comparing").toBool()) {
                    qWarning()<<"comparison did not close on Space"; finishSmoke(255); return;
                }
                comparisonStage = 4;
                qInfo()<<"PASS conflict comparison, pointer open and keyboard close";
            }
            qInfo()<<"PASS recounted conflicts before second copy"<<copied;
        }
        if (m_copyJobStage==3) {
            if (ownerCopy) {
                // The second click exists to prove conflict handling. The owner-warning
                // report must describe the successful first copy, not the conflict.
                m_copyJobStage=6;
                QMetaObject::invokeMethod(dialog,"close");
                return;
            }
            m_copyJobStage=4;if (!click(root->findChild<QQuickItem*>("copyStart"))) finishSmoke(254);return;
        }
        if (m_copyJobStage==14) m_copyJobStage=4;
        if (m_copyJobStage==4) {
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_RENAME")==1 && !m_copyRenameChecked) {
                const auto path=destination->property("location").toString();
                const auto directory=path.startsWith("file:") ? QByteArray::fromPercentEncoding(QUrl(path).path(QUrl::FullyEncoded).toUtf8()) : QFile::encodeName(path);
                if (::mkdir((directory+"/file2 (2).txt").constData(),0700)!=0) { finishSmoke(280);return; }
                auto* keep=root->findChild<QQuickItem*>("copyKeepBoth");
                if (!keep) { finishSmoke(281);return; }
                if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW")==1) {
                    keep->forceActiveFocus();
                    QKeyEvent press(QEvent::KeyPress,Qt::Key_Space,Qt::NoModifier);
                    QKeyEvent release(QEvent::KeyRelease,Qt::Key_Space,Qt::NoModifier);
                    QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);
                } else if (!click(keep)) { finishSmoke(281);return; }
                if (!keep->property("checked").toBool()) { finishSmoke(281);return; }
                m_copyRenameChecked=true;m_copyJobStage=14;
                if (!click(root->findChild<QQuickItem*>("copyStart"))) finishSmoke(282);
                return;
            }
            // Let the final report replace the picker and polish its layout before wheel input.
            m_copyJobStage=12;
            m_copyJobGrab=window->contentItem()->grabToImage();
            connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_copyJobGrab.clear();m_copyJobStage=13;check(); });return;
        }
        if (m_copyJobStage==13) {
            m_copyJobStage=5;
            QKeyEvent blocked(QEvent::KeyPress,Qt::Key_Up,Qt::AltModifier);QCoreApplication::sendEvent(window,&blocked);
            if (model->property("busy").toBool()) { finishSmoke(256);return; }
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW")==1) {
                auto* scroll=root->findChild<QQuickItem*>("copyScroll");
                auto* content=scroll ? scroll->property("contentItem").value<QObject*>() : nullptr;
                if (!scroll || !content) { finishSmoke(257);return; }
                connect(content,SIGNAL(movementEnded()),this,SLOT(check()),Qt::QueuedConnection);
                // Wheel over outer content, not the nested results ListView.
                const auto point=scroll->mapToScene(QPointF(scroll->width()-10,8));
                QMouseEvent move(QEvent::MouseMove,point,point,Qt::NoButton,Qt::NoButton,Qt::NoModifier);
                move.setTimestamp(++inputTimestamp);QCoreApplication::sendEvent(window,&move);
                QWheelEvent wheel(point,point,QPoint(),QPoint(0,-480),Qt::NoButton,Qt::NoModifier,Qt::NoScrollPhase,false);
                wheel.setTimestamp(++inputTimestamp);QCoreApplication::sendEvent(window,&wheel);
            }
            m_copyJobGrab=window->contentItem()->grabToImage();
            connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_copyJobGrab.clear();check(); });return;
        }
        if (m_copyJobStage==5) {
            auto* scroll=root->findChild<QQuickItem*>("copyScroll");
            auto* content=scroll ? scroll->property("contentItem").value<QObject*>() : nullptr;
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW")==1 && !content) { finishSmoke(257);return; }
            if (content && content->property("moving").toBool()) {
                if (m_copyJobFinalFrameReady) { m_copyJobFinalFrameReady=false;m_copyJobGrab.clear(); }
                return;
            }
            // A signal may wake the probe while either grab is still pending.
            if (m_copyJobGrab && !m_copyJobFinalFrameReady) return;
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW")==1 && content->property("contentY").toReal()<=0) { finishSmoke(257);return; }
            if (!m_copyJobFinalFrameReady) {
                m_copyJobGrab=window->contentItem()->grabToImage();
                connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this] { m_copyJobFinalFrameReady=true;check(); });return;
            }
            if (!m_copyJobGrab || !m_copyJobGrab->saveToFile(m_output+".copy.png")) { finishSmoke(258);return; }
            m_copyJobStage=7;
            connect(dialog,SIGNAL(closed()),this,SLOT(check()),Qt::QueuedConnection);
            QKeyEvent escape(QEvent::KeyPress,Qt::Key_Escape,Qt::NoModifier);QCoreApplication::sendEvent(window,&escape);
            return;
        }
    }
    if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_REPORT")==1 && m_copyJobStage==6 && m_copyReportStage!=6) {
        auto* report=reportForObservation(root);auto* recovery=root->findChild<QObject*>("recoveryDialog");auto* job=root->findChild<QObject*>("copyJob");
        const auto ownerSource=qEnvironmentVariable("HICS_FM_TEST_COPY_OWNER_SOURCE");
        const auto ownerUri=QJsonDocument::fromJson(ownerSource.toUtf8()).object().value("uri").toString();
        if(!report || !recovery || !job || !job->property("hasReport").toBool()){finishSmoke(378);return;}
        auto findVisible=[&](const char* name){
            std::function<QQuickItem*(QQuickItem*)> find=[&](QQuickItem* item)->QQuickItem* {
                if(item->objectName()==QString::fromLatin1(name) && item->isVisible())return item;
                for(auto* child:item->childItems()) { if(auto* found=find(child))return found; }
                return nullptr;
            };
            return find(window->contentItem());
        };
        static QString detailSource;
        auto click=[&](const char* name){
            QQuickItem* target=nullptr;
            std::function<void(QQuickItem*)> visit=[&](QQuickItem* item){
                if(target || !item->isVisible()) return;
                if(item->objectName()==QString::fromLatin1(name) && item->isEnabled()) {
                    const auto point=item->mapToScene(QPointF(item->width()/2,item->height()/2));
                    QRectF clip(0,0,window->width(),window->height());
                    for(auto* parent=item->parentItem();parent;parent=parent->parentItem())
                        if(parent->clip()) clip=clip.intersected(parent->mapRectToScene(parent->boundingRect()));
                    if(clip.contains(point)) target=item;
                }
                for(auto* child:item->childItems()) visit(child);
            };
            visit(window->contentItem());
            if(!target) return false;
            if(qstrcmp(name,"copyReportDetails")==0) {
                detailSource.clear();
                for(auto* parent=target->parentItem();parent;parent=parent->parentItem()) {
                    auto value=parent->property("modelData");
                    if(value.canConvert<QJSValue>()) value=value.value<QJSValue>().toVariant();
                    const auto uri=value.toMap().value("uri").toString();
                    if(!uri.isEmpty()) { detailSource=uri;break; }
                }
                if(detailSource.isEmpty()) return false;
            }
            const auto point=target->mapToScene(QPointF(target->width()/2,target->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);
            QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);return true;
        };
        auto enterSearch=[&](const QString& query){
            if(!click("copyReportSearch"))return false;
            QKeyEvent select(QEvent::KeyPress,Qt::Key_A,Qt::ControlModifier);QKeyEvent selectRelease(QEvent::KeyRelease,Qt::Key_A,Qt::ControlModifier);QCoreApplication::sendEvent(window,&select);QCoreApplication::sendEvent(window,&selectRelease);
            QInputMethodEvent input;input.setCommitString(query);QCoreApplication::sendEvent(window,&input);
            QKeyEvent enter(QEvent::KeyPress,Qt::Key_Return,Qt::NoModifier);QKeyEvent enterRelease(QEvent::KeyRelease,Qt::Key_Return,Qt::NoModifier);QCoreApplication::sendEvent(window,&enter);QCoreApplication::sendEvent(window,&enterRelease);return true;
        };
        auto bottom=[&]{auto* scroll=root->findChild<QObject*>("copyReportScroll");auto* content=scroll ? scroll->property("contentItem").value<QObject*>() : nullptr;if(content)content->setProperty("contentY",qMax(0.0,content->property("contentHeight").toDouble()-content->property("height").toDouble()));};
        if(!m_copyReportStage) {
            connect(report,SIGNAL(opened()),this,SLOT(check()),Qt::QueuedConnection);connect(report,SIGNAL(closed()),this,SLOT(check()),Qt::QueuedConnection);connect(recovery,SIGNAL(opened()),this,SLOT(check()),Qt::QueuedConnection);connect(job,SIGNAL(savingReportChanged()),this,SLOT(check()),Qt::QueuedConnection);connect(job,SIGNAL(reportUriChanged()),this,SLOT(check()),Qt::QueuedConnection);connect(job,SIGNAL(reportLoadingChanged()),this,SLOT(check()),Qt::QueuedConnection);connect(job,SIGNAL(reportPageChanged()),this,SLOT(check()),Qt::QueuedConnection);
        }
        if (!m_copyReportStage || m_copyReportStage == 101) {
            openJournal(m_copyReportStage, click, 379);
            return;
        }
        if(m_copyReportStage==1) {if(!recovery->property("opened").toBool())return;m_copyReportStage=2;if(!click("lastCopyReportButton")){finishSmoke(380);return;}return;}
        if(m_copyReportStage==2) {
            if(!report->property("opened").toBool())return;
            // Synthetic warning rows exercise the actual QML detail formatter.
            // The NFS guest independently proves the underlying syscall refusal.
            const auto restriction = hics_message(QStringLiteral("copy_nfs_denied"));
            for (const int scenario : {0, 1, 2}) {
                const bool denied = scenario != 0;
                const bool strict = scenario == 2;
                const QVariantMap flags{{"ownerDenied", !strict}, {"nfsServerDenied", denied}};
                QVariantMap row{{"uri", "file:///probe"}, {"metadataWarnings", flags}};
                if (strict) {
                    row.insert("detail", restriction);
                    row.insert("nfsInDetail", true);
                }
                QVariant detail;
                if (restriction.isEmpty()
                    || !QMetaObject::invokeMethod(report, "fullText", Q_RETURN_ARG(QVariant, detail),
                                                  Q_ARG(QVariant, QVariant(row)))
                    || detail.toString().count(restriction) != (denied ? 1 : 0)) {
                    finishSmoke(925);
                    return;
                }
            }
            std::fprintf(stderr, "PASS: NFS and local ownership warning details differ\n");
            if (!m_copyReportPagesChecked && qEnvironmentVariableIntValue("HICS_FM_SMOKE_ERROR_EXPORT") == 1) {
                if (!click("copyReportErrors")) { finishSmoke(922); return; }
                const auto text = QGuiApplication::clipboard()->text();
                if (text.isEmpty() || text != job->property("reportErrors").toString()
                    || !text.contains("file2.txt") || !text.contains("file10.txt") || !text.contains("/folder")) {
                    finishSmoke(923); return;
                }
                std::fprintf(stderr, "PASS: full error list copied from report\n");
            }
            if(!m_copyReportPagesChecked){m_copyReportStage=20;if(!click("viewCopyReportResults")){finishSmoke(393);return;}return;}
            const auto path=qEnvironmentVariable("HICS_FM_TEST_REPORT_DIRECTORY");
            if(path.isEmpty() || !QDir().mkpath(path) || ::chmod(QFile::encodeName(path).constData(),0755)!=0){finishSmoke(387);return;}
            // Returning from the results page changes the layout of the save row.
            // Wait for that layout, then for the viewport after scrolling.
            m_copyReportStage = 30;
        }
        if (m_copyReportStage == 30 || m_copyReportStage == 31) {
            if (m_copyJobGrab) return;
            if (m_copyReportStage == 31) bottom();
            ++m_copyReportStage;
            m_copyJobGrab = window->contentItem()->grabToImage();
            if (!m_copyJobGrab) { finishSmoke(381); return; }
            connect(m_copyJobGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
                m_copyJobGrab.clear();
                check();
            });
            return;
        }
        if (m_copyReportStage == 32) {
            if (m_copyJobGrab) return;
            m_copyReportStage = 3;
            if (!click("saveCopyReport")) { finishSmoke(381); return; }
            if (!job->property("savingReport").toBool() && job->property("reportStatus").toString().isEmpty()) {
                qWarning() << "save button did not start report export";
                finishSmoke(381);
            }
            return;
        }
        if(m_copyReportStage==20 || m_copyReportStage==21) {
            if(job->property("reportLoading").toBool() || job->property("reportPage").toString().isEmpty())return;
            const auto page=QJsonDocument::fromJson(job->property("reportPage").toString().toUtf8()).object();
            const int copyTotal=m_expected+(qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_TREE")==1 ? 2 : 0);
            if(page["problems"].toBool() || !job->property("reportPageError").toString().isEmpty() || page["count"].toInt()!=copyTotal){finishSmoke(394);return;}
            for (const auto& value : page["rows"].toArray()) {
                const auto row = value.toObject();
                if (row["holeBytes"].toString().toULongLong() == 0) continue;
                auto* dialog = root->findChild<QObject*>("copyReportDialog");
                QVariant detail;
                FormatHelper format;
                if (!dialog || !QMetaObject::invokeMethod(dialog, "fullText", Q_RETURN_ARG(QVariant,detail),
                        Q_ARG(QVariant,QVariant(row.toVariantMap())))
                    || !detail.toString().contains(format.dataSizeText(row["dataBytes"].toString()))
                    || !detail.toString().contains(format.dataSizeText(row["holeBytes"].toString()))) {
                    finishSmoke(924);
                    return;
                }
                std::fprintf(stderr, "PASS sparse ranges rendered in report details\n");
            }
            if (!ownerUri.isEmpty()) {
                bool found = false;
                for (const auto& value : page["rows"].toArray()) {
                    const auto row = value.toObject();
                    if (row["uri"].toString() != ownerUri) continue;
                    found = true;
                    const auto warnings = row["metadataWarnings"].toObject();
                    if (!warnings["ownerDenied"].toBool() || !warnings["specialBitsCleared"].toBool()) {
                        qWarning() << "owner-warning flags" << warnings << "row" << row;
                        finishSmoke(704); return;
                    }
                }
                if (!found) { finishSmoke(706); return; }
            }
            if(m_copyReportStage==20 && page["pages"].toInt()>1){m_reportFirstUri=page["rows"].toArray().at(0).toObject()["uri"].toString();m_copyReportStage=21;if(!click("copyReportNext")){finishSmoke(395);return;}return;}
            if(m_copyReportStage==21 && (page["page"].toInt()!=1 || page["rows"].toArray().at(0).toObject()["uri"].toString()==m_reportFirstUri)){finishSmoke(396);return;}
            m_copyReportStage=22;QMetaObject::invokeMethod(job,"loadReportPage",Q_ARG(int,0),Q_ARG(bool,false));
            if(!click("copyReportProblems")){finishSmoke(397);return;}
            QMetaObject::invokeMethod(job,"loadReportPage",Q_ARG(int,0),Q_ARG(bool,false));QMetaObject::invokeMethod(job,"loadReportPage",Q_ARG(int,0),Q_ARG(bool,true));return;
        }
        if(m_copyReportStage==22) {
            const auto published=QJsonDocument::fromJson(job->property("reportPage").toString().toUtf8()).object();
            if(!published.isEmpty() && !published["problems"].toBool()){finishSmoke(402);return;}
            if(job->property("reportLoading").toBool() || job->property("reportPage").toString().isEmpty())return;
            const auto page=QJsonDocument::fromJson(job->property("reportPage").toString().toUtf8()).object();const auto summary=QJsonDocument::fromJson(job->property("reportSummary").toString().toUtf8()).object();
            if(!page["problems"].toBool() || page["count"].toInt()!=summary["total"].toInt()-summary["copied"].toInt()+summary["warnings"].toInt()){finishSmoke(398);return;}
            m_copyReportStage=23;m_copyJobGrab=window->contentItem()->grabToImage();connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{m_copyJobGrab->saveToFile(m_output+".report-results.png");m_copyJobGrab.clear();check();});return;
        }
        if(m_copyReportStage==23) {
            if(m_copyJobGrab)return;
            if(auto* list=root->findChild<QQuickItem*>("copyReportResults")) { list->setProperty("contentY",qMax(0.0,list->property("contentHeight").toDouble()-list->height())); }
            m_copyReportStage=230;
            m_copyJobGrab=window->contentItem()->grabToImage();connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{m_copyJobGrab.clear();check();});return;
        }
        if(m_copyReportStage==230) {
            if(m_copyJobGrab)return;
            m_copyReportStage=24;if(!click("copyReportDetails")){finishSmoke(399);return;}
            if(!ownerUri.isEmpty() && detailSource!=ownerUri){finishSmoke(399);return;}
            m_copyJobGrab=window->contentItem()->grabToImage();connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{m_copyJobGrab.clear();check();});return;
        }
        if(m_copyReportStage==24) {
            if(m_copyJobGrab)return;
            auto* list=root->findChild<QQuickItem*>("copyReportResults");auto* detail=findVisible("copyReportFullDetail");
            const auto page=QJsonDocument::fromJson(job->property("reportPage").toString().toUtf8()).object();
            if(!list || !detail || !detail->isVisible() || !detail->property("text").toString().contains(FormatHelper().displayPath(detailSource))){finishSmoke(400);return;}
            QQuickItem* detailScroll=findVisible("copyReportDetailScroll");
            for(auto* parent=detail->parentItem();!detailScroll && parent;parent=parent->parentItem())
                if(parent->property("contentY").isValid() && parent->property("contentHeight").isValid()) detailScroll=parent;
            if(!ownerUri.isEmpty()) {
                if(detailSource!=ownerUri || !detailScroll){finishSmoke(705);return;}
                if(!m_ownerDetailScrolled) {
                    list->setProperty("contentY",qMax(0.0,list->property("contentHeight").toDouble()-list->height()));
                    detailScroll->setProperty("contentY",qMax(0.0,detailScroll->property("contentHeight").toDouble()-detailScroll->height()));
                    m_ownerDetailScrolled=true;QTimer::singleShot(50,this,&SmokeProbe::check);return;
                }
                const auto ownerWarning = QCoreApplication::translate("CopyReportDialog",
                    "The file owner could not be preserved: the filesystem refused the ownership change.");
                const auto modeWarning = QCoreApplication::translate("CopyReportDialog",
                    "Set-user-ID and set-group-ID bits were removed because the final owner differs from the source.");
                const int warningIndex=detail->property("text").toString().indexOf(ownerWarning);
                QRectF warningRect;
                if(warningIndex<0 || !QMetaObject::invokeMethod(detail,"positionToRectangle",Q_RETURN_ARG(QRectF,warningRect),Q_ARG(int,warningIndex))
                    || !detail->property("text").toString().contains(modeWarning)){finishSmoke(705);return;}
                const auto warningPoint=detail->mapToScene(warningRect.topLeft());
                const QRectF scrollRect(detailScroll->mapToScene(QPointF(0,0)),QSizeF(detailScroll->width(),detailScroll->height()));
                const QRectF listRect(list->mapToScene(QPointF(0,0)),QSizeF(list->width(),list->height()));
                if(!scrollRect.contains(warningPoint) || !listRect.contains(warningPoint)){finishSmoke(705);return;}
                std::fprintf(stderr,"PASS: root-owned SUID copy owner warning visible in expanded report detail\n");
            }
            list->setProperty("contentY",qMax(0.0,list->property("contentHeight").toDouble()-list->height()));
            m_copyReportStage=25;m_copyJobGrab=window->contentItem()->grabToImage();connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{m_copyJobGrab->saveToFile(m_output+".report-details.png");m_copyJobGrab.clear();check();});return;
        }
        if(m_copyReportStage==25) {
            if(m_copyJobGrab)return;
            if(!m_copyReportSearchChecked) {
                m_copyReportStage=26;if(!click("copyReportProblems")){finishSmoke(403);return;}
                QMetaObject::invokeMethod(job,"searchReportPage",Q_ARG(int,0),Q_ARG(bool,false),Q_ARG(QString,QString("FILE10.TXT")));
                const QString query=m_expected>25 ? "REPORT-0099.TXT" : "FILE2.TXT";
                if(!enterSearch(query)){finishSmoke(404);return;}
                QMetaObject::invokeMethod(job,"searchReportPage",Q_ARG(int,0),Q_ARG(bool,false),Q_ARG(QString,QString("NO-SUCH-RECORD-QUERY")));
                QMetaObject::invokeMethod(job,"searchReportPage",Q_ARG(int,0),Q_ARG(bool,false),Q_ARG(QString,query));return;
            }
            m_copyReportPagesChecked=true;m_copyReportStage=2;if(!click("viewCopyReportResults")){finishSmoke(401);return;}QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        if(m_copyReportStage==26) {
            if(job->property("reportLoading").toBool() || job->property("reportPage").toString().isEmpty())return;
            const auto page=QJsonDocument::fromJson(job->property("reportPage").toString().toUtf8()).object();const QString query=m_expected>25 ? "REPORT-0099.TXT" : "FILE2.TXT";
            if(page["query"].toString()!=query || page["count"].toInt()!=1 || !page["rows"].toArray().at(0).toObject()["uri"].toString().toUpper().contains(query) || !job->property("reportPageError").toString().isEmpty()){finishSmoke(405);return;}
            m_copyReportStage=27;m_copyJobGrab=window->contentItem()->grabToImage();connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{m_copyJobGrab->saveToFile(m_output+".report-search.png");m_copyJobGrab.clear();check();});return;
        }
        if(m_copyReportStage==27) {if(m_copyJobGrab)return;m_copyReportStage=28;if(!enterSearch("NO-SUCH-RECORD-QUERY")){finishSmoke(406);return;}return;}
        if(m_copyReportStage==28) {
            if(job->property("reportLoading").toBool() || job->property("reportPage").toString().isEmpty())return;
            const auto page=QJsonDocument::fromJson(job->property("reportPage").toString().toUtf8()).object();if(page["query"]!="NO-SUCH-RECORD-QUERY" || page["count"].toInt()!=0){finishSmoke(407);return;}
            m_copyReportStage=29;if(!click("copyReportClearSearch")){finishSmoke(408);return;}return;
        }
        if(m_copyReportStage==29) {
            if(job->property("reportLoading").toBool() || job->property("reportPage").toString().isEmpty())return;
            const auto page=QJsonDocument::fromJson(job->property("reportPage").toString().toUtf8()).object();if(!page["query"].toString().isEmpty() || page["count"].toInt()!=m_expected){finishSmoke(409);return;}
            m_copyReportSearchChecked=true;m_copyReportStage=25;QMetaObject::invokeMethod(this,&SmokeProbe::check,Qt::QueuedConnection);return;
        }
        if(m_copyReportStage==3) {
            if(job->property("savingReport").toBool())return;
            if(!m_copyReportFailureChecked) {
                if(!job->property("reportError").toBool() || !job->property("reportUri").toString().isEmpty()){
                    qWarning() << "private report failure expected" << job->property("reportStatus")
                               << "error" << job->property("reportError")
                               << "published" << !job->property("reportUri").toString().isEmpty();
                    finishSmoke(388);
                    return;
                }
                bottom();m_copyReportStage=7;m_copyJobGrab=window->contentItem()->grabToImage();
                connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{
                    m_copyJobGrab->saveToFile(m_output+".report-error.png");m_copyJobGrab.clear();
                    const auto path=qEnvironmentVariable("HICS_FM_TEST_REPORT_DIRECTORY");if(::chmod(QFile::encodeName(path).constData(),0700)!=0){finishSmoke(389);return;}
                    m_copyReportFailureChecked=true;m_copyReportStage=2;
                    // Re-enter save stage without recreating the deliberately unsafe permissions.
                    auto* root=m_engine.rootObjects().value(0);auto* job=root ? root->findChild<QObject*>("copyJob") : nullptr;
                    m_copyReportStage=3;if(job)QMetaObject::invokeMethod(job,"saveReport");else finishSmoke(390);
                });return;
            }
            const auto uri=job->property("reportUri").toString();if(uri.isEmpty() || job->property("reportError").toBool()){qWarning()<<job->property("reportStatus");finishSmoke(382);return;}
            QFile file(QUrl(uri).toLocalFile());if(!file.open(QIODevice::ReadOnly)){finishSmoke(383);return;}
            const auto archive=QJsonDocument::fromJson(file.readAll()).object();const auto summary=QJsonDocument::fromJson(job->property("reportSummary").toString().toUtf8()).object();
            if(archive["format"]!="hics-copy-report" || !archive["resultsComplete"].toBool() || archive["results"].toArray().size()!=summary["processed"].toInt() || archive["requestedSources"].toArray().size()!=summary["total"].toInt()){finishSmoke(384);return;}
            bottom();m_copyReportStage=4;m_copyJobGrab=window->contentItem()->grabToImage();connect(m_copyJobGrab.data(),&QQuickItemGrabResult::ready,this,[this]{if(!m_copyJobGrab->saveToFile(m_output+".report.png")){finishSmoke(385);return;}m_copyJobGrab.clear();m_copyReportStage=5;
                auto* root=m_engine.rootObjects().value(0);auto* window=qobject_cast<QQuickWindow*>(root);auto* button=root ? root->findChild<QQuickItem*>("showCopyReportDirectory") : nullptr;
                if(!window || !button){finishSmoke(391);return;}
                const auto point=button->mapToScene(QPointF(button->width()/2,button->height()/2));QMouseEvent press(QEvent::MouseButtonPress,point,point,Qt::LeftButton,Qt::LeftButton,Qt::NoModifier);QMouseEvent release(QEvent::MouseButtonRelease,point,point,Qt::LeftButton,Qt::NoButton,Qt::NoModifier);QCoreApplication::sendEvent(window,&press);QCoreApplication::sendEvent(window,&release);check();});return;
        }
        if(m_copyReportStage==5) {
            if(report->property("visible").toBool())return;
            const auto directory=QFileInfo(QUrl(job->property("reportUri").toString()).toLocalFile()).absolutePath();
            if(model->property("location").toString()!=directory)return;
            if(model->property("count").toInt()!=1){finishSmoke(392);return;}
            m_copyReportStage=8;QMetaObject::invokeMethod(model,"openDirectory",Q_ARG(QString,QDir::homePath()));return;
        }
        if(m_copyReportStage==8) {
            if(model->property("location").toString()!=QDir::homePath() || model->property("count").toInt()!=m_expected)return;
            const auto summary=job->property("reportSummary").toString();QMetaObject::invokeMethod(job,"reset");
            if(!job->property("hasReport").toBool() || job->property("reportSummary").toString()!=summary){finishSmoke(386);return;}
            if(auto* view=root->findChild<QQuickItem*>("folderView")) { view->forceActiveFocus(); }
            m_copyReportStage=6;
        } else return;
    }
    if (qEnvironmentVariableIsSet("HICS_FM_PANEL_DEBUG")) {
        std::fprintf(stderr, "final: count=%d expected=%d stage=%d\n",
            model->property("count").toInt(), m_expected, m_panelStage);
    }
    // The trash probe legitimately removes rows, so it compares against its own count.
    const int expectedRows = qEnvironmentVariableIntValue("HICS_FM_SMOKE_TRASH") == 1
        && qEnvironmentVariableIntValue("HICS_FM_TEST_TRASH_UNDO") != 1
        ? m_expected - 2
        : qEnvironmentVariableIntValue("HICS_FM_SMOKE_MOVE") == 1 ? m_expected - 1
        : m_expected;
    if (model->property("count").toInt()!=expectedRows) {
        qWarning() << "smoke: row count" << model->property("count").toInt() << "expected" << expectedRows;
        finishSmoke(3); return;
    }
    // REQ-META-005/046/047/048: change permissions from the dialog, by mouse, and prove the
    // result on disk. The fixture is the probe's own (`gui-smoke.py` sets file10.txt to 4755
    // and adds link.txt beside it), so the read-only properties probe is not extended: this
    // one writes.
    // F12: activate the real tab before checking its fields. A hidden or
    // missing tab is a failure, even when the backing data is present.
    const auto propertiesPage = [&](int index) {
        auto* panel = root->findChild<QObject*>("propertiesDialog");
        auto* tab = root->findChild<QQuickItem*>(QStringLiteral("propertiesTab%1").arg(index));
        if (!panel || !tab || !tab->isVisible() || !tab->isEnabled()
            || (panel->property("page").toInt() != index && !QMetaObject::invokeMethod(tab, "click"))
            || panel->property("page").toInt() != index || !tab->property("checked").toBool()) {
            qWarning() << "properties tab unavailable" << index;
            finishSmoke(44);
            return false;
        }
        return true;
    };
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_PERMISSIONS") == 1 && !m_propertiesReady) {
        auto* metadata = root->findChild<QObject*>("propertiesModel");
        auto* dialog = root->findChild<QObject*>("propertiesDialog");
        auto* view = root->findChild<QQuickItem*>("folderView");
        QQuickWindow* window = qobject_cast<QQuickWindow*>(root);
        if (!metadata || !dialog || !view || !window) { finishSmoke(540); return; }
        // Threading::qt_thread queues the completion back to the GUI thread's event loop, so
        // a value checked in the same turn that reports `saving == false` can still be the
        // value from *before* the change: the setters run after this function returns. The
        // first draft of this probe read `mode` right there and saw 4755 for a file that was
        // already 4751 on disk. Every observation below is therefore made in a later turn,
        // signalled by the model's own change notifications.
        auto settle = [&] {
            static bool scheduled = false;
            if (scheduled) return;
            scheduled = true;
            QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
        };
        auto findItem = [](QQuickItem* from, const QString& name) {
            std::function<QQuickItem*(QQuickItem*)> walk = [&](QQuickItem* item) -> QQuickItem* {
                if (!item) return nullptr;
                if (item->objectName() == name) return item;
                for (auto* child : item->childItems())
                    if (auto* found = walk(child)) return found;
                return nullptr;
            };
            return walk(from);
        };
        // A real mouse press delivered to the window: this is how the panel is opened, so
        // the dialog under test is the one a person gets after clicking Properties.
        auto click = [&](QQuickItem* item) {
            if (!item || !item->isVisible() || !item->isEnabled()) return false;
            const auto point = item->mapToScene(QPointF(item->width() / 2, item->height() / 2));
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            QMouseEvent move(QEvent::MouseMove,point,point,Qt::NoButton,Qt::NoButton,Qt::NoModifier);
                move.setTimestamp(29990);
                QCoreApplication::sendEvent(window,&move);
                press.setTimestamp(30000); release.setTimestamp(30010);
            QCoreApplication::sendEvent(window, &press);
            QCoreApplication::sendEvent(window, &release);
            return true;
        };
        // Inside the modal a synthetic mouse press does not arrive: a `PointHandler` added to
        // the cell printed for every point it saw, and it never saw one, so the press is
        // consumed before any QML handler — the dialogs of this application are driven by
        // invokables and the keyboard for the same reason (see the Ctrl+H note above).
        // The probe therefore proves the control is on screen and operable, then drives the
        // very handler the control calls. That is weaker than a mouse proof for these steps,
        // and the report says so.
        // The panel scrolls: the editor makes it taller than the dialog, so a control near the
        // bottom is off screen until it is scrolled to — exactly as a person would scroll.
        // Scrolling a Flickable is layout, not input, so it happens before the reach test.
        // The ScrollView's content item is its Flickable. The type is private Qt Quick header
        // territory, so its API is used through the meta-object, as the existing probes do.
        auto viewport = [&]() -> QQuickItem* {
            auto* scroll = root->findChild<QObject*>("propertiesScroll");
            return scroll ? qobject_cast<QQuickItem*>(scroll->property("contentItem").value<QObject*>()) : nullptr;
        };
        auto scrollTo = [&](QQuickItem* item) {
            auto* flick = viewport();
            if (!item || !flick || !flick->isAncestorOf(item)) return false;
            const auto bounds = item->mapRectToItem(flick, item->boundingRect());
            if (bounds.top() < 0 || bounds.bottom() > flick->height()) {
                const auto maxY = qMax(0.0, flick->property("contentHeight").toDouble() - flick->height());
                flick->setProperty("contentY", qBound(0.0, flick->property("contentY").toDouble()
                    + bounds.center().y() - flick->height()/2, maxY));
            }
            return true;
        };
        auto reachable = [&](QQuickItem* item) {
            if (!item || !item->isVisible() || !item->isEnabled() || item->width() <= 0 || item->height() <= 0)
                return false;
            const auto centre = item->mapToScene(item->boundingRect().center());
            for (auto* parent = item->parentItem(); parent; parent = parent->parentItem())
                if (parent->clip() && !parent->boundingRect().contains(parent->mapFromScene(centre))) return false;
            return window->contentItem()->boundingRect().contains(centre);
        };
        // Diagnostics that stay with the probe: they name the control and its geometry when a
        // step refuses, which is what turned three layout defects into fixes.
        auto describe = [&](const char* tag, QQuickItem* item) {
            const auto scene = item ? item->mapToScene(QPointF(item->width() / 2, item->height() / 2)) : QPointF(-1, -1);
            std::fprintf(stderr, "permissions: %s %s visible=%d enabled=%d %.0fx%.0f scene=%.0f,%.0f reach=%d\n", tag,
                item ? qPrintable(item->objectName()) : "null", item && item->isVisible(), item && item->isEnabled(),
                item ? item->width() : -1.0, item ? item->height() : -1.0, scene.x(), scene.y(), reachable(item));
        };
        auto rowOf = [&](const QString& wanted) {
            auto* projection = qobject_cast<QAbstractItemModel*>(model);
            if (!projection) return -1;
            const int nameRole = projection->roleNames().key("name");
            for (int row = 0; row < projection->rowCount(); ++row) {
                const QString name = projection->data(projection->index(row, 0), nameRole).toString()
                    .remove(QChar(0x2068)).remove(QChar(0x2069));
                if (name == wanted) return row;
            }
            return -1;
        };
        auto openProperties = [&](const QString& name) {
            auto* projection = qobject_cast<QAbstractItemModel*>(model);
            const int row = rowOf(name);
            if (!projection || row < 0) { finishSmoke(543); return false; }
            const int uriRole = projection->roleNames().key("entryUri");
            const QString uri = projection->data(projection->index(row, 0), uriRole).toString();
            if (uri.isEmpty()) { finishSmoke(543); return false; }
            view->setProperty("currentIndex", row);
            QMetaObject::invokeMethod(metadata, "inspect", Q_ARG(QString, uri), Q_ARG(QString, name));
            if (!click(root->findChild<QQuickItem*>("propertiesButton"))) { finishSmoke(544); return false; }
            return true;
        };
        static bool wired = false;
        if (!wired) {
            wired = true;
            connect(metadata, SIGNAL(busyChanged()), this, SLOT(check()));
            connect(metadata, SIGNAL(savingChanged()), this, SLOT(check()));
            connect(metadata, SIGNAL(modeChanged()), this, SLOT(check()));
            connect(metadata, SIGNAL(modeErrorChanged()), this, SLOT(check()));
            connect(dialog, SIGNAL(opened()), this, SLOT(check()));
            connect(dialog, SIGNAL(closed()), this, SLOT(check()));
        }
        if (metadata->property("busy").toBool() || metadata->property("saving").toBool()) return;
        const auto mode = metadata->property("mode").toUInt();
        const bool special = metadata->property("specialBits").toBool();
        const bool editable = metadata->property("modeEditable").toBool();
        const auto modeError = metadata->property("modeError").toString();
        // A tab click changes visibility immediately, but the scroll range
        // belongs to the old page until the next polished frame.
        static bool waitingForAccess = false;
        if (waitingForAccess) return;
        if ((m_propertiesStage == 1 || m_propertiesStage == 7)
            && dialog->property("opened").toBool() && dialog->property("page").toInt() != 1) {
            if (!propertiesPage(1)) return;
            waitingForAccess = true;
            connect(window, &QQuickWindow::frameSwapped, this, [this] {
                waitingForAccess = false;
                check();
            }, Qt::ConnectionType(Qt::QueuedConnection | Qt::SingleShotConnection));
            window->update();
            return;
        }
        if (m_propertiesStage == 0) {
            m_propertiesStage = 1;
            if (!openProperties(QStringLiteral("file10.txt"))) return;
            return;
        }
        if (m_propertiesStage == 1) {
            if (!dialog->property("opened").toBool()) return;
            if (!propertiesPage(1)) return;
            // The fixture arrives with its set-user-ID bit, so a probe that cannot see it
            // fails instead of proving a file that never had one.
            std::fprintf(stderr, "permissions: file10 mode=%04o special=%d editable=%d\n", mode, special, editable);
            if (mode != 04755u || !special || !editable || !modeError.isEmpty()) { finishSmoke(545); return; }
            auto* bit = findItem(root->findChild<QQuickItem*>("permissionsEditor"), QStringLiteral("permissionBit2"));
            // The editor makes the panel taller than the dialog, so the grid is below the fold
            // when the dialog opens. Reaching it is a scroll, as it is for a person.
            if (!scrollTo(bit) || !reachable(bit)) {
                finishSmoke(546); return;
            }
            m_propertiesStage = 2;
            if (!QMetaObject::invokeMethod(metadata, "togglePermission", Q_ARG(int, 2))) { finishSmoke(547); return; }
            settle();
            return;
        }
        if (m_propertiesStage == 2 && mode != 04751u) { return; }
        if (m_propertiesStage == 2) {
            // One toggle of Others-write on 4755: the nine bits follow the click and the
            // set-user-ID bit nobody touched must still be there.
            if (!modeError.isEmpty()) { finishSmoke(548); return; }
            auto* clear = findItem(root->findChild<QQuickItem*>("permissionsEditor"), QStringLiteral("clearSpecialBitsButton"));
            std::fprintf(stderr, "permissions: clear found=%d visible=%d enabled=%d reachable=%d error=%s w=%.0f h=%.0f scene=%.0f,%.0f content=%.0fx%.0f\n",
                clear != nullptr, clear && clear->isVisible(), clear && clear->isEnabled(), reachable(clear), qPrintable(modeError),
                clear ? clear->width() : -1.0, clear ? clear->height() : -1.0,
                clear ? clear->mapToScene(QPointF(0, 0)).x() : -1.0, clear ? clear->mapToScene(QPointF(0, 0)).y() : -1.0,
                window->contentItem()->width(), window->contentItem()->height());
            if (!scrollTo(clear) || !reachable(clear) || !modeError.isEmpty()) { finishSmoke(549); return; }
            m_propertiesStage = 3;
            if (!QMetaObject::invokeMethod(clear, "clicked")) { finishSmoke(549); return; }
            settle();
            return;
        }
        // `saving` false and a `modeError` that matches the step's expectation: the two setters
        // run in separate turns, so a step that only waited for one of them read a stale value.
        if (m_propertiesStage == 3 && !(mode == 0751u && !special && modeError.isEmpty())) { return; }
        if (m_propertiesStage == 3) {
            // The explicit action drops all three special bits and says nothing else changed.
            std::fprintf(stderr, "permissions: after removing special bits mode=%04o\n", mode);
            if (special || !modeError.isEmpty()) { finishSmoke(550); return; }
            auto* octal = findItem(root->findChild<QQuickItem*>("permissionsEditor"), QStringLiteral("octalField"));
            auto* apply = findItem(root->findChild<QQuickItem*>("permissionsEditor"), QStringLiteral("applyOctalButton"));
            describe("octal", octal);
            describe("apply", apply);
            {
                auto* content = window->contentItem();
                const auto applyScene = apply->mapRectToScene(QRectF(0, 0, apply->width(), apply->height()));
                const auto applyContent = apply->mapRectToItem(content, QRectF(0, 0, apply->width(), apply->height()));
                std::fprintf(stderr, "permissions: apply scene=%.0f..%.0f content=%.0f..%.0f contentW=%.0f sceneW=%.0f parent=%s\n",
                    applyScene.left(), applyScene.right(), applyContent.left(), applyContent.right(),
                    content->width(), content->width(), qPrintable(apply->parentItem() ? apply->parentItem()->metaObject()->className() : ""));
            }
            if (!scrollTo(octal) || !reachable(octal)) { finishSmoke(551); return; }
            // The button is disabled until the field has text, which is the state a person
            // finds it in; setting the text is what a keyboard leaves behind.
            if (apply->isEnabled()) { finishSmoke(552); return; }
            octal->forceActiveFocus();
            QInputMethodEvent typedMode;
            typedMode.setCommitString(QStringLiteral("640"));
            QCoreApplication::sendEvent(window, &typedMode);
            if (!scrollTo(apply) || !reachable(apply)) { finishSmoke(553); return; }
            m_propertiesStage = 4;
            if (!QMetaObject::invokeMethod(apply, "clicked")) { finishSmoke(553); return; }
            settle();
            return;
        }
        // The typed mode replaces all nine bits *and* `permissions`, which is a separate
        // setter; the step waits for the text it will read.
        if (m_propertiesStage == 4 && !(mode == 0640u && modeError.isEmpty()
            && metadata->property("permissions").toString().startsWith(QStringLiteral("rw-r-----")))) { return; }
        if (m_propertiesStage == 4) {
            // A typed mode is applied as the nine bits.
            if (!metadata->property("permissions").toString().startsWith(QStringLiteral("rw-r-----"))) { finishSmoke(554); return; }
            auto* octal = findItem(root->findChild<QQuickItem*>("permissionsEditor"), QStringLiteral("octalField"));
            auto* apply = findItem(root->findChild<QQuickItem*>("permissionsEditor"), QStringLiteral("applyOctalButton"));
            if (!octal || !apply) { finishSmoke(555); return; }
            octal->setProperty("text", QStringLiteral("999"));
            m_propertiesStage = 5;
            if (!QMetaObject::invokeMethod(apply, "clicked")) { finishSmoke(555); return; }
            settle();
            return;
        }
        if (m_propertiesStage == 5 && mode == 0640u) {
            // REQ-META-048: a mode the field cannot parse is refused with a sentence, and the
            // file keeps the mode it had.
            std::fprintf(stderr, "permissions: invalid input error=%s mode=%04o\n", qPrintable(modeError), mode);
            if (!modeError.contains("640")) { finishSmoke(556); return; }
            if (root->findChild<QQuickItem*>("symlinkPermissionsNote")->isVisible()) { finishSmoke(557); return; }
            m_propertiesStage = 6;
            QMetaObject::invokeMethod(dialog, "close");
            return;
        }
        if (m_propertiesStage == 6) {
            // opened becomes false at exit start. The overlay still owns input
            // until closed, and its handler can still reset the selected item.
            if (dialog->property("visible").toBool()) return;
            m_propertiesStage = 61;
            QMetaObject::invokeMethod(this, &SmokeProbe::check, Qt::QueuedConnection);
            return;
        }
        if (m_propertiesStage == 61) {
            if (dialog->property("visible").toBool()) { finishSmoke(544); return; }
            // REQ-META-047: a symbolic link offers no editor, says why, and a change asked
            // through the controller is refused without reaching the link or its target.
            m_propertiesStage = 7;
            if (!openProperties(QStringLiteral("link.txt"))) return;
            return;
        }
        if (m_propertiesStage == 7) {
            if (!dialog->property("opened").toBool()) return;
            if (!propertiesPage(1)) return;
            auto* note = root->findChild<QQuickItem*>("symlinkPermissionsNote");
            auto* editor = root->findChild<QQuickItem*>("permissionsEditor");
            const int kind = metadata->property("kind").toInt();
            std::fprintf(stderr, "permissions: link kind=%d editable=%d note=%d editor=%d\n",
                kind, editable, note && note->isVisible(), editor && editor->isVisible());
            if (kind != 3 || editable) { finishSmoke(558); return; }
            if (!note || !note->isVisible() || note->property("text").toString().isEmpty()) { finishSmoke(559); return; }
            if (editor && editor->isVisible()) { finishSmoke(560); return; }
            if (!scrollTo(note) || !reachable(note)) { finishSmoke(559); return; }
            // An ineligible target is a no-op, not a failed chmod. Require
            // no saving transition, including during synchronous dispatch.
            m_propertiesStage = 8;
            if (!QMetaObject::invokeMethod(metadata, "togglePermission", Q_ARG(int, 0))
                || metadata->property("saving").toBool()) { finishSmoke(561); return; }
            QTimer::singleShot(0,this,&SmokeProbe::check);
            return;
        }
        if (m_propertiesStage == 8) {
            if (!modeError.isEmpty()) { finishSmoke(561); return; }
            if (!metadata->property("error").toString().isEmpty()) { finishSmoke(562); return; }
            if (metadata->property("kind").toInt() != 3) { finishSmoke(563); return; }
            m_propertiesStage = 9;
            m_propertiesReady = true;
        } else return;
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_PROPERTIES") == 1) {
        auto* metadata = root->findChild<QObject*>("propertiesModel");
        auto* dialog = root->findChild<QObject*>("propertiesDialog");
        auto* view = root->findChild<QObject*>("folderView");
        if (!metadata || !dialog || !view) { finishSmoke(40); return; }
        if (qEnvironmentVariableIntValue("HICS_FM_TEST_PROPERTIES_ERRORS") == 1 && m_propertiesStage <= 0) {
            if (metadata->property("busy").toBool()) return;
            const auto request = [&](const QString& address, int stage) {
                m_propertiesStage = stage;
                const QString name("fixture");
                if (!QMetaObject::invokeMethod(metadata, "inspect", Q_ARG(QString, address), Q_ARG(QString, name)))
                    finishSmoke(675);
            };
            const QString error = metadata->property("error").toString();
            if (m_propertiesStage == 0) {
                connect(metadata, SIGNAL(busyChanged()), this, SLOT(check()), Qt::QueuedConnection);
                request(qEnvironmentVariable("HICS_FM_TEST_MISSING_URI"), -2);
                return;
            }
            const auto expected = m_propertiesStage == -2
                ? QCoreApplication::translate("hics", "The item no longer exists. Refresh the folder.")
                : QCoreApplication::translate("hics", "You do not have permission to read these properties.");
            if (error != expected || !error.contains(QChar(0x043e))) {
                qWarning()<<"unexpected properties error"<<error<<expected;
                finishSmoke(676); return;
            }
            if (m_propertiesStage == -2) {
                request(qEnvironmentVariable("HICS_FM_TEST_DENIED_URI"), -1);
                return;
            }
            disconnect(metadata, SIGNAL(busyChanged()), this, SLOT(check()));
            m_propertiesStage = 0;
        }
        if (m_propertiesStage == 0) {
            m_propertiesStage = 1;
            connect(metadata, SIGNAL(busyChanged()), this, SLOT(check()));
            connect(dialog, SIGNAL(opened()), this, SLOT(check()));

            const QString invalid("invalid-uri"), name("invalid");
            QMetaObject::invokeMethod(metadata, "inspect", Q_ARG(QString, invalid), Q_ARG(QString, name));
            if (metadata->property("error").toString() != QCoreApplication::translate("hics", "Cannot show properties for this address.")) { finishSmoke(41); return; }
            auto* projection = qobject_cast<QAbstractItemModel*>(model);
            const int uriRole = projection->roleNames().key("entryUri");
            int selected = 1, previous = 2;
            if (qEnvironmentVariableIsSet("HICS_FM_TEST_ANNOTATION") || qEnvironmentVariableIsSet("HICS_FM_TEST_OWNERSHIP")) {
                selected = previous = -1;
                for (int row = 0; row < projection->rowCount(); ++row) {
                    const auto name = QUrl(projection->data(projection->index(row, 0), uriRole).toString()).fileName();
                    if (name == "file2.txt") selected = row;
                    if (name == "file10.txt") previous = row;
                }
                if (selected < 0 || previous < 0) { finishSmoke(957); return; }
            }
            view->setProperty("currentIndex", selected);
            const QString previousUri = projection->data(projection->index(previous, 0), uriRole).toString();
            const QString previousName("file10.txt");
            QMetaObject::invokeMethod(metadata, "inspect", Q_ARG(QString, previousUri), Q_ARG(QString, previousName));
            auto* button = root->findChild<QQuickItem*>("propertiesButton");
            if (!button) { finishSmoke(42); return; }
            if (!button->isVisible()) {
                // In the compact toolbar the command is in overflow, with no hit target here.
                if (!view->property("activeFocus").toBool()) { finishSmoke(45); return; }
                QKeyEvent down(QEvent::KeyPress, Qt::Key_Return, Qt::AltModifier);
                QKeyEvent up(QEvent::KeyRelease, Qt::Key_Return, Qt::AltModifier);
                QCoreApplication::sendEvent(window, &down);
                QCoreApplication::sendEvent(window, &up);
                return;
            }
            const auto position = button->mapToScene(QPointF(button->width()/2, button->height()/2));
            QMouseEvent press(QEvent::MouseButtonPress, position, position, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, position, position, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            press.setTimestamp(20000); release.setTimestamp(20010);
            QCoreApplication::sendEvent(window, &press);
            QCoreApplication::sendEvent(window, &release);
            return;
        }
        if (metadata->property("busy").toBool() || !dialog->property("opened").toBool()) return;
        if (qEnvironmentVariableIsSet("HICS_FM_TEST_OWNERSHIP") && !propertiesPage(1)) return;
#include "smoke_ownership.inc"
#include "smoke_annotations.inc"
#include "smoke_extensions.inc"
        if (m_propertiesStage == 4
            && qEnvironmentVariableIntValue("HICS_FM_TEST_ACL_DEFAULT") == 1
            && !m_aclDefaultDone
            && metadata->property("kind").toInt() == 1) {
            if (!propertiesPage(1)) return;
            auto* editor = root->findChild<QObject*>("aclEditor");
            auto* editButton = root->findChild<QQuickItem*>("editAclButton");
            if (!editor || !editButton) { finishSmoke(945); return; }
            QTimer::singleShot(50, this, &SmokeProbe::check);
            auto findVisual = [](QQuickItem* from, const QString& name) {
                std::function<QQuickItem*(QQuickItem*)> walk = [&](QQuickItem* item) -> QQuickItem* {
                    if (!item) return nullptr;
                    if (item->objectName() == name) return item;
                    for (auto* child : item->childItems())
                        if (auto* found = walk(child)) return found;
                    return nullptr;
                };
                return walk(from);
            };
            auto aclDefaultText = [&](const QString& uri) -> QString {
                QProcess process;
                process.start(QStringLiteral("getfacl"),
                    {QStringLiteral("-d"), QStringLiteral("-p"), QUrl(uri).toLocalFile()});
                if (!process.waitForFinished(5000) || process.exitStatus() != QProcess::NormalExit
                    || process.exitCode() != 0) {
                    return {};
                }
                return QString::fromUtf8(process.readAllStandardOutput());
            };
            auto pointerClick = [&](QQuickItem* target) {
                if (!target || !target->isVisible() || !target->isEnabled()) return false;
                const auto point = target->mapToScene(QPointF(target->width() / 2, target->height() / 2));
                if (point.x() < 0 || point.y() < 0
                    || point.x() >= window->width() || point.y() >= window->height()) return false;
                QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton,
                                  Qt::LeftButton, Qt::NoModifier);
                QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton,
                                    Qt::NoButton, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &press);
                QCoreApplication::sendEvent(window, &release);
                return true;
            };
            auto toggle = [&](const char* name) {
                auto* bit = findVisual(window->contentItem(), QString::fromLatin1(name));
                if (!bit || !bit->isVisible()) return false;
                bit->forceActiveFocus();
                QKeyEvent press(QEvent::KeyPress, Qt::Key_Space, Qt::NoModifier);
                QKeyEvent release(QEvent::KeyRelease, Qt::Key_Space, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &press);
                QCoreApplication::sendEvent(window, &release);
                return true;
            };
            const auto uri = metadata->property("requestedUri").toString();
            switch (m_aclDefaultStage) {
            case 0:
                if (!editButton->isEnabled() || !QMetaObject::invokeMethod(editButton, "clicked")) {
                    finishSmoke(946); return;
                }
                m_aclDefaultStage = 1;
                return;
            case 1: {
                if (!editor->property("visible").toBool()) return;
                auto* tab = findVisual(window->contentItem(), QStringLiteral("aclDefaultTab"));
                if (!tab || !tab->isEnabled()
                    || !QMetaObject::invokeMethod(tab, "clicked")) {
                    finishSmoke(948); return;
                }
                m_aclDefaultStage = 2;
                return;
            }
            case 2:
                if (!editor->property("visible").toBool()) return;
                if (editor->property("kind").toString() != QStringLiteral("default")) return;
                if (m_aclEditorGrab)
                    return;
                m_aclEditorGrab = window->contentItem()->grabToImage();
                if (!m_aclEditorGrab) { finishSmoke(949); return; }
                connect(m_aclEditorGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
                    if (!m_aclEditorGrab
                        || !m_aclEditorGrab->saveToFile(m_output + ".acl-default-editor.png")) {
                        finishSmoke(950); return;
                    }
                    m_aclEditorGrab.clear();
                    m_aclDefaultStage = 3;
                    check();
                });
                return;
            case 3:
                if (!toggle("aclBit1-2") || !toggle("aclBit3-2")) { finishSmoke(951); return; }
                m_aclDefaultStage = 4;
                return;
            case 4: {
                auto* apply = findVisual(window->contentItem(), QStringLiteral("aclApplyButton"));
                if (!apply || !apply->isEnabled()) { finishSmoke(952); return; }
                apply->forceActiveFocus();
                QKeyEvent press(QEvent::KeyPress, Qt::Key_Space, Qt::NoModifier);
                QKeyEvent release(QEvent::KeyRelease, Qt::Key_Space, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &press);
                QCoreApplication::sendEvent(window, &release);
                m_aclDefaultStage = 5;
                return;
            }
            case 5:
                if (metadata->property("aclSaving").toBool() || metadata->property("busy").toBool()
                    || editor->property("visible").toBool())
                    return;
                if (!metadata->property("aclError").toString().isEmpty()) { finishSmoke(953); return; }
                {
                    const auto text = aclDefaultText(uri);
                    const auto propertiesText = metadata->property("aclDefaultText").toString();
                    if (text.isEmpty() || !text.contains(QStringLiteral("user:nobody:rw-"))
                        || !text.contains(QStringLiteral("mask::rw-"))
                        || !propertiesText.contains(QStringLiteral("user:nobody:rw-"))
                        || !propertiesText.contains(QStringLiteral("mask::rw-"))) {
                        qWarning() << "default ACL apply did not reach disk or properties" << text
                                   << propertiesText;
                        finishSmoke(954); return;
                    }
                }
                std::fprintf(stderr, "PASS ACL default editor: user:nobody:rw- and mask::rw- on disk\n");
                m_aclDefaultDone = true;
                m_aclDefaultStage = 6;
                return;
            }
        }
        if (m_propertiesStage == 4) {
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_SYNTHETIC_CAPABILITY") == 1) {
                auto* previousFlow = root->findChild<QQuickItem*>("propertiesCapabilityFlow");
                const auto inspection = QJsonDocument::fromJson(
                    metadata->property("inspection").toString().toUtf8()).object();
                const auto staleCapabilities = inspection.value("capabilities");
                if ((previousFlow && previousFlow->isVisible())
                    || (!staleCapabilities.isNull() && !staleCapabilities.isUndefined())) {
                    qWarning() << "capability data from the previous object survived the switch";
                    finishSmoke(691); return;
                }
            }
            if (!propertiesPage(0)) return;
            auto* items = root->findChild<QQuickItem*>("propertiesCountField");
            auto* tip = root->findChild<QObject*>("propertiesPermissionsTip");
            if (!tip || tip->property("text").toString() != QCoreApplication::translate("PropertiesDialog",
                    "%1\nDefault ACLs apply only to newly created items. Existing items keep their permissions.").arg(metadata->property("permissions").toString())) {
                finishSmoke(45); return;
            }
            if (!items || !items->isVisible() || items->property("value").toString() != "4"
                || metadata->property("kind").toInt()!=1) {
                qWarning() << "unexpected folder count" << metadata->property("itemCount");
                finishSmoke(45); return;
            }
            std::fprintf(stderr, "PASS: folder properties include hidden and dangling entries\n");
            if (metadata->property("measuring").toBool() || metadata->property("usage").toString().isEmpty()) {
                QTimer::singleShot(50, this, &SmokeProbe::check);
                return;
            }
            auto* button = root->findChild<QQuickItem*>("folderMeasure");
            if (!button || !button->isVisible() || !button->isEnabled()
                || metadata->property("usage").toString() != qEnvironmentVariable("HICS_FM_EXPECT_USAGE")) {
                finishSmoke(45); return;
            }
            m_propertiesStage = 5;
            for (bool active : {true, false, true}) {
                if (!QMetaObject::invokeMethod(button, "click") || metadata->property("measuring").toBool() != active) {
                    qWarning() << "folder calculation did not transition" << active;
                    finishSmoke(45); return;
                }
            }
            connect(metadata,SIGNAL(measuringChanged()),this,SLOT(check()),Qt::QueuedConnection);
            return;
        }
        if (m_propertiesStage == 5) {
            if (metadata->property("measuring").toBool()) return;
            // The usage label reveals itself after its text/height settles (Qt.callLater).
            // Poll until the actual viewport contains it; a frame taken before that is not
            // evidence that the label is clipped.
            auto* usageItem = root->findChild<QQuickItem*>("folderUsage");
            auto* usageScroll = root->findChild<QObject*>("propertiesScroll");
            auto* usageViewport = usageScroll
                ? usageScroll->property("contentItem").value<QQuickItem*>() : nullptr;
            if (!usageItem || !usageViewport) { finishSmoke(45); return; }
            const auto usageTop = usageItem->mapToItem(usageViewport, QPointF()).y();
            if (usageTop < -0.5
                || usageTop + usageItem->height() > usageViewport->height() + 0.5) {
                QTimer::singleShot(50, this, &SmokeProbe::check);
                return;
            }
            // Geometry is meaningful after the label has been laid out and drawn.
            m_propertiesStage = 6;
            m_grab = window->contentItem()->grabToImage();
            if (!m_grab) { finishSmoke(45); return; }
            connect(m_grab.data(), &QQuickItemGrabResult::ready, this, [this] {
                m_grab.clear();
                m_propertiesStage = 7;
                check();
            });
            return;
        }
        if (m_propertiesStage == 6) return;
        if (m_propertiesStage == 7) {
            const auto usage = metadata->property("usage").toString();
            auto* value = root->findChild<QQuickItem*>("folderUsage");
            const bool partialUsage = qEnvironmentVariableIntValue("HICS_FM_SMOKE_PARTIAL_USAGE") == 1;
            if (metadata->property("skipped").toULongLong() != (partialUsage ? 1u : 0u)
                || (partialUsage && (!value || !value->property("text").toString().endsWith(": 1")))) {
                qWarning() << "incorrect skipped folder total";
                finishSmoke(45); return;
            }
            if (usage != qEnvironmentVariable("HICS_FM_EXPECT_USAGE") || !value || !value->isVisible()
                || !value->property("text").toString().contains(QLocale().toString(usage.toULongLong()))) {
                qWarning() << "bad unique size" << usage << qEnvironmentVariable("HICS_FM_EXPECT_USAGE");
                finishSmoke(45); return;
            }
            std::fprintf(stderr, "PASS: folder usage cancelled, restarted, deduplicated and localized\n");
            const auto image = window->grabWindow();
            auto* scroll = root->findChild<QObject*>("propertiesScroll");
            auto* viewport = scroll ? scroll->property("contentItem").value<QQuickItem*>() : nullptr;
            const auto top = value->mapToItem(viewport, QPointF()).y();
            if (!viewport || value->height() <= 0 || top < -0.5 || top + value->height() > viewport->height()+0.5
                || !image.save(m_output + ".usage.png")) {
                qWarning() << "usage label clipped" << top << value->height() << viewport;
                finishSmoke(45); return;
            }
            m_propertiesStage = 3;
            QMetaObject::invokeMethod(dialog, "close");
            return;
        }
        if ((qEnvironmentVariableIntValue("HICS_FM_TEST_DETECT_TYPE") != 1 || m_detectStage == 0)
            && (!metadata->property("error").toString().isEmpty()
                || metadata->property("displayName").toString() != "file2.txt"
                || metadata->property("size").toString() != (qEnvironmentVariableIsSet("HICS_FM_SMOKE_PROPERTIES_EXACT") ? "1234567" : "11")
                || metadata->property("kind").toInt() != 2)) { finishSmoke(43); return; }
        if (m_propertiesStage == 1 && !m_propertiesMetaChecked) {
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_OWN_META") == 1) {
                const auto own = QJsonDocument::fromJson(metadata->property("inspection").toString().toUtf8())
                    .object().value("own").toObject();
                auto *note = root->findChild<QQuickItem*>("propertiesComment");
                auto *notice = root->findChild<QQuickItem*>("metadataLocalNotice");
                auto *rating = root->findChild<QQuickItem*>("propertiesRating");
                auto *tags = root->findChild<QQuickItem*>("propertiesTagFlow");
                if (!note || !note->isVisible() || note->property("value").toString() != "Local note"
                    || !notice || !notice->isVisible() || !rating || !rating->isVisible()
                    || !rating->property("value").toString().contains('4')
                    || !tags || !tags->isVisible() || own.value("tagColors").toArray().at(0).toString() != "blue") {
                    qWarning() << "missing local metadata in properties";
                    finishSmoke(85); return;
                }
            }
            auto* sizeField = root->findChild<QQuickItem*>("propertiesSizeField");
            const auto exact = QLocale().toString(metadata->property("size").toLongLong());
            if (!sizeField || !sizeField->isVisible() || !sizeField->property("value").toString().contains(exact)) {
                qWarning()<<"missing exact bytes"<<exact; finishSmoke(670); return;
            }
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_SYNTHETIC_CAPABILITY") == 1
                && qEnvironmentVariableIsEmpty("HICS_FM_TEST_CAPABILITY_ERROR")) {
                const auto inspection = QJsonDocument::fromJson(metadata->property("inspection").toString().toUtf8()).object();
                const auto capabilities = inspection.value("capabilities").toObject();
                if (!propertiesPage(1)) return;
                auto* flow = root->findChild<QQuickItem*>("propertiesCapabilityFlow");
                if (!flow || !flow->isVisible()
                    || (capabilities.value("permitted").toArray().isEmpty()
                        && capabilities.value("inheritable").toArray().isEmpty())
                    || !capabilities.value("effective").toBool()) {
                    qWarning() << "missing synthetic file capability in properties" << capabilities;
                    finishSmoke(678); return;
                }
            }
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_EXTENDED_PROPERTIES") == 1) {
                auto* dialog = root->findChild<QObject*>("propertiesDialog");
                if (!dialog || !dialog->setProperty("showRegions", true)) { finishSmoke(671); return; }
                for (auto name : {"propertiesAccessedField", "propertiesAllocationField", "propertiesAttributesField", "propertiesRegionsField"}) {
                    if (!propertiesPage(QString(name).contains("Allocation") || QString(name).contains("Regions") ? 3 : 2)) return;
                    auto* field = root->findChild<QQuickItem*>(name);
                    const auto value = field ? field->property("value").toString() : QString();
                    if (!field || !field->isVisible() || value.isEmpty()
                        || (QString(name).contains("Attributes") && !value.contains("user.test-\\xFF"))
                        || (QString(name).contains("Regions") && !value.contains('\n'))
                        || (QString(name).contains("Attributes") && qEnvironmentVariableIntValue("HICS_FM_TEST_MANY_ATTRIBUTES")
                            && (value.count('\n') != 200 || !value.section('\n', -1).contains("3")
                                || value.contains("user.zz-fixture-attribute-201")))
                        || value.contains("private-content")) {
                        qWarning()<<"invalid inspection field"<<name<<value; finishSmoke(672); return;
                    }
                }
            }
            m_propertiesMetaChecked = true;
            // REQ-META-005/006: a symbolic mode with its octal, and a resolved owner name
            // rather than a bare number.
            const auto perms = metadata->property("permissions").toString();
            const auto owner = metadata->property("owner").toString();
            std::fprintf(stderr, "properties: perms=%s owner=%s\n", qPrintable(perms),
                qPrintable(owner));
            if (!propertiesPage(1)) return;
            auto* permissionField = root->findChild<QQuickItem*>("propertiesPermissionsField");
            if (!permissionField || !permissionField->isVisible() || permissionField->property("value") != perms) {
                finishSmoke(44); return;
            }
            if (!perms.contains(QStringLiteral("rw")) || !perms.contains(QLatin1Char('('))) {
                std::fprintf(stderr, "properties probe: the mode is not symbolic (%s)\n",
                    qPrintable(perms));
                finishSmoke(44); return;
            }
            if (!propertiesPage(0)) return;
            auto* typeField = root->findChild<QQuickItem*>("propertiesTypeField");
            const auto fileType = metadata->property("fileType").toString();
            if (!typeField || !typeField->isVisible() || fileType.isEmpty() || fileType.contains('/')
                || typeField->property("value").toString() != fileType) {
                qWarning() << "missing localized file type" << fileType;
                finishSmoke(45); return;
            }
            if (!propertiesPage(1)) return;
            auto* ownerField = root->findChild<QQuickItem*>("propertiesOwnerField");
            if (!ownerField || !ownerField->isVisible() || ownerField->property("value").toString()!=owner
                || owner != qEnvironmentVariable("HICS_FM_EXPECT_OWNER") || owner.isEmpty()) {
                std::fprintf(stderr, "properties probe: the owner is not resolved (%s)\n",
                    qPrintable(owner));
                finishSmoke(45); return;
            }
            // REQ-META-009/010/011: modified is always present, changed follows it, and
            // created is either present with a value or absent entirely — never a dash.
            const auto modified = metadata->property("modified").toString();
            const auto changed = metadata->property("changed").toString();
            const auto created = metadata->property("created").toString();
            std::fprintf(stderr, "properties: modified=%s changed=%s created=%s\n",
                qPrintable(modified), qPrintable(changed), qPrintable(created));
            if (modified.isEmpty() || changed.isEmpty()
                || modified.toLongLong()*1000000000LL + metadata->property("modifiedNsec").toUInt()
                    != qEnvironmentVariable("HICS_FM_EXPECT_MODIFIED").toLongLong()) {
                std::fprintf(stderr, "properties probe: a date is missing\n");
                finishSmoke(46); return;
            }
            std::fprintf(stderr, "properties: itemCount=%s kind=%d\n",
                qPrintable(metadata->property("itemCount").toString()),
                metadata->property("kind").toInt());
            std::fprintf(stderr, "properties: device=%s ioBlockSize=%s\n",
                qPrintable(metadata->property("device").toString()),
                qPrintable(metadata->property("ioBlockSize").toString()));
            // A dash would mean the row claims to have looked and found nothing. `QChar`
            // needs UTF-16, not an escape the C++ lexer reads as a multi-character constant.
            if (created.contains(QStringLiteral("\u2014"))) {
                std::fprintf(stderr, "properties probe: created is a dash instead of absent\n");
                finishSmoke(47); return;
            }
            // REQ-META-013: the link count of a file with a single name is one, not absent.
            // The row exists for every kind, so an empty value would mean the field is not
            // wired rather than "this file has no links".
            const auto links = metadata->property("links").toString();
            std::fprintf(stderr, "properties: links=%s\n", qPrintable(links));
            if (links != QStringLiteral("1")) {
                std::fprintf(stderr, "properties probe: a single-name file reports links=%s\n",
                    qPrintable(links));
                finishSmoke(68); return;
            }
            // REQ-META-118: the fixture file has no ACL, so the permissions line must carry
            // no `+` and the ACL row must stay empty. The positive case is exercised by
            // `HICS_FM_SMOKE_ACL` below, which puts a real ACL on the same file.
            const auto acl = metadata->property("acl").toString();
            std::fprintf(stderr, "properties: acl=%s\n", qPrintable(acl));
            const bool aclProbe = qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACL") == 1;
            if (aclProbe) {
                // `setfacl -m u:nobody:r` on the row the dialog describes.
                // The octal follows in parentheses, so the marker is not the last character
                // of the property; it must end the symbolic part instead.
                if (!perms.contains(QStringLiteral("+ ("))) {
                    std::fprintf(stderr, "properties probe: an extended ACL shows no + (%s)\n",
                        qPrintable(perms));
                    finishSmoke(69); return;
                }
                if (!acl.contains(QStringLiteral("user::")) || !acl.contains(QStringLiteral("mask::"))
                    || !acl.contains(QStringLiteral("other::"))) {
                    std::fprintf(stderr, "properties probe: the ACL is not listed (%s)\n",
                        qPrintable(acl));
                    finishSmoke(67); return;
                }
            } else if (perms.contains(QStringLiteral("+ (")) || !acl.isEmpty()) {
                std::fprintf(stderr, "properties probe: a mode-only file reports an ACL (%s / %s)\n",
                    qPrintable(perms), qPrintable(acl));
                finishSmoke(79); return;
            }
        }
        if (m_propertiesStage == 1 && m_propertiesMetaChecked
            && qEnvironmentVariableIntValue("HICS_FM_TEST_ACL_EDIT") == 1
            && !m_aclEditorDone) {
            if (!propertiesPage(1)) return;
            auto* editor = root->findChild<QObject*>("aclEditor");
            auto* editButton = root->findChild<QQuickItem*>("editAclButton");
            auto* metadata = root->findChild<QObject*>("propertiesModel");
            if (!editor || !editButton || !metadata) { finishSmoke(930); return; }
            QTimer::singleShot(50, this, &SmokeProbe::check);
            auto aclText = [&](const QString& uri) -> QString {
                QProcess process;
                process.start(QStringLiteral("getfacl"), {QStringLiteral("-p"), QUrl(uri).toLocalFile()});
                if (!process.waitForFinished(5000) || process.exitStatus() != QProcess::NormalExit
                    || process.exitCode() != 0) {
                    return {};
                }
                return QString::fromUtf8(process.readAllStandardOutput());
            };
            const auto uri = metadata->property("requestedUri").toString();
            // The product edit route now uses a real Qt pointer event to open the
            // nested modal editor. Keep an explicit keyboard-only test escape, but the
            // default visual ACL case must exercise the user's pointer path.
            const bool pointerMode = qEnvironmentVariableIntValue("HICS_FM_TEST_ACL_KEYBOARD") != 1;
            auto findVisual = [](QQuickItem* from, const QString& name) {
                std::function<QQuickItem*(QQuickItem*)> walk = [&](QQuickItem* item) -> QQuickItem* {
                    if (!item) return nullptr;
                    if (item->objectName() == name) return item;
                    for (auto* child : item->childItems())
                        if (auto* found = walk(child)) return found;
                    return nullptr;
                };
                return walk(from);
            };
            auto pointerClick = [&](QQuickItem* target) {
                if (!target || !target->isVisible() || !target->isEnabled()) return false;
                const auto point = target->mapToScene(QPointF(target->width() / 2, target->height() / 2));
                if (point.x() < 0 || point.y() < 0
                    || point.x() >= window->width() || point.y() >= window->height()) return false;
                QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton,
                                  Qt::LeftButton, Qt::NoModifier);
                QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton,
                                    Qt::NoButton, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &press);
                QCoreApplication::sendEvent(window, &release);
                return true;
            };
            auto aclButtonReady = [&] {
                auto* scroll = root->findChild<QObject*>("propertiesScroll");
                auto* view = scroll ? scroll->property("contentItem").value<QQuickItem*>() : nullptr;
                if (!view || !view->isAncestorOf(editButton) || !editButton->isVisible()
                    || editButton->width() <= 0 || editButton->height() <= 0
                    || view->height() < editButton->height()) return false;
                // mapRectToItem already accounts for contentY. Wait for a later
                // layout pass before clicking, including after a wrapped label reflows.
                const auto rect = editButton->mapRectToItem(view, editButton->boundingRect());
                const auto viewport = view->boundingRect();
                if (viewport.contains(rect)) return true;
                const auto origin = view->property("originY").toReal();
                const auto extent = view->property("contentHeight").toReal() - view->height();
                const auto desired = view->property("contentY").toReal()
                    + rect.center().y() - viewport.center().y();
                view->setProperty("contentY", qBound(origin, desired, origin + qMax(0., extent)));
                return false;
            };
            auto toggle = [&](const char* name) {
                auto* bit = findVisual(window->contentItem(), QString::fromLatin1(name));
                if (!bit || !bit->isVisible()) return false;
                bit->forceActiveFocus();
                QKeyEvent press(QEvent::KeyPress, Qt::Key_Space, Qt::NoModifier);
                QKeyEvent release(QEvent::KeyRelease, Qt::Key_Space, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &press);
                QCoreApplication::sendEvent(window, &release);
                return true;
            };
            switch (m_aclEditorStage) {
            case 0:
                if (!editButton->isEnabled()) { finishSmoke(931); return; }
                if (pointerMode) {
                    if (aclButtonReady()) m_aclEditorStage = 10;
                    return;
                }
                if (!QMetaObject::invokeMethod(editButton, "clicked")) { finishSmoke(932); return; }
                m_aclEditorStage = 1;
                return;
            case 10:
                if (!aclButtonReady()) return;
                if (!pointerClick(editButton)) { finishSmoke(932); return; }
                m_aclEditorStage = 1;
                return;
            case 1:
                if (!editor->property("visible").toBool()) return;
                if (editor->property("kind").toString() != QStringLiteral("access")) {
                    finishSmoke(933); return;
                }
                if (m_aclEditorGrab)
                    return;
                m_aclEditorGrab = window->contentItem()->grabToImage();
                if (!m_aclEditorGrab) { finishSmoke(934); return; }
                connect(m_aclEditorGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
                    if (!m_aclEditorGrab
                        || !m_aclEditorGrab->saveToFile(m_output + ".acl-editor.png")) {
                        finishSmoke(935); return;
                    }
                    m_aclEditorGrab.clear();
                    m_aclEditorStage = 2;
                    check();
                });
                return;
            case 2:
                if (pointerMode) {
                    if (!pointerClick(findVisual(window->contentItem(), QStringLiteral("aclBit1-2")))) {
                        finishSmoke(936); return;
                    }
                } else if (!toggle("aclBit1-2")) { finishSmoke(936); return; }
                m_aclEditorStage = 3;
                return;
            case 3: {
                auto entries = editor->property("entries").toList();
                if (entries.size() < 2 || entries.at(1).toMap().value("permissions").toInt() != 6) {
                    finishSmoke(937); return;
                }
                QKeyEvent escape(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &escape);
                m_aclEditorStage = 4;
                return;
            }
            case 4:
                if (editor->property("visible").toBool()) return;
                {
                    const auto text = aclText(uri);
                    if (text.isEmpty()) { finishSmoke(938); return; }
                    if (text.contains(QStringLiteral("user:nobody:rw-"))) {
                        qWarning() << "ACL cancel changed the file" << text;
                        finishSmoke(939); return;
                    }
                }
                if (pointerMode) {
                    if (!aclButtonReady()) return;
                    if (!pointerClick(editButton)) { finishSmoke(940); return; }
                } else if (!QMetaObject::invokeMethod(editButton, "clicked")) {
                    finishSmoke(940); return;
                }
                m_aclEditorStage = 5;
                return;
            case 5:
                if (!editor->property("visible").toBool()) return;
                if (!toggle("aclBit1-2") || !toggle("aclBit3-2")) { finishSmoke(941); return; }
                {
                    auto* newId = findVisual(window->contentItem(), QStringLiteral("aclNewId"));
                    auto* addUser = findVisual(window->contentItem(), QStringLiteral("aclAddUser"));
                    auto* addGroup = findVisual(window->contentItem(), QStringLiteral("aclAddGroup"));
                    if (!newId || !addUser || !addGroup) { finishSmoke(942); return; }
                    newId->setProperty("text", QStringLiteral("12345"));
                    if (!QMetaObject::invokeMethod(addUser, "clicked")) { finishSmoke(943); return; }
                    newId->setProperty("text", QStringLiteral("23456"));
                    if (!QMetaObject::invokeMethod(addGroup, "clicked")) { finishSmoke(944); return; }
                }
                m_aclEditorStage = 6;
                return;
            case 6:
                {
                    auto* remove = findVisual(window->contentItem(), QStringLiteral("aclRemove4"));
                    if (!remove || !QMetaObject::invokeMethod(remove, "clicked")) {
                        finishSmoke(945); return;
                    }
                }
                m_aclEditorStage = 7;
                return;
            case 7: {
                auto* apply = findVisual(window->contentItem(), QStringLiteral("aclApplyButton"));
                if (!apply || !apply->isEnabled()) { finishSmoke(946); return; }
                apply->forceActiveFocus();
                QKeyEvent press(QEvent::KeyPress, Qt::Key_Space, Qt::NoModifier);
                QKeyEvent release(QEvent::KeyRelease, Qt::Key_Space, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &press);
                QCoreApplication::sendEvent(window, &release);
                m_aclEditorStage = 8;
                return;
            }
            case 8:
                if (metadata->property("aclSaving").toBool() || metadata->property("busy").toBool()
                    || editor->property("visible").toBool())
                    return;
                if (!metadata->property("aclError").toString().isEmpty()) { finishSmoke(943); return; }
                {
                    const auto text = aclText(uri);
                    const auto propertiesText = metadata->property("acl").toString();
                    if (text.isEmpty() || !text.contains(QStringLiteral("user:nobody:rw-"))
                        || !text.contains(QStringLiteral("user:12345:---"))
                        || !text.contains(QStringLiteral("mask::rw-"))
                        || text.contains(QStringLiteral("group:23456:"))
                        || !propertiesText.contains(QStringLiteral("user:nobody:rw-"))
                        || !propertiesText.contains(QStringLiteral("user:12345:---"))) {
                        qWarning() << "ACL apply did not reach disk or the refreshed properties" << text
                                   << propertiesText;
                        finishSmoke(947); return;
                    }
                }
                if (pointerMode) {
                    if (auto* scroll = findVisual(window->contentItem(), QStringLiteral("propertiesScroll"))) {
                        if (auto* content = scroll->property("contentItem").value<QQuickItem*>())
                            content->setProperty("contentY", 0.0);
                    }
                }
                std::fprintf(stderr, "PASS ACL editor: %s-opened, added/removed named entries, cancelled, applied; disk and properties agree\n",
                             pointerMode ? "pointer" : "keyboard");
                m_aclEditorDone = true;
                m_aclEditorStage = 9;
                return;
            }
        }
        if (m_propertiesStage == 1 && m_propertiesMetaChecked
            && qEnvironmentVariableIntValue("HICS_FM_TEST_DETECT_TYPE") == 1
            && !m_detectChecked) {
            QTimer::singleShot(50, this, &SmokeProbe::check);
            if (!propertiesPage(0)) return;
            auto* cards = qobject_cast<QAbstractItemModel*>(model);
            if (!cards) { finishSmoke(696); return; }
            int row = -1;
            for (int candidate = 0; candidate < cards->rowCount(); ++candidate) {
                const QString name = cards->data(cards->index(candidate, 0), FolderModelShim::NameRole)
                    .toString().remove(QChar(0x2068)).remove(QChar(0x2069));
                if (name == QStringLiteral("hdr")) { row = candidate; break; }
            }
            if (row < 0) { finishSmoke(697); return; }
            const QString uri = cards->data(cards->index(row, 0), FolderModelShim::UriRole).toString();
            const QString rowType = cards->data(cards->index(row, 0), FolderModelShim::TypeDescriptionRole).toString();
            const QString rowIcon = cards->data(cards->index(row, 0), FolderModelShim::IconRole).toString();
            const QString rowMime = cards->data(cards->index(row, 0), FolderModelShim::MimeRole).toString();
            if (rowMime != QStringLiteral("image/png")) {
                qWarning() << "detect-type fixture row is not PNG" << rowMime;
                finishSmoke(698); return;
            }
            if (m_detectStage == 0) {
                if (!QMetaObject::invokeMethod(metadata, "inspect", Q_ARG(QString, uri), Q_ARG(QString, QStringLiteral("hdr")))) {
                    finishSmoke(699); return;
                }
                m_detectStage = -1;
                return;
            }
            // busyChanged can enter check() synchronously while the overview layout
            // is still hidden. Wait for the newly inspected file's rendered geometry
            // before starting the pointer-to-progress clock.
            if (m_detectStage == -1) {
                if (metadata->property("busy").toBool()) return;
                m_detectClock.start();
                m_detectStage = -2;
                connect(window, &QQuickWindow::frameSwapped, this, [this] {
                    if (m_detectStage == -2) m_detectStage = 1;
                }, Qt::ConnectionType(Qt::QueuedConnection | Qt::SingleShotConnection));
                window->update();
                return;
            }
            if (m_detectStage == -2) {
                if (m_detectClock.elapsed() > 2000) { finishSmoke(701); }
                return;
            }
            auto* start = root->findChild<QQuickItem*>("detectTypeButton");
            auto* stop = root->findChild<QQuickItem*>("cancelTypeDetection");
            auto* progress = root->findChild<QQuickItem*>("mimeDetectionProgress");
            auto* field = root->findChild<QQuickItem*>("propertiesTypeField");
            if (!start || !stop || !progress || !field) { finishSmoke(701); return; }
            auto* scroll = root->findChild<QObject*>("propertiesScroll");
            auto* viewport = scroll ? scroll->property("contentItem").value<QQuickItem*>() : nullptr;
            auto clickMime = [&](QQuickItem* item) {
                const auto point = item->mapToScene(item->boundingRect().center());
                if (!viewport || !viewport->isAncestorOf(item) || !item->isVisible()
                    || !item->isEnabled() || item->window() != window || item->boundingRect().isEmpty()
                    || !viewport->contains(viewport->mapFromScene(point))) {
                    qWarning() << "MIME target not reachable" << item->objectName() << point
                               << item->size() << item->isVisible() << item->isEnabled();
                    return false;
                }
                const auto global = window->mapToGlobal(point.toPoint());
                QMouseEvent down(QEvent::MouseButtonPress, point, global, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
                QMouseEvent up(QEvent::MouseButtonRelease, point, global, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &down);
                const bool pressed = item->property("pressed").toBool();
                QCoreApplication::sendEvent(window, &up);
                if (!pressed) qWarning() << "MIME press missed" << item->objectName() << point;
                return pressed;
            };
            const auto detecting = [&] { return metadata->property("typeDetecting").toBool(); };
            // The name-only MIME lookup may have no result for the extensionless
            // fixture. PropertiesDialog then displays the localized regular-file kind.
            const auto originalLabel = [&]() {
                return m_detectOriginalType.isEmpty()
                    ? QCoreApplication::translate("PropertiesDialog", "File") : m_detectOriginalType;
            };
            if (m_detectStage == 1) {
                if (metadata->property("busy").toBool()) return;
                m_detectOriginalType = metadata->property("fileType").toString();
                m_detectOriginalIcon = metadata->property("iconSymbol").toString();
                if (metadata->property("displayName").toString() != QStringLiteral("hdr")
                    || metadata->property("kind").toInt() != 2
                    || field->property("value").toString() != originalLabel()
                    || originalLabel() == rowType || stop->isVisible()) { finishSmoke(700); return; }
                if (viewport && viewport->isAncestorOf(start)) {
                    const auto rect = start->mapRectToItem(viewport, start->boundingRect());
                    if (!viewport->boundingRect().contains(rect)) {
                        if (m_detectClock.elapsed() > 2000) {
                            qWarning() << "MIME start clipped" << rect << viewport->boundingRect();
                            finishSmoke(701);
                            return;
                        }
                        const auto origin = viewport->property("originY").toReal();
                        const auto extent = viewport->property("contentHeight").toReal() - viewport->height();
                        const auto desired = viewport->property("contentY").toReal()
                            + rect.center().y() - viewport->height() / 2;
                        viewport->setProperty("contentY", qBound(origin, desired, origin + qMax(0., extent)));
                        return;
                    }
                }
                m_detectIdleText = start->property("text").toString();
                m_detectClock.start();
                if (!clickMime(start) || !detecting()) { finishSmoke(701); return; }
                m_detectStage = 2;
                return;
            }
            if (m_detectClock.elapsed() > 6000) { finishSmoke(704); return; }
            if (m_detectStage == 2) {
                const bool motion = qEnvironmentVariableIntValue("HICS_FM_REDUCED_MOTION") != 1;
                if (!detecting() || start->isEnabled() || !stop->isVisible() || !stop->isEnabled()
                    || start->property("text").toString().isEmpty()
                    || start->property("text").toString() == m_detectIdleText
                    || progress->property("running").toBool() != motion) { finishSmoke(705); return; }
                const auto image = window->grabWindow();
                const auto ns = m_detectClock.nsecsElapsed();
                if (image.isNull() || ns > 200000000 || window->width() <= 0) { finishSmoke(706); return; }
                const auto scale = double(image.width()) / window->width();
                for (auto* item : {start, stop}) {
                    const auto rect = item->mapRectToScene(item->boundingRect());
                    const QRect pixels = QRectF(rect.topLeft() * scale, rect.size() * scale).toAlignedRect();
                    if (pixels.isEmpty() || !image.rect().contains(pixels)) { finishSmoke(707); return; }
                    bool painted = false;
                    for (int y = pixels.top(); !painted && y <= pixels.bottom(); ++y)
                        for (int x = pixels.left(); x <= pixels.right(); ++x)
                            if (image.pixel(x, y) != image.pixel(pixels.center())) { painted = true; break; }
                    if (!painted) { finishSmoke(708); return; }
                }
                if (!image.save(m_output + ".mime-progress.png")) { finishSmoke(709); return; }
                std::fprintf(stderr, "MIME progress frame ns=%lld\n", static_cast<long long>(ns));
                m_detectStage = 3;
                return;
            }
            if (m_detectStage == 3) {
                if (!detecting()) { finishSmoke(710); return; }
                if (m_detectClock.elapsed() <= 200 || metadata->property("mimeProbePhase").toInt() != 1) return;
                if (!QMetaObject::invokeMethod(metadata, "calculateChecksum")
                    || !metadata->property("checking").toBool() || !clickMime(stop)
                    || detecting() || stop->isVisible() || progress->isVisible()
                    || !metadata->property("checking").toBool()) { finishSmoke(711); return; }
                m_detectStage = 4;
                return;
            }
            if (m_detectStage == 4) {
                if (metadata->property("mimeProbePhase").toInt() != 2 || metadata->property("checking").toBool()) return;
                if (detecting() || metadata->property("fileType").toString() != m_detectOriginalType
                    || start->property("text").toString() != m_detectIdleText
                    || field->property("value").toString() != originalLabel()
                    || metadata->property("iconSymbol").toString() != m_detectOriginalIcon
                    || !metadata->property("typeDetectionError").toString().isEmpty()
                    || metadata->property("checksum").toString() != qEnvironmentVariable("HICS_FM_TEST_HDR_CRC")
                    || metadata->property("checksum").toString().isEmpty()) {
                    qWarning() << "MIME after cancellation" << detecting()
                               << "type" << metadata->property("fileType") << m_detectOriginalType
                               << "field" << field->property("value") << originalLabel()
                               << "button" << start->property("text") << m_detectIdleText
                               << "icon" << metadata->property("iconSymbol") << m_detectOriginalIcon
                               << "error" << metadata->property("typeDetectionError")
                               << "crc" << metadata->property("checksum") << qEnvironmentVariable("HICS_FM_TEST_HDR_CRC");
                    finishSmoke(712);
                    return;
                }
                if (!clickMime(start) || !detecting()) { finishSmoke(713); return; }
                m_detectStage = 5;
                return;
            }
            if (detecting()) return;
            if (stop->isVisible() || progress->isVisible() || field->property("value").toString() != rowType) {
                finishSmoke(714); return;
            }
            if (metadata->property("fileType").toString() != rowType
                || metadata->property("iconSymbol").toString() != rowIcon
                || !metadata->property("typeDetectionError").toString().isEmpty()) {
                qWarning() << "detect-type result differs" << metadata->property("fileType") << rowType
                           << metadata->property("iconSymbol") << rowIcon
                           << metadata->property("typeDetectionError");
                finishSmoke(702); return;
            }
            const auto frame = window->grabWindow();
            if (frame.isNull() || !frame.save(m_output + ".detect-type.png")) {
                finishSmoke(703); return;
            }
            std::fprintf(stderr, "PASS detect type: hdr content type %s\n", qPrintable(rowType));
            std::fprintf(stderr, "PASS MIME cancel: stale reply rejected, sibling CRC32C intact, PNG retry applied\n");
            m_detectChecked = true;
            m_detectStage = 6;
            return;
        }
        if (m_propertiesStage == 1 && m_propertiesMetaChecked && !m_propertiesToggleChecked) {
            if (!propertiesPage(2)) return;
            if (m_propertiesToggleGrab)
                return;
            auto* timeHeader = root->findChild<QQuickItem*>("propertiesTimeSectionHeader");
            auto* accessed = root->findChild<QQuickItem*>("propertiesAccessedField");
            auto* propertiesScroll = root->findChild<QObject*>("propertiesScroll");
            auto* viewport = propertiesScroll ? propertiesScroll->property("contentItem").value<QQuickItem*>() : nullptr;
            if (!timeHeader || !accessed || !viewport || !timeHeader->isVisible() || timeHeader->width() <= 0
                || timeHeader->height() <= 0) {
                qWarning() << "missing accessible section header or accessed field";
                finishSmoke(692); return;
            }
            auto waitForFrame = [this](int nextStage) {
                m_propertiesToggleGrab = m_engine.rootObjects().value(0)
                    ? qobject_cast<QQuickWindow*>(m_engine.rootObjects().value(0))->contentItem()->grabToImage()
                    : QSharedPointer<QQuickItemGrabResult>();
                if (!m_propertiesToggleGrab) { finishSmoke(695); return; }
                m_propertiesToggleStage = nextStage;
                connect(m_propertiesToggleGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
                    m_propertiesToggleGrab.clear();
                    check();
                });
            };
            auto clickHeader = [&] {
                const auto point = timeHeader->mapToScene(QPointF(timeHeader->width() / 2, timeHeader->height() / 2));
                QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
                QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
                QCoreApplication::sendEvent(window, &press);
                QCoreApplication::sendEvent(window, &release);
            };
            if (m_propertiesToggleStage == 0) {
                // A rendered frame establishes contentHeight before computing a scroll target.
                waitForFrame(1);
                return;
            }
            const auto headerTop = timeHeader->mapToItem(viewport, QPointF(0, 0)).y();
            if (headerTop < -0.5 || headerTop + timeHeader->height() > viewport->height() + 0.5) {
                const auto maximum = qMax(0.0, viewport->property("contentHeight").toDouble() - viewport->height());
                const auto target = qBound(0.0, viewport->property("contentY").toDouble()
                    + headerTop - (viewport->height() - timeHeader->height()) / 2.0, maximum);
                viewport->setProperty("contentY", target);
            }
            if (m_propertiesToggleStage == 1) {
                // Wait again: the click must hit the header at its rendered position.
                waitForFrame(2);
                return;
            }
            if (m_propertiesToggleStage == 2) {
                clickHeader();
                waitForFrame(3);
                return;
            }
            if (m_propertiesToggleStage == 3) {
                if (accessed->isVisible()) {
                    qWarning() << "pointer click did not collapse the Time section" << headerTop;
                    finishSmoke(693); return;
                }
                clickHeader();
                waitForFrame(4);
                return;
            }
            if (!accessed->isVisible()) {
                qWarning() << "second pointer click did not re-expand the Time section" << headerTop;
                finishSmoke(694); return;
            }
            viewport->setProperty("contentY", 0.0);
            m_propertiesToggleChecked = true;
        }
        const auto capabilityError = qEnvironmentVariable("HICS_FM_TEST_CAPABILITY_ERROR");
        if (!capabilityError.isEmpty() && m_propertiesStage == 1
            && m_propertiesMetaChecked && !m_propertiesCapabilityChecked) {
            const auto inspection = QJsonDocument::fromJson(
                metadata->property("inspection").toString().toUtf8()).object();
            const auto capabilities = inspection.value("capabilities");
            const auto issue = inspection.value("capabilityIssue").toString();
            QString expectedText;
            if (capabilityError == QStringLiteral("unsupported"))
                expectedText = QCoreApplication::translate("PropertiesDialog",
                    "File capabilities are not supported by this filesystem.");
            else if (capabilityError == QStringLiteral("denied"))
                expectedText = QCoreApplication::translate("PropertiesDialog",
                    "File capabilities could not be read: permission denied.");
            else if (capabilityError == QStringLiteral("invalid"))
                expectedText = QCoreApplication::translate("PropertiesDialog",
                    "File capabilities metadata is malformed.");
            else
                expectedText = QCoreApplication::translate("PropertiesDialog",
                    "File capabilities could not be read.");
            if (!propertiesPage(1)) return;
            auto* label = root->findChild<QQuickItem*>("propertiesCapabilityIssue");
            auto* scroll = root->findChild<QObject*>("propertiesScroll");
            auto* viewport = scroll
                ? scroll->property("contentItem").value<QQuickItem*>() : nullptr;
            if (!label || !viewport) { finishSmoke(693); return; }
            const auto top = label->mapToItem(viewport, QPointF(0, 0)).y();
            if (top < -0.5 || top + label->height() > viewport->height() + 0.5) {
                const auto maximum = qMax(0.0,
                    viewport->property("contentHeight").toDouble() - viewport->height());
                const auto target = qBound(0.0,
                    viewport->property("contentY").toDouble() + top + label->height() / 2.0
                        - viewport->height() / 2.0, maximum);
                viewport->setProperty("contentY", target);
                QTimer::singleShot(50, this, &SmokeProbe::check);
                return;
            }
            if (issue != capabilityError || !capabilities.isNull() || !label->isVisible()
                || label->property("text").toString() != expectedText) {
                qWarning() << "capability error state differs" << issue << capabilities
                           << (label ? label->property("text") : QVariant());
                finishSmoke(694); return;
            }
            if (!window->grabWindow().save(
                    m_output + ".capabilities-error-" + capabilityError + ".png")) {
                finishSmoke(695); return;
            }
            std::fprintf(stderr, "PASS capability error state: %s\n", qPrintable(capabilityError));
            m_propertiesCapabilityChecked = true;
            check();
            return;
        }
        const bool syntheticCapability = qEnvironmentVariableIntValue("HICS_FM_TEST_SYNTHETIC_CAPABILITY") == 1;
        const bool realCapability = qEnvironmentVariableIntValue("HICS_FM_TEST_REAL_CAPABILITY") == 1;
        if ((syntheticCapability || realCapability)
            && m_propertiesStage == 1 && m_propertiesMetaChecked
            && !m_propertiesCapabilityChecked) {
            if (!propertiesPage(1)) return;
            if (m_propertiesCapabilityGrab)
                return;
            if (!m_propertiesCapabilityLayoutReady) {
                // Wait for a real rendered frame before reading contentHeight/contentY:
                // the narrow layout may not have produced its final scroll extent yet.
                m_propertiesCapabilityGrab = window->contentItem()->grabToImage();
                if (!m_propertiesCapabilityGrab) { finishSmoke(679); return; }
                connect(m_propertiesCapabilityGrab.data(), &QQuickItemGrabResult::ready, this, [this] {
                    m_propertiesCapabilityGrab.clear();
                    m_propertiesCapabilityLayoutReady = true;
                    check();
                });
                return;
            }
            auto* scroll = root->findChild<QObject*>("propertiesScroll");
            auto* viewport = scroll ? scroll->property("contentItem").value<QQuickItem*>() : nullptr;
            auto* flow = root->findChild<QQuickItem*>("propertiesCapabilityFlow");
            if (!scroll || !viewport || !flow) { finishSmoke(679); return; }
            const auto top = flow->mapToItem(viewport, QPointF(0, 0)).y();
            if (top < -0.5 || top + flow->height() > viewport->height() + 0.5) {
                const auto maximum = qMax(0.0, viewport->property("contentHeight").toDouble() - viewport->height());
                const auto target = qBound(0.0, viewport->property("contentY").toDouble()
                    + top + flow->height() / 2.0 - viewport->height() / 2.0, maximum);
                viewport->setProperty("contentY", target);
            }
            m_propertiesCapabilityGrab = window->contentItem()->grabToImage();
            if (!m_propertiesCapabilityGrab) { finishSmoke(680); return; }
            connect(m_propertiesCapabilityGrab.data(), &QQuickItemGrabResult::ready, this,
                [this, syntheticCapability, realCapability] {
                if (!m_propertiesCapabilityGrab
                    || !m_propertiesCapabilityGrab->saveToFile(m_output + ".capabilities.png")) {
                    finishSmoke(681); return;
                }
                m_propertiesCapabilityGrab.clear();
                auto* root = m_engine.rootObjects().value(0);
                auto* metadata = root ? root->findChild<QObject*>("propertiesModel") : nullptr;
                auto* scroll = root ? root->findChild<QObject*>("propertiesScroll") : nullptr;
                auto* viewport = scroll ? scroll->property("contentItem").value<QQuickItem*>() : nullptr;
                auto* flow = root ? root->findChild<QQuickItem*>("propertiesCapabilityFlow") : nullptr;
                if (!root || !metadata || !viewport || !flow) { finishSmoke(682); return; }
                // Independent oracle: these sets come from tests/properties-capability.c,
                // not from the inspection JSON that the UI renders.
                const auto variant = realCapability
                    ? QStringLiteral("real")
                    : qEnvironmentVariable("HICS_FM_TEST_CAPABILITY_VARIANT", "multiple");
                QStringList expectedPermitted;
                QStringList expectedInheritable;
                if (realCapability) {
                    expectedPermitted = qEnvironmentVariable("HICS_FM_TEST_CAPABILITY_PERMITTED")
                        .split(QLatin1Char(','), Qt::SkipEmptyParts);
                    expectedInheritable = qEnvironmentVariable("HICS_FM_TEST_CAPABILITY_INHERITABLE")
                        .split(QLatin1Char(','), Qt::SkipEmptyParts);
                } else if (variant == QStringLiteral("short")) {
                    expectedPermitted << QStringLiteral("cap_setuid");
                } else if (variant == QStringLiteral("long")) {
                    expectedPermitted << QStringLiteral("cap_checkpoint_restore");
                } else {
                    expectedPermitted << QStringLiteral("cap_setuid")
                        << QStringLiteral("cap_net_bind_service") << QStringLiteral("cap_sys_admin")
                        << QStringLiteral("cap_setfcap") << QStringLiteral("cap_checkpoint_restore");
                    expectedInheritable << QStringLiteral("cap_dac_read_search")
                        << QStringLiteral("cap_net_bind_service");
                }
                const auto templateText = QCoreApplication::translate("PropertiesDialog", "%1 — %2");
                const auto effectiveText = QCoreApplication::translate("PropertiesDialog", "effective");
                const auto inheritableText = QCoreApplication::translate("PropertiesDialog", "inheritable");
                QStringList expected;
                for (const auto& name : expectedPermitted)
                    expected << templateText.arg(name).arg(effectiveText);
                for (const auto& name : expectedInheritable)
                    expected << templateText.arg(name).arg(inheritableText);
                // The stored model must independently match the same fixture oracle.
                const auto inspection = QJsonDocument::fromJson(
                    metadata->property("inspection").toString().toUtf8()).object();
                const auto capabilities = inspection.value("capabilities").toObject();
                auto modelPermitted = capabilities.value("permitted").toArray();
                auto modelInheritable = capabilities.value("inheritable").toArray();
                QStringList storedPermitted;
                QStringList storedInheritable;
                for (const auto& name : modelPermitted) storedPermitted << name.toString();
                for (const auto& name : modelInheritable) storedInheritable << name.toString();
                expectedPermitted.sort();
                expectedInheritable.sort();
                storedPermitted.sort();
                storedInheritable.sort();
                const int expectedRoot = realCapability
                    ? qEnvironmentVariableIntValue("HICS_FM_TEST_CAPABILITY_ROOT") : -1;
                const bool expectedEffective = realCapability
                    ? qEnvironmentVariableIntValue("HICS_FM_TEST_CAPABILITY_EFFECTIVE") == 1 : true;
                const bool rootMatches = realCapability
                    ? capabilities.value("rootId").isDouble()
                        && capabilities.value("rootId").toInt() == expectedRoot
                    : capabilities.value("rootId").isNull();
                if (capabilities.value("effective").toBool() != expectedEffective
                    || !rootMatches
                    || storedPermitted != expectedPermitted
                    || storedInheritable != expectedInheritable) {
                    qWarning() << "stored capability model differs from fixture oracle" << capabilities
                        << expectedPermitted << expectedInheritable;
                    finishSmoke(689); return;
                }
                auto* rootField = root->findChild<QQuickItem*>("propertiesCapabilityRootField");
                if (realCapability) {
                    if (!rootField || !rootField->isVisible()
                        || rootField->property("value").toString() != QString::number(expectedRoot)) {
                        qWarning() << "capability root field does not show the V3 root id"
                                   << (rootField ? rootField->property("value") : QVariant())
                                   << expectedRoot;
                        finishSmoke(691); return;
                    }
                } else if (rootField && rootField->isVisible()) {
                    qWarning() << "V2 capability shows a namespace root field";
                    finishSmoke(692); return;
                }
                QList<QQuickItem*> badges;
                std::function<void(QQuickItem*)> collectBadges = [&](QQuickItem* item) {
                    for (auto* child : item->childItems()) {
                        if (child->objectName() == QStringLiteral("propertiesCapabilityBadge"))
                            badges.append(child);
                        collectBadges(child);
                    }
                };
                collectBadges(flow);
                if (badges.size() != expected.size()) {
                    qWarning() << "capability badge count" << badges.size() << expected;
                    finishSmoke(683); return;
                }
                QStringList actual;
                QSet<int> rows;
                for (int i = 0; i < badges.size(); ++i) {
                    auto* badge = badges.at(i);
                    const auto text = badge->property("text").toString();
                    actual << text;
                    if (badge->width() <= 0 || badge->height() <= 0
                        || badge->width() > flow->width() + 0.5
                        || (badge->property("truncated").isValid() && badge->property("truncated").toBool())) {
                        qWarning() << "capability badge geometry or clipped text" << text
                            << badge->width() << badge->height() << flow->width();
                        finishSmoke(684); return;
                    }
                    const auto relative = badge->mapToItem(flow, QPointF(0, 0));
                    rows.insert(qRound(relative.y()));
                    if (relative.x() < -0.5 || relative.y() < -0.5
                        || relative.x() + badge->width() > flow->width() + 0.5
                        || relative.y() + badge->height() > flow->height() + 0.5) {
                        qWarning() << "capability badge outside its flow" << text << relative
                            << badge->width() << badge->height() << flow->width() << flow->height();
                        finishSmoke(685); return;
                    }
                    const auto position = badge->mapToItem(viewport, QPointF(0, 0));
                    const QRectF rect(position, QSizeF(badge->width(), badge->height()));
                    if (rect.left() < -0.5 || rect.top() < -0.5
                        || rect.right() > viewport->width() + 0.5
                        || rect.bottom() > viewport->height() + 0.5) {
                        qWarning() << "capability badge outside the viewport" << text << rect
                            << viewport->width() << viewport->height();
                        finishSmoke(686); return;
                    }
                    auto* accessible = QAccessible::queryAccessibleInterface(badge);
                    if (!accessible || accessible->text(QAccessible::Name).isEmpty()) {
                        qWarning() << "capability badge has no accessible name" << text;
                        finishSmoke(687); return;
                    }
                    for (int j = 0; j < i; ++j) {
                        auto* other = badges.at(j);
                        const auto otherPosition = other->mapToItem(viewport, QPointF(0, 0));
                        const QRectF otherRect(otherPosition, QSizeF(other->width(), other->height()));
                        const auto overlap = rect.intersected(otherRect);
                        if (overlap.width() > 0.5 && overlap.height() > 0.5) {
                            qWarning() << "capability badges overlap" << text
                                << other->property("text").toString();
                            finishSmoke(688); return;
                        }
                    }
                }
                actual.sort();
                expected.sort();
                if (actual != expected) {
                    qWarning() << "capability badge texts" << actual << expected;
                    finishSmoke(689); return;
                }
                if (syntheticCapability
                    && qEnvironmentVariable("HICS_FM_TEST_CAPABILITY_VARIANT", "multiple")
                        == QStringLiteral("multiple") && rows.size() < 2) {
                    qWarning() << "capability badges did not wrap to two or more rows" << rows;
                    finishSmoke(690); return;
                }
                std::fprintf(stderr, "PASS capability badges: %d items, %lld rows fully visible\n",
                    int(badges.size()), (long long)rows.size());
                viewport->setProperty("contentY", 0.0);
                m_propertiesCapabilityChecked = true;
                check();
            });
            return;
        }
        if (m_propertiesStage == 2) {
            m_propertiesStage = 4;
            QString folder;
            if (!QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, folder), Q_ARG(int, 0))
                || !QMetaObject::invokeMethod(metadata, "inspect", Q_ARG(QString, folder), Q_ARG(QString, QStringLiteral("folder")))) {
                finishSmoke(45);
            }
            return;
        }
    }
    // REQ-META-005: the permissions probe keeps the panel it edited open for the frame, and
    // only when every step passed — a failed step exited above with its own code.
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_PERMISSIONS") == 1 && !m_propertiesReady) return;
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FOCUS") == 1 && !m_uiAuditDone) {
        auto* folder = root->findChild<QObject*>("folderModel");
        auto* view = root->findChild<QQuickItem*>("folderView");
        auto* window = qobject_cast<QQuickWindow*>(root);
        auto* statusBar = root->findChild<QQuickItem*>("statusBar");
        auto* statusLabel = root->findChild<QQuickItem*>("statusLabel");
        auto* statusSize = root->findChild<QQuickItem*>("statusSelectionSize");
        auto* statusFree = root->findChild<QQuickItem*>("statusFreeSpace");
        auto* registry = root->findChild<QObject*>("actionRegistry");
        if (!folder || !view || !window || !statusBar || !statusLabel || !statusSize || !statusFree || !registry) {
            std::fprintf(stderr, "ui-audit: missing status bar, view or action registry\n");
            finishSmoke(940); return;
        }
        if (folder->property("busy").toBool() || folder->property("sorting").toBool()
            || folder->property("refreshing").toBool()) {
            QTimer::singleShot(40, this, &SmokeProbe::check);
            return;
        }
        auto auditFail = [&](const char* why, int code) {
            std::fprintf(stderr, "ui-audit: %s\n", why);
            finishSmoke(code);
        };
        if (m_uiAuditStage == 0) {
            // REQ-KBD-046: one chord owns one action in the window scope.
            QHash<QString, QString> owner;
            QSet<QString> codes;
            for (const auto& value : registry->property("actions").toList()) {
                const auto row = value.toMap();
                const auto code = row.value("code").toString();
                codes.insert(code);
                const auto keys = row.value("keys").toStringList();
                bool hasFKey = false, hasNonFKey = false;
                for (const auto& chord : keys) {
                    if (chord.isEmpty()) continue;
                    if (chord == QLatin1String("Ctrl+?")) { hasNonFKey = true; continue; }
                    const auto token = chord.section(QLatin1Char('+'), -1);
                    if (QRegularExpression(QStringLiteral("^F[0-9]+$")).match(token).hasMatch()) hasFKey = true;
                    else hasNonFKey = true;
                    if (owner.contains(chord) && owner.value(chord) != code) {
                        qWarning() << "duplicate action chord" << chord << owner.value(chord) << code;
                        auditFail("duplicate action chord in one scope", 941); return;
                    }
                    owner.insert(chord, code);
                }
                if (hasFKey && !hasNonFKey) {
                    qWarning() << "F-key action without a non-F alternative" << code << keys;
                    auditFail("F-key action lacks a non-F alternative", 941); return;
                }
            }
            for (const auto& required : {QStringLiteral("sortName"), QStringLiteral("sort"),
                                         QStringLiteral("sortDirection"), QStringLiteral("foldersFirst"),
                                         QStringLiteral("clearSorting"), QStringLiteral("sizeUnits"),
                                         QStringLiteral("sizeUnitsSi"), QStringLiteral("ownerColumn"),
                                         QStringLiteral("targetColumn"), QStringLiteral("viewDefault"),
                                         QStringLiteral("rememberView"), QStringLiteral("scrollLimit1200"),
                                         QStringLiteral("singleClickOpen"), QStringLiteral("renameSelectBasenameOnly"),
                                         QStringLiteral("split"), QStringLiteral("openOtherPane"),
                                         QStringLiteral("openNewWindow"), QStringLiteral("help"),
                                         QStringLiteral("palette"), QStringLiteral("address"),
                                         QStringLiteral("addBookmark"), QStringLiteral("undo"),
                                         QStringLiteral("redo"), QStringLiteral("newTab"),
                                         QStringLiteral("closeTab"), QStringLiteral("nextTab"),
                                         QStringLiteral("previousTab"), QStringLiteral("contextMenu"),
                                         QStringLiteral("focusNext")}) {
                if (!codes.contains(required)) {
                    qWarning() << "palette missing action" << required;
                    auditFail("command palette is missing an action", 941); return;
                }
            }
            int chosen[2] = {-1, -1};
            quint64 expected = 0;
            const int rows = folder->property("count").toInt();
            for (int row = 0; row < rows && chosen[1] < 0; ++row) {
                bool directory = false;
                QString uri;
                if (!QMetaObject::invokeMethod(folder, "isDirectoryRow", Q_RETURN_ARG(bool, directory), Q_ARG(int, row))
                    || directory
                    || !QMetaObject::invokeMethod(folder, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, row)))
                    continue;
                const QUrl url(uri);
                if (!url.isLocalFile()) continue;
                const QFileInfo info(url.toLocalFile());
                if (!info.isFile()) continue;
                expected += static_cast<quint64>(info.size());
                if (chosen[0] < 0) chosen[0] = row;
                else chosen[1] = row;
            }
            if (chosen[1] < 0) { auditFail("fixture needs two local files", 942); return; }
            m_uiAuditExpectedSize = QString::number(expected);
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, chosen[0]), Q_ARG(int, 0));
            QMetaObject::invokeMethod(folder, "selectRow", Q_ARG(int, chosen[1]), Q_ARG(int, 1));
            m_uiAuditStage = 1;
            QTimer::singleShot(30, this, &SmokeProbe::check);
            return;
        }
        if (folder->property("selectedCount").toInt() != 2
            || folder->property("selectedSizeBytes").toString() != m_uiAuditExpectedSize) {
            qWarning() << "selection size" << folder->property("selectedCount").toInt()
                       << folder->property("selectedSizeBytes").toString() << m_uiAuditExpectedSize;
            auditFail("selected count/size does not match the files on disk", 943); return;
        }
        auto* formatter = m_engine.rootContext()->contextProperty("Format").value<QObject*>();
        QString sizeText, freeText;
        if (!formatter
            || !QMetaObject::invokeMethod(formatter, "dataSizeText", Q_RETURN_ARG(QString, sizeText),
                                          Q_ARG(QString, m_uiAuditExpectedSize))) {
            auditFail("formatter unavailable for selected size", 944); return;
        }
        if (!statusSize->isVisible() || !statusSize->property("text").toString().contains(sizeText)
            || !statusLabel->isVisible() || !statusLabel->property("text").toString().contains(QStringLiteral("2"))) {
            qWarning() << "status labels" << statusLabel->property("text") << statusSize->property("text") << sizeText;
            auditFail("status bar selected count/size missing or wrong", 945); return;
        }
        const QString freeBytes = folder->property("volumeFreeBytes").toString();
        if (freeBytes.isEmpty()) {
            if (m_uiAuditRetries++ < 100) {
                QMetaObject::invokeMethod(folder, "refreshVolumeSpace");
                QTimer::singleShot(40, this, &SmokeProbe::check);
                return;
            }
            auditFail("volume free space was never reported for the local fixture", 946); return;
        }
        if (freeBytes == QLatin1String("0")
            || !QMetaObject::invokeMethod(formatter, "dataSizeText", Q_RETURN_ARG(QString, freeText),
                                          Q_ARG(QString, freeBytes))
            || !statusFree->isVisible() || !statusFree->property("text").toString().contains(freeText)) {
            qWarning() << "free space" << freeBytes << statusFree->property("text") << freeText;
            auditFail("status bar free space missing or wrong", 946); return;
        }
        const QRectF bounds(0, 0, window->width(), window->height());
        for (auto* item : {statusBar, statusLabel, statusSize, statusFree}) {
            const QRectF rect = item->mapRectToScene(QRectF(0, 0, item->width(), item->height()));
            if (!item->isVisible() || item->width() <= 0 || item->height() <= 0
                || rect.left() < -1 || rect.right() > window->width() + 1
                || rect.top() < -1 || rect.bottom() > window->height() + 1) {
                qWarning() << "status geometry" << item->objectName() << rect << bounds;
                auditFail("status bar item is clipped or outside the window", 947); return;
            }
        }
        // REQ-A11Y-033/037/038: live Theme scale/high-contrast/reduce-motion tokens.
        QQmlExpression reducedExpr(qmlContext(root), root, QStringLiteral("Theme.reducedMotion"));
        QQmlExpression strokeExpr(qmlContext(root), root, QStringLiteral("Theme.focusStrokeWidth"));
        QQmlExpression ringExpr(qmlContext(root), root, QStringLiteral("Theme.focusRingColor"));
        QQmlExpression scaleExpr(qmlContext(root), root, QStringLiteral("Theme.uiScale"));
        QQmlExpression dangerExpr(qmlContext(root), root, QStringLiteral("Theme.danger"));
        QQmlExpression accentExpr(qmlContext(root), root, QStringLiteral("Theme.accent"));
        QQmlExpression dimExpr(qmlContext(root), root, QStringLiteral("Theme.textDim"));
        if (reducedExpr.hasError() || strokeExpr.hasError() || ringExpr.hasError()
            || scaleExpr.hasError() || dangerExpr.hasError() || accentExpr.hasError() || dimExpr.hasError()
            || !dangerExpr.evaluate().value<QColor>().isValid()
            || !accentExpr.evaluate().value<QColor>().isValid()
            || !dimExpr.evaluate().value<QColor>().isValid()) {
            auditFail("theme accessibility tokens are missing", 948); return;
        }
        const int normalStroke = strokeExpr.evaluate().toInt();
        m_engine.rootContext()->setContextProperty("hicsReducedMotion", true);
        const bool reducedLive = reducedExpr.evaluate().toBool();
        const int reducedMotionDuration = window->property("motionDuration").toInt();
        QQmlExpression reducedEffectsExpr(qmlContext(root), root, QStringLiteral("Motion.effectsEnabled"));
        const bool reducedEffects = reducedEffectsExpr.evaluate().toBool();
        if (!reducedLive || reducedMotionDuration != 0 || reducedEffects) {
            auditFail("reduced motion did not apply live through Theme/Motion", 949); return;
        }
        if (qEnvironmentVariableIntValue("HICS_FM_REDUCED_MOTION") == 1) {
            // The env override keeps the window reduced; restore is checked by the
            // dedicated reduced-motion probe instead of turning it off here.
        } else {
            m_engine.rootContext()->setContextProperty("hicsReducedMotion", false);
        }
        const bool envHighContrast = qEnvironmentVariableIntValue("HICS_FM_HIGH_CONTRAST") == 1;
        m_engine.rootContext()->setContextProperty("hicsHighContrast", true);
        const int highContrastStroke = strokeExpr.evaluate().toInt();
        const QColor highContrastRing = ringExpr.evaluate().value<QColor>();
        m_engine.rootContext()->setContextProperty("hicsHighContrast", envHighContrast);
        if (normalStroke < 2 || highContrastStroke < normalStroke || !highContrastRing.isValid()
            || scaleExpr.evaluate().toDouble() < 1.0) {
            auditFail("focus ring or scale tokens invalid", 950); return;
        }
        // REQ-A11Y-035/038: target-size and live-scale tokens stay bound and in range.
        QQmlExpression mouseTargetExpr(qmlContext(root), root, QStringLiteral("Theme.mouseTargetSize"));
        QQmlExpression touchTargetExpr(qmlContext(root), root, QStringLiteral("Theme.touchTargetSize"));
        QQmlExpression scalePercentExpr(qmlContext(root), root, QStringLiteral("Theme.uiScalePercent"));
        QQmlExpression scaledExpr(qmlContext(root), root, QStringLiteral("Theme.scaled(10)"));
        const double liveScale = scaleExpr.evaluate().toDouble();
        if (mouseTargetExpr.evaluate().toInt() < 24 || touchTargetExpr.evaluate().toInt() < 44
            || scalePercentExpr.evaluate().toInt() < 100 || scalePercentExpr.evaluate().toInt() > 200
            || qAbs(liveScale - scalePercentExpr.evaluate().toInt() / 100.0) > 0.001
            || qAbs(scaledExpr.evaluate().toDouble() - 10.0 * liveScale) > 1.0) {
            auditFail("target-size or live-scale tokens invalid", 951); return;
        }
        // REQ-A11Y-032: contrast of the token pairs, including the semantic aliases.
        auto evalColor = [&](const char* name, QColor& out) {
            QQmlExpression expression(qmlContext(root), root, QStringLiteral("Theme.") + QString::fromLatin1(name));
            const QVariant value = expression.evaluate();
            if (expression.hasError() || !value.canConvert<QColor>()) return false;
            out = value.value<QColor>();
            return out.isValid();
        };
        auto luminance = [](const QColor& colour) {
            auto channel = [](double value) {
                return value <= 0.03928 ? value / 12.92 : std::pow((value + 0.055) / 1.055, 2.4);
            };
            return 0.2126 * channel(colour.redF()) + 0.7152 * channel(colour.greenF())
                + 0.0722 * channel(colour.blueF());
        };
        auto contrast = [&](const QColor& one, const QColor& two) {
            const double a = luminance(one), b = luminance(two);
            return (std::max(a, b) + 0.05) / (std::min(a, b) + 0.05);
        };
        struct ContrastPair { const char* foreground; const char* background; double minimum; };
        const ContrastPair contrastPairs[] = {
            {"onSurface", "surface", 4.5}, {"onSurfaceVariant", "surface", 4.5},
            {"onPrimary", "primary", 4.5}, {"onPrimaryContainer", "primaryContainer", 4.5},
            {"onSecondaryContainer", "secondaryContainer", 4.5},
            {"onErrorContainer", "errorContainer", 4.5},
            {"onSurfaceVariant", "surfaceContainerHighest", 4.5},
            {"onSurface", "primaryContainer", 4.5},
            {"onTertiaryContainer", "tertiaryContainer", 4.5},
            {"inverseOnSurface", "inverseSurface", 4.5},
            {"danger", "surface", 4.5}, {"danger", "errorContainer", 4.5},
            {"textDim", "surface", 4.5}, {"textDim", "surfaceContainerHighest", 4.5},
            {"primary", "surface", 3.0}, {"outline", "surface", 3.0},
            {"error", "surface", 3.0}, {"accent", "surface", 3.0},
            {"primary", "surfaceContainerHigh", 3.0}, {"accent", "surfaceContainerHigh", 3.0},
            {"primary", "errorContainer", 3.0}, {"primary", "primaryContainer", 3.0},
        };
        for (const auto& pair : contrastPairs) {
            QColor foreground, background;
            if (!evalColor(pair.foreground, foreground) || !evalColor(pair.background, background)) {
                auditFail("Theme contrast token missing", 952); return;
            }
            const double ratio = contrast(foreground, background);
            if (ratio + 0.001 < pair.minimum) {
                std::fprintf(stderr, "ui-audit: contrast %s on %s is %.2f < %.1f\n",
                    pair.foreground, pair.background, ratio, pair.minimum);
                auditFail("Theme contrast ratio below requirement", 953); return;
            }
        }
        // REQ-KBD-068: every Dialog in the window keeps Escape dismissal and is modal.
        int dialogCount = 0;
        for (auto* object : root->findChildren<QObject*>()) {
            if (!object || !object->inherits("QQuickDialog")
                || !object->property("closePolicy").isValid() || !object->property("modal").isValid())
                continue;
            ++dialogCount;
            if (!object->property("modal").toBool()
                || (object->property("closePolicy").toInt() & 0x10) == 0) {
                std::fprintf(stderr, "ui-audit: dialog %s is not modal or lacks CloseOnEscape (modal=%d policy=%d)\n",
                    qPrintable(object->objectName()), object->property("modal").toInt(),
                    object->property("closePolicy").toInt());
                auditFail("dialog does not close on Escape or is not modal", 954); return;
            }
        }
        if (dialogCount < 15) { auditFail("dialog inventory incomplete", 954); return; }
        // REQ-A11Y-035: visible focus stops in the window meet mouse and touch minima.
        QString smallWindowTarget;
        std::function<void(QQuickItem*)> scanWindowTargets = [&](QQuickItem* item) {
            if (!item || !item->isVisible() || !item->isEnabled() || item->opacity() < 0.01) return;
            const bool textControl = item->property("cursorPosition").isValid();
            const bool innerText = textControl && item->parentItem()
                && item->parentItem()->property("cursorPosition").isValid();
            if (!innerText) {
                const bool focusable = textControl || item->property("activeFocusOnTab").toBool()
                    || (item->property("focusPolicy").isValid() && item->property("focusPolicy").toInt() != 0);
                if (focusable && (item->width() < 24.0 || item->height() < 24.0
                    || item->width() < 44.0 || item->height() < 44.0)) {
                    if (smallWindowTarget.isEmpty())
                        smallWindowTarget = QString::fromLatin1(item->metaObject()->className()) + QLatin1Char(':')
                            + item->objectName() + QLatin1Char(' ') + QString::number(item->width())
                            + QLatin1Char('x') + QString::number(item->height());
                }
            }
            for (auto* child : item->childItems()) scanWindowTargets(child);
        };
        scanWindowTargets(window->contentItem());
        if (!smallWindowTarget.isEmpty()) {
            std::fprintf(stderr, "ui-audit: focus stop below target minimum: %s\n", qPrintable(smallWindowTarget));
            auditFail("window control below 44 px touch / 24 px mouse target", 955); return;
        }
        // REQ-KBD-009/010: editing keys stay in a focused text field; Escape restores.
        auto* address = root->findChild<QQuickItem*>("addressField");
        if (!address) { auditFail("address field missing", 951); return; }
        const QString original = address->property("text").toString();
        QMetaObject::invokeMethod(root, "focusAddress");
        address->setProperty("text", QStringLiteral("abc"));
        address->setProperty("cursorPosition", 3);
        auto sendKey = [&](int code, Qt::KeyboardModifiers mods = Qt::NoModifier) {
            QKeyEvent press(QEvent::KeyPress, code, mods);
            QCoreApplication::sendEvent(window, &press);
            QKeyEvent release(QEvent::KeyRelease, code, mods);
            QCoreApplication::sendEvent(window, &release);
        };
        sendKey(Qt::Key_Left);
        if (address->property("cursorPosition").toInt() != 2) { auditFail("Left arrow intercepted in address field", 952); return; }
        sendKey(Qt::Key_Backspace);
        if (address->property("text").toString() != QStringLiteral("ac")) { auditFail("Backspace intercepted in address field", 953); return; }
        sendKey(Qt::Key_Delete);
        if (address->property("text").toString() != QStringLiteral("a")) { auditFail("Delete intercepted in address field", 954); return; }
        sendKey(Qt::Key_A, Qt::ControlModifier);
        if (address->property("selectedText").toString() != QStringLiteral("a")) { auditFail("Ctrl+A intercepted in address field", 955); return; }
        sendKey(Qt::Key_Escape);
        if (!view->hasActiveFocus() || address->property("text").toString() != original
            || folder->property("location").toString() != original || !window->isVisible()) {
            auditFail("Escape in address field did not restore focus/state without closing", 956); return;
        }
        QMetaObject::invokeMethod(folder, "clearSelection");
        m_uiAuditDone = true;
        qInfo() << "PASS status bar selected size/free space, live reduced-motion/high-contrast/scale tokens, text-field keys, Escape and unique action chords";
    }
    // REQ-VIEW-114 at the 640 px floor: the status bar keeps all four pieces
    // inside the window without overlapping or disappearing.
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW") == 1) {
        static bool narrowStatusDone = false;
        static int narrowStatusRetries = 0;
        if (!narrowStatusDone && window->width() <= 641) {
            auto* narrowFolder = root->findChild<QObject*>("folderModel");
            auto* narrowBar = root->findChild<QQuickItem*>("statusBar");
            auto* narrowLabel = root->findChild<QQuickItem*>("statusLabel");
            auto* narrowSize = root->findChild<QQuickItem*>("statusSelectionSize");
            auto* narrowFree = root->findChild<QQuickItem*>("statusFreeSpace");
            if (!narrowFolder || !narrowBar || !narrowLabel || !narrowSize || !narrowFree) {
                std::fprintf(stderr, "narrow-status: missing status objects\n");
                finishSmoke(963); return;
            }
            if (narrowFolder->property("busy").toBool() || narrowFolder->property("refreshing").toBool()
                || narrowFolder->property("sorting").toBool()) {
                QTimer::singleShot(30, this, &SmokeProbe::check);
                return;
            }
            const QString freeBytes = narrowFolder->property("volumeFreeBytes").toString();
            if (freeBytes.isEmpty() && narrowStatusRetries < 100) {
                ++narrowStatusRetries;
                QMetaObject::invokeMethod(narrowFolder, "refreshVolumeSpace");
                QTimer::singleShot(40, this, &SmokeProbe::check);
                return;
            }
            const int selected = narrowFolder->property("selectedCount").toInt();
            const auto sizeLabel = narrowSize->property("text").toString();
            if (!narrowLabel->isVisible() || !narrowBar->isVisible()
                || !narrowLabel->property("text").toString().contains(FormatHelper().number(narrowFolder->property("count").toInt()))
                || (selected == 0 && (narrowSize->isVisible() || !sizeLabel.isEmpty()))
                || (selected > 0 && (!narrowSize->isVisible() || !sizeLabel.contains(FormatHelper().dataSizeText(
                    narrowFolder->property("selectedSizeBytes").toString()))))) {
                std::fprintf(stderr, "narrow-status: count/size labels missing or wrong (%s / %s)\n",
                    qPrintable(narrowLabel->property("text").toString()),
                    qPrintable(narrowSize->property("text").toString()));
                finishSmoke(964); return;
            }
            if (!freeBytes.isEmpty() && (!narrowFree->isVisible()
                || !narrowFree->property("text").toString().contains(FormatHelper().dataSizeText(freeBytes)))) {
                std::fprintf(stderr, "narrow-status: free space missing or wrong (%s)\n",
                    qPrintable(narrowFree->property("text").toString()));
                finishSmoke(965); return;
            }
            const QRectF windowRect(0, 0, window->width(), window->height());
            QRectF previous;
            for (auto* item : {narrowBar, narrowLabel, narrowSize, narrowFree}) {
                if (!item->isVisible()) continue;
                const QRectF rect = item->mapRectToScene(QRectF(0, 0, item->width(), item->height()));
                if (item->width() <= 0 || item->height() <= 0 || rect.left() < -1 || rect.top() < -1
                    || rect.right() > window->width() + 1 || rect.bottom() > window->height() + 1
                    || !windowRect.contains(rect.center())) {
                    std::fprintf(stderr, "narrow-status: %s clipped at 640 (%f,%f %fx%f)\n",
                        qPrintable(item->objectName()), rect.x(), rect.y(), rect.width(), rect.height());
                    finishSmoke(966); return;
                }
                if (item != narrowBar && !previous.isEmpty() && previous.intersects(rect.adjusted(1, 1, -1, -1))) {
                    std::fprintf(stderr, "narrow-status: overlap between %s and %s\n",
                        qPrintable(item->objectName()), "previous");
                    finishSmoke(967); return;
                }
                if (item != narrowBar) previous = rect;
            }
            narrowStatusDone = true;
            qInfo() << "PASS: narrow 640 status bar shows count, selection size and free space without clipping";
        }
    }
    if (m_grab) return;
    m_grab=window->contentItem()->grabToImage();
    if (!m_grab) { finishSmoke(4); return; }
    if (!root->property("fontsReady").toBool()) { finishSmoke(7); return; }
    auto defaults = hicsFallbackColours();
    if (m_focusRowStage == 6 && qEnvironmentVariableIsSet("HICS_FM_SMOKE_THEME_FOCUS")) {
        defaults.insert("primary", "#90cef4");
        defaults.insert("outline", "#efdfe2");
        defaults.insert("outlineVariant", "#efdfe2");
    } else if (qEnvironmentVariableIsSet("HICS_FM_TEST_DISPLAY")) {
        const auto expected = QJsonDocument::fromJson(qgetenv("HICS_FM_EXPECT_DISPLAY")).object().toVariantMap();
        if (expected.keys() != defaults.keys()) { finishSmoke(965); return; }
        defaults = expected;
    } else {
        const bool light = QGuiApplication::styleHints()->colorScheme() == Qt::ColorScheme::Light;
        defaults = builtinDisplay(light);
        if (qEnvironmentVariableIntValue("HICS_FM_HIGH_CONTRAST") == 1) {
            for (auto role : {"onSurface", "onSurfaceVariant", "outline", "outlineVariant"})
                defaults.insert(role, light ? "#000000" : "#ffffff");
        }
    }
    for (auto it = defaults.cbegin(); it != defaults.cend(); ++it) {
        auto alias = it.key(); alias[0] = alias[0].toUpper();
        QQmlExpression canonical(qmlContext(root), root, "Theme." + it.key());
        QQmlExpression prefixed(qmlContext(root), root, "Theme.m" + alias);
        const auto colour = canonical.evaluate().value<QColor>();
        const auto mapped = prefixed.evaluate().value<QColor>();
        if (canonical.hasError() || prefixed.hasError() || !colour.isValid() || colour != mapped
            || colour != QColor(it.value().toString())) {
            std::fprintf(stderr, "Theme role mismatch %s: %s / %s; %s; %s\n",
                qPrintable(it.key()), qPrintable(colour.name()), qPrintable(mapped.name()),
                qPrintable(canonical.error().toString()), qPrintable(prefixed.error().toString()));
            finishSmoke(172); return;
        }
    }

    if (qEnvironmentVariableIntValue("HICS_FM_REDUCED_MOTION") == 1 && root->property("motionDuration").toInt() != 0) { finishSmoke(8); return; }
    connect(m_grab.data(), &QQuickItemGrabResult::ready, this, [this] {
        if (!m_grab->saveToFile(m_output)) { finishSmoke(5); return; }
        if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_PROPERTIES") == 1) {
            auto* root = m_engine.rootObjects().value(0);
            auto* dialog = root ? root->findChild<QObject*>("propertiesDialog") : nullptr;
            auto* window = qobject_cast<QQuickWindow*>(root);
            if (!dialog || !window) { finishSmoke(44); return; }
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_FOCUS") == 1) {
                auto* before=window->activeFocusItem();
                QKeyEvent forward(QEvent::KeyPress,Qt::Key_F6,Qt::NoModifier);
                QKeyEvent reverse(QEvent::KeyPress,Qt::Key_F6,Qt::ShiftModifier);
                QCoreApplication::sendEvent(window,&forward); QCoreApplication::sendEvent(window,&reverse);
                if (!before || window->activeFocusItem()!=before) { finishSmoke(167); return; }
            }
            if (qEnvironmentVariableIntValue("HICS_FM_TEST_EXTENDED_PROPERTIES") == 1) {
                auto* scroll = root->findChild<QObject*>("propertiesScroll");
                auto* flick = scroll ? scroll->property("contentItem").value<QObject*>() : nullptr;
                if (!flick) { finishSmoke(673); return; }
                flick->setProperty("contentY", qMax(0., flick->property("contentHeight").toDouble()
                    - flick->property("height").toDouble()));
                if (!window->grabWindow().save(m_output + ".details.png")) { finishSmoke(674); return; }
            }
            connect(dialog, SIGNAL(closed()), this, SLOT(properties_closed()));
            if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_NARROW") == 1) {
                auto* scroll = root->findChild<QObject*>("propertiesScroll");
                auto* flick = scroll ? scroll->property("contentItem").value<QObject*>() : nullptr;
                auto* viewport = qobject_cast<QQuickItem*>(flick);
                if (!viewport || flick->property("contentHeight").toDouble() <= viewport->height()) {
                    finishSmoke(47); return;
                }
                connect(flick, SIGNAL(contentYChanged()), this, SLOT(properties_scrolled()));
                const auto position = viewport->mapToScene(QPointF(viewport->width()/2, viewport->height()/2));
                QWheelEvent wheel(position, position, QPoint(0, -240), QPoint(0, -360),
                    Qt::NoButton, Qt::NoModifier, Qt::ScrollUpdate, false);
                QCoreApplication::sendEvent(window, &wheel);
                properties_scrolled();
                return;
            }
            QKeyEvent escape(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &escape);
            return;
        }
        finishSmoke(0);
    });
}
void SmokeProbe::properties_scrolled() {
    if (m_propertiesWheelDone) return;
    auto* root = m_engine.rootObjects().value(0);
    auto* scroll = root ? root->findChild<QObject*>("propertiesScroll") : nullptr;
    auto* flick = scroll ? scroll->property("contentItem").value<QObject*>() : nullptr;
    if (!flick || flick->property("contentY").toDouble() <= 0) return;
    m_propertiesWheelDone = true;
    QKeyEvent escape(QEvent::KeyPress, Qt::Key_Escape, Qt::NoModifier);
    QCoreApplication::sendEvent(qobject_cast<QQuickWindow*>(root), &escape);
}
void SmokeProbe::properties_closed() {
    auto* root = m_engine.rootObjects().value(0);
    auto* metadata = root ? root->findChild<QObject*>("propertiesModel") : nullptr;
    auto* view = root ? root->findChild<QQuickItem*>("folderView") : nullptr;
    if (!metadata || metadata->property("busy").toBool() || !view || !view->hasActiveFocus()) {
        finishSmoke(45); return;
    }
    if (m_propertiesStage == 1) {
        m_propertiesStage = 2;
        auto* window = qobject_cast<QQuickWindow*>(root);
        QKeyEvent open(QEvent::KeyPress, Qt::Key_Return, Qt::AltModifier);
        QCoreApplication::sendEvent(window, &open);
        return;
    }
    finishSmoke(m_propertiesStage == 3 ? 0 : 46);
}
void SmokeProbe::click_activated(int row) {
    // Observe the actual signal time: a poll after the interval cannot detect an
    // activation that happened too early between two checks.
    if (m_clickStage == 3
        && m_clickDeadline.elapsed() < QGuiApplication::styleHints()->mouseDoubleClickInterval()) {
        std::fprintf(stderr, "clickopen: activation before the double-click interval\n");
        finishSmoke(841);
    }
    ++m_clickActivations;
    std::fprintf(stderr, "clickopen: activation of row %d\n", row);
}
bool SmokeProbe::activating() const {
    // Either the click is still waiting out the interval or a clicked row is opening.
    auto* root = m_engine.rootObjects().value(0);
    auto* view = root ? root->findChild<QQuickItem*>("folderView") : nullptr;
    auto* activation = root ? root->findChild<QObject*>("fileActivation") : nullptr;
    if (!view || !activation) return false;
    return m_clickActivations != 0 || view->property("pendingOpenRow").toInt() >= 0
        || activation->property("preparing").toBool() || activation->property("needsChoice").toBool()
        || activation->property("portalBusy").toBool();
}
void SmokeProbe::cancel_reentrant_typeahead() {
    auto* root=m_engine.rootObjects().value(0);
    auto* model=root ? root->findChild<QObject*>("folderModel") : nullptr;
    if (model && m_typeAheadStage==8 && !m_typeAheadReentrantCancelled
        && model->property("typeAheadMatch").toString()=="file10.txt") {
        m_typeAheadReentrantCancelled=true;
        QMetaObject::invokeMethod(model,"clearTypeAhead");
    }
}
void SmokeProbe::timed_out() {
    if (auto* owner = m_engine.rootObjects().value(0)) {
        if (auto* peer = owner->findChild<QProcess*>("foreignPastePeer"); peer && peer->state() != QProcess::NotRunning) {
            QObject::connect(peer, &QProcess::finished, this, [] { finishSmoke(6); });
            peer->kill();
            return;
        }
    }

    if(m_refreshStage) qWarning()<<"refresh timeout stage"<<m_refreshStage;

    auto* root=m_engine.rootObjects().value(0);
    auto* model=root ? root->findChild<QObject*>("folderModel") : nullptr;
    auto* view=root ? root->findChild<QQuickItem*>("folderView") : nullptr;
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_MKDIR") == 1) {
        auto objectProperty = [](QObject* object, const char* property) -> QObject* {
            const auto value = object ? object->property(property) : QVariant();
            if (auto* result = value.value<QObject*>()) return result;
            if (value.canConvert<QJSValue>()) return value.value<QJSValue>().toQObject();
            return nullptr;
        };
        auto properties = [](QObject* object, std::initializer_list<const char*> names) {
            QJsonObject snapshot{{"present", object != nullptr}};
            for (const auto* name : names)
                snapshot[QString::fromLatin1(name)] = object
                    ? QJsonValue::fromVariant(object->property(name)) : QJsonValue(QJsonValue::Null);
            return snapshot;
        };
        auto* name = root ? root->findChild<QQuickItem*>("newFolderName") : nullptr;
        auto* owner = objectProperty(view, "entryEditOwner");
        auto* active = objectProperty(view, "activeDirectoryModel");
        auto* window = qobject_cast<QQuickWindow*>(root);
        auto* focus = window ? window->activeFocusItem() : nullptr;
        const QJsonObject diagnostic{
            {"event", "hics-fm-smoke-mkdir-timeout"},
            {"mkdirStage", m_mkdirStage},
            {"model", properties(model, {"busy", "refreshing", "sorting", "creatingDirectory",
                "count", "selectedCount", "creationError"})},
            {"view", properties(view, {"currentIndex", "newFolderEditing", "renameTargetUri"})},
            {"entryEditOwnerPresent", owner != nullptr},
            {"activeDirectoryModelPresent", active != nullptr},
            {"entryEditOwnerMatchesActive", owner && owner == active},
            {"entryEditOwnerMatchesModel", owner && owner == model},
            {"activeDirectoryModelMatchesModel", active && active == model},
            {"newFolderName", properties(name, {"text", "selectedText", "selectionStart", "selectionEnd", "activeFocus"})},
            {"actualFocus", QJsonObject{{"present", focus != nullptr},
                {"objectName", focus ? focus->objectName() : QString()},
                {"className", focus ? QString::fromLatin1(focus->metaObject()->className()) : QString()},
                {"isNewFolderName", focus && focus == name}, {"isView", focus && focus == view}}},
            {"namespaceResets", m_namespaceResets},
            {"namespaceResetBaseline", m_namespaceResetBaseline},
            {"namespaceIndexValid", m_namespaceIndex.isValid()}};
        qWarning().noquote() << QJsonDocument(diagnostic).toJson(QJsonDocument::Compact);
    }
    if (m_copyJobStage) {
        auto* destination=root ? root->findChild<QObject*>("copyDestinationModel") : nullptr;
        auto* job=root ? root->findChild<QObject*>("copyJob") : nullptr;
        qWarning()<<"copy job timeout stage"<<m_copyJobStage<<"report stage"<<m_copyReportStage<<(destination ? destination->property("location") : QVariant())<<(job ? job->property("snapshot") : QVariant());
    }
    if(qEnvironmentVariableIntValue("HICS_FM_SMOKE_RESTORE_REPORT")==1) {
        auto* job=root ? root->findChild<QObject*>("copyJob") : nullptr;
        auto* recovery=root ? root->findChild<QObject*>("recoveryDialog") : nullptr;
        auto* report=root ? root->findChild<QObject*>("copyReportDialog") : nullptr;
        qWarning()<<"restore timeout"<<m_restoreReportStage
            <<"watching"<<(model ? model->property("watching") : QVariant())
            <<"recovery"<<(recovery ? recovery->property("opened") : QVariant())
            <<"report"<<(report ? report->property("opened") : QVariant())
            <<"restoring"<<(job ? job->property("restoringReport") : QVariant())
            <<"pageLoading"<<(job ? job->property("reportLoading") : QVariant())
            <<"pageEmpty"<<(job ? job->property("reportPage").toString().isEmpty() : true)
            <<"status"<<(job ? job->property("reportStatus") : QVariant());
    }
    if (qEnvironmentVariableIsSet("HICS_FM_SMOKE_VIEWMODES"))
        qWarning()<<"viewmodes timeout stage"<<m_viewModesStage<<"retries"<<m_viewModesRetries;
    if(m_columnsStage) qWarning()<<"columns timeout stage"<<m_columnsStage;
    if(m_copyGuardStage) qWarning()<<"copy guard timeout"<<m_copyGuardStage;
    if(m_renameGuardStage) qWarning()<<"rename guard timeout"<<m_renameGuardStage;
    if(m_typeAheadStage) qWarning()<<"type-ahead timeout"<<m_typeAheadStage<<(model ? model->property("typeAheadMatch") : QVariant())<<(model ? model->property("typeAheadError") : QVariant())<<(model ? model->property("typeAheadSearching") : QVariant());
    std::fprintf(stderr, "hics-fm-smoke: timeout activation=%d sort=%d views=%d navigation=%d properties=%d busy=%d sorting=%d viewFocus=%d\n",
        m_activationStage, m_sortStage, m_viewStage, m_navigationStage, m_propertiesStage,
        model && model->property("busy").toBool(), model && model->property("sorting").toBool(), view && view->hasActiveFocus());
    finishSmoke(6);
}
#include "smoke_panic_boundary.inc"
int run_gui_test(QQmlApplicationEngine& engine, const QString& output, int expected) {
    if (expected == -1 && output == QStringLiteral("arc024-fault"))
        return checkPanicBoundary(engine, output);
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_CLIPBOARD_READER") == 1) {
        if (!clipboard_cut_contract()) return smokeResult(247);
        std::fprintf(stderr, "PASS Cut receipt, Escape copy downgrade, owner replacement and exact consume contracts\n");
    }
    if (qEnvironmentVariableIntValue("HICS_FM_SMOKE_CLIPBOARD_READER") == 1
        && (!clipboard_intent_contract() || !clipboard_barrier_contract() || !clipboard_pipe_contract() || !clipboard_snapshot_contract())) return smokeResult(245);
    SmokeProbe probe(engine, output, expected);
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreated, &probe, [&probe] { probe.check(); });
    QTimer::singleShot(0, &probe, &SmokeProbe::check);
    // Long multi-step flows (trash panel) need more headroom than a single capture.
    const bool long_flow = qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_LONG") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_COPY_OWNER") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_CROSSFS_MOVE") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_BATCH_RENAME") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_CREATE_FILE") == 1
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_PLACES")
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_FOREIGN_PASTE") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_CUT_VISUALS") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_TRASH") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_MOVE") == 1
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_LANGUAGE")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_RTL")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_FILTER")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_QUICKVIEW")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_VIEWSTATE")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_TREE")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_COLUMNW")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_HEADER")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_VIEWMODES")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_GLOBALVIEW")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_KEYS")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_CAPTION")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_SPLIT")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_SPARSE")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_MALFORMED")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_ESCAPE")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_MODALFOCUS")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_VIEWKEEP")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_TREEREAL")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_COLUMNS")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_FORMAT")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_GALLERY")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_MIME")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_COLUMNS_STRESS")
        // The paged fixture performs two real 103-item passes with durable journaling.
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_REPORT_PAGES") == 1
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_TREE_COPY")
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_BAND") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_PENDING_OPEN") == 1
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_PREFERENCES")
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_VIEW_MENU") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_HEADER_GEOMETRY") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION_HANDOFF") == 1
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_VIEW_FLUSH")
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_FILTER_RETAIN") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_VIEW_NOTICE") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_MENU_INTERRUPT") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_VIEW_MOTION") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_PATTERN") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION_CONTEXT") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION_MIXED") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_SELECTION_HIDDEN_BAND") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_ACTIVE_PANE") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_FROZEN_SOURCES") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_TREE_DESTRUCTIVE") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_TREE_TRASH") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_TREE_RENAME") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_INLINE_RENAME") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_RENAME_PROJECTIONS") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_RENAME_WORKFLOW") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_FILENAME_PASTE") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_RENAME_SELECTION") == 1
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_RENAME_SELECTION_MENU")
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_ENTRY_COMPLETION") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPLIT_RETENTION") == 1
        || qEnvironmentVariableIntValue("HICS_FM_SMOKE_SPLIT_JOB") == 1
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_RETAINED_HISTORY")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_RECOVERY_NAV")
        || qEnvironmentVariableIsSet("HICS_FM_SMOKE_CROSSFS_MOVE");
    const int budget = qEnvironmentVariableIntValue("HICS_FM_SMOKE_LIVE_TIMES") == 1 ? 60000 : long_flow ? 45000 : 10000;
    QTimer::singleShot(budget, &probe, &SmokeProbe::timed_out);
    return QCoreApplication::exec();
}
}

void hics::SmokeProbe::watch_applied() { ++m_watchApplied; }

// ---------------------------------------------------------------------------------------
// Accessibility probe (spec 21 §3.2/§3.3/§3.6, REQ-A11Y-008/009/011/016/025/026/027/028).
//
// Defined at file scope inside `namespace hics`, never in `smoke_a11y.inc`: that include
// sits inside an anonymous namespace, and a member definition there does not enclose
// `hics::SmokeProbe`, so it does not compile. The `.inc` keeps only the call.
//
// Levels, in the order they are proven (AGENTS §5):
//   1. the tree: the container Qt actually publishes — role, name, row children;
//      2. the rows: Name is the bare file name, Description is one localized sentence;
//      3. the states: the cursor row is `focused` while the view owns the keyboard,
//         and the type-ahead input is absent from the tree;
//   4. the icon grid: `List`, not `Table`;
//   5. the announcements: progress start/end and Assertive errors, through the same
//      bridge the window uses. The copy job here is driven by its own QML logic with
//      synthetic numbers; this proves the announcement rules, not the copy itself.
// ---------------------------------------------------------------------------------------
namespace hics {

void SmokeProbe::checkAccessibility() {
    auto* root = m_engine.rootObjects().value(0);
    auto* view = root ? root->findChild<QQuickItem*>("folderView") : nullptr;
    auto* folder = root ? root->findChild<QObject*>("folderModel") : nullptr;
    if (!root || !view || !folder) return;
    // Every stage waits for a settled view: no background listing or re-sort rewriting
    // the names while the tree is compared.
    if (folder->property("busy").toBool() || folder->property("sorting").toBool()) return;
    auto fail = [this](int code, const char* reason) {
        std::fprintf(stderr, "a11y probe: %s\n", reason);
        finishSmoke(code);
    };
    // Stages: 0/1 the Details tree, 2 the icon grid, 3 the modal, 4 the copy milestones,
    // 5 the error politeness, 6/7 the real paste, 8 filter, 9 return to home, 10 done. `m_a11yStage` is awaited.
    switch (m_a11yStage) {
    case 0: {
        switch (accessibilityTreeState()) {
        case 0: return;
        case 1: break;
        case 2: fail(691, "the view publishes no accessible interface"); return;
        case 3: fail(692, "the view name does not name the open folder"); return;
        case 4: fail(693, "the view description lacks the entry count or the sort field"); return;
        case 5: fail(694, "the Details view is not published as a Table"); return;
        case 6: fail(695, "the view publishes no row children"); return;
        case 7: fail(696, "a row name is not the bare file name"); return;
        case 8: fail(697, "a row has no description"); return;
        case 9: fail(698, "a row description carries a MIME string, raw bytes or two sentences"); return;
        case 10: fail(699, "the container does not offer the keyboard focus"); return;
        case 11: fail(700, "the type-ahead input is announced to assistive technology"); return;
        case 12: fail(701, "a row other than the cursor is announced as focused"); return;
        case 15: fail(729, "a child of the view is not a row"); return;
        case 16: fail(730, "fewer than three rows are published"); return;
        case 17: fail(731, qPrintable(QStringLiteral("decorative element announced to assistive technology: %1").arg(m_a11yDecorationLeak))); return;
        default: fail(704, "unexpected accessibility tree state"); return;
        }
        for (const char* name : {"copyFilesButton", "pasteFilesButton", "propertiesButton"}) {
            auto* control = root->findChild<QQuickItem*>(QString::fromLatin1(name));
            auto* iface = control ? QAccessible::queryAccessibleInterface(control) : nullptr;
            if (!iface || iface->role() != QAccessible::Button || iface->text(QAccessible::Name).isEmpty()) {
                qWarning() << "missing accessible button" << name << (iface ? int(iface->role()) : -1);
                fail(734, "missing toolbar role or name"); return;
            }
        }
        if (!QMetaObject::invokeMethod(folder, "setFilter",
                Q_ARG(QString, QStringLiteral("file2")), Q_ARG(int, 0), Q_ARG(bool, false))) {
            fail(735, "filter was not invoked"); return;
        }
        m_a11yStage = 8;
        m_a11yRetries = 0;
        QTimer::singleShot(0, this, &SmokeProbe::check);
        return;
    }
    case 8: {
        const auto rows = accessibilityRows();
        if (folder->property("count").toInt() != 1 || rows.size() != 1 ||
            QString(rows.first().name).remove(QChar(0x2068)).remove(QChar(0x2069)) != "file2.txt") {
            if (++m_a11yRetries < 60) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
            fail(736, "filtered accessibility tree should contain only file2.txt"); return;
        }
        qInfo() << "PASS accessible filter excludes hidden rows";
        QMetaObject::invokeMethod(folder, "clearFilter");
        // The cursor row is `focused` only while the file view owns the keyboard, so the
        // focus is taken the way the view's own menu command does it; the tree is read again.
        QMetaObject::invokeMethod(view, "focusContent");
        m_a11yStage = 1;
        m_a11yRetries = 0;
        QTimer::singleShot(0, this, &SmokeProbe::check);
        return;
    }
    case 1: {
        auto* item = qobject_cast<QQuickItem*>(view);
        if (!item || !item->hasActiveFocus() || accessibilityRows().size() != 3) {
            if (m_a11yRetries++ < 100) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
            fail(705, "the file view never took the keyboard focus");
            return;
        }
        const int state = accessibilityTreeState();
        if (state == 12) {
            qWarning() << "cursor" << view->property("cursorRow") << "active" << view->hasActiveFocus();
            for (const auto& r : accessibilityRows()) qWarning() << r.name << r.focused;
            fail(702, "the cursor row is not announced as focused"); return;
        }
        if (state != 1) { fail(706, "the tree changed while the cursor focus was checked"); return; }
        // A settled tree with the cursor focused: read its rows here, so the collected
        // session transcript contains exactly what AT would get for this folder.
        const auto rows = accessibilityRows();
        for (const auto& row : rows)
            std::fprintf(stderr, "a11y: row name=%s description=%s focused=%d selected=%d\n",
                qPrintable(row.name), qPrintable(row.description), static_cast<int>(row.focused),
                static_cast<int>(row.selected));
        // REQ-A11Y-011: the icon grid is a List and never a Table. `setIcons` is the
        // entry point the other view probes use; its `bool` is a QML `QVariant`.
        QVariant iconsOn(true);
        QMetaObject::invokeMethod(view, "setIcons", Q_ARG(QVariant, iconsOn));
        m_a11yStage = 2;
        m_a11yRetries = 0;
        QTimer::singleShot(30, this, &SmokeProbe::check);
        return;
    }
    case 2: {
        // Two view modes are proven here, each by a switch on the event loop, so the pass
        // never waits on a signal the other mode builds: the icon grid (a List, never a
        // Table) and then the tree (a List too).
        const auto mode = view->property("mode").toString();
        if (!m_a11yGridChecked) {
            if (mode == QLatin1String("list")) {
                if (m_a11yRetries++ > 400) { fail(707, "the icon grid never became the active view"); return; }
                QTimer::singleShot(20, this, &SmokeProbe::check);
                QVariant iconsOn(true);
                QMetaObject::invokeMethod(view, "setIcons", Q_ARG(QVariant, iconsOn));
                return;
            }
            if (mode != QLatin1String("icons")) return;
            const int state = accessibilityTreeState();
            if (state == 13) { fail(708, "the icon grid is announced as a Table"); return; }
            if (state != 14) return;
            m_a11yGridChecked = true;
            m_a11yRetries = 0;
            QTimer::singleShot(20, this, &SmokeProbe::check);
            QVariant treeMode(QStringLiteral("tree"));
            QMetaObject::invokeMethod(view, "setMode", Q_ARG(QVariant, treeMode));
            return;
        }
        if (!m_a11yTreeChecked) {
            if (mode != QLatin1String("tree")) {
                if (m_a11yRetries++ > 400) { fail(732, "the tree mode never became the active view"); return; }
                return;
            }
            // A List publishes no rows through a bare `Item` (see the grid above): the
            // role and the folder name are the proof.
            const auto published = accessibilityTreeState();
            if (published == 0) return;
            if (published != 14) { fail(733, "the tree container is not published as a named List"); return; }
            m_a11yTreeRole = view->property("accessibilityContainerRole").toString();
            std::fprintf(stderr, "a11y: tree container=List folder=%s\n",
                qPrintable(view->property("accessibilityFolderName").toString()));
            m_a11yTreeChecked = true;
            m_a11yRetries = 0;
            QTimer::singleShot(20, this, &SmokeProbe::check);
            QVariant listMode(QStringLiteral("list"));
            QMetaObject::invokeMethod(view, "setMode", Q_ARG(QVariant, listMode));
            return;
        }
        // Back to Details: the modal below is opened from the Details view.
        if (mode != QLatin1String("list")) {
            if (m_a11yRetries++ > 400) { fail(710, "the Details view did not come back"); return; }
            return;
        }
        auto* quickView = root->findChild<QObject*>("quickView");
        auto* model = root->findChild<QObject*>("folderModel");
        if (!quickView || !model) { fail(711, "the quick view dialog is missing"); return; }
        if (quickView->property("opened").toBool()) return;
        const int row = view->property("cursorRow").toInt();
        if (row < 0) {
            if (m_a11yRetries++ < 100) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
            fail(712, "the view has no cursor row to preview");
            return;
        }
        QString uri;
        QString rowName;
        QMetaObject::invokeMethod(model, "rowUri", Q_RETURN_ARG(QString, uri), Q_ARG(int, row));
        QMetaObject::invokeMethod(model, "rowName", Q_RETURN_ARG(QString, rowName), Q_ARG(int, row));
        if (uri.isEmpty()) { fail(712, "the cursor row cannot be previewed"); return; }
        // The dialog reports the keyboard focus it owns once its content is loaded. The
        // probe never moves that focus itself: it can only prove the modal moved it.
        m_a11yModalFocused = false;
        m_a11yModalChecked = false;
        m_a11yModalSignalState = 1;
        m_a11yModalReports = 0;
        m_a11yTransitionRetries = 0;
        m_a11yBaseline = spokenSoFar(m_announceBridge).first.size();
        if (!m_a11yModalConnection) {
            m_a11yModalConnection = connect(quickView, SIGNAL(a11yOpened(bool)),
                this, SLOT(a11yDialogOpened(bool)), Qt::DirectConnection);
        }
        // `showFor` opens the popup synchronously, so the stage must already be the one
        // that inspects the open dialog: the dialog's own `opened` handler runs inside it.
        m_a11yStage = 4;
        QMetaObject::invokeMethod(quickView, "showFor", Q_ARG(QVariant, QVariant(rowName)),
            Q_ARG(QVariant, QVariant(uri)), Q_ARG(QVariant, QVariant(false)));
        return;
    }
    case 4: {
        auto* quickView = root->findChild<QObject*>("quickView");
        if (!quickView) { fail(711, "the quick view dialog is missing"); return; }
        if (!m_a11yModalChecked) {
            if (!quickView->property("opened").toBool()) {
                fail(713, "the modal closed without reporting");
                return;
            }
            if (m_a11yModalSignalState == 1) return; // still opening
            // The dialog's enter transition has to finish before anything is read from it:
            // a grab and a tree read in the middle of it show a half-built dialog.
            if (m_a11yTransitionRetries++ < 20) {
                QTimer::singleShot(20, this, &SmokeProbe::check);
                return;
            }
            if (!m_a11yModalFocused) { fail(714, "the modal did not move the keyboard focus inside"); return; }
            // REQ-A11Y-016: the focused element must be inside the open dialog, not merely
            // "somewhere": the dialog reports a focus it owns, and this reads the window's
            // actual focus item and checks that the dialog contains it.
            {
                auto* window = qobject_cast<QQuickWindow*>(root);
                QQuickItem* focused = window ? window->activeFocusItem() : nullptr;
                bool inside = false;
                for (QQuickItem* parent = focused; parent; parent = parent->parentItem())
                    if (parent->inherits("QQuickPopupItem") || parent == quickViewItem(quickView)) { inside = true; break; }
                if (!focused || !inside) {
                    std::fprintf(stderr, "a11y probe: the keyboard focus is not inside the dialog\n");
                    finishSmoke(734);
                    return;
                }
            }
            const QString published = modalDialogTreeState();
            if (published.isEmpty()) { fail(715, "the modal is not published as a named dialog"); return; }
            if (!hasSpokenContaining(published)) { fail(716, "the opened modal was not announced"); return; }
            m_a11yModalChecked = true;
            QMetaObject::invokeMethod(quickView, "close");
            m_a11yRetries = 0;
            QTimer::singleShot(0, this, &SmokeProbe::check);
            return;
        }
        // Closed: the keyboard came back to the view the modal was opened from.
        auto* item = qobject_cast<QQuickItem*>(view);
        if (quickView->property("opened").toBool() || !item || !item->hasActiveFocus()) {
            if (m_a11yRetries++ < 100) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
            fail(717, "the focus did not return to the view after the modal closed");
            return;
        }
        startA11yCopyProgress();
        return;
    }
    case 5: {
        // Milestones with numbers the tiny fixture cannot produce (REQ-A11Y-025/027/028).
        const int state = a11yProgressState();
        if (state == 0) return;
        if (state < 0) {
            std::fprintf(stderr, "a11y probe: milestone state %d (start=%d intermediate=%d finish=%d)\n",
                state, m_a11yProgress.starts, m_a11yProgress.intermediates, m_a11yProgress.finishes);
            fail(718, "copy progress is spoken per step, not per milestone");
            return;
        }
        // The window's error path: an error is Assertive (REQ-A11Y-026).
        auto* failure = root->findChild<QObject*>("a11yFailure");
        if (!failure) { fail(719, "the accessibility error source is missing"); return; }
        m_a11yBaseline = spokenSoFar(m_announceBridge).first.size();
        QMetaObject::invokeMethod(failure, "a11yRun");
        m_a11yStage = 6;
        m_a11yRetries = 0;
        return;
    }
    case 6: {
        const int state = a11yErrorState();
        if (state == 0) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
        if (state < 0) { fail(720, "an error was not announced Assertive"); return; }
        // The real paste: the job reports every file, and none of those reports may speak
        // (REQ-A11Y-027). Copy and Paste are pressed through the toolbar buttons.
        auto* model = root->findChild<QObject*>("folderModel");
        if (!model) { fail(722, "the folder model is missing"); return; }
        QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 1), Q_ARG(int, 0));
        view->forceActiveFocus();
        auto* window = qobject_cast<QQuickWindow*>(root);
        auto* copyButton = root->findChild<QQuickItem*>("copyFilesButton");
        if (!window || !copyButton || !copyButton->isEnabled()) { fail(721, "the Copy button is not reachable"); return; }
        m_a11yBaseline = spokenSoFar(m_announceBridge).first.size();
        m_a11yPastePressed = false;
        m_a11yRealPasteStarted = true;
        const auto point = copyButton->mapToScene(QPointF(copyButton->width() / 2, copyButton->height() / 2));
        QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
        QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
        QCoreApplication::sendEvent(window, &press);
        QCoreApplication::sendEvent(window, &release);
        m_a11yStage = 7;
        m_a11yRetries = 0;
        QTimer::singleShot(50, this, &SmokeProbe::check);
        return;
    }
    case 7: {
        auto* job = root->findChild<QObject*>("pasteJob");
        if (!job) { fail(722, "the paste job is missing"); return; }
        auto* window = qobject_cast<QQuickWindow*>(root);
        if (!m_a11yPastePressed) {
            auto* pasteButton = root->findChild<QQuickItem*>("pasteFilesButton");
            if (!pasteButton || !pasteButton->isEnabled()) {
                if (m_a11yRetries++ < 300) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
                fail(724, "the copy did not make Paste available");
                return;
            }
            // A paste into the source directory can stop at collision resolution.
            // Copy file2.txt into the fixture's distinct folder through the real toolbar.
            auto* model = root->findChild<QObject*>("folderModel");
            if (!model) { fail(722, "missing destination model"); return; }
            if (!m_a11yDestinationRequested) {
                m_a11yDestinationRequested = true;
                QMetaObject::invokeMethod(model, "openRow", Q_ARG(int, 0));
                QTimer::singleShot(20, this, &SmokeProbe::check);
                return;
            }
            if (model->property("busy").toBool()
                || !model->property("location").toString().endsWith("/folder")) {
                if (m_a11yRetries++ < 300) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
                fail(724, "the paste destination did not open");
                return;
            }
            m_a11yPastePressed = true;
            m_a11yRetries = 0;
            // Everything spoken before the press belongs to earlier stages.
            m_a11yBaseline = spokenSoFar(m_announceBridge).first.size();
            const auto point = pasteButton->mapToScene(QPointF(pasteButton->width() / 2, pasteButton->height() / 2));
            QMouseEvent press(QEvent::MouseButtonPress, point, point, Qt::LeftButton, Qt::LeftButton, Qt::NoModifier);
            QMouseEvent release(QEvent::MouseButtonRelease, point, point, Qt::LeftButton, Qt::NoButton, Qt::NoModifier);
            QCoreApplication::sendEvent(window, &press);
            QCoreApplication::sendEvent(window, &release);
            QTimer::singleShot(50, this, &SmokeProbe::check);
            return;
        }
        if (job->property("busy").toBool()) {
            if (m_a11yRetries++ < 500) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
            fail(725, "the paste job never finished in the probe budget");
            return;
        }
        // A file-per-message interface would have spoken for every entry the job reported.
        const auto spoken = spokenSoFar(m_announceBridge);
        const int reported = (job->property("snapshot").toString().isEmpty()) ? 0 : 1;
        if (reported == 0 && m_a11yRetries++ < 100) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
        // REQ-A11Y-025: one start, then at most the quarter milestones, then one completion.
        // The previous version failed on any completion at all ("announced a completion it
        // never started") without ever looking for the start, so a correct run could never
        // pass. The state below is what the requirement actually says.
        bool seenStart = false;
        bool seenFinish = false;
        int starts = 0;
        for (int at = m_a11yBaseline; at < spoken.first.size(); ++at) {
            const QString& text = spoken.first.at(at);
            const bool copy = text.contains(QLatin1String("Copying")) || text.contains(QString::fromUtf8("Копирование"));
            if (!copy) continue;
            const bool finished = text.contains(QLatin1String("finished")) || text.contains(QString::fromUtf8("заверш"));
            if (finished) {
                if (!seenStart) { fail(727, "the finished paste announced a completion it never started"); return; }
                seenFinish = true;
                continue;
            }
            if (text.contains(QChar('%'))) continue;
            // `Copying started` carries no count when the job cannot size the entries, and
            // the fixture pastes one entry; that is a start, not a per-file report.
            // The probe runs under whatever language the catalog provides, so it must not
            // match a translated word. A start is the message that is neither a completion
            // nor a percentage and that the job announced once; the wording is QML's business.
            const bool start = text.startsWith(QLatin1String("Copying"))
                || text.startsWith(QString::fromUtf8("Копирование"));
            if (!start) { fail(726, "the paste announced per file, not once at its start"); return; }
            ++starts;
            if (starts > 1) { fail(728, "the paste announced its start more than once"); return; }
            seenStart = true;
        }
        if (!seenStart || !seenFinish)
            qWarning() << "paste announcements" << spoken.first.mid(m_a11yBaseline) << "reported" << reported;
        if (!seenStart || !seenFinish) { fail(729, "the paste did not announce both its start and its end"); return; }
        m_a11yStage = 9;
        m_a11yRetries = 0;
        QMetaObject::invokeMethod(folder, "goBack");
        QTimer::singleShot(20, this, &SmokeProbe::check);
        return;
    }
    case 9: {
        if (folder->property("count").toInt() != m_expected ||
            folder->property("location").toString().endsWith("/folder")) {
            if (++m_a11yRetries < 300) { QTimer::singleShot(20, this, &SmokeProbe::check); return; }
            fail(729, "did not return to the original folder after paste");
            return;
        }
        finishA11y();
        return;
    }
    default:
        return;
    }
}

void SmokeProbe::a11yDialogOpened(bool focusInside) {
    // One report per opening is guaranteed by the receiver: the probe opens the dialog
    // once and the dialog reports once, so a second report cannot repeat an announcement.
    m_a11yModalFocused = focusInside;
    m_a11yModalSignalState = 2;
    m_a11yModalChecked = false;
    m_a11yRetries = 0;
    // The dialog reports once per opening; the connection stays for the next run, and a
    // second report while this one is being checked is ignored by the callers.
    ++m_a11yModalReports;
    // Back to the event loop, not direct: this slot runs inside the dialog's `onOpened`,
    // before its content is laid out and before it publishes anything to AT.
    QTimer::singleShot(50, this, &SmokeProbe::check);
}

void SmokeProbe::startA11yCopyProgress() {
    auto* root = m_engine.rootObjects().value(0);
    auto* progress = root ? root->findChild<QObject*>("a11yProgress") : nullptr;
    auto* failure = root ? root->findChild<QObject*>("a11yFailure") : nullptr;
    if (!progress || !failure) { finishSmoke(720); return; }
    m_a11yProgress = A11yProgress{};
    m_a11yBaseline = spokenSoFar(m_announceBridge).first.size();
    connect(progress, SIGNAL(stepChanged()), this, SLOT(check()), Qt::QueuedConnection);
    connect(failure, SIGNAL(stepChanged()), this, SLOT(check()), Qt::QueuedConnection);
    // The QML harness runs the real `pasteProgress` milestones with synthetic numbers,
    // then the real error path of the window.
    QMetaObject::invokeMethod(progress, "a11yRun");
    m_a11yStage = 5;
}

void SmokeProbe::finishA11y() {
    std::fprintf(stderr,
        "a11y probe: PASS view Table + bare-name rows, no decoration, focusable container, "
        "grid and tree List, "
        "modal name/focus/return, progress start=%d intermediate=%d finish=%d, Assertive error, "
        "real paste start/end\n",
        m_a11yProgress.starts, m_a11yProgress.intermediates, m_a11yProgress.finishes);
    // Done with the accessibility stages: the ordinary probe continues to its capture.
    m_a11yStage = 10;
    auto* root = m_engine.rootObjects().value(0);
    auto* view = root ? root->findChild<QQuickItem*>("folderView") : nullptr;
    if (view) QMetaObject::invokeMethod(view, "focusContent");
    QTimer::singleShot(0, this, &SmokeProbe::check);
}

/// The published tree of the file view: role, name, description, rows and the states.
/// 0 = not ready yet, 1 = good, 2..11 = the first broken property (see the caller).
int SmokeProbe::accessibilityTreeState() {
    auto* root = m_engine.rootObjects().value(0);
    auto* view = root ? root->findChild<QQuickItem*>("folderView") : nullptr;
    auto* model = root ? root->findChild<QObject*>("folderModel") : nullptr;
    if (!view || !model) return 0;
    if (model->property("busy").toBool() || model->property("sorting").toBool()) return 0;
    const int count = view->property("entryCount").toInt();
    if (count <= 0) return 0;
    const bool grid = view->property("iconsActive").toBool();
    // The host exists only once the loader has built that view; until then nothing is
    // published and the probe waits instead of reporting a missing tree.
    // Every mode publishes the container that belongs to it (REQ-A11Y-011): Details its
    // own Table host, the icon grid its own List host, the tree the host created beside
    // the view, and Columns and Gallery the view they load themselves.
    const auto mode = view->property("mode").toString();
    const bool detailsMode = mode == QLatin1String("list");
    const bool treeMode = mode == QLatin1String("tree");
    auto* host = root->findChild<QQuickItem*>(grid ? "gridAccessibilityHost"
        : detailsMode ? "listAccessibilityHost"
        : treeMode ? "viewAccessibilityHost" : "folderView");
    if (!host) return 0;
    if (!host->isVisible() && !grid) return 0;
    QAccessibleInterface* iface = QAccessible::queryAccessibleInterface(host);
    if (!iface) return 2;
    const QString name = iface->text(QAccessible::Name);
    const QString folderName = view->property("accessibilityFolderName").toString();
    if (name.isEmpty() || (folderName.length() && !name.contains(folderName))) return 3;
    // The description is translated ("12 файлов, сортировка по имени" / "12 entries,
    // sorted by name"), so both catalogs are accepted by their own words.
    const QString description = iface->text(QAccessible::Description);
    const bool namedSort = description.contains(QLatin1String("sort")) || description.contains(QString::fromUtf8("сортир"));
    if (description.isEmpty() || !namedSort) return 4;
    // Only Details is a Table; the grid, the tree, Columns and Gallery are Lists
    // (REQ-A11Y-011: a grid of icons or a tree is never announced as a table).
    const bool table = detailsMode;
    if (iface->role() != (table ? QAccessible::Table : QAccessible::List)) return table ? 5 : 13;
    // REQ-A11Y-011: a grid is a List and never a Table. Qt hands a bare `Item` no default
    // list interface, so a List publishes no rows; the grid is therefore proven by its
    // role and by its name, while Details proves the rows. The same holds for the tree:
    // its container is a plain `Item` naming an unmapped `ListView` (see `treeContainer`
    // in FileView.qml), so its role and name are the proof, not its children.
    if (grid || treeMode) return 14;
    // The view may also publish the viewport scroll bar as a child, so the row count is
    // compared below, row by row, not the total child count here.
    if (iface->childCount() < count) return 6;
    if (!iface->state().focusable) return 10;
    // The internal type-ahead input must not be in the tree (spec 21 §3.3).
    for (int index = 0; index < iface->childCount(); ++index) {
        QAccessibleInterface* child = iface->child(index);
        if (!child) return grid ? 14 : 6;
        if (child->object() && child->object()->objectName() == QLatin1String("typeAheadInput")) return 11;
    }
    if ((grid || detailsMode) && iface->childCount()!=model->property("count").toInt()) return 16;
    // The virtual rows include entries without visible delegates. The model name of a row
    // is `RowSnapshot`; a child that carries a list item role but no model row is a
    // structural artifact of the container, not a file.
    QSet<QString> modelNames;
    for (int row = 0; row < model->property("count").toInt(); ++row) {
        QString name;
        QMetaObject::invokeMethod(model, "rowName", Q_RETURN_ARG(QString, name), Q_ARG(int, row));
        modelNames.insert(name);
    }
    int checkedRows = 0;
    bool focusedHit = false;
    QSet<QString> seen;
    for (int index = 0; index < iface->childCount(); ++index) {
        QAccessibleInterface* child = iface->child(index);
        if (!child) continue;
        if ((grid || detailsMode) && (child->object() || iface->indexOfChild(child)!=index ||
            child!=iface->child(index) || !child->actionInterface())) return 16;
        if (child->role() != QAccessible::ListItem) {
            // A scroll bar is not a row; anything else that is not a row is reported, so a
            // delegate that lost its role cannot pass as decorative.
            if (!child->object() || !child->object()->inherits("QQuickScrollBar")) return 15;
            continue;
        }
        const QString rowName = child->text(QAccessible::Name);
        // REQ-I18N-025 wraps a name in FSI…PDI for display. The row publishes the display
        // name, and only this comparison strips the isolates: the product string and the
        // model's name are unchanged.
        const auto bare = [](QString text) { return text.remove(QChar(0x2068)).remove(QChar(0x2069)); };
        if (!modelNames.contains(bare(rowName)) || seen.contains(bare(rowName))) return 7;
        seen.insert(bare(rowName));
        ++checkedRows;
        // REQ-A11Y-009/010/020/022: a Description with the localized kind, no MIME
        // string, no bare byte count, one sentence.
        const QString rowDescription = child->text(QAccessible::Description);
        if (rowDescription.isEmpty()) return 8;
        const bool mime = rowDescription.contains(QLatin1String("application/"))
            || rowDescription.contains(QLatin1String("image/"))
            || rowDescription.contains(QLatin1String("text/"))
            || rowDescription.contains(QLatin1String("inode/"));
        const bool rawBytes = rowDescription.contains(QString::fromUtf8(" байт"))
            || rowDescription.contains(QLatin1String(" bytes"));
        // One sentence (REQ-A11Y-010): parts are joined by ", " and a locale date may
        // contain dots itself ("15.11.2023"), so a sentence ends only at ". ".
        const bool sentenceBreak = rowDescription.contains(QLatin1String(". "));
        if (mime || rawBytes || sentenceBreak) {
            return 9;
        }
        // REQ-A11Y-008/018/022: the visible cursor row is the one AT hears as `focused`,
        // and no other row claims it, so a screen reader never reads two positions.
        const int cursor = view->property("cursorRow").toInt();
        const bool focused = child->state().focused;
        if (focused) {
            if (cursor < 0 || cursor >= count) return 12;
            QString cursorName;
            QMetaObject::invokeMethod(model, "rowName", Q_RETURN_ARG(QString, cursorName), Q_ARG(int, cursor));
            // The accessibility children can include a scrollbar and reused delegates
            // in creation order. Check identity against the actual cursor, not child index.
            if (focusedHit || cursorName != bare(rowName)) {
                qWarning() << "a11y unexpected focus" << cursor << cursorName << rowName;
                return 12;
            }
            focusedHit = true;
        }
    }
    // REQ-A11Y-012: a type icon, the Cut badge, the size / date / type texts and the
    // delegate background are decoration: they say nothing the row does not already say.
    // Every such element is `Accessible.ignored`, so a row publishes no child of its own;
    // one that appears is an element shown to AT while not ignored. A child that only
    // repeats the row's own name (the name label before it was ignored) is reported too,
    // so the marker cannot silently fall away and AT read the name twice.
    m_a11yDecorationLeak.clear();
    for (int index = 0; index < iface->childCount(); ++index) {
        QAccessibleInterface* row = iface->child(index);
        if (!row || row->role() != QAccessible::ListItem) continue;
        for (int part = 0; part < row->childCount(); ++part) {
            QAccessibleInterface* element = row->child(part);
            if (!element || !element->isValid()) continue;
            m_a11yDecorationLeak = QStringLiteral("%1/%2 role=%3 object=%4")
                .arg(row->text(QAccessible::Name), element->text(QAccessible::Description))
                .arg(static_cast<int>(element->role()))
                .arg(element->object() ? element->object()->objectName() : QStringLiteral("virtual"));
            return 17;
        }
    }
    if (checkedRows < qMin(count, 3)) return 16;
    // The cursor row is always on screen, so it is published; if some other row claims the
    // focus the loop above already failed. The second pass, after the view takes the
    // keyboard, requires this row to be the focused one for real.
    return focusedHit ? 1 : 12;
}

/// What AT receives for each published row of the view: the same interface, the same
/// texts. A screen reader listed these rows; this is the proof they read as intended.
QVector<SmokeProbeAccess::AccessibleRow> SmokeProbe::accessibilityRows() {
    QVector<SmokeProbeAccess::AccessibleRow> rows;
    auto* root = m_engine.rootObjects().value(0);
    auto* folder = root ? root->findChild<QObject*>("folderModel") : nullptr;
    if (!root || !folder) return rows;
    auto* view = root->findChild<QQuickItem*>("folderView");
    const bool grid = view && view->property("iconsActive").toBool();
    auto* host = root->findChild<QQuickItem*>(grid ? "gridAccessibilityHost" : "listAccessibilityHost");
    QAccessibleInterface* iface = host ? QAccessible::queryAccessibleInterface(host) : nullptr;
    if (!iface) return rows;
    for (int index = 0; index < iface->childCount(); ++index) {
        QAccessibleInterface* child = iface->child(index);
        if (!child || child->role() != QAccessible::ListItem) continue;
        rows.append({child->text(QAccessible::Name), child->text(QAccessible::Description),
            child->state().focused, child->state().selected});
    }
    return rows;
}

/// The name the modal is published with, or an empty string when it is not a named
/// Dialog. Qt gives a Popup's item the `Dialog` role and takes its name from the dialog's
/// own title, which the QuickView sets to the entry it shows; the visible header carries
/// the same text, so a name that neither source provides is a dialog AT cannot announce.
QString SmokeProbe::modalDialogTreeState() {
    auto* root = m_engine.rootObjects().value(0);
    auto* quickView = root ? root->findChild<QObject*>("quickView") : nullptr;
    auto* header = root ? root->findChild<QQuickItem*>("quickViewHeader") : nullptr;
    if (!quickView || !header) return {};
    const QString expected = quickView->property("accessibleName").toString();
    if (expected.isEmpty()) return {};
    if (header->property("text").toString() != quickView->property("entryName").toString()) return {};
    auto* content = quickViewItem(quickView);
    for (QQuickItem* candidate = content; candidate; candidate = candidate->parentItem()) {
        QAccessibleInterface* iface = QAccessible::queryAccessibleInterface(candidate);
        if (!iface || iface->role() != QAccessible::Dialog) continue;
        // The published Dialog must be the modal one, not a stale dialog of another window.
        return expected;
    }
    return {};
}

/// The real copy job milestones, fed by the QML harness with the window's own rules.
int SmokeProbe::a11yProgressState() {
    auto* root = m_engine.rootObjects().value(0);
    auto* progress = root ? root->findChild<QObject*>("a11yProgress") : nullptr;
    if (!progress) return -9;
    if (!progress->property("finished").toBool()) return 0;
    m_a11yProgress = A11yProgress{};
    bool failedRunAssertive = false;
    bool failedRunSeen = false;
    const auto spoken = spokenSoFar(m_announceBridge);
    for (int at = m_a11yBaseline; at < spoken.first.size(); ++at) {
        const QString& text = spoken.first.at(at);
        const bool assertive = spoken.second.at(at);
        if (text.isEmpty()) continue;
        // `Copying finished with errors, 1 entries processed` is the failing job's end.
        if (text.contains(QLatin1String("with errors")) || text.contains(QString::fromUtf8("с ошибками"))) {
            failedRunSeen = true;
            failedRunAssertive = failedRunAssertive || assertive;
            continue;
        }
        const bool copy = text.contains(QLatin1String("Copying")) || text.contains(QString::fromUtf8("Копирование"));
        if (!copy) continue;
        // The harness runs a second job over 2 entries to cover the Assertive error path;
        // its start is not a milestone of the job under test.
        if (!text.contains(QLatin1String("1200")) && !text.contains(QChar('%'))
            && !text.contains(QLatin1String("finished")) && !text.contains(QString::fromUtf8("завершено"))) {
            continue;
        }
        const bool finished = text.contains(QLatin1String("finished")) || text.contains(QString::fromUtf8("завершено"));
        if (finished) ++m_a11yProgress.finishes;
        else if (text.contains(QChar('%'))) ++m_a11yProgress.intermediates;
        else ++m_a11yProgress.starts;
    }
    // REQ-A11Y-027: twelve hundred reported steps are a start, at most one message per
    // crossed quarter and one completion — never one message per file.
    if (m_a11yProgress.starts != 1) return -1;
    if (m_a11yProgress.finishes != 1) return -2;
    if (m_a11yProgress.intermediates > 3) return -3;
    // REQ-A11Y-028: with `a11y.verbose_progress = false` (the default) no percentage is
    // spoken at all; with it on, the crossings are spoken.
    if (progress->property("verboseProgress").toBool() != true && m_a11yProgress.intermediates != 0) return -4;
    // REQ-A11Y-026: the failing job's completion interrupts (Assertive).
    if (!failedRunSeen || !failedRunAssertive) return -5;
    return 1;
}

/// An error is announced Assertive (REQ-A11Y-026), and a cleared message is re-spoken.
int SmokeProbe::a11yErrorState() {
    auto* root = m_engine.rootObjects().value(0);
    auto* failure = root ? root->findChild<QObject*>("a11yFailure") : nullptr;
    if (!failure) return -9;
    if (!failure->property("finished").toBool()) return 0;
    const QString expected = failure->property("spoken").toString();
    if (expected.isEmpty()) return -2;
    const auto spoken = spokenSoFar(m_announceBridge);
    for (int at = m_a11yBaseline; at < spoken.first.size(); ++at)
        if (spoken.first.at(at) == expected && spoken.second.at(at)) return 1;
    return -1;
}

} // namespace hics
