// The compositor owns placement, stacking and focus restoration. Never synthesize
// input or request activation of a window belonging to another process.
#include <QGuiApplication>
#include <QWindow>
#include <QtWaylandClient/QWaylandClientExtension>
#include <QtWaylandClient/private/qwaylandwindow_p.h>
#include "foreign.h"
extern "C" {
#include "foreign.inc"
}

namespace hics {
class PortalParent final : public QWaylandClientExtension {
public:
    explicit PortalParent(QObject* owner) : QWaylandClientExtension(1, owner) {
        initialize();
    }

    ~PortalParent() override {
        reset();
        if (importer) zxdg_importer_v2_destroy(importer);
    }

    const wl_interface* extensionInterface() const override {
        return &zxdg_importer_v2_interface;
    }
    void bind(wl_registry* registry, int id, int) override {
        if (!importer)
            importer = static_cast<zxdg_importer_v2*>(
                wl_registry_bind(registry, id, extensionInterface(), 1));
    }

    void reset() {
        if (link) zxdg_imported_v2_destroy(link);
        link = nullptr;
        revoked = {};
    }

    void attach(QWindow* window, const QString& handle, std::function<void()> cancel) {
        reset();
        if (!window || !importer || !isActive() || handle.isEmpty()) return;
        auto* native = dynamic_cast<QtWaylandClient::QWaylandWindow*>(window->handle());
        if (!native || !native->wlSurface()) return;
        link = zxdg_importer_v2_import_toplevel(importer, handle.toUtf8().constData());
        if (!link) return;
        revoked = std::move(cancel);
        static const zxdg_imported_v2_listener listener{
            [](void* data, zxdg_imported_v2* object) {
                auto* self = static_cast<PortalParent*>(data);
                if (self->link != object) return;
                const auto notify = self->revoked;
                self->reset();
                if (notify) notify();
            }
        };
        zxdg_imported_v2_add_listener(link, &listener, this);
        zxdg_imported_v2_set_parent_of(link, native->wlSurface());
    }

private:
    zxdg_importer_v2* importer = nullptr;
    zxdg_imported_v2* link = nullptr;
    std::function<void()> revoked;
};

void PortalProvider::attach(QObject* host, const QString& token) {
    if (!m_parent || m_handle.isEmpty() || token != m_request.value("token").toString()) return;
    const auto parent = m_request.value("parentWindow").toString();
    if (!parent.startsWith("wayland:")) return;
    m_parent->attach(qobject_cast<QWindow*>(host), parent.mid(8), [this, token] {
        finish(token, {}, true, 0, {});
    });
}
} // namespace hics
