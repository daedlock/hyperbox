import QtQuick
import Hyperbox
import Hyperbox.Ui

// Capture driver for the calendar step's end (artboard CalendarConnected): the inbox right after a Fastmail
// account was added with its calendars, on the demo service (no real account). The out file's
// name picks the colors: a name with "none" (no server colors: account shades), else mixed (three server
// colors and one without).
//   hyperbox-capture file://$PWD/crates/app/tests/capture/CalendarConnected.qml /tmp/connected/mixed-dark.png 1280 800 dark
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property bool none: out.replace(/^.*\//, "").includes("none")

    AppShell {
        id: shell
        anchors.fill: parent
        addedAccount: "Fastmail"
        addedCalendars: [
            { name: "Personal", color: test.none ? null : "#3a87ad" },
            { name: "Work", color: test.none ? null : "#e9a73d" },
            { name: "Family", color: test.none ? null : "#5aa564" },
            { name: "Holidays in Egypt", color: null }
        ]
    }

    // The welcome shows once the demo's mail is in and no first sync runs.
    Timer {
        running: test.busy
        interval: 100
        repeat: true
        onTriggered: if (shell.showAdded && shell.firstSyncs.length === 0 && !shell.firstLoad) test.busy = false
    }
}
