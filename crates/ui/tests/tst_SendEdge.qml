import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// A message's edge light draws each mode as the design's CSS does: the still frames of
// fixtures/send-edge-<theme>.png (rendered by headless Chrome, send-edge.py) on cards and the
// pill, the band at its place in the stills, the seal at its peak and part way out. Off the
// cards' antialiased corners: within 2/255 inside, 4/255 on the 1 px ring and in the halo. Then a
// card's edge lives as long as its light: made at a change to a mode, kept while it fades or
// seals, gone after; a card made after the send left shows none.
Item {
    id: test
    readonly property bool busy: driver.busy

    // The grid of send-edge.py: 300 x 100 cards and a 300 x 40 pill, 40 px apart, 24 px in.
    // [mode, band, stillness, ring opacity, phase, seal, pill]; the band at background-position
    // 34 % (30 % on the pill): phase = (1.2 - position) / 1.4.
    readonly property var frames: [
        ["sending", 1, 0, 1, (1.2 - 0.34) / 1.4, 0, false],
        ["queued", 0.5, 0, 1, (1.2 - 0.34) / 1.4, 0, false],
        ["still", 0, 1, 1, 0, 0, false],
        ["failed", 0, 0, 1, 0, 0, false],
        ["sending", 0, 0, 0, 0, 1, false],
        ["sending", 0, 0, 0, 0, 1.4, false],
        ["sending", 1, 0, 1, (1.2 - 0.30) / 1.4, 0, true],
        ["failed", 0, 0, 1, 0, 0, true],
    ]
    function cell(i) {
        const pill = frames[i][6]
        return Qt.rect(24 + (i % 2) * 340, 24 + Math.floor(i / 2) * 140, 300, pill ? 40 : 100)
    }

    Rectangle { anchors.fill: parent; color: Theme.canvas }
    Item {
        id: grid
        anchors.fill: parent
        Repeater {
            id: cells
            model: test.frames.length
            delegate: Surface {
                required property int index
                readonly property rect at: test.cell(index)
                readonly property Item edge: light
                x: at.x
                y: at.y
                width: at.width
                height: at.height
                level: Theme.shadow.card
                radius: test.frames[index][6] ? Theme.radiusXl : Theme.radiusLg
                color: Theme.surfaceCard
                SendEdge {
                    id: light
                    anchors.fill: parent
                    radius: test.frames[index][6] ? Theme.radiusXl : Theme.radiusLg
                    mode: test.frames[index][0]
                }
            }
        }
    }
    Image {
        id: reference
        visible: false
        smooth: false
    }
    // A card whose edge the app sets.
    MessageCard {
        id: card
        x: 40
        y: 620
        width: 500
        height: implicitHeight
        visible: false
        from: "You"
        time: "09:44"
    }
    Component {
        id: sentCard
        MessageCard { from: "You"; time: "09:44"; edge: "sent" }
    }
    TestResult { id: result }

    function effectOf(edge) {
        for (let i = 0; i < edge.data.length; i++)
            if (edge.data[i] instanceof ShaderEffect) return edge.data[i]
        return null
    }
    function still() {
        for (let i = 0; i < frames.length; i++) {
            const fx = effectOf(cells.itemAt(i).edge), f = frames[i]
            fx.band = f[1]
            fx.stillness = f[2]
            fx.ringOpacity = f[3]
            fx.phase = f[4]
            fx.seal = f[5]
        }
    }
    function settled() {
        for (let i = 0; i < frames.length; i++) {
            const edge = cells.itemAt(i).edge
            for (let j = 0; j < edge.data.length; j++)
                if (edge.data[j] instanceof Animation && edge.data[j].running) return false
        }
        return true
    }
    // The worst difference per part of each cell: inside, on the ring, outside (the halo); the
    // corners' antialiased arcs are skipped.
    function compare(mine, theirs, theme) {
        for (let i = 0; i < frames.length; i++) {
            const c = cell(i), r = frames[i][6] ? Theme.radiusXl : Theme.radiusLg
            const worst = { inside: [0, ""], ring: [0, ""], outside: [0, ""] }
            for (let y = c.y - 16; y < c.y + c.height + 16; y++) {
                for (let x = c.x - 16; x < c.x + c.width + 16; x++) {
                    const qx = Math.abs(x + 0.5 - c.x - c.width / 2) - c.width / 2 + r
                    const qy = Math.abs(y + 0.5 - c.y - c.height / 2) - c.height / 2 + r
                    const d = Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r
                    if (qx > 0 && qy > 0 && Math.abs(d + 0.5) < 2.5) continue
                    const part = d < -1.5 ? "inside" : d < 0.5 ? "ring" : "outside"
                    const off = Math.max(Math.abs(mine.red(x, y) - theirs.red(x, y)), Math.abs(mine.green(x, y) - theirs.green(x, y)),
                                         Math.abs(mine.blue(x, y) - theirs.blue(x, y)))
                    if (off > worst[part][0]) worst[part] = [off, x + "," + y + " " + mine.pixel(x, y) + " vs " + theirs.pixel(x, y)]
                }
            }
            const what = theme + " " + frames[i][0] + (frames[i][5] ? " seal " + frames[i][5] : "") + (frames[i][6] ? " pill" : "")
            check(worst.inside[0] <= 2, what + ": inside off by " + worst.inside[0] + " at " + worst.inside[1])
            check(worst.ring[0] <= 4, what + ": the ring off by " + worst.ring[0] + " at " + worst.ring[1])
            check(worst.outside[0] <= 4, what + ": outside off by " + worst.outside[0] + " at " + worst.outside[1])
        }
    }
    property var mine: null
    function check(ok, what) {
        if (!ok) driver.fail(what)
    }
    function frameSteps(theme) {
        return [
            { what: theme + ": the modes settle", then: () => Theme.current = theme },
            { what: theme + ": still frames", until: () => test.settled(), then: () => test.still() },
            { what: theme + ": grab the edges", then: () => {
                  test.mine = result.grabImage(test)
                  grid.visible = false
                  reference.source = "fixtures/send-edge-" + theme + ".png"
                  reference.visible = true
              } },
            { what: theme + ": the reference frames match", until: () => reference.status === Image.Ready,
              then: () => {
                  test.compare(test.mine, result.grabImage(test), theme)
                  reference.visible = false
                  grid.visible = true
              } },
        ]
    }

    StepDriver {
        id: driver
        timeout: 10000
        steps: [
            ...test.frameSteps("dark"),
            ...test.frameSteps("light"),
            { what: "a card's edge", then: () => {
                  Theme.current = "dark"
                  card.visible = true
                  test.check(test.edgeOf(card) === null, "a card with no edge makes no light")
                  card.edge = "sending"
              } },
            { what: "the light comes with the mode", until: () => test.edgeOf(card) !== null,
              then: () => {
                  test.check(test.edgeOf(card).mode === "sending", "the edge follows the card's mode")
                  card.edge = "sent"
              } },
            { what: "the seal plays, then the light goes", until: () => test.edgeOf(card) === null,
              then: () => card.edge = "queued" },
            { what: "a new mode makes it again", until: () => test.edgeOf(card)?.mode === "queued",
              then: () => card.edge = "" },
            { what: "no mode: the light fades and goes", until: () => test.edgeOf(card) === null,
              then: () => {
                  const later = sentCard.createObject(test, { x: 40, y: 620, width: 500 })
                  test.check(test.edgeOf(later) === null, "a card made after the send left has no light and plays no seal")
                  later.destroy()
              } },
        ]
    }
    function edgeOf(messageCard) {
        for (let i = 0; i < messageCard.children.length; i++) {
            const part = messageCard.children[i]
            if (part instanceof Loader && part.item instanceof SendEdge) return part.item
        }
        return null
    }
}
