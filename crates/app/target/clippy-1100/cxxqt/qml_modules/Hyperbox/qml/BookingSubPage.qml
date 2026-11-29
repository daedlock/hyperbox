import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// A page under Settings › Booking (hours, calendars, your page): "‹ Booking" (Esc), the title,
// the form, and the unsaved bar of the event type editor while there are changes.
FocusScope {
    id: root
    property string title
    property bool dirty: false
    property bool busy: false
    property bool canSave: true
    default property alias content: body.data
    signal back()
    signal save()

    Keys.onEscapePressed: if (!dirty) root.back()
    Shortcut { sequence: "Ctrl+S"; enabled: root.visible && root.dirty && root.canSave; onActivated: root.save() }

    Flickable {
        id: flick
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: footer.visible ? footer.top : parent.bottom }
        contentWidth: width
        contentHeight: column.implicitHeight + 28 + 56
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        WheelScroller { flickable: flick }
        ColumnLayout {
            id: column
            anchors { left: parent.left; top: parent.top; leftMargin: 56; topMargin: 28 }
            width: Math.min(880, flick.width - 112)
            spacing: 0
            transform: rise.shift
            EnterRise { id: rise; target: column; running: true }
            // .ed__back: margin −6px 0 14px −8px.
            Button {
                objectName: "bookingSubPageBack"
                Layout.topMargin: -6
                Layout.leftMargin: -8
                Layout.bottomMargin: 14
                variant: "ghost"; size: "sm"; icon.name: "chevron-left"; kbd: "Esc"
                text: qsTr("Booking")
                onClicked: root.back()
            }
            Label { Layout.bottomMargin: 24; style: Theme.text.title; text: root.title; Accessible.role: Accessible.Heading }
            ColumnLayout { id: body; Layout.fillWidth: true; spacing: 0 }
        }
    }
    ActionFooter {
        id: footer
        visible: root.dirty
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        mark: "warn"
        note: qsTr("Unsaved changes")
        Button { objectName: "bookingSubPageDiscard"; variant: "ghost"; text: qsTr("Discard"); onClicked: root.back() }
        Button { objectName: "bookingSubPageSave"; variant: "primary"; kbd: "Ctrl S"; text: qsTr("Save"); enabled: root.canSave; loading: root.busy; loadingLabel: qsTr("Saving…"); onClicked: root.save() }
    }
}
