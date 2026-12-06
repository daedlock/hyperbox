#include "gestures.h"

#include <QtCore/QList>
#include <QtCore/QMetaMethod>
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

// What the search under the pointer found: nothing yet, content that keeps the gesture, or the
// item that takes it.
struct Hit {
    enum Kind { None, Blocked, Found } kind = None;
    GesturesAttached *target = nullptr;
};

// Whether a visible child of `item` (an open popup, or a modal's dim) is under `scenePos`.
bool childAt(QQuickItem *item, QPointF scenePos)
{
    const QList<QQuickItem *> children = item->childItems();
    return std::any_of(children.begin(), children.end(), [scenePos](QQuickItem *child) {
        return child->isVisible() && child->contains(child->mapFromScene(scenePos));
    });
}

// The items under `scenePos`, as Qt Quick offers a wheel event: the topmost first, an item's
// children before the item itself, so the innermost item decides first. Items that take nothing
// let the search go on to the items under them (a transparent layer over the list); `decide`
// says what one item does with the gesture. An open popup layer under the pointer keeps it.
template<typename Decide>
Hit search(QQuickItem *item, QPointF scenePos, const Decide &decide)
{
    QList<QQuickItem *> children = item->childItems();
    std::stable_sort(children.begin(), children.end(),
                     [](QQuickItem *a, QQuickItem *b) { return a->z() < b->z(); });
    for (auto it = children.crbegin(); it != children.crend(); ++it) {
        QQuickItem *child = *it;
        // Opacity does not count: an OpacityAnimator writes it on the GUI thread only when it
        // ends, so a view that fades in reads 0 while it is on the screen (the month, after the
        // week). Hidden views set `visible` or `enabled`.
        if (!child->isVisible() || !child->isEnabled())
            continue;
        if (!child->contains(child->mapFromScene(scenePos)))
            continue;
        if (const Hit hit = search(child, scenePos, decide); hit.kind != Hit::None)
            return hit;
        if (child->inherits("QQuickOverlay") && childAt(child, scenePos))
            return {Hit::Blocked};
    }
    return decide(item);
}

// The item under `scenePos` that takes a swipe of `delta` on `axis`, or null when content under
// the pointer scrolls that way first. Wheel `notches` go only to an item that handles them: a
// swipe target without a wheelStepped handler (the thread list's row swipe, a stack's swipe back)
// took Shift+wheel and did nothing with it, and the list under the mouse no longer scrolled.
GesturesAttached *swipeTarget(QQuickItem *root, QPointF scenePos, Qt::Orientation axis,
                              QPointF delta, bool notches = false)
{
    const qreal along = axis == Qt::Horizontal ? delta.x() : delta.y();
    return search(root, scenePos, [&](QQuickItem *item) -> Hit {
               if (flickableMoves(item, axis, along))
                   return {Hit::Blocked};
               GesturesAttached *g = attachedTo(item);
               if (!g || (notches && !g->takesNotches()))
                   return {};
               if (g->scrollsFirst(delta))
                   return {Hit::Blocked};
               g->startAt(scenePos);
               return g->allowsSwipe(axis, delta) ? Hit{Hit::Found, g} : Hit{};
           })
            .target;
}

GesturesAttached *zoomTarget(QQuickItem *root, QPointF scenePos)
{
    return search(root, scenePos, [&](QQuickItem *item) -> Hit {
               GesturesAttached *g = attachedTo(item);
               if (!g || !g->zoom())
                   return {};
               g->startAt(scenePos);
               return {Hit::Found, g};
           })
            .target;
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
        // A mouse notch is an event from a wheel device (source NotSynthesized), whatever phase
        // or deltas it carries: the Wayland plugin stamps ScrollUpdate on every event until an
        // axis_stop it never got (the pointer left the window mid-scroll), macOS gives a wheel a
        // pixel delta (its line width estimate), and a notch read as a touchpad then stepped
        // nothing. A ScrollBegin or ScrollEnd has no delta at all.
        const bool notch = event->source() == Qt::MouseEventNotSynthesized
                && event->phase() != Qt::ScrollBegin && event->phase() != Qt::ScrollEnd;
        return notch ? sidewaysNotches(event) : touchpadScroll(event);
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
            // A scroll whose begin the window never got (see wheel()) begins at its first move.
            if (m_scroll == Scroll::Idle)
                begin(event->scenePosition());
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
            GesturesAttached *target = swipeTarget(m_window->contentItem(), m_scenePos, m_axis, along);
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
        const QPointF at = event->scenePosition();
        GesturesAttached *target =
                swipeTarget(m_window->contentItem(), at, Qt::Horizontal, QPointF(dx, 0), true);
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
        GesturesAttached *target = zoomTarget(m_window->contentItem(), event->scenePosition());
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
            m_pinch = zoomTarget(m_window->contentItem(), event->scenePosition());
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

void GesturesAttached::startAt(QPointF scenePos)
{
    const QPointF at = m_item ? m_item->mapFromScene(scenePos) : QPointF();
    if (at == m_startPosition)
        return;
    m_startPosition = at;
    Q_EMIT startPositionChanged();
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

bool GesturesAttached::takesNotches() const
{
    return isSignalConnected(QMetaMethod::fromSignal(&GesturesAttached::wheelStepped));
}

GesturesAttached *Gestures::qmlAttachedProperties(QObject *object)
{
    return new GesturesAttached(object);
}
