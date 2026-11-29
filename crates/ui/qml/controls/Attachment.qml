import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A file on a message or in a draft: Attachment { name: "itinerary-updated.pdf"; size: "84 KB" }
// Open and Download fade in on hover or focus. `state`: rest | saved | failed | downloading | uploading.
T.Control {
    id: root

    property string name
    property string size
    // An image file: the image icon instead of the paperclip.
    property bool image: false
    // In a draft: a Remove button instead of Open and Download.
    property bool removable: false
    // rest | saved | failed | downloading | uploading (named `phase`, as `state` is Item's own)
    property string phase: "rest"
    // 0 … 100 while downloading or uploading.
    property int progress: 0
    // The file is not on this computer and there is no network: Open and Download wait.
    property bool offline: false
    // A file that can run a program (.desktop, .sh, .exe, …): Download only, never Open.
    property bool runsCode: false
    // The failed state's words: "Download failed" on a message; the composer's is the default.
    property string error
    // Draws a state without input, for the gallery and the state matrix: hover.
    property string forceState: ""

    readonly property bool showHover: hovered || forceState === "hover"
    // CSS :focus-within: the chip or one of its buttons has keyboard focus.
    readonly property bool focusWithin: activeFocus || openButton.activeFocus || downloadButton.activeFocus
    readonly property bool busy: phase === "downloading" || phase === "uploading"

    signal openClicked()
    signal downloadClicked()
    signal showClicked()
    signal retryClicked()
    signal removeClicked()

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-attach: height 32px, padding 0 6px 0 10px, gap 8px.
    leftPadding: 10
    rightPadding: 6
    topPadding: 0
    bottomPadding: 0
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    Accessible.role: Accessible.Grouping
    Accessible.name: name + ", " + label.text

    // Most chips are never right-clicked. Build the menu on first use.
    property var contextMenu: null
    function fileMenu() {
        if (!contextMenu) contextMenu = menuFactory.createObject(root)
        return contextMenu
    }
    Keys.onPressed: event => {
        if (event.key === Qt.Key_Menu || (event.key === Qt.Key_F10 && event.modifiers === Qt.ShiftModifier)) {
            fileMenu().popupFromKeyboard(root)
            event.accepted = true
        }
    }
    MouseArea {
        anchors.fill: parent
        z: 1
        acceptedButtons: Qt.RightButton
        onClicked: mouse => root.fileMenu().popup(root, mouse.x, mouse.y)
    }
    Component {
        id: menuFactory
        Menu {
            id: popup
            objectName: "attachmentContextMenu"
            readonly property string unavailable: root.offline ? qsTr("Connect to the internet to download this file.")
                : root.busy ? qsTr("Wait for the transfer to finish.") : ""
            MenuItem {
                visible: !root.removable && !root.runsCode
                height: visible ? implicitHeight : 0
                text: qsTr("Open")
                icon.name: "eye"
                kbd: "Enter"
                enabled: popup.unavailable === ""
                reason: popup.unavailable
                onTriggered: root.openClicked()
            }
            MenuItem {
                visible: !root.removable
                height: visible ? implicitHeight : 0
                text: qsTr("Download")
                icon.name: "download"
                enabled: popup.unavailable === ""
                reason: popup.unavailable
                onTriggered: root.downloadClicked()
            }
            MenuItem {
                visible: root.phase === "saved"
                height: visible ? implicitHeight : 0
                text: qsTr("Show in folder")
                icon.name: "folder"
                onTriggered: root.showClicked()
            }
            MenuItem {
                visible: root.phase === "failed"
                height: visible ? implicitHeight : 0
                text: qsTr("Retry")
                icon.name: "refresh"
                enabled: !root.offline
                reason: root.offline ? popup.unavailable : ""
                onTriggered: root.retryClicked()
            }
            MenuItem {
                visible: root.removable
                height: visible ? implicitHeight : 0
                text: root.phase === "uploading" ? qsTr("Cancel upload") : qsTr("Remove attachment")
                icon.name: "x"
                onTriggered: root.removeClicked()
            }
        }
    }

    background: Surface {
        implicitHeight: 32
        // .hb-attach--failed: a 1 px danger ring instead of the card shadow.
        level: root.phase === "failed" ? null : Theme.shadow.card
        radius: Theme.radiusMd
        color: root.showHover ? Theme.surfaceCardHover : Theme.surfaceCard

        Rings {
            visible: root.phase === "failed"
            rings: [{ width: 1, color: Theme.danger }]
            radius: Theme.radiusMd
        }
        // .hb-attach__bar: real progress along the bottom edge, cut by the chip's rounded corners
        // (CSS overflow: hidden). Two rectangular clips, the bottom 2 px and the progress share,
        // over a chip-sized rounded rectangle give exactly that shape, without an offscreen layer.
        Item {
            id: barStrip
            visible: root.busy
            anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
            height: 2
            clip: true
            Item {
                anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
                width: barStrip.width * root.progress / 100 // a progress fill: a share of the chip
                clip: true
                Behavior on width {
                    // Real progress is never eased (README "Attachment progress": ease-linear).
                    NumberAnimation {
                        duration: Theme.duration.base * Theme.motionScale
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.easing.linear
                    }
                }
                Rectangle {
                    anchors { left: parent.left; bottom: parent.bottom }
                    width: barStrip.width
                    height: root.height
                    radius: Theme.radiusMd
                    color: Theme.accentSolid
                }
            }
        }
        FocusRing {
            visible: root.visualFocus
            radius: Theme.radiusMd
        }
    }

    Tooltip {
        visible: text !== "" && (root.hovered || root.visualFocus)
        text: root.offline ? qsTr("Connect to the internet to download this file.")
            : root.runsCode ? qsTr("Hyperbox does not open files that can run programs.") : ""
    }

    contentItem: RowLayout {
        spacing: 8

        Icon {
            name: root.image ? "image" : "paperclip"
            size: 14
            color: Theme.fg
        }
        StyleMetrics {
            id: metrics
            style: Theme.text.caption
        }
        Label {
            // .hb-attach__name: flex 0 1 auto, min-width 7ch, ellipsis.
            Layout.fillWidth: true
            Layout.minimumWidth: Math.floor(7 * metrics.ch)
            Layout.maximumWidth: Math.ceil(implicitWidth)
            style: Theme.text.caption
            elide: Text.ElideRight
            text: root.name
        }
        Label {
            id: label
            style: Theme.text.caption
            color: root.phase === "failed" ? Theme.danger : Theme.fgSubtle
            font.features: { "tnum": 1 }
            text: root.phase === "downloading" ? qsTr("Downloading… %1%").arg(root.progress)
                : root.phase === "uploading" ? qsTr("Uploading… %1%").arg(root.progress)
                : root.phase === "saved" ? qsTr("Saved")
                : root.phase === "failed" ? (root.error !== "" ? root.error : qsTr("Upload failed"))
                : root.size
        }
        Button {
            visible: root.phase === "saved" || root.phase === "failed"
            variant: "ghost"
            size: "sm"
            onCard: true
            text: root.phase === "saved" ? qsTr("Show in folder") : qsTr("Retry")
            onClicked: root.phase === "saved" ? root.showClicked() : root.retryClicked()
        }
        // .hb-attach__acts: hidden until hover or focus, but they keep their space (opacity 0).
        RowLayout {
            visible: !root.busy && !root.removable && root.phase !== "saved" && root.phase !== "failed"
            Layout.fillWidth: false
            spacing: 0
            id: actions
            opacity: 0
            // In at 0ms on hover or focus (keyboard actions are immediate), out over duration-fast.
            // A state with a one-way transition: only the change out animates.
            states: State {
                name: "shown"
                when: root.showHover || root.focusWithin
                PropertyChanges { actions.opacity: 1 }
            }
            transitions: Transition {
                from: "shown"
                to: ""
                OpacityAnimator {
                    duration: Theme.duration.fast * Theme.motionScale
                    easing.type: Easing.BezierSpline
                    easing.bezierCurve: Theme.easing.standard
                }
            }
            IconButton {
                id: openButton
                visible: !root.runsCode
                enabled: !root.offline
                size: "sm"
                onCard: true
                icon.name: "eye"
                text: qsTr("Open")
                onClicked: root.openClicked()
            }
            IconButton {
                id: downloadButton
                enabled: !root.offline
                size: "sm"
                onCard: true
                icon.name: "download"
                text: qsTr("Download")
                onClicked: root.downloadClicked()
            }
        }
        IconButton {
            visible: root.removable
            Layout.leftMargin: -2 // .hb-attach__remove: margin-left -2px
            size: "sm"
            onCard: true
            icon.name: "x"
            text: root.phase === "uploading" ? qsTr("Cancel upload") : qsTr("Remove attachment")
            onClicked: root.removeClicked()
        }
    }
}
