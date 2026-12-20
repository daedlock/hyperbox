import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Settings › General, the first row of the Updates card (Hyperbox Screens, page Settings): the
// status (a title and a caption, an icon before the title only for a warning, an error or a
// waiting update) on the left and one 32 px slot on the right with the state's control, so a
// change never moves the rows below. A change of state fades out (duration-exit, ease-exit), then
// in (duration-base, ease-standard); two texts never overlap (M2). When only the caption changes
// (a check that found nothing, M2b), only the caption fades and the button stays. The download's
// amount counts up in place, and the bar glides between the progress reports.
RowLayout {
    id: root

    required property QtObject flow
    // Seams for tests: the browser and the clipboard.
    property var openUrl: url => Qt.openUrlExternally(url)

    readonly property QtObject source: flow.source
    readonly property string status: flow.status
    readonly property bool packaged: flow.packaged
    readonly property string version: flow.newVersion
    // For the tests and the About page's focus moves.
    readonly property alias checkButton: checkButton
    readonly property alias primaryButton: primaryButton
    readonly property alias commandField: commandField
    readonly property alias statusItem: statusItem
    readonly property alias notesLink: notesLink

    readonly property string releasesUrl: "https://github.com/daedlock/hyperbox/releases"

    spacing: 32
    Layout.fillWidth: true

    function clock(ms) {
        return new Date(ms).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
    }
    function megabytes(bytes) {
        return Qt.locale().toString(bytes / 1048576, "f", 1)
    }
    function checked() {
        return source.lastChecked > 0 ? qsTr("Checked %1").arg(Format.displayTime(Math.floor(source.lastChecked / 1000))) : qsTr("Not checked yet")
    }

    // What the state shows: { icon, tone ("", "warning", "danger"), dot, title, caption, code, slot }.
    // slot: "check", "bar", "update", "restart", "command", "notes" or "".
    readonly property var view: {
        const v = version
        switch (status) {
        case "unsupported":
            return { icon: "info", title: qsTr("This copy was built from source"), caption: qsTr("Hyperbox cannot update it. Use"), code: true, slot: "" }
        case "checking":
        case "idle":
            if (source.lastCheckFailed && status === "idle")
                return { icon: "info", title: qsTr("Up to date as of %1").arg(Format.displayTime(Math.floor(source.lastChecked / 1000))),
                         caption: source.nextCheck > 0 ? qsTr("The last check did not finish. Hyperbox tries again at %1.").arg(clock(source.nextCheck))
                                                       : qsTr("The last check did not finish."), slot: "check" }
            return { icon: "check", title: qsTr("Hyperbox is up to date"), caption: checked(), slot: "check" }
        case "checkOff":
            return { icon: "info", title: qsTr("Automatic checks are off"),
                     caption: source.lastChecked > 0 ? qsTr("Last checked %1").arg(Format.displayTime(Math.floor(source.lastChecked / 1000))) : qsTr("Not checked yet"), slot: "check" }
        case "offline":
            return { icon: "wifi-off", title: qsTr("You are offline"), caption: qsTr("Hyperbox checks when you are back online."), slot: "check" }
        case "failed":
            return { icon: "alert", tone: "warning", title: qsTr("Hyperbox could not check for updates"),
                     caption: source.nextCheck > 0 ? qsTr("GitHub did not answer. Hyperbox tries again at %1.").arg(clock(source.nextCheck))
                                                   : qsTr("GitHub did not answer."), slot: "check" }
        case "downloading": {
            const size = source.newSize
            const amount = size > 0 ? qsTr("%1 of %2 MB").arg(megabytes(size * source.progress)).arg(megabytes(size)) : ""
            return { icon: "download", title: qsTr("Downloading Hyperbox %1").arg(v),
                     caption: flow.offline ? (amount ? qsTr("%1 · continues when you are back online").arg(amount) : qsTr("Continues when you are back online")) : amount,
                     paused: flow.offline, slot: "bar" }
        }
        case "available":
            if (packaged) {
                const p = source
                return { dot: true, title: qsTr("Hyperbox %1 is available").arg(v),
                         caption: p.explanation !== "" ? p.explanation : p.command !== "" ? qsTr("Update it with your package manager:") : qsTr("Update it with your package manager."),
                         slot: p.explanation === "" && p.command !== "" ? "command" : "notes" }
            }
            return { dot: true, title: qsTr("Hyperbox %1 is available").arg(v),
                     caption: [source.released !== "" ? qsTr("Released %1").arg(Qt.locale().toString(new Date(source.released), "d MMMM yyyy")) : "",
                               source.newSize > 0 ? qsTr("%1 MB to download").arg(megabytes(source.newSize)) : ""].filter(t => t).join(" · "),
                     slot: "update" }
        case "ready":
            return { dot: true, title: qsTr("Hyperbox %1 is ready").arg(v),
                     caption: source.installsOnQuit ? qsTr("It installs when you quit. Restart now to use it.") : qsTr("It installs when you press Restart to update."),
                     slot: "restart" }
        case "installed":
            return { dot: true, title: qsTr("Hyperbox %1 is installed").arg(v), caption: qsTr("Restart Hyperbox to use it."), slot: "restart" }
        case "restarting":
            return { dot: true, title: qsTr("Restarting Hyperbox"), caption: qsTr("Opens again in a few seconds."), slot: "restart" }
        case "installFailed":
            return { icon: "alert", tone: "danger", title: qsTr("Hyperbox %1 did not install").arg(flow.prefs.restartVersion),
                     caption: qsTr("Hyperbox keeps %1 for now and tries again when you quit.").arg(flow.version), slot: "restart" }
        }
        return { icon: "check", title: "", caption: "", slot: "" }
    }

    // What shows now; it follows `view` through the out-then-in change.
    property var shown: view
    property bool _ready: false
    // What a running change shows after its fade out, and where the focus goes then. They are on
    // the row, not on the animations: Qt 6.12.0 can lose the declared properties of a non-visual
    // object that was made during a garbage collection (QTBUG-152364); an item keeps its own.
    property var _changeNext
    property var _captionNext
    property bool _focusWasIn: false
    property bool _focusOnStatus: false
    Component.onCompleted: { shown = view; _ready = true }
    onViewChanged: {
        if (!_ready) return
        const old = shown
        const next = view
        // The focus was on a control that goes away: it moves to the status (no Tab stop), and
        // from the status to "Restart to update" when the download ends (updates.md, focus).
        const focusWasIn = slot.activeFocusInside()
        const focusOnStatus = statusItem.activeFocus
        const same = old.slot === next.slot && old.title === next.title && old.icon === next.icon && old.dot === next.dot
        // A progress report: a fade on each one made the caption blink. During a fade, the fade
        // shows the newest amount.
        if (same && next.slot === "bar" && old.paused === next.paused) {
            if (change.running) _changeNext = next
            else if (captionChange.running) _captionNext = next
            else shown = next
            return
        }
        if (same) {
            _captionNext = next
            captionChange.restart()
            return
        }
        _changeNext = next
        _focusWasIn = focusWasIn && old.slot !== next.slot
        _focusOnStatus = focusOnStatus
        change.restart()
    }

    SequentialAnimation {
        id: change
        NumberAnimation { target: root; property: "contentOpacity"; to: 0; duration: Theme.duration.exit; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit }
        ScriptAction {
            script: {
                root.shown = root._changeNext
                if (root._focusWasIn || root._focusOnStatus) Qt.callLater(root.moveFocus, root._focusOnStatus)
            }
        }
        NumberAnimation { target: root; property: "contentOpacity"; to: 1; duration: Theme.duration.base; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
    }
    SequentialAnimation {
        id: captionChange
        NumberAnimation { target: caption; property: "opacity"; to: 0; duration: Theme.duration.exit; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit }
        ScriptAction { script: root.shown = root._captionNext }
        NumberAnimation { target: caption; property: "opacity"; to: 1; duration: Theme.duration.base; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
    }
    property real contentOpacity: 1

    // After a change that removed the focused control: the slot's main control if there is one
    // ("Update now", "Restart to update", "Copy", "Check again"), else the status.
    function moveFocus(fromStatus) {
        const target = shown.slot === "restart" || shown.slot === "update" ? primaryButton
            : shown.slot === "command" ? commandField.button
            : shown.slot === "check" ? checkButton
            : shown.slot === "notes" ? notesLink : null
        if (fromStatus && shown.slot !== "restart") return
        if (target && target.visible) target.forceActiveFocus(Qt.TabFocusReason)
        else statusItem.forceActiveFocus(Qt.TabFocusReason)
    }

    // The status: a 16 px icon (or the update dot) and two lines, as a polite live region.
    Item {
        id: statusItem
        Layout.fillWidth: true
        implicitHeight: statusRow.implicitHeight
        activeFocusOnTab: false
        opacity: root.contentOpacity
        Accessible.role: Accessible.StatusBar
        Accessible.name: root.status === "restarting" ? qsTr("Restarting Hyperbox") : root.shown.title + ". " + root.shown.caption

        RowLayout {
            id: statusRow
            width: parent.width
            spacing: 6

            Item {
                // A plain status ("up to date") shows no icon; a tone or a waiting update does.
                visible: !!root.shown.dot || (root.shown.tone ?? "") !== ""
                Layout.alignment: Qt.AlignTop
                implicitWidth: 14
                implicitHeight: 20
                Icon {
                    visible: !root.shown.dot
                    anchors.centerIn: parent
                    name: root.shown.icon ?? "check"
                    size: 14
                    color: root.shown.tone === "warning" ? Theme.warning : root.shown.tone === "danger" ? Theme.danger : Theme.fgMuted
                }
                Rectangle {
                    visible: !!root.shown.dot
                    anchors.centerIn: parent
                    width: 8
                    height: 8
                    radius: 4
                    color: Theme.fg
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2
                Label {
                    Layout.fillWidth: true
                    // The row title: 14/20 at 500.
                    style: Theme.text.heading
                    font.weight: 500
                    color: Theme.fg
                    font.features: { "tnum": 1 }
                    wrapMode: Text.WordWrap
                    text: root.shown.title
                }
                RowLayout {
                    id: caption
                    Layout.fillWidth: true
                    spacing: 4
                    Label {
                        Layout.fillWidth: !root.shown.code
                        style: Theme.text.row
                        color: Theme.fgSubtle
                        font.features: { "tnum": 1 }
                        wrapMode: Text.WordWrap
                        text: root.shown.caption
                    }
                    // A source build's command, as a typed thing: Geist Mono on a chip.
                    Rectangle {
                        visible: !!root.shown.code
                        implicitWidth: codeLabel.implicitWidth + 10
                        implicitHeight: codeLabel.implicitHeight + 2
                        radius: Theme.radiusXs
                        color: Theme.surfaceSelected
                        Label {
                            id: codeLabel
                            anchors.centerIn: parent
                            style: Theme.TextStyle {
                                font: Qt.font({ family: Theme.fontMono, pixelSize: Theme.px(12), weight: 500 })
                                lineHeight: Theme.px(16)
                            }
                            color: Theme.fg
                            text: "git pull"
                        }
                    }
                    Label {
                        visible: !!root.shown.code
                        Layout.fillWidth: true
                        style: Theme.text.row
                        color: Theme.fgSubtle
                        text: qsTr("and build it again.")
                    }
                }
            }
        }
        // The focus ring hugs the status: 6 px left of the icon, 8 px past the longer line.
        FocusRing {
            visible: statusItem.activeFocus && root.keyboardFocus
            x: -6
            y: -4
            width: statusRow.width + 14
            height: statusRow.height + 8
            radius: Theme.radiusMd
        }
    }
    // The ring shows for keyboard focus only (a mouse click moves the focus with no ring).
    property bool keyboardFocus: true

    // The slot: one 32 px row at the right edge.
    RowLayout {
        id: slot
        visible: root.shown.slot !== ""
        Layout.alignment: Qt.AlignRight | Qt.AlignVCenter
        Layout.preferredHeight: 32
        spacing: 16
        opacity: root.contentOpacity

        function activeFocusInside() {
            return checkButton.activeFocus || primaryButton.activeFocus || commandField.button.activeFocus || notesLink.activeFocus
        }

        ProgressLine {
            id: progress
            visible: root.shown.slot === "bar"
            Layout.preferredWidth: 172
            implicitHeight: 4
            value: shownProgress
            // Reports come in 1 % steps; a linear glide over about one step hides the jumps. A new
            // download (a lower value) starts at once.
            property real shownProgress: root.source.progress
            Behavior on shownProgress {
                id: progressGlide
                NumberAnimation { duration: progressGlide.targetValue > progress.shownProgress ? 600 * Theme.motionScale : 0 }
            }
            // Paused while offline: the fill turns fg-subtle until the download goes on.
            fillColor: root.flow.offline ? Theme.fgSubtle : Theme.accentSolid
        }
        Button {
            id: checkButton
            objectName: "checkForUpdates"
            visible: root.shown.slot === "check"
            // One width for every state of the row, so the slot never moves.
            Layout.preferredWidth: 172
            icon.name: "refresh"
            text: root.status === "failed" ? qsTr("Check again") : qsTr("Check for updates")
            loading: root.status === "checking"
            loadingLabel: qsTr("Checking…")
            enabled: root.status !== "offline"
            onClicked: {
                root.keyboardFocus = visualFocus
                root.flow.check()
            }
        }
        Button {
            id: primaryButton
            objectName: "updatePrimary"
            visible: root.shown.slot === "update" || root.shown.slot === "restart"
            variant: "primary"
            text: root.shown.slot === "update" ? qsTr("Update now") : qsTr("Restart to update")
            loading: root.status === "restarting"
            loadingLabel: qsTr("Restarting…")
            onClicked: {
                root.keyboardFocus = visualFocus
                if (root.shown.slot === "update") root.flow.updateNow()
                else root.flow.restart()
            }
        }
        CopyField {
            id: commandField
            visible: root.shown.slot === "command"
            compact: true
            value: root.source.command
            action: qsTr("Copy")
        }
        RowLayout {
            visible: ["update", "restart", "command", "notes"].includes(root.shown.slot) && root.status !== "restarting" && root.version !== ""
            spacing: 4
            TextLink {
                id: notesLink
                text: qsTr("What is new in %1").arg(root.version)
                onClicked: root.openUrl(root.releasesUrl + "/tag/v" + root.version)
            }
            Icon { name: "external"; size: 12; color: Theme.accent }
        }
    }
}
