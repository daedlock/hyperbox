import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. An account's dot and what it carries share one center, read from
// the drawn pixels: the chosen color's ring in ColorSwatches, the letter of a color in use, and the
// letter on an AccountMark's disc (the icon picker, the sidebar), at every text size, dark and light.
// The ring was half a pixel off (an odd ring centered on its own is rounded to one side) and the
// letter up to a pixel off (its line box was centered, not its ink). tst_DiscCenterScaled runs it at
// desktop scales of 1.25 and 1.5.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    readonly property real dpr: Window.window?.devicePixelRatio ?? 1
    // How far a center may be off, in logical px. The ring and its dot share one box, so their
    // centers agree to the antialiasing. A letter's ink snaps to whole device pixels, so its center
    // can sit half a pixel off each way; a centered line box put it a pixel off at 1x. At a desktop
    // scale the dot itself sits between device pixels, and only a gross error shows.
    readonly property real ringSlack: 0.25
    readonly property real letterSlack: dpr === 1 ? 1 : 1.3

    function check(ok, what) {
        if (!ok) driver.fail(what)
    }
    function swatch(i) {
        return swatches.contentItem.children[i]
    }
    function named(item, name) {
        if (item.objectName === name) return item
        for (const child of item.children) {
            const found = named(child, name)
            if (found) return found
        }
        return null
    }
    function rgb(c) {
        return [c.r * 255, c.g * 255, c.b * 255]
    }
    function near(img, x, y, c, from) {
        // How far the pixel has gone from `from` toward `c`, 0 … 1.
        const p = [img.red(x, y), img.green(x, y), img.blue(x, y)]
        const span = Math.hypot(c[0] - from[0], c[1] - from[1], c[2] - from[2])
        const along = ((p[0] - from[0]) * (c[0] - from[0]) + (p[1] - from[1]) * (c[1] - from[1]) + (p[2] - from[2]) * (c[2] - from[2])) / span
        return along / span
    }
    // The center (device px) of what is drawn in `c` over `from` in `box` (logical, in test), at
    // the pixels `keep(x, y)` keeps. Each edge counts its antialiasing: a column of the ink that is
    // a third covered moves that edge by two thirds of a pixel, so a centered letter reads as
    // centered whichever way its stems fall on the pixel grid.
    function centerOf(img, box, c, from, keep) {
        const l = Math.floor(box.x * dpr), t = Math.floor(box.y * dpr)
        const r = Math.ceil((box.x + box.width) * dpr), b = Math.ceil((box.y + box.height) * dpr)
        const cols = new Array(r - l).fill(0), rows = new Array(b - t).fill(0)
        for (let y = t; y < b; y++) {
            for (let x = l; x < r; x++) {
                if (keep && !keep(x, y)) continue
                const cover = Math.max(0, Math.min(1, near(img, x, y, rgb(c), rgb(from))))
                cols[x - l] = Math.max(cols[x - l], cover)
                rows[y - t] = Math.max(rows[y - t], cover)
            }
        }
        const middle = cover => {
            const first = cover.findIndex(v => v > 0.15), last = cover.length - 1 - [...cover].reverse().findIndex(v => v > 0.15)
            return first < 0 ? NaN : (first + 1 - cover[first] + last + cover[last]) / 2
        }
        const x = middle(cols), y = middle(rows)
        return isNaN(x) || isNaN(y) ? null : { x: l + x, y: t + y }
    }
    function boxOf(item, grow) {
        const p = item.mapToItem(test, -grow, -grow)
        return Qt.rect(p.x, p.y, item.width + 2 * grow, item.height + 2 * grow)
    }
    function off(a, b) {
        return Math.max(Math.abs(a.x - b.x), Math.abs(a.y - b.y)) / dpr
    }
    // A dot's center from its pixels, the letter's ink in `ink` on it, and how far apart they are.
    function checkLetter(img, disc, ink, what) {
        const box = boxOf(disc, 0)
        const dot = centerOf(img, box, disc.color, Theme.surfaceCard)
        const r = disc.width / 2 * dpr - 1.5
        const inside = (x, y) => Math.hypot(x + 0.5 - dot.x, y + 0.5 - dot.y) < r
        const letter = centerOf(img, box, ink, disc.color, inside)
        check(dot && letter, what + ": the dot and its letter are drawn")
        const by = off(dot, letter)
        check(by <= letterSlack, what + ": the letter is " + by.toFixed(2) + " px off the dot's center ("
              + (letter.x - dot.x).toFixed(1) + ", " + (letter.y - dot.y).toFixed(1) + " device px)")
    }
    function checkAll(what) {
        const img = result.grabImage(test)
        // The chosen color: its ring around the dot, centered on it.
        const chosen = swatch(swatches.indexOf(swatches.value))
        const disc = named(chosen, "dot"), ring = named(chosen, "ring")
        check(ring.visible, what + ": the chosen color is ringed")
        const dot = centerOf(img, boxOf(disc, 0), disc.color, Theme.surfaceCard)
        const outside = (x, y) => Math.hypot(x + 0.5 - dot.x, y + 0.5 - dot.y) > (disc.width / 2 + 1) * dpr
        const around = centerOf(img, boxOf(disc, 6), Theme.fg, Theme.surfaceCard, outside)
        check(dot && around, what + ": the dot and its ring are drawn")
        const by = off(dot, around)
        check(by <= ringSlack, what + ": the ring is " + by.toFixed(2) + " px off the dot's center")
        // The colors in use carry their accounts' letters.
        for (let i = 0; i < swatches.count; i++) {
            const letter = named(swatch(i), "letter")
            if (letter.visible)
                checkLetter(img, named(swatch(i), "dot"), Theme.surfaceCard, what + ", swatch " + letter.text)
        }
        // The marks' discs, 14 px (the icon picker) and 28 px.
        for (const row of [marks, bigMarks]) {
            for (const mark of row.children) {
                if (mark.letter === undefined) continue
                const disc = mark.children.find(c => c.visible && c.width === mark.size && c.radius === mark.size / 2)
                checkLetter(img, disc, Theme.islands ? Theme.island : Theme.canvas, what + ", " + mark.size + " px mark " + mark.letter)
            }
        }
    }

    Rectangle { anchors.fill: parent; color: Theme.surfaceCard }
    // At a desktop scale the offscreen window draws only its bottom left 1280 x 800 device px.
    Column {
        anchors { left: parent.left; bottom: parent.bottom; margins: 40 }
        spacing: 16
        ColorSwatches {
            id: swatches
            label: "Color for Work"
            value: 3
            usedMarks: ({ 1: { letter: "G" }, 5: { letter: "Y" }, 7: { letter: "W" }, 9: { letter: "M" },
                          11: { letter: "F" }, 12: { letter: "A" } })
        }
        Row {
            id: marks
            spacing: 16
            Repeater {
                model: ["G", "Y", "W", "M", "F", "A", "J", "Q"]
                AccountMark { required property string modelData; required property int index; glyph: true; tone: index + 1; letter: modelData }
            }
        }
        Row {
            id: bigMarks
            spacing: 16
            Repeater {
                model: ["G", "Y", "W", "J"]
                AccountMark { required property string modelData; required property int index; glyph: true; size: 28; tone: index + 5; letter: modelData }
            }
        }
    }
    TestResult { id: result }

    StepDriver {
        id: driver
        steps: {
            const steps = []
            for (const theme of ["dark", "light"]) {
                for (const size of [["Smaller", 0.92], ["Default", 1], ["Larger", 1.125]]) {
                    const what = theme + ", " + size[0]
                    steps.push({ what: what, then: () => { Theme.current = theme; Theme.textScale = size[1] } })
                    steps.push({ what: what + " is laid out", then: () => test.checkAll(what) })
                }
            }
            return steps
        }
    }
}
