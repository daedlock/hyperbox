import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// The Sender artboard. The anchor belongs to the open message and can disappear on navigation.
T.Popup {
    id: popup

    property Item anchor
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
        x = Math.max(8, Math.min(p.x, parent.width - width - 8))
        y = p.y + anchor.height + 8 + height <= parent.height - 8
            ? p.y + anchor.height + 8 : Math.max(8, p.y - height - 8)
    }
    onOpened: if (keyboard) card.firstAction.forceActiveFocus(Qt.TabFocusReason)
    onAnchorChanged: if (!anchor && visible) close()
    onClosed: if (keyboard && anchor) anchor.forceActiveFocus(Qt.PopupFocusReason)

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
