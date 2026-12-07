import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Capture driver for the account page's sending groups (your name, the aliases, Gmail's list,
// the signatures) of a Google account with two aliases. The out file's name picks the state:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/AccountSending.qml /tmp/sending/<state>-dark.png 1280 1500 dark
// States: sending (the groups), alias (the "Add an address" dialog), empty (an IMAP account with
// no name, alias or signature).
Rectangle {
    id: test
    property bool busy: true
    width: 1280
    height: 1500
    color: Theme.canvas

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string scenario: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(dark|light)$/, "")
    readonly property bool empty: scenario === "empty"
    readonly property var account: empty
        ? ({ id: 8, tone: 2, name: "Personal", address: "you@mail.example.org", provider: "generic", providerName: "",
             signIn: "password", server: "imap.example.org · smtp.example.org", mailHost: "imap.example.org", sendHost: "smtp.example.org",
             calendar: false, addresses: [{ address: "you@mail.example.org", name: "", own: true, signature: null }] })
        : ({ id: 7, tone: 1, name: "Gmail", address: "hossam@example.com", provider: "google", providerName: "",
             signIn: "google", server: "", mailHost: "imap.gmail.com", sendHost: "smtp.gmail.com", calendar: true,
             addresses: [
                 { address: "hossam@example.com", name: "Hossam Ahmed", own: true,
                   signature: { stored: { html: "<p><b>Hossam Ahmed</b></p><p>Product, Hyperbox · <a href=\"https://hyperbox.email\">hyperbox.email</a></p>" },
                                design: "custom", text: "Hossam Ahmed\nProduct, Hyperbox · hyperbox.email", forNew: true, forReplies: true, aboveQuote: true } },
                 { address: "help@example.com", name: "Hyperbox help", own: false, signature: null },
                 { address: "press@example.com", name: "", own: false, signature: null }
             ] })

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
            calendars: 2
        }
    }

    Timer {
        running: true
        interval: 50
        onTriggered: {
            if (test.scenario === "alias") page.sending.addressDialog.edit(null)
            done.start()
        }
    }
    Timer { id: done; interval: 600; onTriggered: test.busy = false }
}
