#ifdef HICS_LAB_GSETTINGS
#include <gio/gio.h>
#endif
#include "systemmotion.h"
#include <QGuiApplication>
#include <QStyleHints>
#include <QVariant>
#if QT_VERSION >= QT_VERSION_CHECK(6, 12, 0)
#include <QAccessibilityHints>
#endif

namespace {
class MotionSource final : public QObject {
public:
    explicit MotionSource(QObject *window) : QObject(window) {
#if QT_VERSION >= QT_VERSION_CHECK(6, 12, 0)
        if (const auto *hints = QGuiApplication::styleHints()->accessibility()) {
            qtReduced = hints->motionPreference() == Qt::MotionPreference::ReducedMotion;
            connect(hints, &QAccessibilityHints::motionPreferenceChanged, this, [this](auto preference) {
                qtReduced = preference == Qt::MotionPreference::ReducedMotion;
                publish();
            });
        }
#endif
#ifdef HICS_LAB_GSETTINGS
        if (auto *source = g_settings_schema_source_get_default()) {
            if (auto *schema = g_settings_schema_source_lookup(source, "org.gnome.desktop.interface", true)) {
                if (g_settings_schema_has_key(schema, "enable-animations"))
                    settings = g_settings_new_full(schema, nullptr, nullptr);
                g_settings_schema_unref(schema);
            }
        }
        if (settings) {
            g_signal_connect(settings, "changed::enable-animations", G_CALLBACK(changed), this);
            animationsDisabled = !g_settings_get_boolean(settings, "enable-animations");
        }
#endif
        publish();
    }
    ~MotionSource() override {
#ifdef HICS_LAB_GSETTINGS
        if (settings) {
            g_signal_handlers_disconnect_by_data(settings, this);
            g_object_unref(settings);
        }
#endif
    }
private:
    void publish() { parent()->setProperty("systemReduced", qtReduced || animationsDisabled); }
    bool qtReduced = false;
    bool animationsDisabled = false;
#ifdef HICS_LAB_GSETTINGS
    GSettings *settings = nullptr;
    static void changed(GSettings *settings, const gchar *key, gpointer data) {
        auto *source = static_cast<MotionSource *>(data);
        source->animationsDisabled = !g_settings_get_boolean(settings, key);
        source->publish();
    }
#endif
};
}

void followSystemMotion(QObject *window) {
    new MotionSource(window);
}
