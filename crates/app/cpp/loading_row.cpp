#include "loading_row.h"

#include <QtCore/QAbstractItemModel>
#include <QtQuick/private/qquickitemview_p_p.h>

void LoadingRow::setView(QQuickItem *view)
{
    if (view == m_view)
        return;
    if (m_view)
        disconnect(m_view, nullptr, this, nullptr);
    m_view = view;
    if (auto *list = qobject_cast<QQuickItemView *>(view))
        connect(list, &QQuickItemView::modelChanged, this, &LoadingRow::follow);
    follow();
    emit viewChanged();
}

void LoadingRow::follow()
{
    if (m_model)
        disconnect(m_model, nullptr, this, nullptr);
    m_model = m_view ? m_view->property("model").value<QAbstractItemModel *>() : nullptr;
    if (!m_model)
        return;
    connect(m_model, &QAbstractItemModel::rowsAboutToBeRemoved, this, [this](const QModelIndex &, int first) { rowsGo(first); });
    connect(m_model, &QAbstractItemModel::modelAboutToBeReset, this, [this] { rowsGo(0); });
}

// The rows from `first` on go or get another number. The view asks for its next row again when it has
// laid out the rows that stay.
void LoadingRow::rowsGo(int first)
{
    auto *list = qobject_cast<QQuickItemView *>(m_view);
    if (!list)
        return;
    auto *d = QQuickItemViewPrivate::get(list);
    if (d->requestedIndex < 0 || d->requestedIndex < first)
        return;
    if (d->model)
        d->model->cancel(d->requestedIndex);
    d->requestedIndex = -1;
}
