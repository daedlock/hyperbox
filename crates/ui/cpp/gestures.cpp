#include "gestures.h"

#include <QtCore/QList>
#include <QtCore/QPointer>
#include <QtCore/QTimer>
#include <QtGui/QNativeGestureEvent>
#include <QtGui/QWheelEvent>
#include <QtQml/QQmlEngine>
#include <QtQuick/QQuickWindow>

#include <algorithm>
#include <cmath>

namespace {

// Content pixels per pixel of finger travel: WheelScroller.touchpadFactor, so a swipe keeps pace
// with a scroll.
constexpr qreal touchpadFactor = 2.5;
// The finger samples that set the release speed: the last 150 ms (WheelScroller.sampleWindow).
constexpr ulong sampleWindow = 150;
// The shortest span a release speed is measured over: one frame at 60 Hz.
constexpr ulong minSpan = 16;
// A touchpad without scroll phases (X11) ends a gesture after this long without events.
constexpr int phaselessEnd = 150;
// One mouse wheel notch.
constexpr int notch = 120;

struct Sample {
    ulong time;
    qreal value;
};

// The speed of the samples in the window before `end`, per second.
qreal velocity(const QList<Sample> &samples, ulong end)
{
    qreal sum = 0;
    ulong first = end;
    for (const Sample &s : samples) {
        if (end - s.time > sampleWindow)
            continue;
        sum += s.value;
        first = std::min(first, s.time);
    }
    return sum * 1000 / qreal(std::max(minSpan, end - first));
}

// The deepest visible, enabled item at `scenePos`, the topmost child first.
QQuickItem *deepestAt(QQuickItem *item, QPointF scenePos)
{
    QList<QQuickItem *> children = item->childItems();
    std::stable_sort(children.begin(), children.end(),
                     [](QQuickItem *a, QQuickItem *b) { return a->z() < b->z(); });
    for (auto it = children.crbegin(); it != children.crend(); ++it) {
        QQuickItem *child = *it;
        if (!child->isVisible() || !child->isEnabled() || child->opacity() <= 0)
            continue;
        auto *g = qobject_cast<GesturesAttached *>(qmlAttachedPropertiesObject<Gestures>(child, false));
        if (g && g->isTransparent())
            continue;
        if (!child->contains(child->mapFromScene(scenePos)))
            continue;
        QQuickItem *deeper = deepestAt(child, scenePos);
        return deeper ? deeper : child;
    }
    return nullptr;
}

// Whether a Flickable can still move its content by `delta` (content pixels, positive right or
// down) on `axis`. Read through properties: QQuickFlickable is private API.
bool flickableMoves(QQuickItem *item, Qt::Orientation axis, qreal delta)
{
    if (!item->inherits("QQuickFlickable") || !item->property("interactive").toBool())
        return false;
    const bool horizontal = axis == Qt::Horizontal;
    const auto get = [item](const char *name) { return item->property(name).toReal(); };
    const qreal pos = get(horizontal ? "contentX" : "contentY");
    const qreal origin = get(horizontal ? "originX" : "originY");
    const qreal start = origin - get(horizontal ? "leftMargin" : "topMargin");
    const qreal end = std::max(start, origin + get(horizontal ? "contentWidth" : "contentHeight")
                                              + get(horizontal ? "rightMargin" : "bottomMargin")
                                              - (horizontal ? item->width() : item->height()));
    // Content that moves right or down shows what is before: the position goes back.
    return delta > 0 ? pos > start + 0.5 : pos < end - 0.5;
}

GesturesAttached *attachedTo(QQuickItem *item)
{
    auto *g = qobject_cast<GesturesAttached *>(qmlAttachedPropertiesObject<Gestures>(item, false));
    return g && g->isEnabled() ? g : nullptr;
}

// The innermost item from `leaf` up that takes a swipe of `delta` on `axis`, or null when content
// on the way scrolls that way first.
GesturesAttached *swipeTarget(QQuickItem *leaf, Qt::Orientation axis, QPointF delta)
{
    const qreal along = axis == Qt::Horizontal ? delta.x() : delta.y();
    for (QQuickItem *item = leaf; item; item = item->parentItem()) {
        if (flickableMoves(item, axis, along))
            return nullptr;
        GesturesAttached *g = attachedTo(item);
        if (!g)
            continue;
        if (g->scrollsFirst(delta))
            return nullptr;
        if (g->allowsSwipe(axis, delta))
            return g;
    }
    return nullptr;
}

GesturesAttached *zoomTarget(QQuickItem *leaf)
{
    for (QQuickItem *item = leaf; item; item = item->parentItem()) {
        if (GesturesAttached *g = attachedTo(item); g && g->zoom())
            return g;
    }
    return nullptr;
}

// Whole notches out of an accumulated angle; the rest stays in `accumulated`.
int takeNotches(int &accumulated)
{
    const int steps = accumulated / notch;
    accumulated -= steps * notch;
    return steps;
}

class GestureFilter : public QObject {
public:
    GestureFilter(QQuickWindow *window, QQmlEngine *engine)
        : QObject(window), m_window(window), m_engine(engine)
    {
        m_phaseless.setSingleShot(true);
        m_phaseless.setInterval(phaselessEnd);
        connect(&m_phaseless, &QTimer::timeout, this, [this] { endScroll(m_lastTime); });
        window->installEventFilter(this);
    }

