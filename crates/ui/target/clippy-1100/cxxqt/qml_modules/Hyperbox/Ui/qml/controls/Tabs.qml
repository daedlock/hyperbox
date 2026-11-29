import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// Tabs over the sections of one page (.ed__tabs, the Booking app's event type editor): the labels
// on a line, the current one in fg with a 2 px underline; a tab with an error shows a 6 px danger
// dot. One tab stop: Tab lands on the current tab; Left and Right move to the next tab and show it.
//     Tabs { options: [{ value: "basics", label: qsTr("Basics"), error: true }, …]; value: page.tab
//            onActivated: v => page.tab = v }
// `activated(value)` fires on a choice; the owner sets `value`.
RowLayout {
    id: root

    property string label
    property var options: []
    property var value
    signal activated(var value)

    spacing: 4
    Accessible.role: Accessible.PageTabList
    Accessible.name: label

    readonly property int currentIndex: options.findIndex(o => o.value === value)
    function show(index) {
        const i = (index + options.length) % options.length
        root.activated(options[i].value)
        Qt.callLater(() => tabs.itemAt(i)?.forceActiveFocus(Qt.TabFocusReason))
    }

    Repeater {
        id: tabs
        model: root.options
        delegate: T.AbstractButton {
            id: tab
            required property var modelData
            required property int index
            readonly property bool current: index === root.currentIndex
            implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
            implicitHeight: 36
            leftPadding: 10
            rightPadding: 10
            hoverEnabled: true
            focusPolicy: current || activeFocus ? Qt.StrongFocus : Qt.ClickFocus
            text: modelData.label
            Accessible.role: Accessible.PageTab
            Accessible.name: text + (modelData.error ? ", " + qsTr("has an error") : "")
            Accessible.selected: current
            onClicked: root.activated(modelData.value)
            Keys.onLeftPressed: root.show(index - 1)
            Keys.onRightPressed: root.show(index + 1)

            contentItem: Label {
                verticalAlignment: Text.AlignVCenter
                style: Theme.text.label
                color: tab.current || tab.hovered ? Theme.fg : Theme.fgSubtle
                text: tab.text
            }
            background: Item {
                Rectangle {
                    visible: tab.current
                    anchors { left: parent.left; right: parent.right; bottom: parent.bottom; leftMargin: 10; rightMargin: 10 }
                    height: 2
                    radius: 1
                    color: Theme.fg
                }
                // .ed__dot: 6 px, top 8px, right −2px.
                Rectangle {
                    visible: !!tab.modelData.error
                    anchors { right: parent.right; top: parent.top; rightMargin: -2; topMargin: 8 }
                    width: 6
                    height: 6
                    radius: 3
                    color: Theme.danger
                }
                FocusRing { visible: tab.visualFocus; radius: Theme.radiusSm }
            }
        }
    }
}
