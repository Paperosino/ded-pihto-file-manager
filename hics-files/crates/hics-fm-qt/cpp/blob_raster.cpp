#include "blob_raster.h"

#include <QCoreApplication>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QTimer>
#include <cstdio>
#include <cstdlib>

namespace hics {

bool blob_shader_available(const QQuickWindow* window) {
    if (!window || !window->rendererInterface())
        return false;
    if (qEnvironmentVariableIsSet("HICS_FM_BLOB_NO_SHADER"))
        return false;
    const auto api = window->rendererInterface()->graphicsApi();
    // The RHI backends (OpenGL/Vulkan/Metal/D3D) can run the baked QSB shader; the
    // software adaptation paints only built-in materials, so it must take the
    // rectangle fallback instead of drawing nothing (VIS-188).
    if (api == QSGRendererInterface::Software)
        return false;
    return api != QSGRendererInterface::Unknown;
}

BlobShaderProbe::BlobShaderProbe(QObject* parent)
    : QObject(parent) {
    // Windows are created after the QML engine; retry until one exists, then follow it.
    auto* timer = new QTimer(this);
    timer->setInterval(16);
    connect(timer, &QTimer::timeout, this, [this, timer] {
        watch_windows();
        if (m_window)
            timer->stop();
    });
    timer->start();
}

bool BlobShaderProbe::available() const {
    if (!m_checked)
        return false; // use the rounded QML fallback until the renderer is known
    return m_available;
}

void BlobShaderProbe::watch_windows() {
    const auto windows = QGuiApplication::topLevelWindows();
    for (auto* window : windows) {
        auto* quick = qobject_cast<QQuickWindow*>(window);
        if (!quick || !quick->isVisible())
            continue;
        if (m_window != quick) {
            if (m_window)
                disconnect(m_window, nullptr, this, nullptr);
            m_window = quick;
            connect(quick, &QQuickWindow::sceneGraphInitialized, this, [this] { watch_windows(); });
        }
        const bool available = blob_shader_available(quick);
        if (qEnvironmentVariableIsSet("HICS_FM_BLOB_DEBUG")) {
            std::fprintf(stderr, "blob probe api=%d checked=%d available=%d\n",
                static_cast<int>(quick->rendererInterface()->graphicsApi()),
                static_cast<int>(m_checked), static_cast<int>(available));
        }
        if (!m_checked || available != m_available) {
            m_checked = true;
            m_available = available;
            emit availableChanged();
        }
        return;
    }
}

} // namespace hics