import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// What account setup must tell or ask (design system HelpCard; artboards SetupAppPassword,
// SetupAddress): a provider found from the address, the numbered how-to for an app password,
// servers to check before the password goes to them. On an account page (artboards
// Fix*) it holds the fix in the Sign-in row.
//     HelpCard { title: qsTr("App password needed"); headAction: qsTr("Open Fastmail"); text: …; steps: [[qsTr("Open "), { path: "Settings › …" }, "."], …] }
// Every part is optional, in this order: the head (tone icon, title, second line, one small
// button pinned to the right), the text, the numbered steps, the facts, the Details disclosure
// (facts only experts check: Proton's certificate fingerprint), the children (a CopyField, a
// TextField, a waiting line), the actions.
T.Control {
    id: root

    // An icon name for the head, colored by `tone` (success | warning | danger | "").
    property string icon
    property string tone
    property string title
    property string subtitle
    property string text
    // Text.RichText for a text made with `rich()` (strong parts, like the steps).
    property alias textFormat: textLabel.textFormat
    // The head's button: by default with the external icon, for the provider's page. An action
    // in the app (artboard MoveIn: "Add them") sets `headIcon: ""`.
    property string headAction
    property string headIcon: "external"
    // Each step is a string, or a list of parts: a string, { path } (a place in the provider's
    // app, muted) or { strong } (the exact name of a choice). At most four (the own Google app's
    // guide).
    property var steps: []
    // [{ label, value, mono?, old? }]: `mono` for a fingerprint, `old` (struck, muted) for the
    // value it replaces. A value with line breaks takes one line each.
    property var facts: []
    // Facts under a "Details" button, shown while `detailsOpen`.
    property var details: []
    property bool detailsOpen: false
    // [{ label, icon?, primary?, ghost?, loadingLabel?, disabled?, tooltip? }]. `icon` is the
    // external icon when left out, none when "". `tooltip` says why a disabled action waits.
    property var actions: []
    // The index of the action that runs (a spinner; its width stays), or -1. Not in `actions`:
    // a new list makes new buttons, and the running one would lose its focus.
    property int busyAction: -1
    // Between the facts and the actions.
    default property alias content: slot.data

    signal headActionClicked()
    signal actionClicked(int index)
    signal detailsToggled(bool open)

    // For tests: the head button, the Details button and the action buttons, by index.
    readonly property alias headButton: headButton
    readonly property alias detailsButton: detailsButton
    function actionButton(index) { return actionButtons.itemAt(index) }

    implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.round(implicitContentHeight + topPadding + bottomPadding)
    padding: 14
    Accessible.role: tone === "warning" || tone === "danger" ? Accessible.AlertMessage : Accessible.Grouping
    Accessible.name: title

    background: Surface {
        level: Theme.shadow.card
        radius: Theme.radiusLg
        color: Theme.surfaceCard
    }

    // A step's parts as rich text: paths in fg-muted, strong parts at 500 in fg.
    function escaped(s) {
        return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    }
    function rich(step) {
        const parts = Array.isArray(step) ? step : [step]
        return parts.map(p => typeof p === "string" ? escaped(p)
            : p.path !== undefined ? '<span style="color:' + Theme.fgMuted + '">' + escaped(p.path) + "</span>"
            : '<span style="font-weight:500">' + escaped(p.strong) + "</span>").join("")
    }

    readonly property QtObject textStyle: Theme.TextStyle {
        font: Qt.font({ family: Theme.fontSans, pixelSize: Theme.px(12), weight: 400 })
        lineHeight: Theme.px(18)
    }

    // The parts in a 12 px column; the children and the actions under them, each 12 px lower
    // only when it has content. A layout keeps the spacing before an item of no height (a
    // negative margin cannot take it back), so the optional parts are outside that spacing.
    contentItem: ColumnLayout {
        spacing: 0

        ColumnLayout {
            id: parts
            Layout.fillWidth: true
            spacing: 12

            RowLayout {
                visible: root.title !== ""
                Layout.fillWidth: true
                spacing: 10
                Icon {
                    visible: root.icon !== ""
                    Layout.alignment: Qt.AlignTop
                    Layout.topMargin: 1
                    name: root.icon
                    size: 16
                    color: root.tone === "success" ? Theme.success : root.tone === "warning" ? Theme.warning
                        : root.tone === "danger" ? Theme.danger : Theme.fgMuted
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.alignment: Qt.AlignTop
                    spacing: 2
                    Label {
                        Layout.fillWidth: true
                        style: Theme.text.label
                        lineHeight: Theme.px(18)
                        wrapMode: Text.WordWrap
                        text: root.title
                        Accessible.role: Accessible.Heading
                    }
                    Label {
                        Layout.fillWidth: true
                        visible: text !== ""
                        style: Theme.text.caption
                        color: Theme.fgMuted
                        wrapMode: Text.WordWrap
                        text: root.subtitle
                    }
                }
                Button {
                    id: headButton
                    visible: root.headAction !== ""
                    Layout.alignment: Qt.AlignTop
                    Layout.topMargin: -3
                    Layout.bottomMargin: -3
                    size: "sm"
                    onCard: true
                    icon.name: root.headIcon
                    text: root.headAction
                    onClicked: root.headActionClicked()
                }
            }

            Label {
                id: textLabel
                visible: root.text !== ""
                Layout.fillWidth: true
                style: root.textStyle
                color: Theme.fgMuted
                wrapMode: Text.WordWrap
                text: root.text
            }

            ColumnLayout {
                visible: root.steps.length > 0
                Layout.fillWidth: true
                spacing: 10
                // By index: a model's list of parts would reach the delegate as a QVariantList.
                Repeater {
                    model: root.steps.length
                    delegate: RowLayout {
                        required property int index
                        Layout.fillWidth: true
                        spacing: 10
                        Rectangle {
                            Layout.alignment: Qt.AlignTop
                            Layout.preferredWidth: 18
                            Layout.preferredHeight: 18
                            radius: 9
                            color: Theme.surfaceSelected
                            Label {
                                anchors.centerIn: parent
                                style: Theme.text.micro
                                lineHeight: Theme.px(18)
                                color: Theme.fgMuted
                                text: index + 1
                            }
                        }
                        Label {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            style: Theme.text.row
                            textFormat: Text.RichText
                            wrapMode: Text.WordWrap
                            text: root.rich(root.steps[index])
                        }
                    }
                }
            }

            Facts {
                visible: root.facts.length > 0
                Layout.fillWidth: true
                items: root.facts
            }

            // .hb-help__details: the button sits 8 px out, so its label lines up with the facts.
            ColumnLayout {
                visible: root.details.length > 0
                Layout.fillWidth: true
                spacing: 8
                Button {
                    id: detailsButton
                    Layout.leftMargin: -8
                    variant: "ghost"
                    size: "sm"
                    onCard: true
                    text: qsTr("Details")
                    trailingIcon: "chevron-down"
                    trailingRotation: root.detailsOpen ? 180 : 0
                    Accessible.description: root.detailsOpen ? qsTr("expanded") : qsTr("collapsed")
                    onClicked: {
                        root.detailsOpen = !root.detailsOpen
                        root.detailsToggled(root.detailsOpen)
                    }
                }
                Loader {
                    active: root.detailsOpen
                    visible: active
                    Layout.fillWidth: true
                    sourceComponent: Facts { items: root.details }
                }
            }
        }

        // Hidden children give it no height.
        ColumnLayout {
            id: slot
            Layout.fillWidth: true
            Layout.topMargin: implicitHeight > 0 && parts.implicitHeight > 0 ? 12 : 0
            spacing: 12
        }

        Flow {
            visible: root.actions.length > 0
            Layout.fillWidth: true
            Layout.topMargin: parts.implicitHeight + slot.implicitHeight > 0 ? 12 : 0
            spacing: 8
            Repeater {
                id: actionButtons
                model: root.actions
                delegate: Button {
                    required property var modelData
                    required property int index
                    size: "sm"
                    onCard: true
                    variant: modelData.ghost ? "ghost" : modelData.primary ? "primary" : "secondary"
                    icon.name: modelData.icon ?? "external"
                    text: modelData.label
                    enabled: !(modelData.disabled ?? false)
                    tooltip: modelData.tooltip ?? ""
                    loading: index === root.busyAction
                    loadingLabel: modelData.loadingLabel ?? qsTr("Working…")
                    onClicked: root.actionClicked(index)
                }
            }
        }
    }

    // .hb-facts: labels in fg-muted, values in fg; a mono value is a fingerprint.
    component Facts: GridLayout {
        id: facts
        property var items: []
        columns: 2
        columnSpacing: 16
        rowSpacing: 6
        Repeater {
            model: {
                const cells = []
                for (const f of facts.items) cells.push({ text: f.label, label: true }, { text: f.value, label: false, mono: !!f.mono, old: !!f.old })
                return cells
            }
            delegate: Label {
                required property var modelData
                Layout.fillWidth: !modelData.label
                Layout.minimumWidth: modelData.label ? implicitWidth : 0
                Layout.alignment: Qt.AlignTop
                style: root.textStyle
                font.family: modelData.mono ? Theme.fontMono : Theme.fontSans
                font.letterSpacing: modelData.mono ? 12 * 0.02 : 0
                font.strikeout: !!modelData.old
                color: modelData.label || modelData.old ? Theme.fgMuted : Theme.fg
                elide: modelData.label || modelData.text.includes("\n") ? Text.ElideNone : Text.ElideRight
                text: modelData.text
            }
        }
    }
}
