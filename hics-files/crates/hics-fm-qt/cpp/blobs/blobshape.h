#pragma once

#include <qmatrix4x4.h>
#include <qquickitem.h>
#include <qrect.h>
#include <qvector.h>

#include "blobmaterial.h"

namespace dpfm::blobs {

class BlobGroup;
class BlobShape;

/// One rounded rectangle participating in a `BlobGroup` membrane.
///
/// The item itself is transparent: it only tells the shader where its rectangle
/// lives in scene space. Sizing, radius and (optional) deformation come from the
/// QML that authors the surface, so hit testing keeps following the real item.
class BlobShape : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(dpfm::blobs::BlobGroup* group READ group WRITE setGroup NOTIFY groupChanged)
    Q_PROPERTY(qreal radius READ radius WRITE setRadius NOTIFY radiusChanged)
    Q_PROPERTY(qreal topLeftRadius READ topLeftRadius WRITE setTopLeftRadius NOTIFY topLeftRadiusChanged)
    Q_PROPERTY(qreal topRightRadius READ topRightRadius WRITE setTopRightRadius NOTIFY topRightRadiusChanged)
    Q_PROPERTY(qreal bottomLeftRadius READ bottomLeftRadius WRITE setBottomLeftRadius NOTIFY bottomLeftRadiusChanged)
    Q_PROPERTY(
        qreal bottomRightRadius READ bottomRightRadius WRITE setBottomRightRadius NOTIFY bottomRightRadiusChanged)

public:
    explicit BlobShape(QQuickItem* parent = nullptr);
    ~BlobShape() override = default;

    [[nodiscard]] BlobGroup* group() const;
    void setGroup(BlobGroup* g);

    /// True only for `BlobInvertedRect`; siblings merge into frames, frames do not nest.
    [[nodiscard]] virtual bool isInvertedRect() const;
    /// Exposes the rect record so a frame shape can merge a sibling into the membrane.
    void writeRectDataForGroup(BlobRectData& out, const QPointF& scenePos) const { writeRectData(out, scenePos); }

    [[nodiscard]] qreal radius() const;
    void setRadius(qreal r);

    [[nodiscard]] qreal topLeftRadius() const;
    void setTopLeftRadius(qreal r);
    [[nodiscard]] qreal topRightRadius() const;
    void setTopRightRadius(qreal r);
    [[nodiscard]] qreal bottomLeftRadius() const;
    void setBottomLeftRadius(qreal r);
    [[nodiscard]] qreal bottomRightRadius() const;
    void setBottomRightRadius(qreal r);

signals:
    void groupChanged();
    void radiusChanged();
    void topLeftRadiusChanged();
    void topRightRadiusChanged();
    void bottomLeftRadiusChanged();
    void bottomRightRadiusChanged();

    /// Request a re-polish of every shape of the group (used when a sibling moved).
    void geometryDirty();

protected:
    void componentComplete() override;
    void itemChange(ItemChange change, const ItemChangeData& data) override;
    void geometryChange(const QRectF& newGeometry, const QRectF& oldGeometry) override;
    void updatePolish() override;
    QSGNode* updatePaintNode(QSGNode* oldNode, UpdatePaintNodeData* data) override;

    virtual void cornerRadii(float out[4]) const;
    [[nodiscard]] QRectF localPaddedRect(float pad) const;
    void writeRectData(BlobRectData& out, const QPointF& scenePos) const;
    void updatePaddedBounds(float pad);
    void collectNearbyRects(float pad, QVector<BlobShape*>& rectShapes);
    void applyCornerFill(float smoothFactor, const QVector<BlobShape*>& rectShapes, qsizetype shapeIndex = -1);

    BlobGroup* mGroup = nullptr;
    qreal mRadius = 0;
    qreal mTopLeftRadius = -1;
    qreal mTopRightRadius = -1;
    qreal mBottomLeftRadius = -1;
    qreal mBottomRightRadius = -1;

    float mCachedPaddedX = 0;
    float mCachedPaddedY = 0;
    float mCachedPaddedW = 0;
    float mCachedPaddedH = 0;
    QRectF mLocalPaddedRect;
    QVector<BlobRectData> mCachedRects;
    int mCachedMyIndex = -2;
    bool mUsingFallback = false;
    bool mPolishPending = true;
};

} // namespace dpfm::blobs

Q_DECLARE_OPAQUE_POINTER(dpfm::blobs::BlobGroup*)