import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. A Select option's `detail` (Hyperbox UI, Select README): a
// second line under the label in the list only, 12/16 fg-subtle, that wraps; the trigger shows
// the label alone; the check sits at the top of a two-line option.
Item {
    id: test
    width: 600
    height: 500
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    TestEvent { id: events }

    Select {
        id: select
        x: 40
        y: 40
        width: 240
        listWidth: 360
        label: "Preset"
        hideLabel: true
        value: "read"
        options: [
            { value: "read", label: "Read only", detail: "Search and read mail, see events" },
            { value: "organize", label: "Read and organize", detail: "Also mark, archive, move and write drafts" },
            { value: "all", label: "Everything", detail: "All actions. Anything sent to others asks you first" },
            { value: "custom", label: "Custom", detail: "Your own choice of boxes" }]
    }

    function texts(item) {
        let out = []
        for (const c of item.children) {
            if (c.text !== undefined && c.visible) out.push(c.text)
            out = out.concat(texts(c))
        }
        return out
    }

    Component.onCompleted: {
        const shown = texts(select.trigger)
        check(shown.includes("Read only") && !shown.some(t => t.indexOf("Search and read") >= 0),
              "the trigger shows the label alone: " + shown)
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "open", until: () => true,
              then: () => events.mouseClick(select.trigger, 20, 10, Qt.LeftButton, Qt.NoModifier, -1) },
            { what: "the list shows each detail under its label", until: () => select.list && select.list.opened,
              then: () => {
                  const option = select.list.contentItem.itemAtIndex(2)
                  check(option.detail === "All actions. Anything sent to others asks you first", "the option has its detail")
                  check(option.height > 44, "a two-line option is taller than a plain one: " + option.height)
                  check(texts(option).includes(option.detail), "the detail shows in the list")
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "closed", until: () => !select.list.visible, then: () => {} },
        ]
    }
}
