import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Capture driver for the "Archive folder" row of an IMAP account's page (Settings › Accounts).
// The out file's name picks the state:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/AccountArchive.qml /tmp/archive/archive-<state>-dark.png 1280 800 dark
// States: archive-automatic (Hyperbox found "Архив"), archive-chosen (a folder the person chose),
// archive-none (no folder found: Archive is off), archive-gone (the chosen folder left the
// server), archive-open (the list of folders open).
Rectangle {
    id: test
    property bool busy: true
    width: 1280
    height: 800
    color: Theme.canvas

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string scenario: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(dark|light)$/, "")
    readonly property var account: ({ id: 4, tone: 2, name: "Personal", address: "someone@example.com",
        provider: "generic", signIn: "password", server: "imap.example.com · smtp.example.com",
        mailHost: "imap.example.com", sendHost: "smtp.example.com", archivePicker: true, addresses: [] })
    readonly property var folders: [{ id: "&BBAEQARFBDgEMg-", name: "Архив" }, { id: "Done", name: "Done" },
        { id: "Receipts", name: "Receipts" }, { id: "Travel", name: "Travel" }]
    readonly property var facts: ({
        "archive-automatic": { automatic: "Архив", chosen: null, gone: false, folders: folders },
        "archive-open": { automatic: "Архив", chosen: null, gone: false, folders: folders },
        "archive-chosen": { automatic: "Архив", chosen: { id: "Done", name: "Done" }, gone: false, folders: folders },
        "archive-none": { automatic: "", chosen: null, gone: false, folders: folders.slice(1) },
        "archive-gone": { automatic: "Архив", chosen: { id: "Old/Done", name: "Done 2025" }, gone: true, folders: folders }
    })[scenario] ?? null

    RowLayout {
        anchors.fill: parent
        spacing: 0
        SettingsNav {
            Layout.fillHeight: true
            sections: [qsTr("General"), qsTr("Appearance"), qsTr("Accounts"), qsTr("Notifications")]
            icons: ({ [qsTr("General")]: "sliders", [qsTr("Appearance")]: "droplet", [qsTr("Accounts")]: "people", [qsTr("Notifications")]: "bell" })
            current: qsTr("Accounts")
        }
        AccountPage {
            id: page
            Layout.fillWidth: true
            Layout.fillHeight: true
            account: test.account
            accounts: [test.account]
            archiveFacts: test.facts
        }
    }

    Timer {
        running: true
        interval: 50
        onTriggered: {
            if (test.scenario === "archive-open") page.archiveSelect.openList()
            opened.start()
        }
    }
    // The list's enter motion ends before the grab.
    Timer {
        id: opened
        interval: 400
        onTriggered: test.busy = false
    }
}
