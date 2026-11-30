import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The first-run card (.hb-onboard): the brand icon and "Hyperbox", then the step: a title and a
// line, and the step's own rows (OnboardRow), 24 px apart. 440 px wide; the server form sets 560.
//     OnboardCard { step: flow.step; title: qsTr("Add an account"); body: qsTr("…"); OnboardRow { card: card; … } }
// One transition system (the Add account motion spec on Hyperbox Screens):
// - A step change (T1 Next, T2 Back: set `backward` first) slides the whole step: the last frame
//   of the old step moves push-offset away and fades over duration-exit; then the new step, laid
//   out in its final place from the start, comes from push-offset the other way and fades in
//   over duration-base. The card's size follows over duration-push (duration-pop back).
// - A change inside a step (T3) moves its rows (OnboardRow); the size follows over duration-base.
// - Reduced motion: the new size at once and a cross-fade of duration-exit, with no movement.
// The lockup never moves. The parent places the card (x and y: the modal case of ADR 0003); the
// card sets its own animated width and height. While the pointer is down in the card, nothing
// changes until release.
Item {
    id: root

    property string title
    property string body
    // Text.RichText for a body with a styled part; PlainText by default.
    property int bodyFormat: Text.PlainText
    // The step on show: a change is a step change (T1, T2).
    property string step
    // Set just before a step change that goes back (T2); the card clears it.
    property bool backward: false
    // 440, or 560 for the server settings.
    property int stepWidth: 440
    default property alias content: column.data

    // The pointer is down on the card: its rows hold their state until release (OnboardRow).
    readonly property bool held: press.active
    // A step change is running: rows take their new state at once (the whole step moves).
    readonly property bool stepping: slide.running
    // False until the first layout is on screen: nothing moves before it.
    property bool ready: false

    // The size the step needs. The card's width and height move to it.
    readonly property int targetWidth: shownWidth
    readonly property int targetHeight: Math.round(column.y + column.implicitHeight + 32)
    implicitWidth: targetWidth
    implicitHeight: targetHeight

    // What the card shows: the step, title, lede and width as set, except while held.
    property string shownStep
    property string shownTitle
    property string shownBody
    property int shownBodyFormat: Text.PlainText
    property int shownWidth: 440
    function follow() {
        const oldWidth = column.width
        const oldExtent = extent
        shownTitle = title
        shownBody = body
        shownBodyFormat = bodyFormat
        shownWidth = stepWidth
        if (shownStep !== step) {
            const first = shownStep === ""
            shownStep = step
            if (!first) slideStep(oldWidth, oldExtent)
        }
    }
    onTitleChanged: if (!held) follow()
    onBodyChanged: if (!held) follow()
    onBodyFormatChanged: if (!held) follow()
    onStepWidthChanged: if (!held) follow()
    onStepChanged: if (!held) follow()
    onHeldChanged: if (!held) follow()
    Component.onCompleted: {
        follow()
        width = targetWidth
        height = targetHeight
        extent = column.height
        start.start()
    }
    Timer {
        id: start
        interval: 100
        onTriggered: root.ready = true
    }

    // Ends every running change at once: the step, the size and the rows take their new state.
    // For a card that comes back on screen after a page that covered it (the first-run pages).
    signal jumped()
    function jump() {
        slide.complete()
        size.complete()
        jumped()
    }

    // ---- Size ----

    onTargetWidthChanged: resize()
    onTargetHeightChanged: resize()
    property bool slideBack: false
    function resize() {
        const d = !ready ? 0
            : (stepping ? (slideBack ? Theme.duration.pop : Theme.duration.push) : Theme.duration.base) * Theme.motionScale
        size.stop()
        if (d === 0) {
            width = targetWidth
            height = targetHeight
            return
        }
        widthMotion.to = targetWidth
        heightMotion.to = targetHeight
        widthMotion.duration = d
        heightMotion.duration = d
        size.start()
    }
    ParallelAnimation {
        id: size
        NumberAnimation {
            id: widthMotion
            target: root
            property: "width"
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.standard
        }
        NumberAnimation {
            id: heightMotion
            target: root
            property: "height"
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.standard
        }
        onStopped: root.settleExtent()
    }

    // ---- Step change ----

    // The step's content moves with these (transform and opacity only, ADR 0012).
    property real enterX: 0
    property real enterOpacity: 1
    property real leaveX: 0
    property real leaveOpacity: 0

    function slideStep(oldWidth, oldExtent) {
        slideBack = backward
        backward = false
        if (!ready) return
        const reduced = Theme.motionScale === 0
        const direction = slideBack ? 1 : -1
        slide.stop()
        // The layer that records the column now holds the old step's last frame; the other
        // records the new step.
        const old = layerA.role === "record" ? layerA : layerB
        const next = old === layerA ? layerB : layerA
        old.freeze(oldWidth, oldExtent)
        next.role = "record"
        leaveX = enterX
        leaveOpacity = 1
        leaveMotion.to = reduced ? leaveX : leaveX + direction * Theme.pushOffset
        enterMotion.from = reduced ? 0 : -direction * Theme.pushOffset
        enterX = enterMotion.from
        enterOpacity = 0
        enterWait.duration = reduced ? 0 : Theme.duration.exit
        enterFade.duration = reduced ? Theme.duration.exit : Theme.duration.base
        slide.start()
        resize()
    }

    ParallelAnimation {
        id: slide
        NumberAnimation {
            id: leaveMotion
            target: root
            property: "leaveX"
            duration: Theme.duration.exit
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.exit
        }
        NumberAnimation {
            target: root
            property: "leaveOpacity"
            to: 0
            duration: Theme.duration.exit
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.exit
        }
        SequentialAnimation {
            PauseAnimation { id: enterWait }
            ParallelAnimation {
                NumberAnimation {
                    id: enterMotion
                    target: root
                    property: "enterX"
                    to: 0
                    duration: Theme.duration.base
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.easing.enter
                }
                NumberAnimation {
                    id: enterFade
                    target: root
                    property: "enterOpacity"
                    to: 1
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.easing.enter
                }
            }
        }
        onStopped: {
            for (const layer of [layerA, layerB])
                if (layer.role === "frozen") layer.role = ""
            root.enterX = 0
            root.enterOpacity = 1
            root.settleExtent()
        }
    }

    // The height the layers record: the column, or more while rows that leave still fade below it.
    property real extent: 0
    function settleExtent() {
        if (!size.running && !slide.running) extent = column.height
    }

    PointHandler { id: press }

    Surface {
        anchors.fill: parent
        level: Theme.shadow.card
        radius: Theme.radiusXl
        color: Theme.surface
    }

    Item {
        anchors.fill: parent
        clip: true

        // The brand: the 48 px app icon, the indigo box (Hyperbox Brand hand-off), 10 px, and the
        // name in text-heading with letter spacing −3%; the app UI keeps Geist.
        RowLayout {
            x: 32
            y: 32
            spacing: 10
            Image {
                source: "../images/hyperbox-icon.png"
                sourceSize: Qt.size(48, 48)
                Layout.preferredWidth: 48
                Layout.preferredHeight: 48
                smooth: true
                mipmap: true
                Accessible.ignored: true
            }
            Label {
                style: Theme.TextStyle {
                    font: Qt.font({ family: Theme.fontSans, pixelSize: 14, weight: 600, letterSpacing: -0.42 })
                    lineHeight: 20
                }
                text: "Hyperbox"
            }
        }

        // The step, laid out once at its final width.
        ColumnLayout {
            id: column
            x: 32
            y: 104
            width: root.shownWidth - 64
            spacing: 24
            opacity: root.enterOpacity
            transform: Translate { x: root.enterX }
            onHeightChanged: root.extent = Math.max(root.extent, height)

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 8
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.title
                    wrapMode: Text.Wrap
                    text: root.shownTitle
                    Accessible.role: Accessible.Heading
                }
                Label {
                    Layout.fillWidth: true
                    visible: text !== ""
                    style: Theme.text.body
                    color: Theme.fgMuted
                    wrapMode: Text.Wrap
                    textFormat: root.shownBodyFormat
                    // RichText (a QTextDocument) puts a line's extra height above the line, plain
                    // text below it: the padding moves it below, so both sit on the same baseline.
                    readonly property real richShift: textFormat === Text.RichText
                        ? style.lineHeight - Math.ceil(bodyMetrics.height) : 0
                    topPadding: -richShift
                    bottomPadding: richShift
                    text: root.shownBody
                    FontMetrics {
                        id: bodyMetrics
                        font: Theme.text.body.font
                    }
                }
            }
        }
    }

    // Two layers take turns. One records the column all the time (a 1 px item under the surface,
    // so its texture always holds the last frame on screen). At a step change it freezes and
    // shows that frame where the column was, while the other starts to record.
    component Layer: Item {
        id: holder
        // record | frozen | ""
        property string role: ""
        property real frozenWidth
        property real frozenHeight
        function freeze(oldWidth, oldExtent) {
            frozenWidth = oldWidth
            frozenHeight = oldExtent
            role = "frozen"
        }
        anchors.fill: parent
        clip: true
        z: role === "frozen" ? 1 : -1
        visible: role !== ""
        ShaderEffectSource {
            // Recording: under the lockup icon, where the surface covers it.
            x: holder.role === "frozen" ? column.x + root.leaveX : 40
            y: holder.role === "frozen" ? column.y : 40
            width: holder.role === "frozen" ? holder.frozenWidth : 1
            height: holder.role === "frozen" ? holder.frozenHeight : 1
            opacity: holder.role === "frozen" ? root.leaveOpacity : 1
            sourceItem: holder.role !== "" ? column : null
            live: holder.role === "record"
            hideSource: false
            sourceRect: Qt.rect(0, 0, column.width, root.extent)
            textureSize: Qt.size(Math.ceil(column.width * Screen.devicePixelRatio), Math.ceil(root.extent * Screen.devicePixelRatio))
        }
    }
    Layer { id: layerA; role: "record" }
    Layer { id: layerB }
}
