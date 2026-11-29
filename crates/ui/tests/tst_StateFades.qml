import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. State colors (StateFade) with a real pointer and motion on: hover
// and press show their color at once, and leaving eases back over duration-fast. A duration bound
// to the state alone raced the color binding and faded the hover color in (HB-052). In every
// theme, the fade out stays between its two ends as seen on the surface: a fade to clear black
// passed through a gray darker than the pressed fill in the light themes (HB-098).
// (Switch, Checkbox, Segmented and TextField: tst_Inputs pointerStates.)
Item {
    id: root

    // Holds hyperbox-capture open until the eased colors are back at rest.
    property bool busy: true

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    // Two colors look the same: equal, or both clear.
    function same(a, b) {
        const x = Qt.color(a), y = Qt.color(b)
        return Qt.colorEqual(x, y) || (x.a === 0 && y.a === 0)
    }
    // The luminance of `c` drawn on the surface.
    function seen(color) {
        const c = Qt.color(color), bg = Theme.surface
        const mix = k => c.a * c[k] + (1 - c.a) * bg[k]
        return 0.2126 * mix("r") + 0.7152 * mix("g") + 0.0722 * mix("b")
    }

    TestEvent { id: events }

    ColumnLayout {
        // Leaves an empty corner at (1, 1) for the pointer to leave to.
        x: 40
        y: 40
        spacing: 8
        Button { id: button; text: "Archive" }
        IconButton { id: iconButton; text: "Archive"; icon.name: "archive" }
        RailItem { id: rail; text: "Inbox"; icon.name: "inbox" }
        ThreadRow { id: row; Layout.preferredWidth: 480; from: "Dana Fikri"; subject: "Trip"; time: "9:41" }
        SearchField { id: search; Layout.preferredWidth: 240 }
        // The resizer anchors itself to a pane's border.
        Item {
            Layout.preferredWidth: 40
            Layout.preferredHeight: 80
            PaneResizer { id: resizer; from: 200; to: 600; value: 300; shownValue: 300 }
        }
    }

    // Each control: the item and property that show its state color, and that color at rest, on
    // hover and pressed (none: the press is not a state of its own here).
    readonly property var cases: [
        { name: "Button", control: button, fill: () => button.background.color,
          rest: "transparent", hover: button.hoverFill, pressed: button.pressedFill },
        { name: "IconButton", control: iconButton, fill: () => iconButton.background.color,
          rest: "transparent", hover: iconButton.hoverFill, pressed: iconButton.pressedFill },
        { name: "RailItem", control: rail, fill: () => rail.background.color,
          rest: "transparent", hover: Theme.surfaceHover, pressed: Theme.surfacePressed },
        { name: "ThreadRow", control: row, fill: () => row.background.color,
          rest: "transparent", hover: Theme.surfaceHover, pressed: Theme.surfacePressed },
        // A press focuses the field, which keeps the accent border after the pointer leaves.
        { name: "SearchField", control: search, fill: () => search.background.border.color,
          rest: "transparent", hover: Theme.controlOff },
        { name: "PaneResizer", control: resizer, fill: () => resizer.background.children[0].color,
          rest: "transparent", hover: Theme.controlOff, pressed: Theme.accentSolid },
    ]

    function leave() {
        check(events.mouseMove(root, 1, 1, -1, Qt.NoButton, Qt.NoModifier), "the pointer leaves")
    }

    property int theme: 0
    // While the fades run: the lowest and highest luminance each control showed, per case name.
    property var seenRange: ({})
    property bool watching: false
    FrameAnimation {
        running: root.watching
        onTriggered: {
            for (const c of root.cases) {
                const l = root.seen(c.fill())
                const r = root.seenRange[c.name] ?? { lo: l, hi: l }
                root.seenRange[c.name] = { lo: Math.min(r.lo, l), hi: Math.max(r.hi, l) }
            }
        }
    }

    function run() {
        Theme.motionScale = 1
        Theme.current = Theme.themes[theme]
        seenRange = {}
        for (const c of cases) {
            check(same(c.fill(), c.rest), `${c.name}: rest is ${c.rest}, got ${c.fill()}`)
            const [x, y] = [c.control.width / 2, c.control.height / 2]
            check(events.mouseMove(c.control, x, y, -1, Qt.NoButton, Qt.NoModifier), `${c.name}: the pointer moves over it`)
            check(same(c.fill(), c.hover), `${c.name}: hover shows ${c.hover} at once, got ${c.fill()}`)
            if (c.pressed !== undefined) {
                check(events.mousePress(c.control, x, y, Qt.LeftButton, Qt.NoModifier, -1), `${c.name}: pressed`)
                check(same(c.fill(), c.pressed), `${c.name}: pressed shows ${c.pressed} at once, got ${c.fill()}`)
                check(events.mouseRelease(c.control, x, y, Qt.LeftButton, Qt.NoModifier, -1), `${c.name}: released`)
                check(same(c.fill(), c.hover), `${c.name}: the release shows hover again at once, got ${c.fill()}`)
            }
            leave()
            check(!same(c.fill(), c.rest), `${c.name}: leaving does not jump to rest; it eases back`)
            // The ends of this fade as seen: hover, then rest.
            c.ends = [seen(c.hover), seen(c.rest)]
        }
        watching = true
        settled.start()
    }

    // duration-fast is 90 ms; this leaves room for slow frames under load.
    Timer {
        id: settled
        interval: 600
        onTriggered: {
            root.watching = false
            const theme = Theme.current
            for (const c of root.cases) {
                root.check(root.same(c.fill(), c.rest), `${theme} ${c.name}: back at rest after the fade, got ${c.fill()}`)
                const r = root.seenRange[c.name]
                const lo = Math.min(c.ends[0], c.ends[1]) - 0.004, hi = Math.max(c.ends[0], c.ends[1]) + 0.004
                root.check(r && r.lo >= lo && r.hi <= hi,
                           `${theme} ${c.name}: the fade stays between hover and rest, saw ${r ? r.lo.toFixed(3) + "–" + r.hi.toFixed(3) : "nothing"}, ends ${lo.toFixed(3)}–${hi.toFixed(3)}`)
            }
            if (++root.theme < Theme.themes.length) {
                root.run()
                return
            }
            Theme.motionScale = 0
            Theme.current = Theme.themes[0]
            root.busy = false
        }
    }

    // The first frames are slow while everything loads.
    Timer {
        running: true
        interval: 100
        onTriggered: root.run()
    }
}
