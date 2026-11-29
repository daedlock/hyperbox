import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// What the previewer shows instead of the file (.hb-qv__card; attachments.md S3–S12, P7): an
// icon, the sentence that says why, and the actions that work. Centered on the stage, at most
// 420px wide, text 14/22 fg-muted. A named card (P7, S7, S12) shows the file's name, kind and
// size under a 40px icon.
//     PreviewCard { phase: "offline"; kind: "pdf"; name: "lease.pdf" }
Item {
    id: root

    // offline | failed | busy | gone | tooLarge | imageTooLarge | password | cannotRead |
    // noPlayer | blocked | unsupported
    property string phase
    property string kind: "other"
    property string name
    // "Word document · 46 KB" on a named card.
    property string detail
    property string size
    // Busy: when the server takes the file again ("09:52").
    property string retryAt
    // Under the password field after a wrong password.
    property string passwordError

    signal downloadRequested()
    signal saveRequested()
    signal openInAppRequested()
    signal openWithRequested()
    signal passwordEntered(string text)

    readonly property string kindIcon: ({ image: "image", code: "code", audio: "volume", video: "play", mail: "mail", program: "shield" })[kind] ?? "file"
    readonly property bool named: phase === "unsupported" || phase === "blocked" || phase === "tooLarge"
    // [icon, tone, sentence, [[action, variant, icon, signal]]]
    readonly property var spec: ({
        offline: ["wifi-off", "", qsTr("This file is not on this computer yet. Connect to the internet to preview it."), []],
        failed: ["alert", "danger", qsTr("This file did not download."), [[qsTr("Try again"), "secondary", "", "download"]]],
        busy: ["clock", "warning", qsTr("Gmail asked Hyperbox to wait. The file downloads at %1.").arg(retryAt), []],
        gone: ["trash", "", qsTr("This file is no longer on the server."), []],
        tooLarge: [kindIcon, "", qsTr("This file is %1. Download it to preview it.").arg(size),
            [[qsTr("Download and preview"), "primary", "", "download"], [qsTr("Save"), "secondary", "download", "save"], [qsTr("Open in app"), "secondary", "external", "open"]]],
        imageTooLarge: ["image", "", qsTr("This image is too large to preview. Open it in an app."), [[qsTr("Open in app"), "primary", "external", "open"]]],
        password: ["lock", "", qsTr("This PDF is protected with a password."), []],
        cannotRead: ["alert", "danger", qsTr("Hyperbox cannot read this file. It may be damaged."),
            [[qsTr("Open in app"), "secondary", "external", "open"], [qsTr("Save"), "secondary", "download", "save"]]],
        noPlayer: [kindIcon, "", qsTr("Hyperbox cannot play this file on this computer."),
            [[qsTr("Open in app"), "secondary", "external", "open"], [qsTr("Save"), "secondary", "download", "save"]]],
        blocked: ["shield", "", qsTr("Hyperbox does not open files that can run programs. You can save it."), [[qsTr("Save"), "primary", "download", "save"]]],
        unsupported: [kindIcon, "", qsTr("Hyperbox cannot preview this kind of file."),
            [[qsTr("Open in app"), "primary", "external", "open"], [qsTr("Open with…"), "secondary", "", "openWith"], [qsTr("Save"), "secondary", "download", "save"]]]
    })[phase] ?? ["file", "", "", []]

    function act(what) {
        if (what === "download") downloadRequested()
        else if (what === "save") saveRequested()
        else if (what === "open") openInAppRequested()
        else if (what === "openWith") openWithRequested()
    }

    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(420, parent.width - 48)
        spacing: 12
        Accessible.role: Accessible.StatusBar
        Accessible.name: root.spec[2]

        Icon {
            Layout.alignment: Qt.AlignHCenter
            name: root.spec[0]
            size: root.named ? 40 : 28
            color: root.spec[1] === "danger" ? Theme.danger : root.spec[1] === "warning" ? Theme.warning : Theme.fgMuted
        }
        Label {
            visible: root.named
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            style: Theme.text.subtitle
            elide: Text.ElideMiddle
            text: root.name
        }
        // .hb-qv__carddetail: margin-top -8px.
        Label {
            visible: root.named && root.detail !== ""
            Layout.fillWidth: true
            Layout.topMargin: -8
            horizontalAlignment: Text.AlignHCenter
            style: Theme.text.caption
            color: Theme.fgSubtle
            font.features: { "tnum": 1 }
            text: root.detail
        }
        BalancedLabel {
            Layout.alignment: Qt.AlignHCenter
            maximumWidth: Math.min(420, root.width - 48)
            style: Theme.text.body
            color: Theme.fgMuted
            text: root.spec[2]
        }
        // S9: the password, never stored; Open tries it.
        RowLayout {
            visible: root.phase === "password"
            Layout.alignment: Qt.AlignHCenter
            spacing: 8
            TextField {
                id: password
                objectName: "previewPassword"
                Layout.preferredWidth: 260
                label: qsTr("Password")
                hideLabel: true
                placeholderText: qsTr("Password")
                echoMode: TextInput.Password
                error: root.passwordError
                Connections {
                    target: password.input
                    function onAccepted() { root.passwordEntered(password.text) }
                }
            }
            Button {
                Layout.alignment: Qt.AlignTop
                variant: "primary"
                text: qsTr("Open")
                onClicked: root.passwordEntered(password.text)
            }
        }
        RowLayout {
            visible: root.spec[3].length > 0
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: 4
            spacing: 8
            Repeater {
                model: root.spec[3]
                Button {
                    required property var modelData
                    variant: modelData[1]
                    icon.name: modelData[2]
                    text: modelData[0]
                    onClicked: root.act(modelData[3])
                }
            }
        }
    }
}
