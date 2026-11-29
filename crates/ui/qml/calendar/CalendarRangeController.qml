import QtQuick
import Hyperbox.Ui

// The one way the calendar changes range, view or data (calendar.md M1–M7, M11–M15; ADR 0012).
// What the person asks for (a mode, a date, the first day of the data) changes at once; what is
// on the screen, `frame`, changes when the model has the data for it. The old frame holds until then, and one
// motion takes the views to the new frame:
//   a step of up to one range: the strip slides (M1); a longer jump: a push and fade (M2);
//   a swipe: the strip follows and is adopted where it rests (M3); Day, Week and Month cross-fade
//   (M5); a new scope fades over the old (M6); an in-place change animates its events (M7, M11,
//   M12, M14). A key that repeats, a first frame or a hidden page shows the frame at once.
//   frame: { mode, start, first, days, viewDate, data, motion }
QtObject {
    id: controller

    // The calendar model: loadWeek, loadMonth, weekJson, loading; cachedRange and prefetch when it
    // has them (layout ahead).
    required property var model
    // The Day and Week views (CalendarRangeView) and the Month view (a CalendarStrip of months).
    required property Item range
    required property Item month
    property int firstDay: 1
    property string scope: ""
    property var hidden: []
    // Off (a hidden page): frames show with no motion.
    property bool active: true
    property var frame: ({ mode: "week", start: new Date(), first: 0, days: 7, viewDate: new Date(), data: {}, motion: "" })
    // The frame that the sidebar follows: it changes when a slide lands (M1, M3).
    property var band: frame
    property var pending: null
    // How the next frame that nobody asked for (the model reloaded by itself) animates.
    property string nextKind: "refresh"
    readonly property bool moving: range.moving || month.moving
    // A new frame is on the screen; `update` is an in-place change of the same range.
    signal committed(var next, var old, bool update)

    function utcDay(value) { return Date.UTC(value.getFullYear(), value.getMonth(), value.getDate()) }
    function addDays(value, offset) { return new Date(value.getFullYear(), value.getMonth(), value.getDate() + offset, 12) }
    function daysBetween(from, to) { return Math.round((utcDay(to) - utcDay(from)) / 86400000) }
    function weekOf(value) { return addDays(value, -((value.getDay() - firstDay + 7) % 7)) }
    function dataStart(viewMode, value) { return weekOf(viewMode === "month" ? new Date(value.getFullYear(), value.getMonth(), 1, 12) : value) }
    function key(value) { return Qt.formatDate(value, "yyyy-MM-dd") }
    function hiddenJson() { return JSON.stringify(hidden) }
    function isUpdate(kind) { return ["refresh", "calendars", "delete", "create", "move"].includes(kind) }
    function cachedData(from, blockMode) {
        if (typeof model.cachedRange !== "function") return null
        const json = model.cachedRange(key(from), blockMode, scope, hiddenJson())
        if (!json) return null
        try { return JSON.parse(json) } catch (e) { return null }
    }
    // The ranges on both sides are laid out ahead, so a step never waits.
    function prefetchAround(f) {
        if (typeof model.prefetch !== "function" || !f.data.startDate) return
        for (const side of [-1, 1]) {
            const from = f.mode === "month"
                ? dataStart("month", new Date(f.viewDate.getFullYear(), f.viewDate.getMonth() + side, 1, 12))
                : addDays(f.start, side * 7)
            model.prefetch(key(from), f.mode === "month" ? "month" : "week", scope, hiddenJson())
        }
    }

    // Asks for the frame of `ask`: { mode, date, start } (start: the first day of the data, a week
    // start or any day after a swipe). `kind` says what changed: a range or view (navigation),
    // "scope", "shift" or "adopt" (a swipe), or an in-place change. An in-place reload keeps a
    // navigation that is in flight.
    function request(kind, immediate, ask) {
        if (pending && isUpdate(kind) && !isUpdate(pending.kind)) kind = pending.kind
        const mode = ask.mode, date = ask.date
        const from = mode === "day" ? weekOf(date) : ask.start
        const req = { kind: kind, immediate: immediate, mode: mode, start: from,
                      first: mode === "day" ? daysBetween(from, date) : 0, days: mode === "day" ? 1 : 7, viewDate: date }
        pending = req
        // A layout made ahead does not know of a change just written: only navigation uses it.
        const cached = !isUpdate(kind) ? cachedData(from, mode === "month" ? "month" : "week") : null
        if (cached) commit(req, cached)
        if (mode === "month") model.loadMonth(key(from), scope, hiddenJson())
        else model.loadWeek(key(from), scope, hiddenJson())
        // A model that answers at once (the tests' fakes) may not change its text.
        if (pending === req && !model.loading) commit(req, null)
    }
    // The frame beside the one on the screen, for a swipe (M3).
    function neighbour(side) {
        const f = frame
        if (f.mode === "day" && f.first + side >= 0 && f.first + side < 7)
            return Object.assign({}, f, { first: f.first + side, motion: "" })
        const from = addDays(f.start, side * 7)
        const data = cachedData(from, "week") ?? { startDate: key(from), events: [] }
        return { mode: f.mode, start: from, first: f.mode === "day" ? (side > 0 ? 0 : 6) : 0, days: f.days,
                 viewDate: addDays(f.viewDate, side * f.days), data: data, motion: "" }
    }
    function takeNextKind() {
        const kind = nextKind
        nextKind = "refresh"
        return kind
    }
    // The model's answer: from `json` (text or parsed), or its weekJson.
    function commit(req, json) {
        if (pending === req) pending = null
        let data = json
        if (data === null || typeof data === "string") {
            try { data = JSON.parse(data ?? (model.weekJson || "{}")) } catch (e) { data = {} }
        }
        // An answer for another range is stale.
        if (data.startDate && data.startDate !== key(req.start)) return
        const old = frame
        const next = { mode: req.mode, start: req.start, first: req.first, days: req.days,
                       viewDate: req.viewDate, data: data, motion: "" }
        const update = isUpdate(req.kind)
        const instant = req.immediate || !old.data.startDate || !active
        // The sidebar follows a slide when it lands, and anything else at once.
        let slides = false
        frame = next
        if (req.kind === "adopt" && next.mode !== "month" && old.mode === next.mode) {
            range.adopt(next)
        } else if (next.mode !== old.mode) {
            showView(next, old, instant)
        } else if (next.mode === "month") {
            const months = (next.viewDate.getFullYear() - old.viewDate.getFullYear()) * 12 + next.viewDate.getMonth() - old.viewDate.getMonth()
            if (instant) month.show(next)
            else if (update && !months) { next.motion = req.kind; month.update(next) }
            else if (req.kind === "scope") month.fadeOver(next)
            else if (!months) month.update(next)
            else if (Math.abs(months) === 1) { slides = true; month.slide(next, months * month.width) }
            else month.jump(next, Math.sign(months))
        } else {
            const shift = daysBetween(addDays(old.start, old.first), addDays(next.start, next.first))
            if (instant) range.show(next)
            else if (!shift && update) { next.motion = req.kind; range.update(next) }
            else if (req.kind === "scope") range.fadeOver(next)
            else if (!shift) range.update(next)
            else if (Math.abs(shift) <= next.days) { slides = true; range.slide(next, shift * range.front.colWidth) }
            else range.jump(next, Math.sign(shift))
        }
        if (!slides && !(update && moving)) band = next
        if (!update) prefetchAround(next)
        committed(next, old, update)
    }
    // M5: Day and Week cross-fade their panes; Month and the range views cross-fade as views,
    // and both views stay alive.
    function showView(next, old, instant) {
        const toMonth = next.mode === "month"
        const incoming = toMonth ? month : range
        const outgoing = toMonth ? range : month
        viewFade.stop()
        if (!toMonth && old.mode !== "month" && !instant && range.front) {
            range.crossFade(next)
            return
        }
        if (toMonth) month.show(next)
        else range.show(next)
        incoming.visible = true
        incoming.z = 1
        outgoing.z = 0
        if (instant || !outgoing.visible) {
            outgoing.visible = false
            incoming.opacity = 1
            return
        }
        incoming.opacity = 0
        fadeIn.target = incoming
        fadeOut.target = outgoing
        viewFade.start()
    }
    readonly property ParallelAnimation viewFade: ParallelAnimation {
        onFinished: fadeOut.target.visible = false
        OpacityAnimator {
            id: fadeOut
            from: 1; to: 0; duration: Theme.fade(Theme.duration.base)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
        }
        OpacityAnimator {
            id: fadeIn
            from: 0; to: 1; duration: Theme.fade(Theme.duration.base)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
        }
    }
    readonly property Connections rangeSettled: Connections {
        target: controller.range
        function onSettled() { controller.band = controller.frame }
    }
    readonly property Connections monthSettled: Connections {
        target: controller.month
        function onSettled() { controller.band = controller.frame }
    }
    readonly property Connections answers: Connections {
        target: controller.model
        ignoreUnknownSignals: true
        function onWeekJsonChanged() {
            const f = controller.frame
            if (controller.pending) controller.commit(controller.pending, controller.model.weekJson)
            else if (f.data.startDate)
                controller.commit({ kind: controller.takeNextKind(), mode: f.mode, start: f.start, first: f.first, days: f.days, viewDate: f.viewDate },
                                  controller.model.weekJson)
        }
        function onLoadingChanged() {
            if (!controller.model.loading && controller.pending) controller.commit(controller.pending, controller.model.weekJson)
        }
    }
}
