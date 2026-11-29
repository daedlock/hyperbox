import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

Item {
    id: test
    readonly property bool busy: driver.busy
    Component.onCompleted: Theme.motionScale = 1
    TestEvent { id: input }
    Button { id: search; x: 24; y: 20; text: "Search" }
    SyncActivity {
        id: status
        anchors { left: parent.left; bottom: parent.bottom; margins: 16 }
        text: syncing ? "Syncing…" : "Synced just now"
        activities: [{ name: "Personal", tone: 2, detail: "Checking for new mail" }]
    }

    function check(value, why) { if (!value) console.error("FAIL: " + why) }
    function point(item) { input.mouseMove(item, item.width / 2, item.height / 2, -1, Qt.NoButton, Qt.NoModifier) }
    function find(item, match) {
        if (match(item)) return item
        for (const child of item.children) {
            const result = find(child, match)
            if (result) return result
        }
        return null
    }
    function shows(copy) { return find(status.panel.contentItem, c => c instanceof Label && c.text === copy) }

    StepDriver {
        id: driver
        timeout: 4500
        steps: [
            { what: "the status is laid out", until: () => status.width > 0, then: () => {
                search.forceActiveFocus(Qt.TabFocusReason)
                point(status)
            }},
            { what: "hover opens the panel", until: () => status.panel.opened, then: () => {
                check(find(status, c => c instanceof Spinner)?.visible, "the syncing label has a moving spinner")
                check(search.activeFocus, "hover preserves the current keyboard focus")
                check(shows("Personal") && shows("Checking for new mail"), "shows the provider activity")
                check(status.panel.y + status.panel.height < 0, "panel sits above the footer")
                point(status.panel.contentItem)
                status.activities = [{ name: "Personal", tone: 2, detail: "28 messages downloaded" }]
            }},
            { what: "the pointer stays in the panel", until: () => driver.waited > 350, then: () => {
                check(status.panel.opened && shows("28 messages downloaded"), "pointer can enter the panel and read live progress")
                point(search)
            }},
            { what: "the pointer leaves: the panel closes", until: () => !status.panel.visible, then: () => status.forceActiveFocus(Qt.TabFocusReason) },
            { what: "keyboard focus opens the panel", until: () => status.panel.opened, then: () => input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "Escape closes the panel", until: () => !status.panel.visible, then: () => {
                check(status.activeFocus, "Escape leaves keyboard focus on its trigger")
                input.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
            }},
            { what: "Space opens the panel", until: () => status.panel.opened, then: () => {
                Theme.motionScale = 0
                check(!find(status, c => c instanceof Spinner).visible, "reduced motion removes the decorative animation")
                check(status.text === "Syncing…", "activity text remains available")
                status.activities = []
            }},
            { what: "idle closes the panel", until: () => !status.panel.visible, then: () => {
                check(!status.enabled && status.text === "Synced just now", "idle status has no active popup or tab stop")
                Theme.motionScale = 1
            }}
        ]
    }
}
