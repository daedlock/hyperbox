import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The time slot of your own message on its way (MessageCard
// `sendStatus`, SendStatus): each status shows its words with its Accessible name, and a change is
// heard once (Not sent at once, never the time); at rest the slot is as wide as its words, and the
// time is the card's own MailTimestamp, to the pixel; at reduced motion the width is at its end at
// once and the plane does not bob.
Item {
    id: test
    width: 760
    height: 400
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, pred) {
        if (!item) return null
        if (pred(item)) return item
        for (const child of item.children) {
            const found = find(child, pred)
            if (found) return found
        }
        return null
    }
    // Every animation that `item` and the items under it hold, groups opened up.
    function animations(item) {
        const found = []
        const open = a => {
            found.push(a)
            if (a instanceof ParallelAnimation || a instanceof SequentialAnimation)
                for (let i = 0; i < a.animations.length; i++) open(a.animations[i])
        }
        const walk = it => {
            for (let i = 0; i < it.data.length; i++) {
                const d = it.data[i]
                if (d instanceof Animation) open(d)
                else if (d instanceof Item) walk(d)
            }
        }
        walk(item)
        return found
    }
    // The running top-level animations under `item`.
    function running(item) {
        const top = []
        const walk = it => {
            for (let i = 0; i < it.data.length; i++) {
                const d = it.data[i]
                if (d instanceof Animation && d.running) top.push(d)
                else if (d instanceof Item) walk(d)
            }
        }
        walk(item)
        return top
    }

    readonly property real sentAt: 1800000000
    readonly property Item status: card.sendStatusItem
    readonly property Item plainTime: find(plain, i => i instanceof MailTimestamp)
    property var heard: []

    MessageCard {
        id: card
        x: 20
        y: 20
        width: 680
        from: "You"
        email: "to Lina, Omar, Sara"
        canReplyAll: true
        sendTime: test.sentAt
    }
    // A card as the reader draws your own sent message: its time, the same instant.
    MessageCard {
        id: plain
        x: 20
        y: 200
        width: 680
        from: "You"
        email: "to Lina, Omar, Sara"
        canReplyAll: true
        time: Format.displayTime(test.sentAt)
        exactTime: Format.exactTime(test.sentAt)
    }

    // The face on show and the face that leaves, and their parts.
    function face(shown) {
        return test.status.children.filter(c => c.status !== undefined && c.status !== "").find(c => (c === test.status.shown) === shown) ?? null
    }
    function named(face, name) { return find(face, i => i instanceof Icon && i.name === name && i.visible) }

    TestResult { id: result }
    // TestResult.grabImage takes an item's place in its parent as its place in the window: the
    // probes sit at the top over the parts they grab.
    Item { id: probeA }
    Item { id: probeB }
    // Where an item's box is, without its own transform (a Label moves its glyphs to the CSS baseline).
    function place(item, to) { return item.parent.mapToItem(to, item.x, item.y) }
    function grab(probe, item) {
        const p = place(item, test)
        probe.x = p.x
        probe.y = p.y
        probe.width = item.width
        probe.height = item.height
        return result.grabImage(probe)
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "a card of your own message, sending", then: () => {
                  check(test.status === null && test.find(card, i => i instanceof SendStatus) === null,
                        "a card with no send status makes no SendStatus")
                  card.sendStatus = "sending"
                  test.status.announced.connect((text, assertive) => test.heard.push(text + (assertive ? "!" : "")))
              } },
            { what: "Sending shows and is heard once", until: () => test.status !== null && test.heard.length === 1,
              then: () => {
                  check(test.heard.join() === "Sending", "heard Sending, got " + test.heard)
                  check(test.status.Accessible.role === Accessible.StaticText && test.status.Accessible.name === "Sending",
                        "a status text named Sending, got " + test.status.Accessible.name)
                  check(test.named(test.face(true), "send") !== null, "the plane shows")
                  card.sendStatus = "retrying"
              } },
            { what: "Retrying", then: () => {
                  check(test.heard.join() === "Sending,Retrying", "heard Retrying once, got " + test.heard)
                  check(test.status.Accessible.name === "Retrying", "named Retrying")
                  card.sendStatus = "sent"
              } },
            { what: "Sent: the check shows", then: () => {
                  check(test.heard.join() === "Sending,Retrying,Sent", "heard Sent once, got " + test.heard)
                  const glyph = test.find(test.face(true), i => i instanceof SendGlyph && i.visible)
                  check(glyph && glyph.name === "check" && Qt.colorEqual(glyph.color, Theme.success), "the check shows, in success")
              } },
            { what: "Sent at rest", until: () => test.running(test.status).length === 0,
              then: () => {
                  check(test.status.width === test.face(true).implicitWidth, "the slot rests at the width of its words")
                  card.sendStatus = "time"
              } },
            { what: "the time: not heard", until: () => test.running(test.status).length === 0, then: () => {
                  check(test.heard.join() === "Sending,Retrying,Sent", "the time is not heard, got " + test.heard)
                  check(test.status.Accessible.ignored, "the slot leaves the time to its MailTimestamp")
                  const stamp = test.find(test.face(true), i => i instanceof MailTimestamp)
                  check(stamp.text === test.plainTime.text && stamp.exactTime === test.plainTime.exactTime && stamp.exactTime !== "",
                        "the time and its tooltip of the card's own: " + stamp.text + " / " + test.plainTime.text)
                  check(test.status.width === test.plainTime.width && test.status.height === test.plainTime.height,
                        "the slot is as large as the MailTimestamp: " + test.status.width + "x" + test.status.height
                        + " and " + test.plainTime.width + "x" + test.plainTime.height)
                  const a = test.place(test.status, card), b = test.place(test.plainTime, plain)
                  check(a.x === b.x && a.y === b.y, "in the same place on its card: " + a.x + "," + a.y + " and " + b.x + "," + b.y)
                  const mine = test.grab(probeA, test.status), theirs = test.grab(probeB, test.plainTime)
                  check(mine.width === theirs.width && mine.width > 0 && mine.equals(theirs),
                        "at rest the time slot draws as the MailTimestamp, to the pixel")
                  card.sendStatus = "failed"
              } },
            { what: "Not sent: the width at once", then: () => {
                  check(test.heard.join() === "Sending,Retrying,Sent,Not sent!", "Not sent is heard at once, got " + test.heard)
                  check(test.status.Accessible.name === "Not sent" && !test.status.Accessible.ignored, "named Not sent")
                  check(test.status.implicitWidth === test.face(true).implicitWidth, "the width is at its end at once")
                  check(test.named(test.face(true), "alert") !== null, "the alert shows")
              } },
            { what: "the crossfade ends", until: () => test.running(test.status).length === 0, then: () => {
                  card.sendStatus = "sending"
              } },
            { what: "no bob at reduced motion", then: () => {
                  const bob = test.animations(test.face(true)).find(a => a.loops < 0)
                  check(!bob.running, "the plane is still at reduced motion")
                  card.sendStatus = ""
              } },
            { what: "back to the time of every card", then: () => {
                  const own = test.status.parent.children.find(i => i instanceof MailTimestamp)
                  check(!test.status.visible && own.visible, "no status: the card's own time")
                  check(test.heard.join() === "Sending,Retrying,Sent,Not sent!,Sending", "each status was heard once, got " + test.heard)
              } },
        ]
    }
}
