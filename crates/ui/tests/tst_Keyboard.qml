import QtQuick
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. Tab focus, the focus ring and accessible names of the controls.
// Activation by Space and Enter is Qt's own T.Button behavior.
Item {
    id: root

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function ringOf(control) {
        for (const child of control.background.children)
            if (child.rings !== undefined) return child
        return null
    }

    // In the middle of the window: a popup near a window edge is kept 8 px inside it.
    Row {
        id: row
        anchors.centerIn: parent
        Button { id: send; text: "Send"; kbd: "Ctrl Enter" }
        IconButton { id: star; icon.name: "star"; text: "Star"; kbd: "S" }
        RailItem { id: mail; icon.name: "inbox"; text: "Unified Inbox"; kbd: "G I" }
    }

    Component.onCompleted: {
        for (const c of [send, star]) {
            check(c.focusPolicy & Qt.TabFocus, c.text + " takes Tab focus")
            check(c.Accessible.role === Accessible.Button, c.text + " has the button role")
            check(c.Accessible.name === c.text, c.text + " has its text as accessible name")
            check(c.Accessible.description === c.kbd, c.text + " describes its shortcut")
            check(ringOf(c) !== null && !ringOf(c).visible, c.text + " shows no focus ring at rest")
        }
        send.forceActiveFocus(Qt.TabFocusReason)
        check(send.visualFocus, "Tab focus is visual focus")
        check(ringOf(send).visible, "the focus ring shows on Tab focus")
        check(send.nextItemInFocusChain(true) === star, "Tab moves from Send to Star")
        star.forceActiveFocus(Qt.MouseFocusReason)
        check(!star.visualFocus && !ringOf(star).visible, "a mouse click does not show the focus ring")

        // Tooltips sit 8 px from their anchor: below and centered by default, to the right in the
        // rail. A Popup takes its size and place when it opens, so they are checked a moment later.
        for (const tip of [tipOf(send), tipOf(mail)]) {
            tip.delay = 0
            tip.open()
        }
        tipCheck.start()
    }

    function tipOf(control) {
        // An IconButton makes its tooltip on first use, in a Loader: make it now.
        if (control.tooltipMade !== undefined) control.tooltipMade = true
        // A tooltip is a Popup (not an Item): it is in `data`, not `children`.
        const tip = k => k?.kbd !== undefined && k.delay !== undefined
        return Array.from(control.data).map(k => k instanceof Loader ? k.item : k).find(tip)
    }

    Timer {
        id: handoffEnd
        interval: 200
        onTriggered: {
            check(tipOf(star).delay === Theme.timing.delayTooltip, "with no tooltip open, the delay is delay-tooltip again, got " + tipOf(star).delay)
            // A control destroyed with its tooltip open (a row during j/k) must not keep the hand-off on.
            const doomed = Qt.createQmlObject('import Hyperbox.Ui; IconButton { icon.name: "archive"; text: "Archive" }', row)
            const doomedTip = tipOf(doomed)
            doomedTip.delay = 0
            doomedTip.open()
            destroyCheck.start()
        }
    }

    Timer {
        id: destroyCheck
        interval: 50
        onTriggered: {
            const doomed = row.children[row.children.length - 1]
            check(tipOf(star).delay === 0, "precondition: with the doomed tooltip open, the hand-off is on")
            doomed.destroy()
            afterDestroy.start()
        }
    }

    Timer {
        id: afterDestroy
        interval: 50
        onTriggered: check(tipOf(star).delay === Theme.timing.delayTooltip, "after a control is destroyed with its tooltip open, the delay is delay-tooltip again, got " + tipOf(star).delay)
    }

    Timer {
        id: tipCheck
        interval: 50
        onTriggered: {
            const sendTip = tipOf(send)
            check(sendTip.y === send.height + Theme.space2, "a button's tooltip is 8 px below it, got y " + sendTip.y)
            check(Math.abs(sendTip.x - (send.width - sendTip.width) / 2) <= 0.5, "a button's tooltip is centered, got x " + sendTip.x)
            const railTip = tipOf(mail)
            check(railTip.x === mail.width + Theme.space2, "a rail item's tooltip is 8 px to its right, got x " + railTip.x)
            check(Math.abs(railTip.y - (mail.height - railTip.height) / 2) <= 0.5, "a rail item's tooltip is centered on it, got y " + railTip.y)
            // Hand-off: while a tooltip is open, the next one has no delay.
            const starTip = tipOf(star)
            check(starTip.delay === 0, "with a tooltip open, the next tooltip opens at once, got delay " + starTip.delay)
            sendTip.close()
            railTip.close()
            handoffEnd.start()
        }
    }
}
