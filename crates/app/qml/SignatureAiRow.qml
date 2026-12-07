import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The line above the paper (artboard Signatures), 28 px high in every state, so nothing jumps:
// while a first signature loads, its step ("Reading your sent mail", then "Claude Code is designing
// your signature") with a spinner and the seconds so far; "Looking for your signature in your sent
// mail…" while a search without AI takes long; "Suggested by AI"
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
    // The step of a first signature's loading: "read" (the sent mail), "design" (AI) or "".
    property string loadingStep: ""
    // Seconds since the loading started.
    property int seconds: 0
    // What the AI run does now, in words ("Searching the web").
    property string stepText: ""

    signal suggestRequested()
    signal anotherRequested()
    signal undoRequested()

    implicitHeight: 28
    Layout.fillWidth: true
    enterDuration: Theme.duration.base
    onLoadingStepChanged: if (loadingStep === "") seconds = 0
    Timer {
        interval: 1000
        repeat: true
        running: root.loadingStep !== "" && root.visible
        onRunningChanged: if (running) root.seconds = 0
        onTriggered: root.seconds++
    }
    view: {
        if (loadingStep !== "") return { key: "load", step: loadingStep, backend: editor.backendName, seconds: root.seconds, now: root.stepText }
        if (looking) return { key: "look" }
        const label = editor.aiLabel
        if (label !== "") return { key: label, canUndo: editor.canUndo, busy: root.busy, asked: root.changedAsk, backend: editor.backendName }
        if (editor.startNote !== "") return { key: "start-" + editor.startNote, count: editor.foundCount, aiOn: root.aiOn, busy: root.busy }
        if (aiOn) return { key: "offer", busy: root.busy }
        return { key: "none" }
    }

    delegate: RowLayout {
        id: row
        property var view: ({ key: "none" })
        spacing: 8
        visible: view.key !== "none"

        Spinner { visible: (row.view.key === "look" || row.view.key === "load") && Theme.motionScale > 0; size: 13; decorative: true; color: row.view.key === "load" ? Theme.accent : Theme.fgMuted }
        Icon {
            // Reduced motion: a loading step keeps the sparkle in place of the ring.
            visible: row.view.key === "suggested" || row.view.key === "changed" || row.view.key === "load" && Theme.motionScale === 0
            name: "sparkle"; size: 13; color: Theme.accent
        }
        Icon {
            visible: row.view.key === "start-found" || row.view.key === "start-none"
            name: row.view.key === "start-found" ? "search" : "info"; size: 13; color: Theme.fgMuted
        }
        Label {
            objectName: "signatureAiRowText"
            Layout.fillWidth: row.view.key !== "suggested" && row.view.key !== "changed"
            Layout.maximumWidth: row.view.key === "load" ? Number.POSITIVE_INFINITY : implicitWidth
            Layout.minimumWidth: 0
            visible: row.view.key !== "offer" && row.view.key !== "none"
            style: row.view.key === "suggested" || row.view.key === "changed" || row.view.key === "load" ? Theme.text.labelSm : Theme.text.caption
            color: row.view.key === "suggested" || row.view.key === "changed" || row.view.key === "load" ? Theme.fg : Theme.fgMuted
            elide: Text.ElideRight
            textFormat: Text.StyledText
            text: {
                switch (row.view.key) {
                case "look": return qsTr("Looking for your signature in your sent mail…")
                case "load": return (row.view.step === "read" ? qsTr("Reading your sent mail")
                                     : row.view.now || qsTr("%1 is designing your signature").arg(row.view.backend || qsTr("AI")))
                                    + (row.view.seconds >= 2 ? "<font color=\"" + Theme.fgMuted + "\" style=\"font-weight:400\"> · " + qsTr("%n s", "", row.view.seconds) + "</font>" : "")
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
            Accessible.description: qsTr("%1 got your name, address, company and logo, and the signature from your sent mail.").arg(row.view.backend ?? "") + " " + qsTr("It got no messages.")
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
                            text: qsTr("%1 got your name, address, company and logo, and the signature from your sent mail.").arg(row.view.backend ?? "") }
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
