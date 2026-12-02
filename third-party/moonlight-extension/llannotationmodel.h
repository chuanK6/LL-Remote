#pragma once
#include <QJsonObject>
#include <QJsonArray>
#include <QMap>
#include <QVector>
#include <QPointF>
#include <QRectF>
#include <QPainter>
#include <QSslCertificate>

namespace LLAnnotation {
constexpr int MaxMessageBytes = 65536;
constexpr int MaxPoints = 32000;
constexpr int MaxStrokes = 256;
constexpr int PortOffset = 31;

bool validId(const QString& id);
bool trustedCertificate(const QSslCertificate& certificate, const QJsonObject& state);
QString hostId(const QJsonObject& state);

struct Stroke {
    QString owner, id, color;
    double width = 4;
    QVector<QPointF> points;
    bool ended = false;
};

class Document {
public:
    bool apply(const QString& owner, const QJsonObject& message);
    void removeOwner(const QString& owner);
    void clear();
    bool empty() const { return m_Order.isEmpty(); }
    int pointCount() const { return m_PointCount; }
    int strokeCount() const { return m_Order.size(); }
    void paint(QPainter& painter, const QRectF& videoRect) const;
    QJsonArray snapshot() const;
    bool restore(const QJsonArray& strokes);
private:
    QMap<QString, Stroke> m_Strokes;
    QVector<QString> m_Order;
    int m_PointCount = 0;
    void remove(const QString& key);
};

// The same geometry is used for video crop, local pen rendering and inverse
// pointer mapping. Pan is stored in fractions of the local viewport for DPI.
class View {
public:
    double zoom = 1, panX = 0, panY = 0;
    QRectF rectangle(double width, double height, double aspect) const;
    void clamp(double width, double height, double aspect);
    void zoomAt(double factor, const QPointF& anchor, double width, double height, double aspect);
    void pan(const QPointF& delta, double width, double height, double aspect);
    bool point(const QPointF& local, double width, double height, double aspect, QPointF& normalized) const;
    void reset() { zoom = 1; panX = panY = 0; }
};
}
