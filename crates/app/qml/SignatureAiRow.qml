import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The line above the paper (artboard Signatures), 28 px high in every state, so nothing jumps:
// "Looking for your signature in your sent mail…" while the search takes long; "Suggested by AI"
// or "Changed by AI" with what AI got (the info tooltip), Try another and Undo; where a new
// signature started from; or "Suggest with AI" for a signature AI did not write. It keeps its
// label while AI works, so it is never empty. States crossfade (SignatureSwap).
SignatureSwap {
    id: root

    required property QtObject editor
    property bool aiOn: true
    property bool looking: false
    // The words of the change the row names ("Changed by AI · “…”").
    property string changedAsk
    property bool busy: false

    signal suggestRequested()
    signal anotherRequested()
    signal undoRequested()

    implicitHeight: 28
    Layout.fillWidth: true
    enterDuration: Theme.duration.base
    view: {
        if (looking) return { key: "look" }
        // The skeleton says it all while AI writes a first signature.
        if (editor.writingFirst) return { key: "none" }
        const label = editor.aiLabel
        if (label !== "") return { key: label, canUndo: editor.canUndo, busy: root.busy, asked: root.changedAsk, tool: editor.toolName }
        if (editor.startNote !== "") return { key: "start-" + editor.startNote, count: editor.foundCount, aiOn: root.aiOn, busy: root.busy }
        if (aiOn) return { key: "offer", busy: root.busy }
        return { key: "none" }
    }

    delegate: RowLayout {
        id: row
        property var view: ({ key: "none" })
        spacing: 8
        visible: view.key !== "none"

        Spinner { visible: row.view.key === "look"; size: 13; decorative: true }
        Icon {
            visible: row.view.key === "suggested" || row.view.key === "changed"
            name: "sparkle"; size: 13; color: Theme.accent
        }
        Icon {
            visible: row.view.key === "start-found" || row.view.key === "start-none"
            name: row.view.key === "start-found" ? "search" : "info"; size: 13; color: Theme.fgMuted
        }
        Label {
            objectName: "signatureAiRowText"
            Layout.fillWidth: row.view.key !== "suggested" && row.view.key !== "changed"
            Layout.maximumWidth: implicitWidth
            Layout.minimumWidth: 0
            visible: row.view.key !== "offer" && row.view.key !== "none"
            style: row.view.key === "suggested" || row.view.key === "changed" ? Theme.text.labelSm : Theme.text.caption
            color: row.view.key === "suggested" || row.view.key === "changed" ? Theme.fg : Theme.fgMuted
            elide: Text.ElideRight
            textFormat: Text.StyledText
            text: {
                switch (row.view.key) {
                case "look": return qsTr("Looking for your signature in your sent mail…")
                case "suggested": return qsTr("Suggested by AI")
                case "changed": return qsTr("Changed by AI") + (row.view.asked ? "<font color=\"" + Theme.fgMuted + "\" style=\"font-weight:400\"> · “" + row.view.asked.replace(/</g, "&lt;") + "”</font>" : "")
                case "start-found": return qsTr("Hyperbox started from the signature in %n of your sent messages.", "", row.view.count)
                case "start-none": return qsTr("Hyperbox found no signature in your sent mail. It started from your name and company.")
                }
                return ""
            }
        }
        // What AI got, in a tooltip.
        Item {
            id: info
            visible: row.view.key === "suggested" || row.view.key === "changed"
            objectName: "signatureAiInfo"
            implicitWidth: 17
            implicitHeight: 17
            activeFocusOnTab: visible
            Accessible.role: Accessible.Button
            Accessible.name: qsTr("What AI got")
            Accessible.description: qsTr("%1 got your name, address, company and logo, and the signature from your sent mail.").arg(row.view.tool ?? "") + " " + qsTr("It got no messages.")
            HoverHandler { id: infoHover; cursorShape: Qt.WhatsThisCursor }
            Icon { anchors.centerIn: parent; name: "info"; size: 13; color: infoHover.hovered ? Theme.fg : Theme.fgMuted }
            FocusRing { visible: info.activeFocus; radius: Theme.radiusXs }
            T.ToolTip {
                id: tip
                parent: info
                visible: infoHover.hovered || info.activeFocus
                delay: Theme.timing.delayTooltip
                x: -10
                y: info.height + 6
                implicitWidth: implicitContentWidth
                implicitHeight: implicitContentHeight
                padding: 0
                contentItem: Surface {
                    level: Theme.shadow.popover
                    radius: Theme.radiusMd
                    color: Theme.surfaceRaised
                    implicitWidth: 300
                    implicitHeight: tipText.implicitHeight + 14
                    Column {
                        id: tipText
                        x: 10; y: 7
                        width: 280
                        spacing: 4
                        Label { width: parent.width; style: Theme.text.caption; color: Theme.fg; wrapMode: Text.WordWrap
                            text: qsTr("%1 got your name, address, company and logo, and the signature from your sent mail.").arg(row.view.tool ?? "") }
                        Label { width: parent.width; style: Theme.text.caption; color: Theme.fg; wrapMode: Text.WordWrap; text: qsTr("It got no messages.") }
                    }
                }
                background: null
            }
        }
        Item { Layout.fillWidth: true }
        Button {
            objectName: "signatureTryAnother"
            visible: row.view.key === "suggested"
            size: "sm"
            variant: "ghost"
            icon.name: "refresh"
            text: qsTr("Try another")
            enabled: !row.view.busy
            tooltip: row.view.busy ? qsTr("Stop the current change first") : ""
            onClicked: root.anotherRequested()
        }
        Button {
            objectName: "signatureRowUndo"
            visible: (row.view.key === "suggested" || row.view.key === "changed") && row.view.canUndo
            size: "sm"
            variant: "ghost"
            icon.name: "undo"
            text: qsTr("Undo")
            kbd: "Ctrl Z"
            enabled: !row.view.busy
            onClicked: root.undoRequested()
        }
        Button {
            objectName: "signatureSuggest"
            visible: row.view.key === "offer" || (row.view.key.startsWith("start-") && row.view.aiOn)
            size: "sm"
            variant: row.view.key === "offer" ? "ghost" : "secondary"
            icon.name: "sparkle"
            text: qsTr("Suggest with AI")
            enabled: !row.view.busy
            onClicked: root.suggestRequested()
        }
    }
}