    static void ensure(QQuickWindow *window, QQmlEngine *engine)
    {
        // One filter per window; the mark is a dynamic property of the window.
        static constexpr char installed[] = "_hyperboxGestureFilter";
        if (!window || !engine || window->property(installed).toBool())
            return;
        window->setProperty(installed, true);
        new GestureFilter(window, engine);
    }

protected:
    bool eventFilter(QObject *, QEvent *event) override
    {
        switch (event->type()) {
        case QEvent::Wheel:
            return wheel(static_cast<QWheelEvent *>(event));
        case QEvent::NativeGesture:
            return pinch(static_cast<QNativeGestureEvent *>(event));
        default:
            return false;
        }
    }

private:
    enum class Scroll { Idle, Pending, Passed, Claimed };

    QQuickItem *leafAt(QPointF scenePos) const
    {
        QQuickItem *root = m_window->contentItem();
        QQuickItem *leaf = deepestAt(root, scenePos);
        return leaf ? leaf : root;
    }

    qreal axisLock() const
    {
        QObject *theme = m_engine->singletonInstance<QObject *>(QStringLiteral("Hyperbox.Ui"),
                                                                QStringLiteral("Theme"));
        QObject *gesture = theme ? theme->property("gesture").value<QObject *>() : nullptr;
        return gesture ? gesture->property("axisLock").toReal() : 0;
    }

    bool wheel(QWheelEvent *event)
    {
        if (event->modifiers() & Qt::ControlModifier)
            return zoomNotches(event);
        const bool touchpad = !event->pixelDelta().isNull() || event->phase() != Qt::NoScrollPhase;
        return touchpad ? touchpadScroll(event) : sidewaysNotches(event);
    }

    bool touchpadScroll(QWheelEvent *event)
    {
        const ulong time = event->timestamp();
        switch (event->phase()) {
        case Qt::ScrollBegin:
            begin(event->scenePosition());
            return false;
        case Qt::ScrollEnd:
            return endScroll(time);
        case Qt::ScrollMomentum:
            return m_scroll == Scroll::Claimed;
        case Qt::NoScrollPhase:
            // A touchpad without phases: the first event begins, a pause ends.
            if (m_scroll == Scroll::Idle)
                begin(event->scenePosition());
            m_phaseless.start();
            break;
        case Qt::ScrollUpdate:
            break;
        }
        m_lastTime = time;
        return move(QPointF(event->pixelDelta()) * touchpadFactor, time);
    }

