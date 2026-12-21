import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The sender card with a long name, a long address with no spaces and right-to-left text, beside a
// short one, at a text size and a theme:
//   hb.py capture crates/app/tests/capture/SenderCards.qml <dir>/<dark|light>-<default|larger>.png 1440 300
Rectangle {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "").match(/^(dark|light)-(default|larger)$/)
    width: 1440
    height: 300
    color: Theme.surface

    Component.onCompleted: {
        Theme.current = parts[1]
        Theme.textScale = parts[2] === "larger" ? 1.125 : 1
        save.start()
    }

    RowLayout {
        anchors.fill: parent
        anchors.margins: 24
        spacing: 24
        Repeater {
            model: [
                { name: "Lina Haddad", email: "lina@example.com" },
                { name: "Open-Data-Plattform Mobilität Schweiz und Liechtenstein", email: "opendata@in.mailing.example.ch" },
                { name: "Lina", email: "notifications-and-subscription-updates@mailing.example-provider.example.com" },
                { name: "منصة البيانات المفتوحة للتنقل في سويسرا", email: "opendata@example.org" }
            ]
            SenderCard {
                required property var modelData
                Layout.alignment: Qt.AlignTop
                name: modelData.name
                email: modelData.email
                meta: "In Gmail"
            }
        }
        Item { Layout.fillWidth: true }
    }

    Timer {
        id: save
        interval: 300
        onTriggered: test.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() })
    }
}
