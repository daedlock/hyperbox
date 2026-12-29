#pragma once

#include <QtCore/QPointer>
#include <QtQml/qqmlregistration.h>
#include <QtQuick/QQuickItem>

class QAbstractItemModel;

// Beside a ListView whose rows can go: LoadingRow { view: list }
// Qt makes the rows outside the view one at a time, in the background, and the view waits for the row
// that it asked for. When that row goes from the model before Qt has begun with it, Qt drops it and
// does not tell the view. The view then waits until that row comes into view: it makes no row ahead of
// a scroll any more, and it writes a warning when it is emptied ("DelegateModel::cancel: index out
// range"). This ends the wait before the row goes.
class LoadingRow : public QObject {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QQuickItem *view READ view WRITE setView NOTIFY viewChanged REQUIRED)

public:
    using QObject::QObject;

    QQuickItem *view() const { return m_view; }
    void setView(QQuickItem *view);

signals:
    void viewChanged();

private slots:
    void follow();

private:
    void rowsGo(int first);

    QPointer<QQuickItem> m_view;
    QPointer<QAbstractItemModel> m_model;
};
