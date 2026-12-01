import QtQuick
import Hyperbox.Ui

Menu {
    id: menu
    objectName: "calendarEventMenu"
    property Item sourceItem
    property var sourcePoint: null
    property var occurrence
    property bool choosing: false
    // The event's actions (CalendarWeekPage.eventActions): the palette shows the same ones.
    property var actions: []
    signal chosen(string action, Item anchor, var point, var occurrence)

    function action(id) { return actions.find(a => a.id === id) ?? null }
    function showFor(anchor, point, event, eventActions) {
        choosing = false
        sourceItem = anchor
        sourcePoint = point
        occurrence = event
        actions = eventActions
        if (point === null) popupFromKeyboard(anchor)
        else popup(anchor, point.x, point.y)
    }
    function choose(action) {
        choosing = true
        chosen(action, sourceItem, sourcePoint, occurrence)
    }
    onClosed: if (!choosing && sourceItem?.visible) sourceItem.forceActiveFocus(Qt.PopupFocusReason)
    MenuItem { text: menu.action("open")?.label ?? ""; onTriggered: menu.choose("open") }
    Repeater {
        model: menu.actions.filter(a => ["join", "copy", "edit"].includes(a.id))
        MenuItem {
            required property var modelData
            text: modelData.label
            icon.name: modelData.icon
            onTriggered: menu.choose(modelData.id)
        }
    }
    Repeater {
        model: menu.actions.filter(a => a.response)
        MenuItem {
            required property var modelData
            text: modelData.label
            checkable: true; checked: modelData.current
            onTriggered: menu.choose(modelData.id)
        }
    }
    MenuSeparator { visible: !!menu.removal; height: visible ? implicitHeight : 0 }
    readonly property var removal: actions.find(a => a.danger) ?? null
    MenuItem {
        visible: !!menu.removal
        height: visible ? implicitHeight : 0
        text: menu.removal?.label ?? ""
        icon.name: "trash"; danger: true
        onTriggered: menu.choose(menu.removal.id)
    }
}
