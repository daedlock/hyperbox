import QtQuick
import QtQuick.Effects
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// One message of a thread. Collapsed: sender, one line, time; click to expand. Open: the header
// with sender, recipients, time, Reply and More, then the body: a `bodyComponent` (the app's mail
// page, plain text and HTML alike: docs/adr/0015). `reply`: the reply box (or its draft line) joined to the bottom
// of the card, under a 1px line (InlineReply README).
T.Control {
    id: root

    property url photoSource
    property string from
    // The recipient line under the sender, such as "to you, Omar".
    property string email: qsTr("to you")
    property string time
    property string exactTime
    property bool collapsed: false
    // Closed, keep the body: the one that the last open made, or one the host prepares before a
    // click (the host keeps a few: each HTML page is a Chromium renderer).
    property bool keepBody: false
    // The pointer or the keyboard focus is on the collapsed card: it may open next.
    readonly property bool mayOpen: collapsed && (compactHit.containsMouse || disclosure.activeFocus)
    // The message has a star: a filled star before the time.
    property bool starred: false
    // A collapsed row that was unread when the thread opened: a 6 px accent-solid dot
    // before the time, until you leave the thread.
    property bool unread: false
    // The one line a collapsed card shows.
    property string snippet
    // [{ name, size, kind, source, phase, progress, offline, runsCode, menuOpen, dragging }]:
    // AttachmentTile's properties.
    property var attachments: []
    // One tile per row at the card's width, with a 140px thumbnail (a window under width-medium).
    property bool narrowFiles: false
    // The tile of file `index`, for the previewer's motion and the focus after it closes.
    function attachmentTile(index) { return filesRow ? filesRow.tiles.itemAt(index) : null }
    property Item filesRow: null
    // A notice between the header and the body, such as a Banner for blocked remote images. An
    // item with `shown: false` takes no place (an invitation card that found no invitation).
    property Component notice: null
    // The body.
    property Component bodyComponent: null
    // The body is not on this computer (README "Body not on this computer", old-mail.md R2–R6):
    // downloading | offline | failed | busy | deleted. The card shows the snippet and a line
    // about the body in place of `bodyComponent`.
    property string bodyState: ""
    // downloading: the size after the slow line ("1.2 MB of 4.0 MB", no-break spaces); empty
    // when it is not known.
    property string bodyProgress: ""
    // busy: who asked to wait, and when the message downloads (Unix ms).
    property string bodyProvider: "Gmail"
    property real bodyRetryAt: 0
    // failed: "Try again".
    signal bodyRetryClicked()
    // The body is an HTML mail: edge to edge under a 1px line; last in the
    // card, it takes the card's bottom corners (.hb-msg__body--html). The app no longer uses it
    // (every body sits in the card padding); the designer updates the README.
    property bool html: false
    // Your own unsent mail (the Outbox): no Reply, Reply all, More or details; its files are shown
    // only (not on this computer to open or save).
    property bool readOnly: false
    property bool canReplyAll: false
    // The reply box or the draft line of this message. The card takes it as its bottom part: it
    // grows in, and fades then collapses when it is set back to null. One item can move between
    // cards; the card it left only collapses.
    property Item reply: null
    // The box is open here: the Reply button shows its active state.
    property bool replying: false
    // Focus is in the box: the accent ring goes round the whole card.
    property bool replyFocus: false
    readonly property bool hasReply: reply !== null
    function focusReplyButton() { actions.item?.replyButton.forceActiveFocus(Qt.OtherFocusReason) }
    // Keyboard focus on the card: its disclosure, which a collapsed card rings as a whole. `quiet`:
    // the app moved it (a fold handed its place to this card), so no tooltip comes with it.
    function focusHeader(reason, quiet) {
        disclosure.quietFocus = quiet === true
        disclosure.forceActiveFocus(reason)
    }
    // The controls of an open card are made when it opens: a thread makes all its cards at once,
    // and a collapsed card that made them cost the reader 80 ms per thread on real mail.
    readonly property bool opening: !collapsed || openness > 0 || headerOpenness > 0
    // Draws a state without input, for the gallery and the state matrix: hover | active.
    property string forceState: ""

    signal expandClicked()
    signal collapseClicked()
    signal replyClicked()
    signal replyAllClicked()
    signal moreClicked(Item anchor)
    signal senderClicked(Item anchor)
    signal detailsClicked()
    property Component details: null
    signal contextRequested(Item anchor, real x, real y, bool keyboard)

    // Children (including attachments) can handle a right click first. Left clicks go
    // straight to the expand button, text links and header controls.
    MouseArea {
        z: -0.5
        anchors.fill: parent
        acceptedButtons: Qt.RightButton
        onClicked: event => root.contextRequested(root, event.x, event.y, false)
    }
    Keys.onPressed: event => {
        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers === Qt.ShiftModifier)) {
            event.accepted = true
            root.contextRequested(root, root.inset, root.collapsed ? root.height : root.headerInset, true)
        }
    }
    // A link in the plain text, for the desktop's browser.
    signal linkActivated(string link)
    // The file at `index`: its tile's Preview (the eye, Space), Save, "…" and right click, Show in
    // folder (a saved file), Try again, Ctrl C and Ctrl O. Save all, with 2 or more files.
    signal attachmentPreviewClicked(int index)
    signal attachmentDownloadClicked(int index)
    signal attachmentShowClicked(int index)
    signal attachmentRetryClicked(int index)
    signal attachmentCopyRequested(int index)
    signal attachmentOpenInAppRequested(int index)
    signal attachmentMenuRequested(int index, Item anchor, real x, real y, bool keyboard)
    signal saveAllClicked()
    signal attachmentDragStarted(int index)

    // The header stays mounted. Only the height below it changes. The body can report
    // a new measured height while it is opening, for example when an HTML page loads.
    readonly property int inset: 18
    readonly property int headerInset: 12
    readonly property int bodyGap: 14
    readonly property int bodyBottom: html && attachments.length === 0 && !hasReply ? 0 : 18
    property bool ready: false
    property real openness: 0
    // Drives the header handover (snippet -> recipients, actions, chevron). Starts immediately on
    // click even when a cold HTML body is still measuring, so the click never feels dead.
    property real headerOpenness: 0
    // Decoupled body opacity while opening so the body fades in smoothly with the spring unfold.
    property real bodyOpacity: 0
    // Optional scrolling viewport for tall cards: caps the animated travel to the visible span and
    // attaches the off-screen remainder once the card edge clears the viewport bottom.
    property Flickable viewport: null
    // The header's open parts (recipients, Reply, More) and its collapsed snippet share their
    // places: the one goes out by this point of the motion, the other comes in after it.
    readonly property real handOver: 0.35
    property real spaceBelowHeader: headerInset
    readonly property real naturalSpace: collapsed ? headerInset : bodyGap + (bodyLoader.item ? bodyLoader.item.implicitHeight : 0) + bodyBottom
    // Opens and resizes without motion: in a compact window the page push is the only motion
    // (owner, 2026-11-12).
    property bool instantMotion: false
    // Opens and closes without motion: the card takes its new height and shows its body in one
    // frame. A reader opens many messages, and a motion on each one is noise (owner, 2026-12-01).
    property bool noMotion: true
    readonly property bool snapHeight: Theme.motionScale === 0 || instantMotion || noMotion
    readonly property int motionDuration: (collapsed ? Theme.duration.base : Theme.duration.slow) * Theme.motionScale
    readonly property bool bodyMeasured: bodyState !== "" || bodyComponent === null
        || (bodyLoader.item !== null && bodyLoader.item.bodyMeasured)
    property bool waitingForBody: false
    property bool bodyTimedOut: false
    property bool heightCapped: false
    property real springTarget: headerInset
    property real springVelocity: 0
    property real springOpenSpan: 1
    property bool springClosing: false
    property bool springDrivesOpenness: false
    readonly property real bodySlideOffset: Theme.motionScale === 0 || instantMotion ? 0
        : (collapsed ? -5 : -10) * (1 - openness)
    readonly property real bodyRevealOpacity: Theme.motionScale === 0 || instantMotion
        ? Motion.incoming(openness, collapsed ? 0.6 : 0.22)
        : (collapsed ? Math.min(bodyOpacity, Motion.incoming(openness, 0.6), Motion.incoming(headerOpenness, handOver)) : bodyOpacity)

    function targetSpace() {
        return collapsed ? headerInset : bodyGap + (bodyLoader.item ? bodyLoader.item.implicitHeight : 0) + bodyBottom
    }
    function visibleSpaceCap() {
        if (!viewport || viewport.height <= 0) return Number.POSITIVE_INFINITY
        const topInViewport = mapToItem(viewport, 0, 0).y
        const headerHeight = headerInset + header.implicitHeight
        // Let the card's bottom edge travel 36 px past the viewport bottom before attaching any
        // off-screen remainder so the full spring curve plays in view.
        const remaining = viewport.height - (topInViewport + headerHeight) + 36
        return Math.max(headerInset + 120, remaining)
    }
    function cappedTarget(space) {
        if (collapsed || snapHeight) {
            heightCapped = false
            return space
        }
        const cap = visibleSpaceCap()
        if (space > cap && spaceBelowHeader < cap) {
            heightCapped = true
            return cap
        }
        heightCapped = false
        return space
    }
    function isBodyMeasured() {
        if (bodyState !== "" || bodyComponent === null) return true
        if (!bodyLoader.item) return false
        return bodyLoader.item.isBodyMeasured()
    }
    function needsBodyWait() {
        return !collapsed && openness === 0 && !bodyTimedOut
            && Theme.motionScale > 0 && !instantMotion && !isBodyMeasured()
    }

    // Animate from the current frame on reversal or remeasurement. Standalone animations
    // can be stopped synchronously when the desktop switches to reduced motion.
    function moveTo(animation, value, customDuration) {
        const targetDuration = customDuration !== undefined
            ? customDuration
            : (collapsed ? Theme.duration.base : Theme.duration.slow) * Theme.motionScale
        if (snapHeight) {
            animation.stop()
            root[animation.property] = value
            return
        }
        if (animation.running && animation.to === value && animation.duration === targetDuration) return
        animation.stop()
        if (root[animation.property] === value) return
        animation.duration = targetDuration
        animation.to = value
        animation.start()
    }
    function finishHeightSpring() {
        heightSpring.running = false
        springVelocity = 0
        if (heightCapped && !collapsed) {
            heightCapped = false
            spaceBelowHeader = naturalSpace
        } else {
            spaceBelowHeader = springTarget
        }
        if (springDrivesOpenness) {
            springDrivesOpenness = false
            openness = collapsed ? 0 : 1
        }
        if (collapsed) bodyOpacity = 0
    }
    function startHeightSpring(target, driveOpenness) {
        if (snapHeight) {
            heightSpring.running = false
            springVelocity = 0
            heightCapped = false
            springDrivesOpenness = false
            spaceBelowHeader = naturalSpace
            openness = collapsed ? 0 : 1
            return
        }
        springTarget = target
        springClosing = collapsed
        if (driveOpenness !== undefined) springDrivesOpenness = driveOpenness
        if (!collapsed) {
            springOpenSpan = Math.max(1, target - headerInset)
        } else if (spaceBelowHeader > headerInset + 1) {
            springOpenSpan = Math.max(1, spaceBelowHeader - headerInset)
        }
        if (Math.abs(spaceBelowHeader - springTarget) < 0.5 && Math.abs(springVelocity) < 8) {
            finishHeightSpring()
            return
        }
        heightSpring.running = true
    }
    function startBodyFadeIn(fromColdWait) {
        bodyFadeIn.stop()
        if (snapHeight) {
            bodyOpacity = 1
            return
        }
        if (bodyOpacity >= 1) return
        // With the spring's soft takeoff, start fading almost immediately (0 ms after a cold wait
        // or reversal, 16 ms on a fresh warm open) so the card never slides open as an empty box.
        const pauseMs = !fromColdWait && bodyOpacity <= 0.01 ? Math.round(16 * Theme.motionScale) : 0
        const fadeMs = Math.max(1, Math.round(150 * Theme.motionScale))
        bodyFadePause.duration = pauseMs
        bodyFadeAnim.duration = fadeMs
        bodyFadeIn.start()
    }
    function beginOpen(fromColdWait) {
        // The header first: without motion, its open height and the body's come in one change.
        moveTo(headerMotion, 1, Math.round(180 * Theme.motionScale))
        const target = cappedTarget(targetSpace())
        startHeightSpring(target, openness < 1)
        startBodyFadeIn(fromColdWait === true)
    }
    function cancelBodyWait() {
        waitingForBody = false
        bodyWait.stop()
        paintSettle.running = false
    }
    Component.onCompleted: {
        openness = collapsed ? 0 : 1
        headerOpenness = openness
        bodyOpacity = openness
        spaceBelowHeader = naturalSpace
        if (reply) {
            shownReply = reply
            reply.parent = replyColumn
            replyOpacity = 1
            replySpace = Qt.binding(() => root.replyTarget)
        }
        ready = true
    }
    onOpennessChanged: {
        // Keep direct openness stepping (tests and reduced motion) synchronized.
        if (!headerMotion.running && !waitingForBody && !heightSpring.running)
            headerOpenness = openness
        if (collapsed && openness === 0)
            bodyOpacity = 0
    }
    onBodyStateChanged: {
        if (!ready || collapsed || openness === 0) return
        // Hydrating an already-open card from "downloading" to an unmeasured HTML body: hold the
        // current skeleton height until the page measures instead of shrinking to the 44 px stub.
        if (bodyState === "" && Theme.motionScale > 0 && !instantMotion && !isBodyMeasured()) {
            heightSpring.running = false
            springVelocity = 0
            bodyFadeIn.stop()
            bodyOpacity = 0
            bodyTimedOut = false
            waitingForBody = true
            paintSettle.running = false
            bodyWait.restart()
        }
    }
    onCollapsedChanged: {
        if (!ready) return
        if (collapsed) {
            bodyTimedOut = false
            heightCapped = false
            cancelBodyWait()
            bodyFadeIn.stop()
            if (!snapHeight) {
                const cap = visibleSpaceCap()
                if (spaceBelowHeader > cap) {
                    spaceBelowHeader = cap
                    springVelocity = 0
                }
            }
            moveTo(headerMotion, 0, Math.round(120 * Theme.motionScale))
            startHeightSpring(headerInset, true)
            return
        }
        if (needsBodyWait()) {
            heightSpring.running = false
            springVelocity = 0
            springDrivesOpenness = false
            bodyFadeIn.stop()
            bodyOpacity = 0
            heightCapped = false
            waitingForBody = true
            paintSettle.running = false
            bodyWait.restart()
            // Start the header handover right away so the click feels immediate while the body measures.
            moveTo(headerMotion, 1, Math.round(150 * Theme.motionScale))
            return
        }
        cancelBodyWait()
        beginOpen(false)
    }
    onBodyMeasuredChanged: {
        if (!waitingForBody || !bodyMeasured) return
        bodyWait.stop()
        if (bodyLoader.item?.asyncBody) {
            paintSettle.running = true
        } else {
            waitingForBody = false
            beginOpen(true)
        }
    }
    onNaturalSpaceChanged: {
        if (!ready || waitingForBody || needsBodyWait()) return
        if (!collapsed && !bodyTimedOut && Theme.motionScale > 0 && !instantMotion && !isBodyMeasured()) {
            // Body switched to an unmeasured async body (for example, downloading -> HtmlBody):
            // hold the current height until it measures instead of shrinking to the 44 px stub.
            heightSpring.running = false
            springVelocity = 0
            bodyFadeIn.stop()
            bodyOpacity = 0
            waitingForBody = true
            paintSettle.running = false
            bodyWait.restart()
            return
        }
        const target = cappedTarget(naturalSpace)
        startHeightSpring(target)
    }
    onInstantMotionChanged: {
        if (!ready || !instantMotion) return
        heightCapped = false
        if (waitingForBody) {
            cancelBodyWait()
            beginOpen(true)
        } else if (heightSpring.running || headerMotion.running || bodyFadeIn.running) {
            heightSpring.running = false
            springVelocity = 0
            springDrivesOpenness = false
            bodyFadeIn.stop()
            moveTo(headerMotion, collapsed ? 0 : 1)
            spaceBelowHeader = naturalSpace
            openness = collapsed ? 0 : 1
            bodyOpacity = collapsed ? 0 : 1
        }
    }
    Connections {
        target: Theme
        function onMotionScaleChanged() {
            if (root.ready && Theme.motionScale === 0) {
                root.heightCapped = false
                root.cancelBodyWait()
                heightSpring.running = false
                root.springVelocity = 0
                root.springDrivesOpenness = false
                bodyFadeIn.stop()
                root.moveTo(headerMotion, root.collapsed ? 0 : 1)
                root.spaceBelowHeader = root.naturalSpace
                root.openness = root.collapsed ? 0 : 1
                root.bodyOpacity = root.collapsed ? 0 : 1
            }
        }
    }
    // One frame lets the body ColumnLayout polish its new implicitHeight before the
    // open motion starts, and aligns the start of the motion with the frame boundary.
    FrameAnimation {
        id: paintSettle
        onTriggered: {
            running = false
            if (!root.waitingForBody) return
            root.waitingForBody = false
            root.beginOpen(true)
        }
    }
    // Critically-damped spring for card height: lifts off from zero velocity instead of slamming
    // from frame 1, glides smoothly to rest at any display refresh rate, and preserves momentum on
    // mid-flight reversal.
    FrameAnimation {
        id: heightSpring
        onTriggered: {
            if (root.snapHeight) {
                root.finishHeightSpring()
                return
            }
            const rawDt = frameTime > 0 ? Math.min(0.05, frameTime) : (1 / 60)
            const dt = rawDt / Math.max(0.01, Theme.motionScale)
            const stiffness = root.springClosing ? 480 : 340
            const damping = 2 * Math.sqrt(stiffness)
            const substeps = 4
            const h = dt / substeps
            let pos = root.spaceBelowHeader
            let vel = root.springVelocity
            const target = root.springTarget
            for (let i = 0; i < substeps; ++i) {
                const acc = -stiffness * (pos - target) - damping * vel
                vel += acc * h
                pos += vel * h
            }
            if (pos < root.headerInset) {
                pos = root.headerInset
                if (vel < 0) vel = 0
            }
            root.springVelocity = vel
            if (Math.abs(pos - target) < 0.5 && Math.abs(vel) < 8) {
                root.finishHeightSpring()
                return
            }
            root.spaceBelowHeader = pos
            if (root.springDrivesOpenness) {
                const progress = (pos - root.headerInset) / root.springOpenSpan
                root.openness = Math.max(0.001, Math.min(0.999, progress))
            }
        }
    }
    Timer {
        id: bodyWait
        interval: 350
        onTriggered: {
            if (!root.waitingForBody) return
            root.bodyTimedOut = true
            root.waitingForBody = false
            root.beginOpen(true)
        }
    }
    NumberAnimation {
        id: headerMotion
        target: root
        property: "headerOpenness"
        duration: root.motionDuration
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.easing.standard
    }
    SequentialAnimation {
        id: bodyFadeIn
        PauseAnimation { id: bodyFadePause; duration: 0 }
        NumberAnimation {
            id: bodyFadeAnim
            target: root
            property: "bodyOpacity"
            to: 1
            duration: Math.round(150 * Theme.motionScale)
            easing.type: Easing.OutQuad
        }
    }

    readonly property bool showHover: collapsed && (compactHit.containsMouse || forceState === "hover")
    readonly property bool showActive: collapsed && (compactHit.pressed || forceState === "active")
    padding: 0
    implicitWidth: implicitContentWidth
    implicitHeight: Math.round(headerInset + header.implicitHeight + spaceBelowHeader + replySpace)

    // .hb-msg__reply: 18px under the body, a 1px line, then the box to the card's bottom edge.
    readonly property real replyTarget: hasReply ? 1 + replyColumn.implicitHeight : 0
    // The height when the running motions end, for a reader that scrolls in the same motion.
    readonly property real finalHeight: Math.round(headerInset + header.implicitHeight + naturalSpace + replyTarget)
    property real replySpace: 0
    property real replyOpacity: 0
    readonly property bool replyInstant: Theme.motionScale === 0 || instantMotion
    // The item in the slot now; it stays while it fades out.
    property Item shownReply: null
    onReplyChanged: {
        replyClose.stop()
        replyOpen.stop()
        replyResize.stop()
        if (reply) {
            // The box becomes its draft line (Esc) or the line the box: the slot changes height
            // over duration-base.
            const swap = shownReply !== null && shownReply !== reply && shownReply.parent === replyColumn && replyOpacity > 0
            if (shownReply && shownReply !== reply && shownReply.parent === replyColumn) shownReply.parent = null
            shownReply = reply
            reply.parent = replyColumn
            if (replyInstant) {
                replyOpacity = 1
                replySpace = Qt.binding(() => root.replyTarget)
            } else if (swap) {
                replyOpacity = 1
                replySpace = replySpace
                replyResize.start()
            } else {
                replyOpen.start()
            }
            return
        }
        replySpace = replySpace
        // The box went to another card: only the space collapses here.
        if (replyColumn.children.length < 2) replyOpacity = 0
        if (replyInstant) {
            replyOpacity = 0
            replySpace = 0
        } else {
            replyClose.start()
        }
    }
    NumberAnimation {
        id: replyResize
        target: root; property: "replySpace"; to: root.replyTarget
        duration: Theme.duration.base * Theme.motionScale
        easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
        onFinished: root.replySpace = Qt.binding(() => root.replyTarget)
    }
    // Grows over duration-slow on the entrance curve, so most of the box shows early and its
    // end (Send) is cut only briefly; the box fades in over duration-base from the first frame,
    // so the space never shows empty.
    ParallelAnimation {
        id: replyOpen
        NumberAnimation {
            target: root; property: "replySpace"; to: root.replyTarget
            duration: Theme.duration.slow * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
        NumberAnimation {
            target: root; property: "replyOpacity"; to: 1
            duration: Theme.duration.base * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
        }
        onFinished: root.replySpace = Qt.binding(() => root.replyTarget)
    }
    // Fades over duration-exit, then collapses over duration-base.
    SequentialAnimation {
        id: replyClose
        NumberAnimation {
            target: root; property: "replyOpacity"; to: 0
            duration: Theme.fade(Theme.duration.exit)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        NumberAnimation {
            target: root; property: "replySpace"; to: 0
            duration: Theme.duration.base * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
        }
    }

    background: Item {
        // .hb-msg.is-focus: a collapsed card is one control, so its focus ring goes round the
        // whole card, outside the card shadow (shadow-card paints over it, as in CSS).
        FocusRing {
            visible: (root.collapsed && disclosure.visualFocus) || root.forceState === "focus"
            radius: Theme.radiusLg
        }
        // The ring is drawn first, under the card shadow, as CSS paints it. It comes in at once
        // and goes out over duration-fast.
        Rings {
            rings: [{ width: 1, color: Theme.accentSolid }]
            radius: Theme.radiusLg
            opacity: root.replyFocus ? 1 : 0
            visible: opacity > 0
            Behavior on opacity {
                NumberAnimation {
                    id: ringFade
                    duration: ringFade.targetValue === 1 ? 0 : Theme.duration.fast * Theme.motionScale
                }
            }
        }
        Surface {
            anchors.fill: parent
            level: Theme.shadow.card
            radius: Theme.radiusLg
            color: root.showActive ? Theme.surfaceCardPressed : root.showHover ? Theme.surfaceCardHover : Theme.surfaceCard
            Behavior on color {
                enabled: root.ready && Theme.motionScale > 0 && !root.instantMotion
                ColorAnimation {
                    duration: Theme.duration.fast * Theme.motionScale
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.easing.standard
                }
            }
        }
    }

    // Clicking anywhere on the short card uses the same disclosure as keyboard navigation.
    MouseArea {
        id: compactHit
        z: 1
        anchors.fill: parent
        enabled: root.collapsed
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton
        onClicked: {
            disclosure.forceActiveFocus(Qt.MouseFocusReason)
            root.expandClicked()
        }
    }

    contentItem: Item {
        implicitWidth: header.implicitWidth + 2 * root.inset
        clip: true

        RowLayout {
            id: header
            anchors {
                left: parent.left; right: parent.right; top: parent.top
                leftMargin: root.inset; rightMargin: root.inset; topMargin: root.headerInset
            }
            spacing: 10
            Avatar {
                photoSource: root.photoSource
                name: root.from
                size: 32
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.fillHeight: false
                Layout.minimumWidth: 0
                spacing: 1
                InlineAction {
                    Layout.fillWidth: true
                    Layout.leftMargin: -4
                    Layout.maximumWidth: Math.ceil(implicitWidth)
                    Layout.minimumWidth: 0
                    enabled: !root.collapsed
                    Accessible.ignored: root.collapsed
                    style: Theme.text.row
                    weight: 600
                    restColor: Theme.fg
                    hoverColor: Theme.fg
                    text: root.from
                    Accessible.description: qsTr("Show sender")
                    onClicked: root.senderClicked(this)
                }
                Item {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    implicitHeight: Theme.text.caption.lineHeight
                    Label {
                        // As wide as when collapsed: the column widens while Reply and More go,
                        // and the elision would move along the line.
                        anchors { fill: parent; rightMargin: -actionSlot.width }
                        style: Theme.text.caption
                        color: Theme.fgMuted
                        elide: Text.ElideRight
                        text: root.snippet || root.email
                        opacity: Motion.outgoing(root.headerOpenness, root.handOver)
                        visible: opacity > 0
                        Accessible.ignored: true
                    }
                    Loader {
                        anchors { fill: parent; leftMargin: -4 }
                        active: root.opening
                        opacity: Motion.incoming(root.headerOpenness, root.handOver)
                        visible: opacity > 0
                        enabled: !root.collapsed
                        sourceComponent: RowLayout {
                        spacing: 0
                        InlineAction {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            Layout.maximumWidth: Math.ceil(implicitWidth)
                            style: Theme.text.caption
                            restColor: Theme.fgSubtle
                            hoverColor: Theme.fgMuted
                            enabled: !root.readOnly
                            text: root.email
                            trailingIcon: root.readOnly ? "" : "chevron-down"
                            trailingIconFlipped: root.details !== null
                            Accessible.checkable: true
                            Accessible.checked: root.details !== null
                            Accessible.description: root.details ? qsTr("Hide details") : qsTr("Show details")
                            onClicked: root.detailsClicked()
                        }
                        Item { Layout.fillWidth: true }
                        }
                    }
                }
            }
            // Reply and More reveal into the space after the sender. The timestamp and
            // disclosure keep the same position at the trailing edge throughout.
            RowLayout {
                spacing: 0
                Item {
                    id: actionSlot
                    Layout.preferredWidth: root.headerOpenness * (actions.implicitWidth + header.spacing)
                    Layout.minimumWidth: Layout.preferredWidth
                    Layout.maximumWidth: Layout.preferredWidth
                    implicitHeight: actions.implicitHeight
                    clip: true
                    Loader {
                        id: actions
                        anchors { right: parent.right; rightMargin: header.spacing; verticalCenter: parent.verticalCenter }
                        active: root.opening
                        opacity: Motion.incoming(root.headerOpenness, root.handOver)
                        visible: opacity > 0
                        enabled: !root.collapsed
                        sourceComponent: RowLayout {
                        readonly property alias replyButton: replyButton
                        spacing: header.spacing
                        IconButton {
                            id: replyButton
                            objectName: "messageReplyButton"
                            visible: !root.readOnly
                            active: root.replying
                            size: "sm"
                            onCard: true
                            icon.name: "reply"
                            text: qsTr("Reply")
                            kbd: "R"
                            onClicked: root.replyClicked()
                        }
                        IconButton {
                            visible: !root.readOnly && root.canReplyAll
                            size: "sm"
                            onCard: true
                            icon.name: "reply-all"
                            text: qsTr("Reply all")
                            kbd: "Shift R"
                            onClicked: root.replyAllClicked()
                        }
                        IconButton {
                            visible: !root.readOnly
                            size: "sm"
                            onCard: true
                            icon.name: "more"
                            text: qsTr("More actions")
                            onClicked: root.moreClicked(this)
                        }
                        }
                    }
                }
                Icon {
                    visible: root.starred
                    Layout.rightMargin: 6
                    name: "star-fill"
                    size: 13
                }
                // .hb-msg__unread
                Rectangle {
                    visible: root.collapsed && root.unread
                    Layout.rightMargin: 8
                    implicitWidth: 6
                    implicitHeight: 6
                    radius: 3
                    color: Theme.accentSolid
                    Accessible.role: Accessible.Graphic
                    Accessible.name: qsTr("Unread")
                }
                MailTimestamp {
                    id: headerTime
                    // The compact card's click target sits above its header.
                    hoveredThroughCard: root.collapsed && compactHit.containsMouse
                        && contains(mapFromItem(compactHit, compactHit.mouseX, compactHit.mouseY))
                    exactTime: root.exactTime
                    style: Theme.text.caption
                    color: Theme.fgSubtle
                    font.features: { "tnum": 1 }
                    text: root.time
                }
            }
            IconButton {
                id: disclosure
                objectName: "messageDisclosure"
                size: "sm"
                onCard: true
                implicitWidth: 28
                implicitHeight: 28
                icon.name: "chevron-right"
                contentItem.rotation: 90 * root.headerOpenness
                ownFocusRing: !root.collapsed
                text: root.collapsed ? qsTr("Expand message from %1").arg(root.from)
                                     : qsTr("Collapse message from %1").arg(root.from)
                Accessible.checkable: true
                Accessible.checked: !root.collapsed
                Accessible.description: root.collapsed ? [root.snippet || root.email, root.exactTime || root.time].filter(Boolean).join(", ") : (root.exactTime || root.time)
                onClicked: {
                    quietFocus = true
                    if (root.collapsed) root.expandClicked()
                    else root.collapseClicked()
                }
                Keys.onReturnPressed: clicked()
                Keys.onEnterPressed: clicked()
            }
        }

        Loader {
            id: bodyLoader
            objectName: "messageBodyLoader"
            anchors {
                top: header.bottom; topMargin: root.bodyGap
                left: parent.left; right: parent.right
            }
            // A closed card with `keepBody` keeps its body: open again, it has its page, its
            // selection and its loaded images. Closed, it is transparent and takes no input.
            active: !root.collapsed || root.openness > 0 || root.keepBody
            enabled: !root.collapsed
            transform: Translate {
                y: root.bodySlideOffset
            }
            // Opening, fades in after a brief pause while unfolding; closing, gone before the
            // snippet comes back so the snippet never shows over its own first line.
            opacity: root.bodyRevealOpacity
            sourceComponent: bodyView
        }

        // The reply slot sits outside the body's Loader, so a box that moves or closes is never
        // destroyed with a body.
        ColumnLayout {
            id: replyColumn
            anchors {
                top: bodyLoader.bottom; topMargin: 18
                left: parent.left; right: parent.right
            }
            visible: root.hasReply || replyClose.running
            opacity: root.replyOpacity
            spacing: 0
            Separator {}
        }
    }

    Component {
        id: bodyView

        Item {
            implicitHeight: column.implicitHeight
            readonly property bool asyncBody: bodyContent.item !== null && bodyContent.item.ready !== undefined
            readonly property bool bodyMeasured: root.bodyState !== "" || root.bodyComponent === null
                || (bodyContent.item !== null && (bodyContent.item.ready ?? true))
            function isBodyMeasured() {
                if (root.bodyState !== "" || root.bodyComponent === null) return true
                if (!bodyContent.item) return false
                return bodyContent.item.ready !== undefined ? bodyContent.item.ready : true
            }

            ColumnLayout {
                id: column
                anchors {
                    left: parent.left; right: parent.right; top: parent.top
                    leftMargin: root.inset; rightMargin: root.inset
                }
                spacing: root.bodyGap

                Loader {
                    active: root.details !== null
                    visible: active
                    Layout.fillWidth: true
                    sourceComponent: root.details
                }

                Loader {
                    active: root.notice !== null
                    visible: active && item?.shown !== false
                    Layout.fillWidth: true
                    sourceComponent: root.notice
                }

                Loader {
                    id: bodyContent
                    active: root.bodyComponent !== null && root.bodyState === ""
                    visible: active
                    Layout.fillWidth: true
                    Layout.leftMargin: root.html ? -root.inset : 0
                    Layout.rightMargin: root.html ? -root.inset : 0
                    sourceComponent: root.html ? htmlFrame : root.bodyComponent
                }

                Loader {
                    active: root.bodyState !== ""
                    visible: active
                    Layout.fillWidth: true
                    sourceComponent: bodyStatus
                }

                // .hb-msg__tilerow: the tiles wrap in a row, 8px apart, and never grow; "Save all (n)"
                // sits at the right, 10px above the bottom, with 2 or more files. Narrow:
                // one tile per row at the card's width (.hb-tiles-stack).
                GridLayout {
                    id: files
                    readonly property alias tiles: tiles
                    Component.onCompleted: root.filesRow = files
                    visible: root.attachments.length > 0
                    Layout.fillWidth: true
                    Layout.fillHeight: false
                    flow: root.narrowFiles ? GridLayout.TopToBottom : GridLayout.LeftToRight
                    columns: root.narrowFiles ? 1 : 2
                    columnSpacing: 12
                    rowSpacing: 8
                    Flow {
                        id: tileFlow
                        Layout.fillWidth: true
                        spacing: 8
                        Repeater {
                            id: tiles
                            // By count: a change of a file's state updates its tile, never makes a
                            // new one (focus, an open menu and thumbnails stay).
                            model: root.attachments.length
                            delegate: AttachmentTile {
                                id: tile
                                required property int index
                                readonly property var modelData: root.attachments[index] ?? ({ name: "", size: "" })
                                width: root.narrowFiles ? tileFlow.width : implicitWidth
                                narrow: root.narrowFiles
                                inert: root.readOnly
                                name: modelData.name
                                size: modelData.size
                                kind: modelData.kind ?? "other"
                                source: modelData.source ?? ""
                                thumbnailSource: modelData.thumbnail ?? ""
                                phase: modelData.phase ?? "rest"
                                progress: modelData.progress ?? -1
                                offline: modelData.offline ?? false
                                runsCode: modelData.runsCode ?? false
                                menuOpen: modelData.menuOpen ?? false
                                dragging: modelData.dragging ?? false
                                onPreviewClicked: root.attachmentPreviewClicked(index)
                                onSaveClicked: root.attachmentDownloadClicked(index)
                                onShowClicked: root.attachmentShowClicked(index)
                                onRetryClicked: root.attachmentRetryClicked(index)
                                onCopyRequested: root.attachmentCopyRequested(index)
                                onOpenInAppRequested: root.attachmentOpenInAppRequested(index)
                                onMoreClicked: anchor => root.attachmentMenuRequested(index, anchor, 0, anchor.height + Theme.space1, anchor.visualFocus)
                                onContextRequested: (x, y, keyboard) => root.attachmentMenuRequested(index, tile, x, y, keyboard)
                                onStepRequested: delta => tiles.itemAt(index + delta)?.forceActiveFocus(Qt.TabFocusReason)
                                onDragStarted: root.attachmentDragStarted(index)
                            }
                        }
                    }
                    TextLink {
                        objectName: "saveAll"
                        visible: root.attachments.length > 1 && !root.readOnly
                        Layout.alignment: root.narrowFiles ? Qt.AlignRight : Qt.AlignRight | Qt.AlignBottom
                        Layout.bottomMargin: root.narrowFiles ? 0 : 10
                        text: qsTr("Save all (%1)").arg(root.attachments.length)
                        onClicked: root.saveAllClicked()
                    }
                }
            }
        }
    }

    // A body that is not here: the snippet (.hb-msg__pending, fg-muted, none when deleted), then
    // 12 px under it the skeleton lines (after delay-skeleton) and the slow line (after
    // delay-slow-status), or the status line (.hb-msg__status: 13/18, a 14 px icon, gap 8).
    Component {
        id: bodyStatus

        ColumnLayout {
            id: pending
            spacing: 12
            readonly property var line: ({
                offline: ["wifi-off", qsTr("This message is not on this computer yet. Connect to the internet to read it."), ""],
                failed: ["alert", qsTr("This message did not download."), qsTr("Try again")],
                busy: ["clock", qsTr("%1 asked Hyperbox to wait. The message downloads at %2.").arg(root.bodyProvider)
                    .arg(new Date(root.bodyRetryAt).toLocaleTimeString(Format.locale, Locale.ShortFormat)), ""],
                deleted: ["trash", qsTr("This message was deleted on the server."), ""]
            })[root.bodyState] ?? null

            Label {
                objectName: "bodySnippet"
                visible: root.bodyState !== "deleted" && text !== ""
                Layout.fillWidth: true
                style: Theme.text.body
                color: Theme.fgMuted
                wrapMode: Text.WordWrap
                text: root.snippet === "" ? "" : root.snippet.endsWith("…") ? root.snippet : root.snippet + "…"
            }
            // .hb-msg__fetch: the skeleton lines, then the slow line. Each download waits its own
            // delays: delay-skeleton for the lines, delay-slow-status for the slow line.
            ColumnLayout {
                id: fetch
                objectName: "bodyFetch"
                readonly property bool downloading: root.bodyState === "downloading"
                readonly property string label: root.bodyProgress !== ""
                    ? qsTr("Downloading the message · %1").arg(root.bodyProgress) : qsTr("Downloading the message…")
                visible: downloading
                Layout.fillWidth: true
                spacing: 12
                Skeleton {
                    Layout.fillWidth: true
                    // Its bars' maximum follows its width: without this, its own maximum is 0.
                    Layout.maximumWidth: Number.POSITIVE_INFINITY
                    lines: [92, 100, 64]
                    color: Theme.surfaceCardPressed
                    pending: fetch.downloading
                    label: fetch.label
                }
                Label {
                    objectName: "bodySlow"
                    visible: slow.done
                    Layout.fillWidth: true
                    style: Theme.text.row
                    color: Theme.fgSubtle
                    wrapMode: Text.WordWrap
                    font.features: { "tnum": 1 }
                    Accessible.ignored: true
                    text: fetch.label
                }
                Timer {
                    id: slow
                    property bool done: false
                    interval: Theme.timing.delaySlowStatus
                    running: fetch.downloading
                    onRunningChanged: if (running) done = false
                    onTriggered: done = true
                }
            }
            RowLayout {
                objectName: "bodyStatusLine"
                visible: pending.line !== null
                Layout.fillWidth: true
                spacing: 8
                Accessible.role: Accessible.StatusBar
                Accessible.name: statusText.text
                Icon {
                    Layout.alignment: Qt.AlignTop
                    Layout.topMargin: 2
                    name: pending.line?.[0] || "alert"
                    size: 14
                    color: Theme.fgMuted
                }
                Label {
                    id: statusText
                    // As wide as its text, wrapping when the card is narrower; the link follows it.
                    Layout.fillWidth: true
                    Layout.maximumWidth: Math.ceil(implicitWidth)
                    style: Theme.text.row
                    color: Theme.fgMuted
                    wrapMode: Text.WordWrap
                    font.features: { "tnum": 1 }
                    text: pending.line?.[1] ?? ""
                }
                TextLink {
                    id: statusLink
                    objectName: "bodyRetry"
                    Layout.alignment: Qt.AlignTop
                    Layout.topMargin: 1
                    Layout.leftMargin: -2
                    visible: text !== ""
                    text: pending.line?.[2] ?? ""
                    onClicked: root.bodyRetryClicked()
                }
                Item { Layout.fillWidth: true }
            }
        }
    }

    // .hb-msg__body--html: a 1px line, then the page. Last in the card, the page is cut to the
    // card's bottom corners (a mask on this one item; the reader is not a list, docs/adr/0002).
    Component {
        id: htmlFrame

        ColumnLayout {
            readonly property bool ready: page.item !== null && (page.item.ready ?? true)
            spacing: 0
            Separator {}
            Loader {
                id: page
                readonly property bool last: root.attachments.length === 0 && !root.hasReply
                Layout.fillWidth: true
                sourceComponent: root.bodyComponent
                // On for the page's life: a layer that turns on or off while the window resizes
                // crashes Qt in QQuickShaderEffectSource::itemGeometryChanged (AttachmentTile).
                layer.enabled: true
                layer.effect: MultiEffect {
                    maskEnabled: true
                    maskSource: corners
                    maskThresholdMin: 0.5
                    maskSpreadAtMin: 1
                }
                Rectangle {
                    id: corners
                    anchors.fill: parent
                    visible: false
                    layer.enabled: true
                    topLeftRadius: 0
                    topRightRadius: 0
                    bottomLeftRadius: page.last ? Theme.radiusLg : 0
                    bottomRightRadius: page.last ? Theme.radiusLg : 0
                }
            }
        }
    }
}