    void begin(QPointF scenePos)
    {
        m_scroll = Scroll::Pending;
        m_scenePos = scenePos;
        m_travel = {};
        m_samples.clear();
        m_target.clear();
    }

    bool move(QPointF delta, ulong time)
    {
        switch (m_scroll) {
        case Scroll::Idle:
        case Scroll::Passed:
            return false;
        case Scroll::Pending: {
            m_travel += delta;
            if (std::max(std::abs(m_travel.x()), std::abs(m_travel.y())) < axisLock())
                return false;
            m_axis = std::abs(m_travel.x()) > std::abs(m_travel.y()) ? Qt::Horizontal
                                                                     : Qt::Vertical;
            const QPointF along = onAxis(m_travel);
            GesturesAttached *target = swipeTarget(leafAt(m_scenePos), m_axis, along);
            if (!target) {
                m_scroll = Scroll::Passed;
                return false;
            }
            // The travel before the lock went to the content, which could not use it on this
            // axis; the swipe starts with all of it, so nothing the fingers did is lost.
            m_scroll = Scroll::Claimed;
            m_target = target;
            m_offset = along;
            m_samples.append({time, m_axis == Qt::Horizontal ? along.x() : along.y()});
            Q_EMIT target->swipeBegan(m_offset.x(), m_offset.y());
            return true;
        }
        case Scroll::Claimed: {
            const QPointF along = onAxis(delta);
            m_offset += along;
            m_samples.append({time, m_axis == Qt::Horizontal ? along.x() : along.y()});
            if (m_target)
                Q_EMIT m_target->swipeMoved(m_offset.x(), m_offset.y());
            return true;
        }
        }
        return false;
    }

    bool endScroll(ulong time)
    {
        m_phaseless.stop();
        const bool claimed = m_scroll == Scroll::Claimed;
        m_scroll = Scroll::Idle;
        if (claimed && m_target) {
            const qreal v = velocity(m_samples, time);
            Q_EMIT m_target->swipeEnded(m_axis == Qt::Horizontal ? v : 0,
                                        m_axis == Qt::Vertical ? v : 0);
        }
        m_target.clear();
        m_samples.clear();
        return claimed;
    }

    QPointF onAxis(QPointF delta) const
    {
        return m_axis == Qt::Horizontal ? QPointF(delta.x(), 0) : QPointF(0, delta.y());
    }

    // A mouse wheel sideways: a tilt wheel, or Shift with a plain wheel.
    bool sidewaysNotches(QWheelEvent *event)
    {
        const QPoint angle = event->angleDelta();
        const int dx = angle.x() != 0                                  ? angle.x()
                       : event->modifiers() & Qt::ShiftModifier ? angle.y()
                                                                       : 0;
        if (dx == 0)
            return false;
        GesturesAttached *target =
                swipeTarget(leafAt(event->scenePosition()), Qt::Horizontal, QPointF(dx, 0));
        if (!target)
            return false;
        if (target != m_notchTarget || (dx > 0) != (m_notches > 0))
            m_notches = 0;
        m_notchTarget = target;
        m_notches += dx;
        if (const int steps = takeNotches(m_notches))
            Q_EMIT target->wheelStepped(steps);
        return true;
    }

    bool zoomNotches(QWheelEvent *event)
    {
        const int dy = event->angleDelta().y();
        GesturesAttached *target = zoomTarget(leafAt(event->scenePosition()));
        if (!target || dy == 0)
            return false;
        if (target != m_zoomNotchTarget || (dy > 0) != (m_zoomNotches > 0))
            m_zoomNotches = 0;
        m_zoomNotchTarget = target;
        m_zoomNotches += dy;
        if (const int steps = takeNotches(m_zoomNotches))
            Q_EMIT target->zoomStepped(steps, target->item()->mapFromScene(event->scenePosition()));
        return true;
    }

