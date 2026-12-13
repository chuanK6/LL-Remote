#include "llannotationmodel.h"
#include <QUuid>
#include <QPainterPath>
#include <QDateTime>
#include <cmath>
#include <limits>

namespace LLAnnotation {
bool validId(const QString& id) {
    return id.size() == 36 && !QUuid(id).isNull();
}
QString hostId(const QJsonObject& state) { return state["root"].toObject()["uniqueid"].toString(); }

bool trustedCertificate(const QSslCertificate& certificate, const QJsonObject& state) {
    if (certificate.isNull() || certificate.isBlacklisted() ||
        certificate.effectiveDate() > QDateTime::currentDateTimeUtc() ||
        certificate.expiryDate() < QDateTime::currentDateTimeUtc()) return false;
    const auto root = state["root"].toObject();
    if (!validId(root["uniqueid"].toString())) return false;
    bool named = false;
    for (const auto& value : root["named_devices"].toArray()) {
        const auto device = value.toObject();
        const QSslCertificate paired(device["cert"].toString().toUtf8(), QSsl::Pem);
        if (paired.isNull() || paired.toDer() != certificate.toDer()) continue;
        named = true;
        const auto enabled = device["enabled"];
        // Sunshine's boost property tree serializes booleans as strings.
        if (enabled.isUndefined() || enabled == QJsonValue(true) || enabled == QJsonValue("true") || enabled == QJsonValue("1")) return true;
    }
    if (named) return false;
    // Sunshine also loads older pairings directly from root.devices.
    for (const auto& entry : root["devices"].toArray()) {
        for (const auto& pem : entry.toObject()["certs"].toArray()) {
            const QSslCertificate paired(pem.toString().toUtf8(), QSsl::Pem);
            if (!paired.isNull() && paired.toDer() == certificate.toDer()) return true;
        }
    }
    return false;
}

static bool readPoint(const QJsonValue& value, QPointF& point) {
    const auto array = value.toArray();
    if (array.size() != 2 || !array[0].isDouble() || !array[1].isDouble()) return false;
    point = {array[0].toDouble(), array[1].toDouble()};
    return std::isfinite(point.x()) && std::isfinite(point.y()) &&
        point.x() >= 0 && point.x() <= 1 && point.y() >= 0 && point.y() <= 1;
}
static bool validColor(const QString& color) {
    if (color.size() != 7 || color[0] != '#') return false;
    for (int i = 1; i < 7; ++i) if (!((color[i] >= '0' && color[i] <= '9') || (color[i] >= 'a' && color[i] <= 'f'))) return false;
    return true;
}
void Document::remove(const QString& key) {
    auto it = m_Strokes.find(key);
    if (it == m_Strokes.end()) return;
    m_PointCount -= it->points.size();
    m_Strokes.erase(it);
    m_Order.removeAll(key);
}
void Document::removeOwner(const QString& owner) {
    const auto order = m_Order;
    for (const auto& key : order) if (m_Strokes[key].owner == owner) remove(key);
}
void Document::clear() { m_Strokes.clear(); m_Order.clear(); m_PointCount = 0; }
bool Document::apply(const QString& owner, const QJsonObject& message) {
    if (!validId(owner)) return false;
    const auto op = message["op"].toString();
    if (op == "clear") { removeOwner(owner); return true; }
    if (op == "undo") {
        for (int i = m_Order.size() - 1; i >= 0; --i) {
            const auto key = m_Order[i];
            if (m_Strokes[key].owner == owner) { remove(key); break; }
        }
        return true;
    }
    const auto id = message["id"].toString();
    if (!validId(id)) return false;
    const auto key = owner + ':' + id;
    if (op == "begin") {
        QPointF point;
        const auto color = message["color"].toString();
        const double width = message["width"].toDouble(std::numeric_limits<double>::quiet_NaN());
        if (m_Strokes.contains(key) || m_Order.size() >= MaxStrokes || m_PointCount >= MaxPoints ||
            !readPoint(message["point"], point) || !validColor(color) || !std::isfinite(width) || width < 1 || width > 12) return false;
        m_Strokes[key] = {owner, id, color, width, {point}, false};
        m_Order.append(key); ++m_PointCount;
        return true;
    }
    auto it = m_Strokes.find(key);
    if (it == m_Strokes.end() || it->ended) return false;
    if (op == "end") { it->ended = true; return true; }
    if (op != "points") return false;
    const auto points = message["points"].toArray();
    if (points.isEmpty() || points.size() > 64 || m_PointCount + points.size() > MaxPoints || it->points.size() + points.size() > 8192) return false;
    QVector<QPointF> validated;
    for (const auto& value : points) {
        QPointF point;
        if (!readPoint(value, point)) return false;
        validated.append(point);
    }
    it->points += validated; m_PointCount += validated.size();
    return true;
}
void Document::paint(QPainter& painter, const QRectF& rect) const {
    painter.save(); painter.setRenderHint(QPainter::Antialiasing);
    const auto map = [&rect](const QPointF& p) { return QPointF(rect.x() + p.x() * rect.width(), rect.y() + p.y() * rect.height()); };
    for (const auto& key : m_Order) {
        const auto& stroke = m_Strokes[key];
        QPen pen(QColor(stroke.color), stroke.width * rect.height() / 1080.0, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin);
        painter.setPen(pen);
        if (stroke.points.size() == 1) { painter.drawPoint(map(stroke.points[0])); continue; }
        QPainterPath path(map(stroke.points[0]));
        for (int i = 1; i < stroke.points.size(); ++i) path.lineTo(map(stroke.points[i]));
        painter.drawPath(path);
    }
    painter.restore();
}
QJsonArray Document::snapshot() const {
    QJsonArray result;
    for (const auto& key : m_Order) {
        const auto& stroke = m_Strokes[key];
        QJsonArray points;
        for (const auto& point : stroke.points) points.append(QJsonArray{point.x(), point.y()});
        result.append(QJsonObject{{"owner", stroke.owner}, {"id", stroke.id}, {"color", stroke.color}, {"width", stroke.width}, {"points", points}, {"ended", stroke.ended}});
    }
    return result;
}
bool Document::restore(const QJsonArray& strokes) {
    Document next;
    if (strokes.size() > MaxStrokes) return false;
    for (const auto& value : strokes) {
        const auto stroke = value.toObject();
        const auto points = stroke["points"].toArray();
        if (points.isEmpty()) return false;
        const auto owner = stroke["owner"].toString();
        if (!next.apply(owner, {{"op", "begin"}, {"id", stroke["id"]}, {"color", stroke["color"]}, {"width", stroke["width"]}, {"point", points[0]}})) return false;
        for (int start = 1; start < points.size(); start += 64) {
            QJsonArray chunk;
            for (int i = start; i < qMin(start + 64, int(points.size())); ++i) chunk.append(points[i]);
            if (!next.apply(owner, {{"op", "points"}, {"id", stroke["id"]}, {"points", chunk}})) return false;
        }
        if (stroke["ended"].toBool() && !next.apply(owner, {{"op", "end"}, {"id", stroke["id"]}})) return false;
    }
    *this = std::move(next); return true;
}

QRectF View::rectangle(double width, double height, double aspect) const {
    if (width <= 0 || height <= 0 || aspect <= 0) return {};
    const double fitWidth = qMin(width, height * aspect), fitHeight = fitWidth / aspect;
    return {(width - fitWidth * zoom) / 2 + panX * width, (height - fitHeight * zoom) / 2 + panY * height, fitWidth * zoom, fitHeight * zoom};
}
void View::clamp(double width, double height, double aspect) {
    if (width <= 0 || height <= 0 || aspect <= 0) { reset(); return; }
    zoom = qBound(0.5, zoom, 6.0);
    const auto rect = rectangle(width, height, aspect);
    const double maxX = qMax(0.0, (rect.width() - width) / (2 * width));
    const double maxY = qMax(0.0, (rect.height() - height) / (2 * height));
    panX = qBound(-maxX, panX, maxX); panY = qBound(-maxY, panY, maxY);
}
void View::zoomAt(double factor, const QPointF& anchor, double width, double height, double aspect) {
    const auto before = rectangle(width, height, aspect);
    if (before.isEmpty() || !std::isfinite(factor) || factor <= 0) return;
    const QPointF normalized((anchor.x() - before.x()) / before.width(), (anchor.y() - before.y()) / before.height());
    zoom = qBound(0.5, zoom * factor, 6.0);
    const auto after = rectangle(width, height, aspect);
    panX += (anchor.x() - after.x() - normalized.x() * after.width()) / width;
    panY += (anchor.y() - after.y() - normalized.y() * after.height()) / height;
    clamp(width, height, aspect);
}
void View::pan(const QPointF& delta, double width, double height, double aspect) {
    if (width <= 0 || height <= 0) return;
    panX += delta.x() / width; panY += delta.y() / height; clamp(width, height, aspect);
}
bool View::point(const QPointF& local, double width, double height, double aspect, QPointF& normalized) const {
    const auto rect = rectangle(width, height, aspect);
    if (rect.isEmpty() || !QRectF(0, 0, width, height).contains(local) || !rect.contains(local)) return false;
    normalized = {(local.x() - rect.x()) / rect.width(), (local.y() - rect.y()) / rect.height()};
    return true;
}
}
