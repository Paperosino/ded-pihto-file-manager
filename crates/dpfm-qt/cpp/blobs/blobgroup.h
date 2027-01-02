#pragma once

#include <qcolor.h>
#include <qlist.h>
#include <qobject.h>
#include <qqmlengine.h>
#include <qmetatype.h>

namespace dpfm::blobs {

class BlobShape;
class BlobGroup;

/// A membrane that merges several rounded rectangles into one continuous surface.
///
/// The shapes register themselves in `shapes`; each one draws the SDF of the
/// whole group, so the merge, the fillets and the shadow are computed on the GPU.
/// Intent (VIS-186/187): one group per authored surface cluster (a popup with its
/// anchor button, a dock-like bar, a disclosure strip) — never one group per file
/// row and never an unbounded list of shapes.
class BlobGroup : public QObject {
    Q_OBJECT
    QML_ELEMENT
    /// Fillet radius of the merged membrane in logical pixels.
    Q_PROPERTY(qreal smoothing READ smoothing WRITE setSmoothing NOTIFY smoothingChanged)
    /// Shared fill colour of every shape in the group.
    Q_PROPERTY(QColor color READ color WRITE setColor NOTIFY colorChanged)
    /// When true the corners facing a neighbour are squared off.
    Q_PROPERTY(bool cornerFill READ cornerFill WRITE setCornerFill NOTIFY cornerFillChanged)
    Q_PROPERTY(QColor shadowColor READ shadowColor WRITE setShadowColor NOTIFY shadowChanged)
    Q_PROPERTY(qreal shadowSize READ shadowSize WRITE setShadowSize NOTIFY shadowChanged)
    Q_PROPERTY(qreal shadowOffset READ shadowOffset WRITE setShadowOffset NOTIFY shadowChanged)
    /// Shape count actually uploaded to the shader (clamped to the uniform budget).
    Q_PROPERTY(int activeShapeCount READ activeShapeCount NOTIFY shapesChanged)

public:
    explicit BlobGroup(QObject* parent = nullptr);
    ~BlobGroup() override;

    [[nodiscard]] qreal smoothing() const;
    void setSmoothing(qreal s);

    [[nodiscard]] QColor color() const;
    void setColor(const QColor& c);

    [[nodiscard]] bool cornerFill() const;
    void setCornerFill(bool e);

    [[nodiscard]] QColor shadowColor() const;
    void setShadowColor(const QColor& color);
    [[nodiscard]] qreal shadowSize() const;
    void setShadowSize(qreal size);
    [[nodiscard]] qreal shadowOffset() const;
    void setShadowOffset(qreal offset);

    [[nodiscard]] int activeShapeCount() const;

    void addShape(BlobShape* shape);
    void removeShape(BlobShape* shape);

    [[nodiscard]] const QList<BlobShape*>& shapes() const;

    /// Re-polish every shape after a group-wide property changed.
    void markDirty();

signals:
    void smoothingChanged();
    void colorChanged();
    void cornerFillChanged();
    void shadowChanged();
    void shapesChanged();

private:
    qreal mSmoothing = 32.0;
    QColor mColor{ 0x44, 0x88, 0xff };
    bool mCornerFill = true;
    QColor mShadowColor{ Qt::transparent };
    qreal mShadowSize = 0;
    qreal mShadowOffset = 0;
    QList<BlobShape*> mShapes;
};

} // namespace dpfm::blobs

Q_DECLARE_OPAQUE_POINTER(dpfm::blobs::BlobShape*)