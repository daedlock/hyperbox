import QtQuick
import Hyperbox.Ui

// The one navigation controller: a stack of pages with the motion of the design system
// (README "Layout", push and pop). Every screen that moves between pages uses it.
//     NavStack { id: nav; anchors.fill: parent }
//     nav.show(appearancePage)           // a menu choice: replaces the whole stack
//     nav.open(accountPage)              // drill in
//     nav.back()                         // back
//     nav.set([listPage, privacyPage])   // the same place in a new layout, at once
// The motion is the Settings motion (see the ParallelAnimation below): pages never show together
// and no frame is empty.
// Only opacity and position move, on the render thread (Animators) except the old page's short
// fade; a page is laid out once, at the stack's size. A page is opaque: during a show the old page fades out on top of the new one,
// during a push the new page comes in on top of the old one.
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

    // The running motion: "open", "back" or "show", and its two pages.
    property string kind
    property Item entering: null
    property Item leaving: null
    // The control that opened each page above the first, for back().
    property var openers: []

    // A menu choice: `page` replaces the whole stack. The first page shows at once.
    function show(page) {
        if (currentItem === page && depth === 1) return
        const inside = holds(root, Window.activeFocusItem)
        const reason = focusReason()
        const from = currentItem
        for (const p of pages)
            if (p !== from && p !== page) p.visible = false
        openers = []
        pages = [page]
        run("show", from, page)
        if (inside) focusFirst(page, reason)
    }
    // A new layout of the same place (a window that turns narrow): `list` replaces the stack at
    // once, with no motion.
    function set(list) {
        if (motion.running) {
            motion.stop()
            settle()
        }
        for (const p of pages)
            if (!list.includes(p)) p.visible = false
        openers = []
        pages = list
        for (const p of list) {
            if (p.parent !== root) {
                p.parent = root
                p.anchors.fill = root
            }
            p.visible = p === currentItem
            p.z = 0
        }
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
        // Back and show: the page that leaves stays on top while it fades.
        const leavingOnTop = next !== "open"
        to.z = leavingOnTop ? 0 : 1
        to.enabled = true
        to.visible = true
        if (leaving) {
            leaving.z = leavingOnTop ? 1 : 0
            leaving.enabled = false
            // The entering page waits at its start values until its part of the motion begins.
            to.opacity = reduced ? 0 : pageEnters ? 1 : next === "show" ? 0.35 : 0
            to.x = reduced ? 0 : next === "open" ? 24 : next === "back" ? -24 : 0
            if (pageEnters) to.enter(exitTime)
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

    // The Settings motion (Hyperbox Screens, page Settings). Show (a menu choice): the old page fades
    // out over 64 ms (ease-exit); the new page comes in from 35% opacity and 4 px low over
    // duration-pop (ease-enter) from 64 ms, so no frame is empty and no two pages overlap. A page
    // with `enter(delay)` brings its own parts in, one after another (SettingsPage).
    // Open: the old page moves 16 px left and fades out over 72 ms (ease-exit); the new page comes
    // 24 px from the right over duration-push (ease-enter) from 72 ms. Back is the mirror, with
    // duration-pop. Reduced motion: no movement; the two pages cross-fade over duration-exit.
    readonly property int exitTime: kind === "show" ? 64 : 72
    readonly property bool reduced: Theme.motionScale === 0
    readonly property bool pageEnters: kind === "show" && !reduced && entering !== null && typeof entering.enter === "function"

    ParallelAnimation {
        id: motion
        onFinished: root.settle()

        // On the GUI thread: with an OpacityAnimator the old page was gone in the first frames
        // of a show (a grab of the window caught the page area empty), and this fade is short.
        NumberAnimation {
            property: "opacity"
            target: root.leaving
            from: 1
            to: 0
            duration: root.reduced ? Theme.duration.exit : root.exitTime * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        XAnimator {
            target: root.leaving
            from: 0
            to: root.reduced ? 0 : root.kind === "open" ? -16 : root.kind === "back" ? 16 : 0
            duration: root.reduced ? Theme.duration.exit : root.exitTime * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        SequentialAnimation {
            PauseAnimation { duration: root.reduced ? 0 : root.exitTime * Theme.motionScale }
            ParallelAnimation {
                OpacityAnimator {
                    target: root.entering
                    from: root.reduced ? 0 : root.pageEnters ? 1 : root.kind === "show" ? 0.35 : 0
                    to: 1
                    duration: root.reduced ? Theme.duration.exit
                        : (root.kind === "show" ? Theme.duration.pop : root.kind === "back" ? Theme.duration.pop : Theme.duration.push) * Theme.motionScale
                    easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
                }
                XAnimator {
                    target: root.entering
                    from: root.reduced ? 0 : root.kind === "open" ? 24 : root.kind === "back" ? -24 : 0
                    to: 0
                    duration: (root.kind === "back" ? Theme.duration.pop : Theme.duration.push) * Theme.motionScale
                    easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
                }
                YAnimator {
                    target: root.entering
                    from: root.reduced || root.kind !== "show" || root.pageEnters ? 0 : 4
                    to: 0
                    duration: Theme.duration.pop * Theme.motionScale
                    easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
                }
            }
        }
    }
}
