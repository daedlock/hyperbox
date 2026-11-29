#include "calendargridlines.h"

#include <QtQuick/QQuickWindow>
#include <QtQuick/QSGGeometryNode>
#include <QtQuick/QSGVertexColorMaterial>
#include <algorithm>
#include <cmath>

// All lines and work-hour bands share a draw call. Scrolling translates the item;
// it does not rebuild the geometry as each hour passes through the viewport.
CalendarGridLines::CalendarGridLines(QQuickItem *parent) : QQuickItem(parent) {
    setFlag(ItemHasContents);
    connect(this, &CalendarGridLines::gridChanged, this, &QQuickItem::update);
}

void CalendarGridLines::geometryChange(const QRectF &now, const QRectF &old) {
    QQuickItem::geometryChange(now, old);
    if (now.size() != old.size())
        update();
}

void CalendarGridLines::itemChange(ItemChange change, const ItemChangeData &data) {
    QQuickItem::itemChange(change, data);
    if (change == ItemDevicePixelRatioHasChanged || change == ItemSceneChange)
        update();
}

QSGNode *CalendarGridLines::updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *) {
    auto *node = static_cast<QSGGeometryNode *>(oldNode);
    if (!node) {
        node = new QSGGeometryNode;
        auto *geometry = new QSGGeometry(QSGGeometry::defaultAttributes_ColoredPoint2D(), 0);
        geometry->setDrawingMode(QSGGeometry::DrawTriangles);
        node->setGeometry(geometry);
        node->setFlag(QSGNode::OwnsGeometry);
        auto *material = new QSGVertexColorMaterial;
        material->setFlag(QSGMaterial::Blending);
        node->setMaterial(material);
        node->setFlag(QSGNode::OwnsMaterial);
    }
    auto *geometry = node->geometry();
    const qreal w = width(), h = height();
    // Theme colours arrive after the item is made: an invalid colour would draw black.
    const bool colours = m_line.isValid() && m_offHours.isValid() && m_working.isValid();
    if (!colours || !(w > 0) || !(h > 0) || !std::isfinite(m_hourHeight) || m_hourHeight <= 0
        || m_dayCount <= 0) {
        geometry->allocate(0);
        node->markDirty(QSGNode::DirtyGeometry);
        return node;
    }
    // Clamp in double: a tiny hour height would overflow the int.
    const int halfHours = static_cast<int>(std::clamp(std::ceil(h * 2 / m_hourHeight), 0.0, 48.0));
    // A month view has 42 days; a larger count is a bug and must not overflow the allocation.
    const int days = std::min(m_dayCount, 366);
    geometry->allocate((2 + halfHours + days) * 6);
    auto *v = geometry->vertexDataAsColoredPoint2D();
    // Lines sit on whole device pixels and are one device pixel or more thick, so they stay
    // sharp at fractional scales. The item itself is kept on whole pixels by its layout.
    const qreal dpr = window() ? window()->effectiveDevicePixelRatio() : 1.0;
    const auto snap = [dpr](qreal logical) { return std::round(logical * dpr) / dpr; };
    const qreal thickness = std::max<qreal>(1.0, std::round(dpr)) / dpr;
    auto rect = [&](float x, float y, float right, float bottom, QColor color) {
        const QRgb c = qPremultiply(color.rgba());
        auto point = [&](float px, float py) {
            (v++)->set(px, py, qRed(c), qGreen(c), qBlue(c), qAlpha(c));
        };
        point(x,y); point(right,y); point(x,bottom);
        point(right,y); point(right,bottom); point(x,bottom);
    };
    rect(0, 0, w, h, m_offHours);
    rect(0, snap(std::clamp((9-m_hourOrigin)*m_hourHeight, 0., h)),
         w, snap(std::clamp((18-m_hourOrigin)*m_hourHeight, 0., h)), m_working);
    QColor half = m_line;
    half.setAlphaF(half.alphaF() * 0.44);
    for (int i = 0; i < halfHours; ++i) {
        const qreal y = snap(i * m_hourHeight / 2);
        rect(0, y, w, y + thickness, i % 2 ? half : m_line);
    }
    for (int day = 0; day < days; ++day) {
        const qreal x = snap(w * day / m_dayCount);
        rect(x, 0, x + thickness, h, m_line);
    }
    node->markDirty(QSGNode::DirtyGeometry);
    return node;
}