    bool pinch(QNativeGestureEvent *event)
    {
        const ulong time = event->timestamp();
        switch (event->gestureType()) {
        case Qt::BeginNativeGesture:
            m_pinch = zoomTarget(leafAt(event->scenePosition()));
            m_scale = 1;
            m_pinchSamples.clear();
            if (m_pinch)
                Q_EMIT m_pinch->zoomBegan(m_pinch->item()->mapFromScene(event->scenePosition()));
            return !m_pinch.isNull();
        case Qt::ZoomNativeGesture:
            if (!m_pinch)
                return false;
            m_scale *= 1 + event->value();
            m_pinchSamples.append({time, std::log1p(event->value())});
            Q_EMIT m_pinch->zoomMoved(m_scale, m_pinch->item()->mapFromScene(event->scenePosition()));
            return true;
        case Qt::EndNativeGesture: {
            if (!m_pinch)
                return false;
            Q_EMIT m_pinch->zoomEnded(velocity(m_pinchSamples, time));
            m_pinch.clear();
            return true;
        }
        default:
            return !m_pinch.isNull();
        }
    }

    QQuickWindow *m_window;
    QQmlEngine *m_engine;

    Scroll m_scroll = Scroll::Idle;
    Qt::Orientation m_axis = Qt::Horizontal;
    QPointF m_scenePos;
    QPointF m_travel;
    QPointF m_offset;
    QList<Sample> m_samples;
    QPointer<GesturesAttached> m_target;
    QTimer m_phaseless;
    ulong m_lastTime = 0;

    QPointer<GesturesAttached> m_notchTarget;
    int m_notches = 0;
    QPointer<GesturesAttached> m_zoomNotchTarget;
    int m_zoomNotches = 0;

    QPointer<GesturesAttached> m_pinch;
    qreal m_scale = 1;
    QList<Sample> m_pinchSamples;
};

} // namespace

GesturesAttached::GesturesAttached(QObject *parent)
    : QObject(parent), m_item(qobject_cast<QQuickItem *>(parent))
{
    if (!m_item) {
        qWarning("Gestures: attached to an object that is not an Item");
        return;
    }
    const auto ensure = [this](QQuickWindow *window) {
        GestureFilter::ensure(window, qmlEngine(m_item));
    };
    connect(m_item, &QQuickItem::windowChanged, this, ensure);
    // The engine is set once the item's creation finishes.
    QMetaObject::invokeMethod(
            this, [this, ensure] { ensure(m_item->window()); }, Qt::QueuedConnection);
}

void GesturesAttached::setEnabled(bool enabled)
{
    if (m_enabled == enabled)
        return;
    m_enabled = enabled;
    Q_EMIT enabledChanged();
}

void GesturesAttached::setSwipe(Qt::Orientations swipe)
{
    if (m_swipe == swipe)
        return;
    m_swipe = swipe;
    Q_EMIT swipeChanged();
}

void GesturesAttached::setZoom(bool zoom)
{
    if (m_zoom == zoom)
        return;
    m_zoom = zoom;
    Q_EMIT zoomChanged();
}

void GesturesAttached::setTransparent(bool transparent)
{
    if (m_transparent == transparent)
        return;
    m_transparent = transparent;
    Q_EMIT transparentChanged();
}

void GesturesAttached::setCanSwipe(const QJSValue &function)
{
    m_canSwipe = function;
    Q_EMIT canSwipeChanged();
}

void GesturesAttached::setContentScrolls(const QJSValue &function)
{
    m_contentScrolls = function;
    Q_EMIT contentScrollsChanged();
}

bool GesturesAttached::allowsSwipe(Qt::Orientation axis, QPointF delta)
{
    if (!m_item || !(m_swipe & axis))
        return false;
    if (!m_canSwipe.isCallable())
        return true;
    return m_canSwipe.call({delta.x(), delta.y()}).toBool();
}

bool GesturesAttached::scrollsFirst(QPointF delta)
{
    return m_contentScrolls.isCallable() && m_contentScrolls.call({delta.x(), delta.y()}).toBool();
}

GesturesAttached *Gestures::qmlAttachedProperties(QObject *object)
{
    return new GesturesAttached(object);
}
