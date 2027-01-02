import QtQuick
import Hyperbox

// Only presentation choices live here. Thread and message IDs are local SQLite keys.
QtObject {
    id: state
    property real threadId: -1
    readonly property int capacity: 32
    property var recent: []
    readonly property var current: recent.find(entry => entry.id === threadId) ?? null
    // The message with your draft reply under it (R11). A collapsed message does not show its draft, so
    // it opens when its thread opens, and when the draft comes later.
    property real draft: -1
    onDraftChanged: setChoice("open", draft, true)
    // A visit lasts from the thread's first observe until another thread is observed. The fold
    // plan (FoldRule) runs once per visit and is then frozen: new mail never folds a message you
    // can see. The visit follows observe, not threadId: a cached thread is observed before the
    // threadId binding updates, and a plan keyed to threadId was then dropped (real mail).
    property real observed: -1
    // The plan ({ items, open, unread }) of the thread on screen, or null until it is observed.
    readonly property var plan: current?.plan ?? null

    // Keep existing choices when flags change. New messages get the initial reader defaults.
    function observe(id, messages) {
        if (id < 0 || !messages.length) return
        const previous = recent.find(entry => entry.id === id)
        const fresh = !previous || observed !== id
        observed = id
        const unfolded = previous?.unfolded ?? {}
        const json = FoldRule.plan(JSON.stringify({
            messages: messages.map(m => ({ id: m.id, unread: m.unread })),
            draft: draft >= 0 ? draft : null,
            unfolded: Object.keys(unfolded).map(Number),
            frozen: fresh ? null : previous.plan
        }))
        const plan = json ? JSON.parse(json)
            : { items: messages.map(m => ({ kind: "message", id: m.id })), open: [messages[messages.length - 1].id], unread: [] }
        const planOpen = new Set(plan.open)
        // A message that folds again is collapsed when you unfold it.
        const folded = new Set(fresh ? [].concat(...plan.items.filter(item => item.kind === "fold").map(item => item.ids)) : [])
        const open = {}, details = {}, folds = {}
        for (const message of messages) {
            const key = message.id
            open[key] = folded.has(key) ? false : (fresh && key === draft) || (previous?.open[key] ?? planOpen.has(key))
            if (previous?.details[key]) details[key] = true
            if (previous?.folds[key]) folds[key] = previous.folds[key]
        }
        recent = [{ id, open, details, folds, unfolded, plan }, ...recent.filter(entry => entry.id !== id).slice(0, capacity - 1)]
    }

    function setChoice(field, message, value) {
        const entry = current
        if (!entry || !(message in entry.open)) return
        const choices = Object.assign({}, entry[field], { [message]: value })
        recent = recent.map(item => item === entry ? Object.assign({}, entry, { [field]: choices }) : item)
    }

    // Messages you showed from a fold: rows, collapsed, until the thread leaves the recent threads.
    function unfold(ids) {
        const entry = current
        if (!entry) return
        const unfolded = Object.assign({}, entry.unfolded)
        const open = Object.assign({}, entry.open)
        for (const id of ids) {
            unfolded[id] = true
            open[id] = false
        }
        recent = recent.map(item => item === entry ? Object.assign({}, entry, { unfolded, open }) : item)
    }
}
