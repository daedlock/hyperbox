import QtQuick
import Hyperbox.Ui

Menu {
    id: menu
    objectName: "calendarEventMenu"
    property Item sourceItem
    property var sourcePoint: null
    property var occurrence
    property bool choosing: false
    readonly property bool hasMeeting: !occurrence?.cancelled && /^https:\/\/[^\s]+$/i.test(occurrence?.joinUrl ?? "")
    signal chosen(string action, Item anchor, var point, var occurrence)

    function showFor(anchor, point, event) {
        choosing = false
        sourceItem = anchor
        sourcePoint = point
        occurrence = event
        if (point === null) popupFromKeyboard(anchor)
        else popup(anchor, point.x, point.y)
    }
    function choose(action) {
        choosing = true
        chosen(action, sourceItem, sourcePoint, occurrence)
    }
    onClosed: if (!choosing && sourceItem?.visible) sourceItem.forceActiveFocus(Qt.PopupFocusReason)
    MenuItem { text: qsTr("Open event"); onTriggered: menu.choose("open") }
    MenuItem {
        visible: menu.hasMeeting; height: visible ? implicitHeight : 0
        text: menu.occurrence?.meetingProvider ? qsTr("Join %1").arg(menu.occurrence.meetingProvider) : qsTr("Join meeting")
        icon.name: "external"; onTriggered: menu.choose("join")
    }
    MenuItem {
        visible: menu.hasMeeting; height: visible ? implicitHeight : 0
        text: qsTr("Copy meeting link"); icon.name: "copy"; onTriggered: menu.choose("copy")
    }
    MenuItem {
        visible: menu.occurrence?.editable === true
        height: visible ? implicitHeight : 0
        text: menu.occurrence?.recurringInstance ? qsTr("Edit this occurrence") : qsTr("Edit event")
        icon.name: "pencil"; onTriggered: menu.choose("edit")
    }
    Repeater {
        model: menu.occurrence?.canRespond && !menu.occurrence?.cancelled ? [
            { label: qsTr("Accept"), verb: "accepted", response: "yes" }, { label: qsTr("Maybe"), verb: "tentative", response: "maybe" },
            { label: qsTr("Decline"), verb: "declined", response: "no" }] : []
        MenuItem {
            required property var modelData
            text: modelData.label
            checkable: true; checked: menu.occurrence?.response === modelData.response
            onTriggered: menu.choose(modelData.verb)
        }
    }
    MenuSeparator { visible: !!menu.occurrence?.editable || !!menu.occurrence?.canRemove; height: visible ? implicitHeight : 0 }
    MenuItem {
        visible: (!!menu.occurrence?.editable || !!menu.occurrence?.canRemove) && !menu.occurrence?.cancelled
        height: visible ? implicitHeight : 0
        text: menu.occurrence?.editable ? qsTr("Delete event") : qsTr("Remove from my calendar")
        icon.name: "trash"; danger: true
        onTriggered: menu.choose(menu.occurrence?.editable ? "delete" : "remove")
    }
}
