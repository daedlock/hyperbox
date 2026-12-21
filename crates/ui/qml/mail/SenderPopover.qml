import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// The Sender artboard. The anchor belongs to the open message and can disappear on navigation.
// It closes when its anchor scrolls (the wheel, a touchpad, the keys): it does not follow the
// sender's name, and it would stay over other text. A scroll that does not move the anchor (a page
// above it that measures itself while the reader keeps its place) leaves it open.
T.Popup {
    id: popup

    property Item anchor
    // The view the anchor scrolls in (the reader).
    property Flickable scroller
    // Where the anchor was in the overlay when the popover opened.
    property point anchoredAt
    property string senderName
    property string address
    property string accountName
    property bool keyboard
    signal copyAddress()
    signal compose()
    signal search()

    function show(button, message) {
        anchor = button
        senderName = message.sender?.name || message.from
        address = message.sender?.email ?? ""
        accountName = message.account_name ?? ""
        keyboard = button.visualFocus
        open()
    }

    parent: T.Overlay.overlay
    width: Math.min(320, parent ? parent.width - 16 : 320)
    implicitHeight: card.implicitHeight
    padding: 0
    margins: 8
    focus: keyboard
    closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside
    onAboutToShow: {
        const p = anchor.mapToItem(parent, 0, 0)
        anchoredAt = p
        x = Math.max(8, Math.min(p.x, parent.width - width - 8))
        y = p.y + anchor.height + 8 + height <= parent.height - 8
            ? p.y + anchor.height + 8 : Math.max(8, p.y - height - 8)
    }
    onOpened: if (keyboard) card.firstAction.forceActiveFocus(Qt.TabFocusReason)
    onAnchorChanged: if (!anchor && visible) close()
    onClosed: if (keyboard && anchor) anchor.forceActiveFocus(Qt.PopupFocusReason)
    function closeIfAnchorMoved() {
        if (!anchor) return
        const p = anchor.mapToItem(parent, 0, 0)
        if (Math.abs(p.x - anchoredAt.x) >= 1 || Math.abs(p.y - anchoredAt.y) >= 1) close()
    }
    Connections {
        target: popup.scroller
        enabled: popup.visible
        function onContentYChanged() { popup.closeIfAnchorMoved() }
        function onContentXChanged() { popup.closeIfAnchorMoved() }
    }

    contentItem: SenderCard {
        id: card
        name: popup.senderName
        email: popup.address
        meta: popup.accountName ? qsTr("In %1").arg(popup.accountName) : ""
        onCopyClicked: popup.copyAddress()
        onNewMessageClicked: {
            popup.keyboard = false
            popup.close()
            popup.compose()
        }
        onAllMailClicked: {
            popup.keyboard = false
            popup.close()
            popup.search()
        }
        Keys.onPressed: event => {
            const focused = card.Window.activeFocusItem
            const back = event.key === Qt.Key_Backtab || (event.key === Qt.Key_Tab && event.modifiers & Qt.ShiftModifier)
            if ((back && focused === card.copyAction) || (event.key === Qt.Key_Tab && focused === card.lastAction)) {
                event.accepted = true
                popup.close()
            }
        }
        transformOrigin: Item.TopLeft
    }
    enter: Transition { PopIn { target: card } }
    exit: Transition { PopOut { target: card } }
}
