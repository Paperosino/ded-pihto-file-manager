#include "blob.h"
#include <QGuiApplication>
#include <cmath>

// Test the render paths, including overlap and shadow, rather than a second
// implementation of placement. Reject crossings and collinear backtracking.
static bool simple(const QPainterPath &path) {
    const auto parts = path.toSubpathPolygons();
    if (parts.size()!=1) return false;
    QPolygonF polygon;
    for (auto point : parts.first()) {
        if (!std::isfinite(point.x()) || !std::isfinite(point.y())) return false;
        if (polygon.isEmpty() || QLineF(polygon.last(),point).length()>1e-8)
            polygon << point;
    }
    if (polygon.size()<4 || QLineF(polygon.first(),polygon.last()).length()>1e-8) return false;
    const auto n=polygon.size()-1;
    for (qsizetype i=0;i<n;++i) {
        const auto a=polygon[i], b=polygon[i+1], c=polygon[(i+2)%n];
        if (std::abs((b.x()-a.x())*(c.y()-b.y())-(b.y()-a.y())*(c.x()-b.x()))<1e-9
            && QPointF::dotProduct(b-a,c-b)<0) return false;
        for (auto j=i+2;j<n;++j) {
            if (i==0 && j==n-1) continue;
            const auto u=polygon[j], v=polygon[j+1];
            if (std::max(a.x(),b.x())<std::min(u.x(),v.x())
                || std::max(u.x(),v.x())<std::min(a.x(),b.x())
                || std::max(a.y(),b.y())<std::min(u.y(),v.y())
                || std::max(u.y(),v.y())<std::min(a.y(),b.y())) continue;
            if (QLineF(a,b).intersects(QLineF(u,v),nullptr)==QLineF::BoundedIntersection)
                return false;
        }
    }
    return true;
}

int main(int argc, char **argv) {
    QGuiApplication app(argc,argv);
    MotionBlobSurface surface;
    const QRectF screen(0,0,800,800);
    auto sample=[&](double join,double corner) {
        return surface.place({336,100,128,40},screen,Qt::BottomEdge,0,join,corner,120,100);
    };
    const auto base=sample(12,18);
    if (base.value("corner").toDouble()!=18 || base.value("join").toRectF().height()!=12
        || sample(24,18).value("corner")!=base.value("corner")
        || sample(12,45).value("join")!=base.value("join")) return 1;
    // 128 dp support, 120 dp body: both concave arcs must end 4 dp
    // below the seam, regardless of the requested depth of 12.
    const auto outline=MotionBlobSurface::paths(base,{}).outline;
    if (outline.elementCount()<8) return 2;
    int ends=0;
    for (int i=0;i<outline.elementCount();++i) {
        const auto e=outline.elementAt(i);
        if (e.y==4 && (e.x==4 || e.x==124)) ++ends;
    }
    if (ends!=2) return 3;
    int count=0;
    for (int size=0;size<=600;++size) {
        const double s=size;
        for (auto edge : {Qt::TopEdge,Qt::BottomEdge,Qt::LeftEdge,Qt::RightEdge}) {
            auto check=[&](QRectF anchor,QRectF available,double w,double h,double j,double c) {
                ++count;
                const auto layout=surface.place(anchor,available,edge,0,j,c,w,h);
                const auto body=layout.value("body").toRectF();
                const auto neck=layout.value("join").toRectF();
                const auto radius=layout.value("corner").toDouble();
                if (w<=0 || h<=0 || anchor.isEmpty() || available.isEmpty())
                    return !layout.value("edge").toInt() && body.isNull();
                if (body.isEmpty() || !available.adjusted(-1e-7,-1e-7,1e-7,1e-7).contains(body)
                    || neck.width()<0 || neck.height()<0 || radius<0 || radius>c
                    || 2*radius>std::min(body.width(),body.height())) return false;
                const auto paths=MotionBlobSurface::paths(layout,QTransform::fromScale(1.25,1.25));
                return simple(paths.fill) && simple(paths.outline);
            };
            const QRectF tile(380,380,40,40);
            if (!check(tile,screen,s,s,12,18)
                || !check(tile,screen,s,83,600,s)
                || !check(tile,screen,97,s,s,600)
                || !check({400-s/2,400-s/2,s,s},screen,120,140,s,600-s)
                || !check({0,0,12,12},screen,s,s,0,s)
                || !check({s/4,s/4,s/2,s/2},{0,0,s,s},300,280,600,600)) {
                qCritical() << count << size << edge;
                return 4;
            }
        }
    }
    qInfo() << count << "placements";
    return 0;
}
