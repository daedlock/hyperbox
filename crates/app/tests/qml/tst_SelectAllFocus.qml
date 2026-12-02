import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Ctrl A checks every thread only while the list has the focus. In the reader (a web view takes
// no shortcut override) it must select the mail's text, not the list. A window shortcut fires only
// in an active window: the test waits for it (the offscreen platform activates it; a headless
// Weston does not).
Item {
    id: test
    width: 1400
    height: 900
    readonly property bool busy: driver.busy
    TestEvent { id: events }
    RailedShell {
        id: workspace
        width: test.width
        height: test.height
    }
    readonly property var shell: workspace.shell
    readonly property var threads: shell.threads
    function check(ok, reason) {
        if (!ok) throw Error(reason)
    }
    StepDriver {
        id: driver
        interval: 25
        timeout: 3250
        steps: [
            { what: "the shell opens a thread", until: () => shell.thread && shell.listPane.listView.count > 1,
              then: () => test.Window.window.requestActivate() },
            { what: "the window is active", until: () => test.Window.active,
              then: () => {
                  shell.readerPane.flickable.forceActiveFocus(Qt.TabFocusReason)
                  check(shell.readerPane.flickable.activeFocus, "the reader did not take the focus")
                  events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
              } },
            { what: "Ctrl A in the reader checks nothing", then: () => {
                  check(threads.checkedCount === 0, "the reader's Ctrl A checked " + threads.checkedCount + " threads")
                  shell.listPane.listView.forceActiveFocus(Qt.TabFocusReason)
                  check(shell.listPane.listView.activeFocus, "the list did not take the focus")
                  events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
              } },
            { what: "Ctrl A in the list checks every thread", until: () => threads.checkedCount === shell.listPane.listView.count,
              then: () => {
                  check(shell.selecting, "the action bar did not show")
                  threads.clearChecked()
              } },
            { what: "the checks are cleared", until: () => threads.checkedCount === 0 && !shell.selecting }
        ]
    }
}
