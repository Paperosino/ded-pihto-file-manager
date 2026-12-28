#pragma once

// Qt Quick Templates is a version-matched private SDK dependency; no private
// fields or object layout are accessed by this adapter.
#include <QtQml/qqmlregistration.h>
#include <QtQuickTemplates2/private/qquickmenu_p.h>
#include <QtQuick/QQuickItem>
#include <QPointer>

// Register Hics.Native at QT_VERSION_MAJOR/QT_VERSION_MINOR, with an unversioned
// QML import: inherited Menu/Popup revisioned APIs follow the same Qt SDK.
namespace hics {
class MenuControl : public QQuickMenu {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QString searchText READ searchText NOTIFY searchTextChanged FINAL)
    Q_PROPERTY(QQuickItem* exitFocusTarget READ exitFocusTarget WRITE setExitFocusTarget NOTIFY exitFocusTargetChanged)
public:
    QString searchText() const { return m_search; }
    explicit MenuControl(QObject* parent = nullptr);
    void setVisible(bool visible) override;
    QQuickItem* exitFocusTarget() const;
    void setExitFocusTarget(QQuickItem* target);
protected:
    void keyPressEvent(QKeyEvent* event) override;
Q_SIGNALS:
    void searchTextChanged();
    void exitFocusTargetChanged();
private:
    QString m_search;
    void updateSearch(const QString& text);
    QPointer<QQuickItem> m_exitFocusTarget;
};
}
