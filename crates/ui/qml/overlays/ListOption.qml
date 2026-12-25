import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// One choice in a Listbox (.hb-option): a Select's value, a suggestion under a field.
//     ListOption { text: "30 days"; checked: true; showCheck: true; current: true }
// A person (`address` set, the composer's suggestions) is 44 px: an avatar, the name and address in
// two lines with `query` marked, and the account's mark on the right.
// `current` is the keyboard's current option, with the palette's look: surface-raised-selected and
// the 2 px accent-solid tick. `checked` is the chosen value (a check on the right, in the column
// that `showCheck` keeps). A `disabled` option stays enabled for the pointer, so its tooltip can
// give the `reason`; the list ignores its clicks.
T.ItemDelegate {
    id: control

    // Shown after the label in fg-subtle, 12 px.
    property string hint
    // A second line under the label, 12/16 fg-subtle, that wraps: what the choice does.
    property string detail
    property string address
    property string query
    // The one-line label's text style (the font picker draws each family in itself), and whether it
    // marks `query` as a person's name does.
    property QtObject labelStyle: Theme.text.control
    property bool markQuery: false
    // An icon name, or an account tone 1 … 8 (the account's mark) as the lead.
    property string iconName
    property int account: 0
    // Under the option before it (an account's alias): the lead starts where that one's label does.
    property bool nested: false
    // The mark's own color (a calendar's); else the account tone's.
    property color mark: "transparent"
    property bool current: false
    property bool showCheck: false
    property bool disabled: false
    property string reason
    // Draws a state without input, for the gallery: hover.
    property string forceState: ""

    // An address after a name reads as the name does, and keeps its domain when it is cut.
    readonly property bool hintIsAddress: /^\S+@/.test(hint)
    readonly property bool person: address !== ""
    readonly property bool showHover: !disabled && (hovered || forceState === "hover")
    readonly property color foreground: disabled ? Theme.fgDisabled : Theme.fg

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-option: min-height 30px, padding 0 8px, gap 10px; 7 px above and below a detail.
    readonly property bool twoLines: detail !== "" && !person
    leftPadding: nested ? 28 : 8
    rightPadding: 8
    topPadding: twoLines ? 7 : 0
    bottomPadding: twoLines ? 7 : 0
    spacing: 10
    hoverEnabled: true
    focusPolicy: Qt.NoFocus
    Accessible.role: Accessible.ListItem
    Accessible.name: [text, address || hint || detail].filter(s => s !== "").join(", ")
    Accessible.description: disabled ? reason : ""
    Accessible.selected: checked

    contentItem: RowLayout {
        spacing: control.spacing

        Avatar {
            visible: control.person
            size: 24
            name: control.text
            // .hb-pop sets --surface-pressed to surface-raised-selected.
            color: Theme.surfaceRaisedSelected
        }
        AccountMark {
            visible: control.account > 0 && !control.person
            tone: control.account
            color: control.mark
        }
        Icon {
            visible: control.account === 0 && control.iconName !== ""
            name: control.iconName
            size: 15
            color: control.disabled ? Theme.fgDisabled : Theme.fgMuted
        }
        // .hb-option__text: the label, then the hint 8 px after, on one baseline; both cut at the end.
        // .hb-option--person .hb-option__text: a column, gap 2px.
        ColumnLayout {
            visible: control.person
            Layout.fillWidth: true
            spacing: 2
            MarkedLabel {
                Layout.fillWidth: true
                text: control.text
                query: control.query
            }
            MarkedLabel {
                // A person without a name has the address as its label: once is enough.
                visible: control.address !== control.text
                Layout.fillWidth: true
                style: Theme.text.caption
                color: Theme.fgSubtle
                text: control.address
                query: control.query
            }
        }
        AccountMark {
            visible: control.person && control.account > 0
            tone: control.account
        }
        // The label over its detail, gap 2px.
        ColumnLayout {
            visible: control.twoLines
            Layout.fillWidth: true
            Layout.alignment: Qt.AlignTop
            spacing: 2
            Label {
                Layout.fillWidth: true
                style: Theme.text.control
                color: control.foreground
                elide: Text.ElideRight
                text: control.text
            }
            Label {
                Layout.fillWidth: true
                style: Theme.text.caption
                color: control.disabled ? Theme.fgDisabled : Theme.fgSubtle
                wrapMode: Text.WordWrap
                text: control.detail
            }
        }
        RowLayout {
            visible: !control.person && !control.twoLines
            Layout.fillWidth: true
            spacing: 8
            Label {
                visible: !marked.active
                Layout.fillWidth: true
                // An alias stays whole; its hint is cut first.
                Layout.minimumWidth: control.nested ? Math.min(Math.ceil(implicitWidth), parent.width) : 0
                Layout.maximumWidth: control.hint !== "" ? Math.ceil(implicitWidth) : Number.POSITIVE_INFINITY
                style: control.labelStyle
                color: control.foreground
                elide: Text.ElideRight
                text: control.text
            }
            Loader {
                id: marked
                active: control.markQuery && control.query !== ""
                visible: active
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.maximumWidth: control.hint !== "" ? Math.ceil(implicitWidth) : Number.POSITIVE_INFINITY
                sourceComponent: MarkedLabel {
                    style: control.labelStyle
                    color: control.foreground
                    text: control.text
                    query: control.query
                }
            }
            Label {
                visible: control.hint !== ""
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                style: control.hintIsAddress ? Theme.text.control : Theme.text.caption
                color: control.disabled ? Theme.fgDisabled : Theme.fgSubtle
                elide: control.hintIsAddress ? Text.ElideMiddle : Text.ElideRight
                text: (control.hintIsAddress ? "· " : "") + control.hint
            }
        }
        // .hb-option__check: a 15 px column on every option of a list that has a value.
        Item {
            visible: control.showCheck
            Layout.alignment: control.twoLines ? Qt.AlignTop : Qt.AlignVCenter
            Layout.topMargin: control.twoLines ? 1 : 0
            implicitWidth: 15
            implicitHeight: 15
            Icon {
                visible: control.checked
                name: "check"
                size: 15
                color: control.disabled ? Theme.fgDisabled : Theme.fg
            }
        }
    }

    background: Rectangle {
        implicitHeight: control.person ? 44 : 30
        radius: Theme.radiusMd
        color: control.current && !control.disabled ? Theme.surfaceRaisedSelected
             : control.showHover ? Theme.surfaceRaisedHover : "transparent"
        StateFade on color { instant: () => control.showHover || control.current }

        // .hb-option.is-current::before: a 2 px accent tick, 8 px from the top and bottom.
        Rectangle {
            visible: control.current && !control.disabled
            anchors { left: parent.left; top: parent.top; bottom: parent.bottom; topMargin: 8; bottomMargin: 8 }
            width: 2
            radius: 1
            color: Theme.accentSolid
        }
    }

    Tooltip {
        visible: control.disabled && control.reason !== "" && control.hovered
        text: control.reason
    }
}
