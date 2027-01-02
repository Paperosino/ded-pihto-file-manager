#pragma once

#include <qqmlengine.h>
#include <qmetatype.h>

#include "blobshape.h"

namespace dpfm::blobs {

/// A rectangular frame with a hole: the inner rectangle is carved out of the group.
///
/// HICS uses this for menus and popups that open *inside* the membrane of their
/// anchor: the button stays a solid island while the surrounding plate flows around
/// it through the fillet. Input still belongs to the real child items; the frame
/// only paints.
class BlobInvertedRect : public BlobShape {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(qreal borderLeft READ borderLeft WRITE setBorderLeft NOTIFY borderLeftChanged)
    Q_PROPERTY(qreal borderRight READ borderRight WRITE setBorderRight NOTIFY borderRightChanged)
    Q_PROPERTY(qreal borderTop READ borderTop WRITE setBorderTop NOTIFY borderTopChanged)
    Q_PROPERTY(qreal borderBottom READ borderBottom WRITE setBorderBottom NOTIFY borderBottomChanged)

public:
    explicit BlobInvertedRect(QQuickItem* parent = nullptr);
    ~BlobInvertedRect() override;

    [[nodiscard]] qreal borderLeft() const;
    void setBorderLeft(qreal v);
    [[nodiscard]] qreal borderRight() const;
    void setBorderRight(qreal v);
    [[nodiscard]] qreal borderTop() const;
    void setBorderTop(qreal v);
    [[nodiscard]] qreal borderBottom() const;
    void setBorderBottom(qreal v);

signals:
    void borderLeftChanged();
    void borderRightChanged();
    void borderTopChanged();
    void borderBottomChanged();

protected:
    [[nodiscard]] bool isInvertedRect() const;
    QSGNode* updatePaintNode(QSGNode* oldNode, UpdatePaintNodeData* data) override;
    void updatePolish() override;
    void cornerRadii(float out[4]) const override;

private:
    qreal mBorderLeft = 0;
    qreal mBorderRight = 0;
    qreal mBorderTop = 0;
    qreal mBorderBottom = 0;
};

} // namespace dpfm::blobs
