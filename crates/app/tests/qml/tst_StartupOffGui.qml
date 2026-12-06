import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The mail store opens off the GUI thread, the demo too: the
// first touch of Startup (the app's first binding to `ready`) costs the GUI thread less than a
// frame, and `ready` comes later from the worker. The demo's sync of its Accounts into memory
// took seconds on a loaded machine; on the GUI thread it held the first frame back and tripped
// the hang watch.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real touched: 0

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }

    Component.onCompleted: {
        const before = Date.now()
        const ready = Startup.ready
        touched = Date.now() - before
        check(touched < 16, "the first touch of Startup took " + touched + " ms of the GUI thread")
        check(!ready, "the store was open at the first touch of Startup: it opened on the GUI thread")
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the store opens on the worker", until: () => Startup.ready,
              then: () => check(JSON.parse(MailService.accountsJson).length === 3, "the demo Accounts are there") },
        ]
    }
}
