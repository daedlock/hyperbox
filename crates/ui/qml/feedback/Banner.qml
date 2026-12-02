import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A persistent condition with one way to fix it, at the top of the pane it affects:
//     Banner { Layout.fillWidth: true; tone: "warning"; text: qsTr("Offline. …"); action: qsTr("Retry") }
// The tone colors the icon only. `shown: false` fades the banner out, then collapses it; `shown: true`
// grows it back in. `stacked` puts the action under the text, with the icon on the first line: a
// sentence too long to share its line with the action (the browser sign-in's "Access blocked").
T.Control {
    id: root

    // "" | warning | danger
    property string tone: ""
    property string text
    // An icon name from Icons.qml; by default the tone's: wifi-off, alert, or image.
    property string icon: tone === "warning" ? "wifi-off" : tone === "danger" ? "alert" : "image"
    // The fix, named by its verb. `primary` for sign-in problems.
    property string action
    property bool primary: false
    property bool stacked: false
    // A second, quieter choice before the action.
    property string secondaryAction
    property bool shown: true
    // A danger banner that shows as people move between items (reader R8): a polite status
    // for screen readers, not an alert, so J and K do not repeat it.
    property bool polite: false

    function focusAction() { actionButton.forceActiveFocus(Qt.TabFocusReason) }
    // For tests: they click the real action.
    readonly property alias actionItem: actionButton
    signal actionClicked()
    signal secondaryActionClicked()

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-banner: min-height 40px, padding 6px 6px 6px 12px, gap 10px.
    padding: 6
    leftPadding: 12
    spacing: 10
    Accessible.role: tone === "danger" && !polite ? Accessible.AlertMessage : Accessible.StatusBar
    Accessible.name: text

    background: Surface {
        implicitHeight: 40
        level: Theme.shadow.card
        radius: Theme.radiusLg
        color: Theme.surfaceCard
    }

    contentItem: GridLayout {
        columns: root.stacked ? 2 : 4
        columnSpacing: root.spacing
        rowSpacing: 8

        Icon {
            Layout.alignment: root.stacked ? Qt.AlignTop : Qt.AlignVCenter
            Layout.topMargin: root.stacked ? 1 : 0
            name: root.icon
            size: 16
            color: root.tone === "warning" ? Theme.warning : root.tone === "danger" ? Theme.danger : Theme.fgMuted
        }
        Label {
            id: label
            objectName: "text"
            // .hb-banner__text: flex 1, min-width 0; a long sentence wraps.
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            // The one-line width of the text, from the font. Not implicitWidth: once the second
            // pass below sets a line's width, Qt measures implicitWidth from those lines, so it
            // follows the label's own width. A hidden banner is out of its layout and takes its
            // implicit width, and the two fed each other in one polish pass forever.
            // Rounded up: a layout gives whole pixels, and a fraction less wraps the last word.
            Layout.preferredWidth: Math.ceil(oneLine.advanceWidth)
            style: Theme.text.row
            // As CSS (no overflow-wrap): breaks only between words, so a long address never splits.
            wrapMode: Text.WordWrap
            text: root.text

            // text-wrap: pretty. When the last line holds only the last word, a second layout pass
            // makes the line before it 1 px shorter, so that line's last word moves down. One pass
            // per width and text.
            property var lineWidths: []
            property string prettyFor
            property int shortLine: -1
            onLineLaidOut: line => {
                const key = width + "|" + text
                if (line.number === 0 && key !== prettyFor) {
                    shortLine = -1
                    lineWidths = []
                }
                if (shortLine >= 0) {
                    if (line.number === shortLine)
                        line.width = lineWidths[shortLine] - 1
                    return
                }
                lineWidths[line.number] = line.implicitWidth
                if (line.isLast && line.number > 0 && movesWordDown(line.implicitWidth, lineWidths[line.number - 1])) {
                    prettyFor = key
                    shortLine = line.number - 1
                    Qt.callLater(label.forceLayout)
                }
            }
            // The last line is exactly the last word; the line before holds more than that line's
            // last word (shortening a one-word line would only push it out); and the two last words
            // fit on one line, so the line count stays.
            function movesWordDown(lastWidth, beforeWidth) {
                const words = text.trim().split(/\s+/)
                if (words.length < 3)
                    return false
                const [before, last] = words.slice(-2)
                return Math.abs(lastWidth - metrics.advanceWidth(last)) <= 0.5
                    && beforeWidth > metrics.advanceWidth(" " + before) + 0.5
                    && metrics.advanceWidth(before + " " + last) <= width
            }
            FontMetrics {
                id: metrics
                font: label.font
            }
            TextMetrics {
                id: oneLine
                font: label.font
                text: label.text
            }
        }
        Button {
            visible: root.secondaryAction !== ""
            variant: "ghost"
            size: "sm"
            onCard: true
            text: root.secondaryAction
            onClicked: root.secondaryActionClicked()
        }
        Button {
            id: actionButton
            visible: root.action !== ""
            Layout.column: root.stacked ? 1 : -1
            Layout.row: root.stacked ? 1 : -1
            Layout.bottomMargin: root.stacked ? 4 : 0
            variant: root.primary ? "primary" : "secondary"
            size: "sm"
            onCard: true
            text: root.action
            onClicked: root.actionClicked()
        }
    }

    // In: height 0 → content over duration-base (ease-enter). Out: fade over duration-exit, then
    // collapse over duration-base. At motion scale 0 the height changes at once; the fade stays.
    // A banner made with `shown: false` starts hidden, with no fade.
    property bool created: false
    Component.onCompleted: created = true
    states: State {
        name: "hidden"
        when: !root.shown
        PropertyChanges {
            root.opacity: 0
            root.implicitHeight: 0
            root.visible: false
        }
    }
    transitions: [
        Transition {
            to: "hidden"
            enabled: root.created
            SequentialAnimation {
                OpacityAnimator {
                    target: root
                    duration: Theme.fade(Theme.duration.exit)
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.easing.exit
                }
                NumberAnimation {
                    target: root
                    property: "implicitHeight"
                    duration: Theme.duration.base * Theme.motionScale
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.easing.standard
                }
                PropertyAction { target: root; property: "visible" }
            }
        },
        Transition {
            id: grow
            from: "hidden"
            SequentialAnimation {
                PropertyAction { target: root; properties: "visible,opacity" }
                NumberAnimation {
                    target: root
                    property: "implicitHeight"
                    duration: Theme.duration.base * Theme.motionScale
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.easing.enter
                }
            }
        }
    ]
    // The content stays inside the growing card; at rest the buttons' focus rings may overflow.
    clip: grow.running
}
