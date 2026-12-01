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
        contentHeight: column.implicitHeight + column.y + 56
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        WheelScroller { flickable: flick }
        ColumnLayout {
            id: column
            // The Settings page column: centered, at most 880 px, 48 px sides (24 px when narrow).
            readonly property int side: flick.width < 640 ? 24 : 48
            x: Math.max(side, (flick.width - width) / 2)
            y: flick.width < 640 ? 28 : 40
            width: Math.min(880, flick.width - 2 * side)
            spacing: 0
            transform: rise.shift
            EnterRise { id: rise; target: column; running: true }
            Button {
                objectName: "bookingSubPageBack"
                // In the top padding, as a Settings page's back, so the title keeps its place.
                Layout.topMargin: -34
                Layout.leftMargin: -13
                Layout.bottomMargin: 4
                variant: "ghost"; size: "sm"; leading: true; icon.name: "chevron-left"; kbd: "Esc"
                text: qsTr("Booking")
                onClicked: root.back()
            }
            Label { Layout.bottomMargin: 24; style: Theme.text.title; font.pixelSize: 24; lineHeight: 32; text: root.title; Accessible.role: Accessible.Heading }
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
