#pragma once

#include <QtQuick/QQuickItem>
#include <QtQml/qqmlregistration.h>

class CalendarGridLines : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(qreal hourHeight MEMBER m_hourHeight NOTIFY gridChanged)
    Q_PROPERTY(int hourOrigin MEMBER m_hourOrigin NOTIFY gridChanged)
    Q_PROPERTY(int dayCount MEMBER m_dayCount NOTIFY gridChanged)
    Q_PROPERTY(QColor lineColor MEMBER m_line NOTIFY gridChanged)
    Q_PROPERTY(QColor offHoursColor MEMBER m_offHours NOTIFY gridChanged)
    Q_PROPERTY(QColor workingColor MEMBER m_working NOTIFY gridChanged)

public:
    explicit CalendarGridLines(QQuickItem *parent = nullptr);

signals:
    void gridChanged();

protected:
    QSGNode *updatePaintNode(QSGNode *oldNode, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &now, const QRectF &old) override;
    void itemChange(ItemChange change, const ItemChangeData &data) override;

private:
    qreal m_hourHeight = 52;
    int m_hourOrigin = 0;
    int m_dayCount = 7;
    QColor m_line, m_offHours, m_working;
};
