import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The providers a person picks when they add an account (design system ProviderList, artboard
// SetupChooser), under the browser sign-in buttons:
//     ProviderList { label: qsTr("With a password"); providers: [{ key: "fastmail", name: "Fastmail", meta: qsTr("App password") }] }
// One 36 px row per provider: the name, a quiet meta and a chevron pinned to the right padding.
// No logos. Up and Down move focus between the rows; Tab moves through them as buttons.
ColumnLayout {
    id: root

    property string label
    // [{ key, name, meta, state? }]; `state` draws hover | active | focus without input (captures).
    property var providers: []
    signal picked(string key)

    // The row of a provider, for tests: they click the real button.
    function row(key) {
        for (let i = 0; i < rows.count; i++)
            if (rows.itemAt(i).key === key) return rows.itemAt(i)
        return null
    }

    spacing: 8

    Label {
        visible: root.label !== ""
        style: Theme.text.labelSm
        color: Theme.fgMuted
        text: root.label
    }

    T.Control {
        Layout.fillWidth: true
        padding: 4
        implicitHeight: Math.round(implicitContentHeight + topPadding + bottomPadding)
        background: Surface {
            level: Theme.shadow.card
            radius: Theme.radiusLg
            color: Theme.surfaceCard
        }
        contentItem: ColumnLayout {
            spacing: 0
            Repeater {
                id: rows
                model: root.providers
                delegate: T.Button {
                    id: control
                    required property var modelData
                    required property int index
                    readonly property string key: modelData.key
                    readonly property string forceState: modelData.state ?? ""
                    readonly property bool showHover: hovered || forceState === "hover"
                    readonly property bool showActive: down || forceState === "active"

                    Layout.fillWidth: true
                    implicitHeight: 36
                    leftPadding: 10
                    rightPadding: 10
                    hoverEnabled: true
                    text: modelData.name
                    Accessible.role: Accessible.Button
                    Accessible.name: modelData.name
                    Accessible.description: modelData.meta
                    onClicked: root.picked(key)
                    Keys.onUpPressed: if (index > 0) rows.itemAt(index - 1).forceActiveFocus(Qt.TabFocusReason)
                    Keys.onDownPressed: if (index < rows.count - 1) rows.itemAt(index + 1).forceActiveFocus(Qt.TabFocusReason)

                    background: Rectangle {
                        radius: Theme.radiusMd
                        color: control.showActive ? Theme.surfaceCardPressed
                            : control.showHover ? Theme.surfaceCardHover : Qt.alpha(Theme.surfaceCardHover, 0)
                        StateFade on color { instant: () => control.showHover || control.showActive }
                        FocusRing {
                            visible: control.visualFocus || control.forceState === "focus"
                            radius: Theme.radiusMd
                        }
                    }
                    contentItem: RowLayout {
                        spacing: 10
                        Label {
                            style: Theme.text.label
                            text: control.text
                        }
                        Label {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            horizontalAlignment: Text.AlignRight
                            style: Theme.text.caption
                            color: Theme.fgMuted
                            elide: Text.ElideRight
                            text: control.modelData.meta
                        }
                        Icon {
                            name: "chevron-right"
                            size: 14
                            color: control.showHover || control.showActive ? Theme.fgMuted : Theme.fgSubtle
                        }
                    }
                }
            }
        }
    }
}
