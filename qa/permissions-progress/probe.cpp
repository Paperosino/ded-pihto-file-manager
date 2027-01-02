#include "../cancel-routes/progress_frame.h"
#include <QGuiApplication>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTest>
#include <QTimer>
#include <atomic>
#include <cstring>
#include <dlfcn.h>
#include <sys/stat.h>
#include <sys/xattr.h>

// Hold only the reply from a successful write to the selected inode.
static std::atomic<int> gate{0};
static int stage = 0;

static void require(bool ok, const char *what) {
    if (!ok) {
        fprintf(stderr, "FAIL stage=%d gate=%d %s\n", stage, gate.load(), what);
        std::_Exit(91);
    }
}

static int hold(int fd, int result, int kind) {
    const int saved = errno;
    struct stat target{}, actual{};
    int armed = -kind;
    if (!result && gate == armed && !stat("fixture", &target) && !fstat(fd, &actual)
        && actual.st_dev == target.st_dev && actual.st_ino == target.st_ino
        && gate.compare_exchange_strong(armed, kind)) {
        gate.wait(kind);
    }
    errno = saved;
    return result;
}

extern "C" int fchmod(int fd, mode_t mode) noexcept {
    static auto real = reinterpret_cast<decltype(&fchmod)>(dlsym(RTLD_NEXT, "fchmod"));
    return hold(fd, real(fd, mode), 1);
}

extern "C" int fsetxattr(int fd, const char *name, const void *value, size_t size, int flags) noexcept {
    static auto real = reinterpret_cast<decltype(&fsetxattr)>(dlsym(RTLD_NEXT, "fsetxattr"));
    const int result = real(fd, name, value, size, flags);
    if (result == 0 && gate == -2 && std::strcmp(name, "system.posix_acl_access") == 0)
        return hold(fd, result, 2);
    return result;
}

static QQuickItem *visibleItem(QQuickItem *parent, const QString &name) {
    if (!parent->isVisible()) return nullptr;
    if (parent->objectName() == name) return parent;
    for (auto child : parent->childItems())
        if (auto match = visibleItem(child, name)) return match;
    return nullptr;
}

static void start() {
    auto timer = new QTimer(qApp);
    QTimer::singleShot(20000, qApp, [] { require(false, "timeout"); });
    QObject::connect(timer, &QTimer::timeout, timer, [timer] {
        static ProgressFrame frame;
        const bool acl = qEnvironmentVariableIsSet("ACL_PROBE");
        const bool escape = qEnvironmentVariableIsSet("ESCAPE_PROBE");
        const int kind = acl ? 2 : 1;
        for (auto window : QGuiApplication::allWindows()) {
            auto w = qobject_cast<QQuickWindow *>(window);
            if (!w || !w->isExposed()) continue;
            auto model = w->findChild<QObject *>("folderModel");
            auto view = w->findChild<QQuickItem *>("folderView");
            if (!view || !model) continue;
            auto item = [w](const char *name) { return visibleItem(w->contentItem(), name); };
            auto press = [w](QQuickItem *button) {
                require(button && button->isEnabled(), "control unavailable");
                button->forceActiveFocus();
                QTest::keyClick(w, Qt::Key_Space);
            };
            auto dialog = w->findChild<QObject *>("propertiesDialog");
            auto meta = w->findChild<QObject *>("propertiesModel");
            if (stage >= 2 && (!dialog || !dialog->property("opened").toBool() || !meta
                               || meta->property("busy").toBool())) return;
            auto progress = item("permissionsSaveProgress");
            auto cancel = item(acl && !(escape && stage >= 6) ? "aclCancelButton" : "cancelPermissionsSave");
            auto saving = [&] { return meta->property(acl ? "aclSaving" : "saving").toBool(); };
            auto stopping = [&] { return meta->property("stoppingSave").toBool(); };
            auto mode = [&] { return meta->property("mode").toUInt() & 0777U; };
            switch (stage) {
            case 0:
                if (model->property("busy").toBool() || model->property("totalCount").toInt() != 1) return;
                view->forceActiveFocus();
                require(QMetaObject::invokeMethod(model, "selectRow", Q_ARG(int, 0), Q_ARG(int, 0)), "select");
                break;
            case 1:
                QTest::keyClick(w, Qt::Key_Return, Qt::AltModifier);
                break;
            case 2:
                require(!progress && !saving() && !stopping() && mode() == 0600, "initial state");
                press(item("propertiesTab1"));
                if (acl) press(item("editAclButton"));
                break;
            case 3:
                if (acl) {
                    auto editor = w->findChild<QObject *>("aclEditor");
                    if (!editor || !editor->property("opened").toBool()) return;
                    press(item("aclBit0-1"));
                }
                break;
            case 4:
                gate = -kind;
                frame.start(w, item, "permissionsSaveStatus", acl ? "aclCancelButton" : "cancelPermissionsSave",
                            QStringLiteral("Applying permissions…"));
                press(item(acl ? "aclApplyButton" : "permissionBit6"));
                require(saving() && !item("permissionsSaveProgress"), "initial save");
                break;
            case 5: {
                if (!frame.heldPastDeadline()) return;
                if (gate != kind || !progress || !cancel) return;
                struct stat st{};
                require(!stat("fixture", &st) && (st.st_mode & 0777) == 0700, "write before cancel");
                require(saving() && !stopping() && cancel->isEnabled(), "pending save");
                auto point = cancel->mapToScene(cancel->boundingRect().center()).toPoint();
                require(w->contentItem()->boundingRect().contains(point), "cancel outside window");
                require(w->grabWindow().save("../pending.png"), "capture");
                if (escape)
                    QTest::keyClick(w, Qt::Key_Escape);
                else
                    QTest::mouseClick(w, Qt::LeftButton, Qt::NoModifier, point);
                break;
            }
            case 6:
                if (escape) {
                    auto editor = w->findChild<QObject *>("aclEditor");
                    if (!editor || editor->property("visible").toBool() || !progress || !cancel) return;
                }
                require(progress && cancel && !cancel->isEnabled() && saving() && stopping(), "cancel pending");
                require(w->grabWindow().save("../stopping.png"), "capture");
                gate = 0;
                gate.notify_all();
                break;
            case 7:
                if (saving() || progress || mode() != 0700) return;
                require(!stopping() && meta->property(acl ? "aclError" : "modeError").toString().isEmpty(),
                        "final result");
                timer->stop();
                frame.report("permissions", escape ? "acl-escape" : acl ? "acl" : "mode");
                fprintf(stderr, "PASS permissions late cancel %s\n", escape ? "acl-escape" : acl ? "acl" : "mode");
                qApp->quit();
                return;
            }
            fprintf(stderr, "completed stage %d\n", stage++);
            return;
        }
    });
    timer->start(60);
}
Q_COREAPP_STARTUP_FUNCTION(start)
