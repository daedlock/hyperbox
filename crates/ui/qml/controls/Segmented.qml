import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A choice of two to four options that applies at once, sized to its content:
//     Segmented { label: qsTr("Theme"); options: ["System", "Dark", "Light"]; value: "System"
//                 onActivated: v => settings.theme = v }
// An option is a string or { value, label, disabled, reason }. Tab lands on the selected option;
// the arrow keys move the selection and apply it (focus follows the selection), past a disabled
// option. A disabled option says its `reason` in a tooltip.
// `manual` (the invitation answer): the arrows move the focus only, and Enter or Space
// picks the focused option. `value` may match no option: then no thumb shows, and Tab lands on
// the first option. A pick does not set `value`: the owner binds it to its data.
T.Control {
    id: root

    property string label
    property var options: []
    property var value
    property bool manual: false
    // Draws a state without input, for the gallery and the state matrix: focus (on the selected
    // option), or hover | active on the option whose value is `forceValue`.
    property string forceState: ""
    property var forceValue

    // The user picked an option (click, Space, or an arrow key). `value` is already set.
    signal activated(var value)

    readonly property var items: options.map(o => typeof o === "string" ? { value: o, label: o } : o)
    readonly property int selectedIndex: items.findIndex(o => o.value === value)
    readonly property int currentIndex: manual ? selectedIndex : Math.max(0, selectedIndex)

    // Focuses the option that Tab lands on.
    function focusOption(reason) {
        const at = currentIndex >= 0 ? currentIndex : items.findIndex(o => !o.disabled)
        if (at >= 0 && at < buttons.count) buttons.itemAt(at).forceActiveFocus(reason)
    }

    // Manual: the arrow moves the focus to the next enabled option in its direction.
    function focusNext(index, step) {
        for (let i = 1; i < items.length; i++) {
            const next = (index + step * i + items.length) % items.length
            if (!items[next].disabled) {
                buttons.itemAt(next).forceActiveFocus(Qt.TabFocusReason)
                return
            }
        }
    }

    // `step` (1 or -1): the arrow's direction, to pass over a disabled option.
    function select(index, reason, step = 1) {
        let next = (index + items.length) % items.length
        for (let i = 0; i < items.length && items[next].disabled; i++)
            next = (next + step + items.length) % items.length
        if (items[next].disabled) return
        if (reason === Qt.TabFocusReason) buttons.itemAt(next).forceActiveFocus(reason)
        // A thumb that was not shown appears in place; it does not slide in.
        thumb.slides = thumb.width > 0
        // Manual: the owner sets `value` from its data (the answer the engine kept).
        if (manual) {
            activated(items[next].value)
            return
        }
        value = items[next].value
        activated(value)
    }

    onValueChanged: if (thumb.width > 0) thumb.slides = true
    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // An owner's design width (Settings: 240 px) is a preferred width; a larger text size, a wider
    // font (Segoe UI) or a longer translation needs more, and the options then ran out of the track.
    Layout.minimumWidth: implicitWidth
    // .hb-seg: padding 2px.
    padding: 2
    Accessible.role: Accessible.Grouping
    Accessible.name: label

    background: Rectangle {
        radius: Theme.radiusMd
        color: Theme.surfaceSelected
    }

    contentItem: Item {
        implicitWidth: row.implicitWidth
        implicitHeight: row.implicitHeight

        // .hb-seg__thumb: lighter than the track, with a 1 px control-off ring (the Settings look),
        // and slides to the selected option. It follows the option that the layout placed; it
        // computes no position of its own.
        Rectangle {
            id: thumb
            objectName: "thumb"
            // Off until the thumb has a place: the first layout must place it, not slide it in from 0.
            // A value set from outside (a shortcut) glides too.
            property bool slides: false
            // Reads `count`, so the binding runs again when the Repeater makes its items.
            readonly property Item current: root.currentIndex >= 0 && root.currentIndex < buttons.count ? buttons.itemAt(root.currentIndex) : null
            visible: current !== null
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            x: current ? current.x : 0
            width: current ? current.width : 0
            radius: Theme.radiusMd - root.padding
            color: Theme.controlThumb
            border.width: 1
            // Disabled: the thumb stays, with a quieter ring.
            border.color: root.enabled ? Theme.controlOff : Theme.line
            Behavior on x {
                enabled: thumb.slides
                XAnimator { duration: Theme.duration.base * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard }
            }
        }

        // .hb-seg: grid-auto-columns 1fr, so every option has the width of the widest. Uniform cells
        // share the sum of the preferred widths; a minimum of each implicit width makes it the widest.
        RowLayout {
            id: row
            anchors.fill: parent
            spacing: 0
            uniformCellSizes: true

            Repeater {
                id: buttons
                model: root.items
                delegate: T.AbstractButton {
                    id: option
                    required property var modelData
                    required property int index
                    readonly property bool selected: index === root.currentIndex
                    readonly property bool forced: root.forceValue === modelData.value
                    // Only an option that is not selected shows hover and pressed.
                    readonly property bool showHover: enabled && !selected && (hovered || forced && root.forceState === "hover")
                    readonly property bool showActive: enabled && !selected && (down || forced && root.forceState === "active")

                    Layout.fillWidth: true
                    Layout.minimumWidth: implicitWidth
                    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
                    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
                    // .hb-seg__opt: height 28px, padding 0 14px.
                    leftPadding: 14
                    rightPadding: 14
                    topPadding: 0
                    bottomPadding: 0
                    hoverEnabled: true
                    text: modelData.label
                    enabled: modelData.disabled !== true
                    // Only the selected option (manual with no value: the first) is in the Tab chain; a
                    // click still focuses any option. The focused one stays in until it loses focus:
                    // Qt cannot take an item out of the chain while it has focus (the value can change
                    // under it).
                    readonly property bool tabStop: selected || root.currentIndex < 0 && index === 0
                    focusPolicy: tabStop || activeFocus ? Qt.StrongFocus : Qt.ClickFocus
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: text
                    Accessible.checkable: true
                    Accessible.checked: selected

                    onClicked: if (!selected) root.select(index, Qt.MouseFocusReason)
                    Keys.onPressed: event => {
                        const back = event.key === Qt.Key_Left || event.key === Qt.Key_Up
                        const ahead = event.key === Qt.Key_Right || event.key === Qt.Key_Down
                        if (root.manual) {
                            if (back || ahead) root.focusNext(index, back ? -1 : 1)
                            else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) option.clicked()
                            else return
                            event.accepted = true
                            return
                        }
                        if (event.key === Qt.Key_Left || event.key === Qt.Key_Up) root.select(index - 1, Qt.TabFocusReason, -1)
                        else if (event.key === Qt.Key_Right || event.key === Qt.Key_Down) root.select(index + 1, Qt.TabFocusReason)
                        else return
                        event.accepted = true
                    }

                    contentItem: Label {
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        style: Theme.text.label
                        color: !option.enabled ? Theme.fgDisabled
                            : option.selected || option.showHover || option.showActive ? Theme.fg : Theme.fgMuted
                        text: option.text
                        StateFade on color { instant: () => option.showHover || option.showActive }
                    }

                    // .hb-seg__opt: radius-md minus the 2 px padding; pressed: surface-pressed
                    // behind the label. The thumb moves on release (onClicked).
                    background: Rectangle {
                        implicitHeight: 28
                        radius: Theme.radiusMd - root.padding
                        color: option.showActive ? Theme.surfacePressed : "transparent"
                        StateFade on color { instant: () => option.showHover || option.showActive }
                        FocusRing {
                            visible: root.manual ? option.visualFocus || option.forced && root.forceState === "focus"
                                : option.selected && (option.visualFocus || root.forceState === "focus")
                            radius: Theme.radiusMd - root.padding
                        }
                    }

                    // A disabled option gets no hover of its own: the switch's pointer, inside it.
                    Tooltip {
                        delay: TooltipState.open > 0 ? 0 : Theme.timing.delayTooltip
                        visible: !option.enabled && (option.modelData.reason ?? "") !== "" && pointer.hovered
                            && option.contains(option.mapFromItem(root, pointer.point.position))
                        text: option.modelData.reason ?? ""
                        y: option.height + Theme.space2
                    }
                }
            }
        }
    }

    HoverHandler {
        id: pointer
        enabled: root.items.some(o => o.disabled && o.reason)
    }
}
