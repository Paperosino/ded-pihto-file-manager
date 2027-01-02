#pragma once

#include <QObject>
#include <QPointer>

class QQuickWindow;

namespace hics {

/// True when the running scene graph can execute the custom SDF shader.
///
/// The software adaptation of Qt Quick cannot compile scene-graph shaders, so the
/// membrane falls back to per-shape rounded rectangles with the same palette (see
/// HicsBlob.qml). This keeps the app functional without a GPU (VIS-188) while the
/// regular smoke suite stays on the software rasterizer.
[[nodiscard]] bool blob_shader_available(const QQuickWindow* window);

/// Context object publishing `blob_shader_available` to QML as `hicsBlobShaders`.
///
/// A blob shape paints once before the window has a renderer, so the first answer can
/// be "unknown"; the probe re-checks on the next frame and on every window change.
class BlobShaderProbe : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool available READ available NOTIFY availableChanged)
public:
    explicit BlobShaderProbe(QObject* parent = nullptr);
    [[nodiscard]] bool available() const;

signals:
    void availableChanged();

private:
    void watch_windows();
    QPointer<QQuickWindow> m_window;
    bool m_available = true;
    bool m_checked = false;
};

} // namespace hics
