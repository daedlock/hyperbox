import QtCore
import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Settings › Compose › Snippets and the Scheduled reader of a reply that cancels if someone
// replies, one state per run:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/SnippetsAndScheduled.qml <dir>/<state>-dark-900x760.png 900 760
// state: list (the snippets group) | editor (a snippet's editor open) | scheduled (the reader's
// banner with the cancel line)
Rectangle {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property var parts: String(args[2]).split("/").pop().replace(/\.png$/, "")
        .match(/^(list|editor|scheduled)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    width: Number(parts[3])
    height: Number(parts[4])
    color: Theme.surface
    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Component.onCompleted: {
        Theme.current = test.parts[2]
        composeFile.setValue("snippets", JSON.stringify([
            { name: "Thanks", subject: "Thanks, {first_name}", text: "Hi {first_name}, thanks for the update.", html: "<p>Hi {first_name}, thanks for the update.</p>" },
            { name: "Travel plan", subject: "", text: "Here is the plan for {date}.", html: "<p>Here is the plan for {date}.</p>" },
        ]))
        loader.active = true
    }
    Loader {
        id: loader
        active: false
        anchors.fill: parent
        sourceComponent: test.state === "scheduled" ? reader : settings
    }
    Component {
        id: settings
        Item {
            readonly property var group: snippets
            SnippetSettings {
                id: snippets
                x: 40; y: 32
                width: parent.width - 80
            }
        }
    }
    Component {
        id: reader
        OutboxReader {
            account: ({ name: "Work", tone: 3, address: "you@work.example.com" })
            message: ({ id: 1, account: 3, subject: "Re: Q4 offsite", to: ["Lina Haddad"], sendAt: Math.floor(Date.now() / 1000) + 86400,
                        state: "queued", reason: "", scheduled: true, cancelOnReply: true })
        }
    }
    StepDriver {
        id: driver
        timeout: 10000
        steps: [
            { what: "loaded", until: () => loader.item !== null,
              then: () => {
                  if (test.state === "editor") loader.item.group.editor.edit(0)
              } },
            { what: "settled", until: () => driver.waited > 900 && (test.state !== "editor" || loader.item.group.editor.opened), layout: false,
              then: () => test.Window.window.contentItem.grabToImage(r => { r.saveToFile(test.args[2]); Qt.quit() }) },
        ]
    }
}
