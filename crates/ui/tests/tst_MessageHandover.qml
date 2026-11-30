import QtQuick
import Hyperbox.Ui
import "support"

// A card's header parts that share a place never show together while it opens or closes: the
// collapsed snippet and the recipients line (and Reply, More) hand over at `handOver`. The snippet
// keeps its collapsed width, so its elision does not move. Closing, the body is gone before the
// snippet comes back, so the snippet never shows over the body's first line.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 600
    height: 400

    MessageCard {
        id: card
        width: 560
        from: "Ari Dale"
        time: "09:41"
        email: "to you"
        snippet: "Lunch is at noon, and the table is booked for six people near the window."
        collapsed: true
        bodyComponent: Component { Item { implicitHeight: 160 } }
    }

    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }
    function find(item, predicate) {
        for (const child of item.children) {
            if (predicate(child)) return child
            const found = find(child, predicate)
            if (found) return found
        }
        return null
    }
    // The opacity an item shows with: its own and its parents' in the card.
    function shown(item) {
        let o = 1
        for (let p = item; p && p !== card; p = p.parent) o *= p.visible ? p.opacity : 0
        return o
    }
    property real collapsedWidth: 0

    function at(t, collapsing) {
        const snippet = find(card, c => c instanceof Label && c.text === card.snippet)
        const recipients = find(card, c => c.text === card.email && c.trailingIcon !== undefined)
        const body = find(card, c => c.objectName === "messageBodyLoader")
        if (!snippet || !recipients || !body) return check(false, "the card has its parts")
        const s = shown(snippet), r = shown(recipients), b = shown(body)
        const where = (collapsing ? "closing" : "opening") + " at " + t.toFixed(2)
        check(s === 0 || r === 0, `snippet ${s} and recipients ${r} both show, ${where}`)
        // Within the layout's rounding: an elision moves by a glyph (about 6 px), not by a pixel.
        check(Math.abs(snippet.width - collapsedWidth) < 1, `the snippet keeps its width, ${where}: ${snippet.width} against ${collapsedWidth}`)
        if (collapsing) check(s === 0 || b === 0, `snippet ${s} and body ${b} both show, ${where}`)
    }

    StepDriver {
        id: driver
        // One step per point of the motion: each waits for the layout, as a frame does.
        steps: {
            const list = [{ what: "collapsed", then: () => {
                Theme.motionScale = 0
                test.collapsedWidth = test.find(card, c => c instanceof Label && c.text === card.snippet).width
            } }]
            for (const collapsing of [false, true]) {
                for (let i = 1; i < 20; i++) {
                    const t = i / 20
                    list.push({ what: "move to " + t, then: () => { card.collapsed = collapsing; card.openness = t } })
                    list.push({ what: "check " + t, then: () => test.at(t, collapsing) })
                }
            }
            return list
        }
    }
}
