import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. A closed calendar group shows five colors, or three when its name
// is cut, then "+N". Fewer colors widen the name: a count bound to the cut name showed five again,
// cut the name, and looped in the layout's polish (the app froze in Calendar). Here the panel is
// narrowed and widened across that edge, 2 px a step: every step must lay out, and the head must
// never show five colors beside a cut name.
Item {
    id: test
    width: 300
    height: 200
    readonly property bool busy: driver.busy
    readonly property string longName: "Holidays and birthdays"

    function check(ok, what) {
        if (!ok) driver.fail(what)
    }
    function find(item, match) {
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }
    function all(item, match, out = []) {
        if (match(item)) out.push(item)
        for (const child of item.children) all(child, match, out)
        return out
    }
    // The colors on the head (7 px squares) and the name's label.
    function colors() { return all(group.head, i => i.width === 7 && i.height === 7 && i.visible) }
    function name() { return find(group.head, i => i.text === test.longName && i.truncated !== undefined) }
    function checkHead(width) {
        const shown = colors().length
        check(shown === 3 || shown === 5, "at " + width + " px: 3 or 5 colors, got " + shown)
        check(!(shown === 5 && name().truncated), "at " + width + " px: five colors beside a cut name")
    }

    ColumnLayout {
        id: panel
        width: 240
        Repeater {
            id: groups
            model: 1
            SidebarGroup {
                text: test.longName
                tone: 2
                swatches: [0, 1, 2, 3, 4, 5, 6, 7].map(i => ({ color: Theme.acct2, on: i % 3 !== 0 }))
            }
        }
    }
    readonly property Item group: groups.count ? groups.itemAt(0) : null

    // 240 px down to 120 px, then up to 320 px (the whole name and five colors fit), 2 px a step;
    // each step waits for the layout to settle.
    readonly property var widths: {
        const steps = []
        for (let w = 240; w >= 120; w -= 2) steps.push(w)
        for (let w = 122; w <= 320; w += 2) steps.push(w)
        return steps
    }
    StepDriver {
        id: driver
        timeout: 2000
        steps: [{ what: "the group is made", until: () => !!test.group && !!test.name() }].concat(
            test.widths.map(w => ({
                what: "the head settles at " + w + " px",
                then: () => {
                    test.checkHead(panel.width)
                    panel.width = w
                }
            }))).concat([{ what: "the last width settles", then: () => {
                test.checkHead(panel.width)
                check(test.colors().length === 5 && !test.name().truncated, "wide again: five colors and the whole name")
            } }])
    }
}
