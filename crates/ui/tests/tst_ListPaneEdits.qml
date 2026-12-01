import QtQuick
import Hyperbox.Ui
import "support"

// A new search answer changes the rows with removals, moves up and inserts (the app's
// `edits`), and a group change of a kept row. After each answer every row the list shows is a
// row of the model, in its place: no row of the last answer stays on screen under the new ones.
// Also with the motions (a filter turned on or off, also when a new answer comes during it; a
// bulk action), which are the rows' own: a ListView transition, even a disabled one, broke this.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 360
    height: 700

    ListModel { id: threads }
    ListPane {
        id: pane
        anchors.fill: parent
        model: threads
        grouped: true
        groups: [{ key: "today", name: "", count: 0 }, { key: "yesterday", name: "", count: 0 },
                 { key: "week", name: "", count: 0 }, { key: "earlier", name: "", count: 0 }]
    }

    property int seed: 7
    function random() {
        seed = (seed * 1103515245 + 12345) % 2147483648
        return seed / 2147483648
    }
    // A thread's group follows its id; `shift` moves some threads to the next group, as the
    // date groups do when a day ends.
    function group(id, shift) {
        const keys = ["today", "yesterday", "week", "earlier"]
        const k = Math.min(3, Math.floor((200 - id) / 50) + (shift && id % 7 === 0 ? 1 : 0))
        return keys[k]
    }
    // A search answer: some of 200 threads, newest first.
    function answer(share, shift) {
        const out = []
        for (let id = 200; id > 0; --id)
            if (random() < share) out.push({ id: id, group: group(id, shift) })
        return out
    }
    function ids() {
        const out = []
        for (let i = 0; i < threads.count; ++i) out.push(threads.get(i).threadId)
        return out
    }
    // The model changes of the app's `edits` (thread_list_model/rows.rs), then the data changes.
    function apply(rows) {
        const wanted = new Set(rows.map(r => r.id))
        let order = ids()
        let i = order.length
        while (i > 0) {
            if (wanted.has(order[i - 1])) { --i; continue }
            const last = i - 1
            while (i > 0 && !wanted.has(order[i - 1])) --i
            threads.remove(i, last - i + 1)
            order.splice(i, last - i + 1)
        }
        const kept = new Set(order)
        i = 0
        while (i < rows.length) {
            if (!kept.has(rows[i].id)) {
                let n = 0
                while (i + n < rows.length && !kept.has(rows[i + n].id)) ++n
                const fresh = rows.slice(i, i + n).map(r => ({
                    threadId: r.id, from: "Sender " + r.id, subject: "Subject " + r.id, snippet: "Snippet",
                    time: "4 hr. ago", group: r.group, unread: r.id % 3 === 0 }))
                threads.insert(i, fresh)
                order.splice(i, 0, ...fresh.map(r => r.threadId))
                i += n
                continue
            }
            const j = order.indexOf(rows[i].id, i)
            if (j !== i) {
                threads.move(j, i, 1)
                order.splice(i, 0, order.splice(j, 1)[0])
            }
            ++i
        }
        for (let k = 0; k < rows.length; ++k)
            if (threads.get(k).group !== rows[k].group) threads.setProperty(k, "group", rows[k].group)
    }
    // Rows the list shows that are not the model's row at their index, or that overlap.
    function problems() {
        const view = pane.listView
        const items = new Set()
        for (let i = 0; i < threads.count; ++i) {
            const item = view.itemAtIndex(i)
            if (item) items.add(item)
        }
        const out = []
        const shown = []
        for (const child of view.contentItem.children) {
            if (child.pooled === undefined || child.pooled || !child.visible) continue
            // The current row lives on out of view.
            if (child.y + child.height <= view.contentY || child.y >= view.contentY + view.height) continue
            if (!items.has(child)) out.push("a row the list lost: " + child.from + " at y " + child.y)
            else shown.push(child)
            if (child.transform[0].y !== 0 || child.fold !== 1 || child.opacity !== 1)
                out.push("a row the motion left moved, folded or faded: " + child.from)
        }
        shown.sort((a, b) => a.y - b.y)
        for (let k = 1; k < shown.length; ++k)
            if (shown[k].y < shown[k - 1].y + shown[k - 1].height)
                out.push("rows overlap: " + shown[k - 1].from + " and " + shown[k].from)
        for (let i = 0; i < threads.count; ++i) {
            const item = view.itemAtIndex(i)
            if (item && item.from !== "Sender " + threads.get(i).threadId)
                out.push("row " + i + " shows " + item.from)
        }
        return out
    }
    property int round: 0
    property real settled: 0
    // A filter turned on keeps some of the rows; turned off, it brings others back.
    function filtered(on) {
        const now = ids()
        const keep = new Set(on ? now.filter(() => random() < 0.6) : now.concat(answer(0.3, false).map(r => r.id)))
        const out = []
        for (let id = 200; id > 0; --id)
            if (keep.has(id)) out.push({ id: id, group: group(id, false) })
        return out
    }
    // A bulk action: some rows in view fade and fold, then leave the model.
    function bulk() {
        const top = Math.max(0, pane.topRow())
        pane.leavingThreads = [0, 2, 3, 7].map(k => threads.get(Math.min(threads.count - 1, top + k)).threadId)
        settled = Date.now() + Theme.duration.exit + Theme.duration.base + 100
    }
    function bulkDone() {
        const gone = new Set(pane.leavingThreads)
        apply(ids().filter(id => !gone.has(id)).map(id => ({ id: id, group: group(id, false) })))
        pane.leavingThreads = []
    }
    function step(kind) {
        const found = problems()
        if (found.length) driver.fail("answer " + round + ": " + found.slice(0, 4).join("; "))
        ++round
        pane.filterMotion = kind !== "answer"
        apply(kind === "answer" ? answer(0.15 + random() * 0.6, round % 3 === 0) : filtered(kind === "on"))
        if (round % 4 === 1) pane.listView.contentY = random() * Math.max(0, pane.listView.contentHeight - pane.listView.height)
        // The rows that stay slide up into place; the rows that come back fade in.
        settled = Date.now() + (pane.filterMotion ? Theme.duration.exit + Theme.duration.base + 100 : 0)
    }
    function steps() {
        // The motions run (the test runs at motion-scale 0).
        const out = [{ what: "the first answer", then: () => { Theme.motionScale = 1; apply(answer(0.5, false)) } }]
        for (let k = 0; k < 150; ++k)
            out.push({ what: "a new answer", then: () => step("answer") })
        for (let k = 0; k < 18; ++k) {
            const kind = k % 3 === 1 ? "on" : k % 3 === 2 ? "off" : "answer"
            out.push({ what: kind === "answer" ? "a new answer" : "a filter turned " + kind, then: () => step(kind) })
            if (kind === "on") out.push({ what: "an answer during the motion", then: () => apply(answer(0.4, false)) })
            if (kind !== "answer") out.push({ what: "the motion ends", until: () => Date.now() > test.settled,
                                              then: () => { pane.filterMotion = false } })
        }
        for (let k = 0; k < 4; ++k) {
            out.push({ what: "a new answer", then: () => test.step("answer") })
            out.push({ what: "a bulk action", then: () => test.bulk() })
            out.push({ what: "the rows leave", until: () => Date.now() > test.settled, then: () => test.bulkDone() })
        }
        out.push({ what: "the last answer", then: () => step("answer") })
        out.push({ what: "motion back to off", then: () => { Theme.motionScale = 0 } })
        return out
    }
    StepDriver {
        id: driver
        timeout: 4000
        steps: test.steps()
    }
}
