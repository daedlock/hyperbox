import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. Stepper: the current step's mark is primary with its number,
// done steps show a check, later ones are outlined; each step names its state; past the last step
// every step is done.
Item {
    id: test
    width: 600
    height: 100
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, match, out = []) {
        if (!item) return out
        if (match(item)) out.push(item)
        for (const child of item.children ?? []) find(child, match, out)
        return out
    }
    function steps() { return find(stepper, i => i.Accessible.role === Accessible.ListItem) }

    Stepper {
        id: stepper
        x: 20
        y: 20
        labels: ["Your link", "Calendars", "Hours"]
        current: 1
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "three steps, the second current", then: () => {
                const s = test.steps()
                check(s.length === 3, "three steps: " + s.length)
                check(s[0].done && !s[0].here, "the first is done")
                check(s[1].here && !s[1].done, "the second is current")
                check(!s[2].done && !s[2].here, "the third is later")
                check(s[0].Accessible.name === "Your link, done", "a done step says so: " + s[0].Accessible.name)
                check(s[1].Accessible.name === "Calendars, current step", "the current step says so")
                const checks = test.find(stepper, i => i.name === "check" && i.visible)
                check(checks.length === 1, "one check mark: " + checks.length)
                stepper.current = 3
              } },
            { what: "past the last step every step is done", then: () => {
                check(test.steps().every(s => s.done), "all done")
                check(test.find(stepper, i => i.name === "check" && i.visible).length === 3, "three checks")
              } }
        ]
    }
}
