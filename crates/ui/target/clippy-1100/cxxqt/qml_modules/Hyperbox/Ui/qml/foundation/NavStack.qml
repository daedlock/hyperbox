import QtQuick
import Hyperbox.Ui

// The one navigation controller (HB-268): a stack of pages with the motion of the design system
// (README "Layout", push and pop). Every screen that moves between pages uses it.
//     NavStack { id: nav; anchors.fill: parent }
//     nav.show(appearancePage, forward)  // a menu choice: replaces the whole stack
//     nav.open(accountPage)              // drill in
//     nav.back()                         // back
// - Open (push): the new page comes in from push-offset on the right and fades in
//   (duration-push, ease-enter); the old page moves push-offset to the left and fades
//   (duration-exit, ease-exit).
// - Back (pop): the top page moves out to the right and fades (duration-exit); the page under it
//   comes back from -push-offset and fades in (duration-pop, ease-enter).
// - Show: the menu is a vertical list, so the new page comes push-offset from below when its menu
//   item is lower (`forward`), else from above, and fades in (duration-push, ease-enter); the old
//   page fades out (duration-exit). This is calendar M2 on the vertical axis.
// - Reduced motion (motion-scale 0): no movement, a crossfade over duration-exit.
// Only opacity and position move, on the render thread (Animators); a page is laid out once, at
// the stack's size. A page is opaque: during a push the old page is under the new one.
// Pages are items the caller declares (visible: false); the stack takes them as its children and
// hides the ones it does not show; it never destroys them.
// Not Qt's StackView: it ignores mouse input during a transition, and here input never waits
// (README "Motion"). The new page takes input at once and the old one at once stops; a new call
// during a motion ends the motion first.
// Focus: open() gives it to the new page's first control and back() returns it to the control
// that opened the page. A menu choice keeps it in the menu; when it was in the old page, it goes to
// the new page. A page with a `focusFirst()` function places the focus itself.
Item {
    id: root

    // The pages, from the bottom of the stack to the top.
    property var pages: []
    readonly property int depth: pages.length
    readonly property Item currentItem: depth > 0 ? pages[depth - 1] : null
    readonly property bool busy: motion.running
    // The motion's distance: none with reduced motion.
    readonly property real offset: Theme.motionScale > 0 ? Theme.pushOffset : 0
    // The direction of the last show(): true when the new page is lower in the menu.
    property bool forward: true

    // The running motion: "open", "back" or "show", and its two pages.
    property string kind
    property Item entering: null
    property Item leaving: null
    // The control that opened each page above the first, for back().
    property var openers: []

    // A menu choice: `page` replaces the whole stack. The first page shows at once.
    function show(page, forward) {
        if (currentItem === page && depth === 1) return
        const inside = holds(root, Window.activeFocusItem)
        const reason = focusReason()
        const from = currentItem
        for (const p of pages)
            if (p !== from && p !== page) p.visible = false
        root.forward = forward
        openers = []
        pages = [page]
        run("show", from, page)
        if (inside) focusFirst(page, reason)
    }
    // Drill in: `page` goes on top.
    function open(page) {
        const reason = focusReason()
        openers = [...openers, Window.activeFocusItem]
        const from = currentItem
        pages = [...pages, page]
        run("open", from, page)
        focusFirst(page, reason)
    }
    // Back to the page under the top one.
    function back() {
        if (depth < 2) return
        const reason = focusReason()
        const opener = openers[openers.length - 1]
        openers = openers.slice(0, -1)
        const from = currentItem
        pages = pages.slice(0, -1)
        run("back", from, currentItem)
        if (opener && opener.visible) opener.forceActiveFocus(reason)
        else focusFirst(currentItem, reason)
    }

    // `item` is `parent` or inside it. (QQuickItem::isAncestorOf is not callable from QML.)
    function holds(parent, item) {
        for (; item; item = item.parent)
            if (item === parent) return true
        return false
    }
    // The focus ring shows on the new control only when the keyboard made the move.
    function focusReason() {
        return Window.activeFocusItem?.visualFocus ? Qt.TabFocusReason : Qt.OtherFocusReason
    }
    function focusFirst(page, reason) {
        if (typeof page.focusFirst === "function") return page.focusFirst()
        const item = page.nextItemInFocusChain(true)
        if (item && item !== page && holds(page, item)) item.forceActiveFocus(reason)
    }

    function run(next, from, to) {
        if (motion.running) {
            motion.stop()
            settle()
        }
        if (to.parent !== root) {
            to.parent = root
            to.anchors.fill = root
        }
        kind = next
        entering = to
        leaving = from === to ? null : from
        // Back: the page that leaves stays on top while it fades.
        to.z = next === "back" ? 0 : 1
        to.enabled = true
        to.visible = true
        if (leaving) {
            leaving.z = next === "back" ? 1 : 0
            leaving.enabled = false
            motion.start()
        } else {
            settle()
        }
    }
    // The end of a motion: the new page in place, the old one hidden and reset.
    function settle() {
        if (leaving) {
            leaving.visible = false
            leaving.enabled = true
            leaving.x = 0
            leaving.y = 0
            leaving.opacity = 1
        }
        if (entering) {
            entering.x = 0
            entering.y = 0
            entering.opacity = 1
        }
        entering = leaving = null
    }

    ParallelAnimation {
        id: motion
        onFinished: root.settle()

        XAnimator {
            target: root.entering
            from: root.kind === "open" ? root.offset : root.kind === "back" ? -root.offset : 0
            to: 0
            duration: Theme.fade(root.kind === "back" ? Theme.duration.pop : Theme.duration.push)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
        YAnimator {
            target: root.entering
            from: root.kind !== "show" ? 0 : root.forward ? root.offset : -root.offset
            to: 0
            duration: Theme.fade(Theme.duration.push)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
        OpacityAnimator {
            target: root.entering
            // Every change fades in (owner, 2026-11-20); with reduced motion it is only the fade.
            from: 0
            to: 1
            duration: Theme.fade(root.kind === "back" ? Theme.duration.pop : Theme.duration.push)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
        XAnimator {
            target: root.leaving
            from: 0
            to: root.kind === "open" ? -root.offset : root.kind === "back" ? root.offset : 0
            duration: Theme.fade(Theme.duration.exit)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        OpacityAnimator {
            target: root.leaving
            from: 1
            to: 0
            duration: Theme.fade(Theme.duration.exit)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
    }
}
