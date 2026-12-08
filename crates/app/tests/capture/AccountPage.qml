import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Capture driver for the account page of a Microsoft account (artboard AccountProvider
// microsoft and signIn: the Sign-in row). The out file's name picks the state:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/AccountPage.qml /tmp/account/account-<state>-dark.png 1280 800 dark
// States: account-microsoft (signed in), account-signIn (Microsoft ended the sign-in),
// account-smtpOff (artboard FixSmtpOff page: on IMAP and SMTP, sending through Microsoft).
// The other Services rows come with their slices.
Rectangle {
    id: test
    property bool busy: true
    width: 1280
    height: 800
    color: Theme.canvas

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string scenario: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(dark|light)$/, "")
    readonly property var account: ({ id: 7, tone: 3, name: "Work", address: "you@work.example.com",
        provider: "microsoft", providerName: "Microsoft 365", signIn: "microsoft", server: "",
        mailHost: "outlook.office365.com", sendHost: "smtp.office365.com", calendar: true })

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
            Layout.fillWidth: true
            Layout.fillHeight: true
            account: test.account
            accounts: [test.account]
            signInExpired: test.scenario === "account-signIn"
            syncState: test.scenario === "account-smtpOff" ? { state: "idle", fix: "", blocked: {}, graphSend: true } : null
            calendars: 4
        }
    }

    Timer {
        running: true
        interval: 50
        onTriggered: test.busy = false
    }
}
