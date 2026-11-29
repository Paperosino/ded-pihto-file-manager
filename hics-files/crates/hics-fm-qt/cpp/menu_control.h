#pragma once

// Qt Quick Templates is a version-matched private SDK dependency; no private
// fields or object layout are accessed by this adapter.
#include <QtQuickTemplates2/private/qquickmenu_p.h>

// Register Hics.Native at QT_VERSION_MAJOR/QT_VERSION_MINOR, with an unversioned
// QML import: inherited Menu/Popup revisioned APIs follow the same Qt SDK.
namespace hics {
class MenuControl : public QQuickMenu {
    Q_OBJECT
public:
    explicit MenuControl(QObject* parent = nullptr);
    void setVisible(bool visible) override;
};
}
