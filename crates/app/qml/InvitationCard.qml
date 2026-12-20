import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The invitation card at the top of a message body (artboards Invitation and
// InvitationStates). One quiet inset on the message
// card: no border, no tint. `card` is one state in the shape of the board's STATES (InvitationView
// makes it from the engine): title, mon, day, when, place, video, videoUrl, repeat, who, sentBy,
// tally, calendar, conflict, notice, status, answer, disabled, cancelled, reply, bar, openCal,
// agenda; or slim with icon, tone, text, sub. **Name** in a text marks a name.
T.Control {
    id: root

    property var card: ({})
    // Under 600 px of card width the day view does not fit: the conflict line carries it.
    readonly property bool narrow: width < 600
    readonly property bool slim: card.slim === true
    // Draws the focus ring of an answer without input (the board's keyboard state).
    property string forceFocus: ""

    signal answered(string value)
    signal openCalendarClicked()
    signal linkActivated(string link)

    function focusAnswer() { contentItem.item?.answer?.focusOption(Qt.TabFocusReason) }
    // **Name** → bold, the rest as text.
    function rich(text) {
        const escaped = String(text ?? "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
        return escaped.replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>")
    }

    padding: 0
    implicitWidth: contentItem.implicitWidth
    implicitHeight: contentItem.implicitHeight
    Accessible.role: Accessible.Grouping
    Accessible.name: slim ? card.text.replace(/\*\*/g, "")
        : (card.cancelled ? qsTr("Cancelled event: %1") : card.reply ? qsTr("Answer to your event: %1") : qsTr("Invitation: %1")).arg(card.title)

    background: Rectangle {
        radius: Theme.radiusLg
        color: Theme.surface
    }

    contentItem: Loader {
        sourceComponent: root.slim ? slimCard : fullCard
    }

    // .inv--slim: a mail that changes nothing.
    Component {
        id: slimCard
        RowLayout {
            spacing: 10
            Accessible.role: Accessible.StatusBar
            Icon {
                Layout.alignment: Qt.AlignTop
                Layout.topMargin: 14
                Layout.leftMargin: 16
                name: root.card.icon
                size: 16
                color: root.card.tone === "warning" ? Theme.warning : Theme.fgMuted
            }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.topMargin: 12
                Layout.bottomMargin: 12
                Layout.rightMargin: 16
                spacing: 0
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.row
                    wrapMode: Text.WordWrap
                    textFormat: Text.StyledText
                    text: root.rich(root.card.text)
                }
                Label {
                    Layout.fillWidth: true
                    visible: !!root.card.sub
                    style: Theme.text.row
                    color: Theme.fgMuted
                    wrapMode: Text.WordWrap
                    text: root.card.sub ?? ""
                }
            }
        }
    }

    Component {
        id: fullCard
        ColumnLayout {
            readonly property alias answer: answer
            spacing: 0

            // .inv__main: padding 16 16 14; the notice spans the info and the day view.
            ColumnLayout {
                Layout.fillWidth: true
                Layout.margins: 16
                Layout.bottomMargin: 14
                spacing: 12

                RowLayout {
                    objectName: "invitationNotice"
                    visible: !!root.card.notice
                    Layout.fillWidth: true
                    spacing: 8
                    Accessible.role: Accessible.StatusBar
                    Accessible.name: (root.card.notice?.text ?? "").replace(/\*\*/g, "")
                    Icon {
                        Layout.alignment: Qt.AlignTop
                        Layout.topMargin: 2
                        name: root.card.notice?.icon ?? "info"
                        size: 14
                        color: ({ warning: Theme.warning, danger: Theme.danger, success: Theme.success })[root.card.notice?.tone] ?? Theme.fgMuted
                    }
                    Label {
                        Layout.fillWidth: true
                        style: Theme.text.row
                        wrapMode: Text.WordWrap
                        textFormat: Text.StyledText
                        text: root.rich(root.card.notice?.text)
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 24

                    ColumnLayout {
                        Layout.fillWidth: true
                        Layout.alignment: Qt.AlignTop
                        spacing: 12

                        // .inv__head: the date tile, the title and the time.
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12
                            Surface {
                                Layout.alignment: Qt.AlignTop
                                Layout.preferredWidth: 40
                                implicitHeight: tile.implicitHeight + 9
                                radius: Theme.radiusMd
                                level: root.card.cancelled ? null : Theme.shadow.card
                                color: root.card.cancelled ? "transparent" : Theme.surfaceCard
                                Rectangle {
                                    anchors.fill: parent
                                    visible: root.card.cancelled === true
                                    radius: Theme.radiusMd
                                    color: "transparent"
                                    border.color: Theme.lineStrong
                                }
                                ColumnLayout {
                                    id: tile
                                    anchors { left: parent.left; right: parent.right; top: parent.top; topMargin: 4 }
                                    spacing: 0
                                    Label {
                                        Layout.alignment: Qt.AlignHCenter
                                        style: Theme.text.labelSm
                                        font.letterSpacing: 0.24
                                        font.capitalization: Font.AllUppercase
                                        color: Theme.fgMuted
                                        text: root.card.mon ?? ""
                                    }
                                    Label {
                                        Layout.alignment: Qt.AlignHCenter
                                        style: Theme.text.title
                                        lineHeight: Theme.px(24)
                                        font.letterSpacing: -0.2
                                        font.features: { "tnum": 1 }
                                        text: root.card.day ?? ""
                                    }
                                }
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                Layout.alignment: Qt.AlignTop
                                spacing: 0
                                Label {
                                    objectName: "invitationTitle"
                                    Layout.fillWidth: true
                                    style: Theme.text.subtitle
                                    wrapMode: Text.WordWrap
                                    font.strikeout: root.card.cancelled === true
                                    text: root.card.title ?? ""
                                    Accessible.role: Accessible.Heading
                                }
                                Label {
                                    Layout.fillWidth: true
                                    style: Theme.text.row
                                    lineHeight: Theme.px(20)
                                    color: Theme.fgMuted
                                    wrapMode: Text.WordWrap
                                    font.features: { "tnum": 1 }
                                    text: root.card.when ?? ""
                                }
                            }
                        }

                        // .inv__facts: under the title, 52 px in.
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.leftMargin: 52
                            spacing: 6
                            Fact {
                                icon: "map-pin"
                                shown: !!root.card.place || !!root.card.video
                                linked: !!root.card.video
                                text: [root.rich(root.card.place), root.card.video
                                    ? "<a href=\"" + encodeURI(root.card.videoUrl ?? "") + "\">" + root.rich(root.card.video) + "</a>" : ""]
                                    .filter(Boolean).join(" · ")
                            }
                            Fact { icon: "refresh"; shown: !!root.card.repeat; text: root.rich(root.card.repeat) }
                            Fact { icon: "people"; shown: !!root.card.who; text: root.rich(root.card.who) }
                            Fact { icon: "send"; shown: !!root.card.sentBy; text: root.rich(root.card.sentBy) }
                            Fact {
                                objectName: "invitationTally"
                                icon: "people"
                                shown: !!root.card.tally
                                // The count in fg, its word muted (.inv__tally).
                                text: (root.card.tally ?? []).map(t => "<font color=\"" + Theme.fg + "\">" + t[0] + "</font> " + t[1])
                                    .join("&nbsp;&nbsp;&nbsp;")
                                color: Theme.fgMuted
                            }
                            Fact {
                                dot: root.card.calendar?.tone ?? 0
                                shown: !!root.card.calendar
                                text: root.rich(root.card.calendar?.text)
                                color: Theme.fgMuted
                            }
                            Fact {
                                objectName: "invitationConflict"
                                icon: "alert"
                                iconColor: Theme.warning
                                shown: !!root.card.conflict
                                text: root.rich(root.card.conflict)
                            }
                        }
                    }

                    InvitationAgenda {
                        visible: !root.narrow && !!root.card.agenda
                        Layout.alignment: Qt.AlignTop
                        Layout.preferredWidth: 224
                        Layout.minimumWidth: 224
                        Layout.maximumWidth: 224
                        agenda: root.card.agenda ?? null
                    }
                }
            }

            // .inv__bar: the answer row of the Event card ("Going?" and Segmented).
            Rectangle {
                visible: root.card.bar !== false
                Layout.fillWidth: true
                implicitHeight: 1
                color: Theme.line
            }
            GridLayout {
                visible: root.card.bar !== false
                Layout.fillWidth: true
                Layout.leftMargin: 16
                Layout.rightMargin: 16
                Layout.topMargin: 12
                Layout.bottomMargin: 12
                // Wide: one row. Narrow: the status and Open in calendar go to a row of their own.
                readonly property bool wraps: root.narrow && !root.card.reply
                columns: 3
                columnSpacing: 12
                rowSpacing: 8

                Label {
                    visible: !root.card.reply
                    Layout.row: 0
                    Layout.column: 0
                    style: Theme.text.label
                    text: root.card.ask ?? qsTr("Going?")
                }
                Segmented {
                    id: answer
                    objectName: "invitationAnswer"
                    visible: !root.card.reply
                    Layout.row: 0
                    Layout.column: 1
                    label: qsTr("Your answer")
                    manual: true
                    enabled: root.card.disabled !== true
                    options: [{ value: "yes", label: qsTr("Yes") }, { value: "maybe", label: qsTr("Maybe") }, { value: "no", label: qsTr("No") }]
                    value: root.card.answer ?? ""
                    forceState: root.forceFocus !== "" ? "focus" : ""
                    forceValue: root.forceFocus
                    onActivated: v => root.answered(v)
                }
                // .inv__end: the status and Open in calendar, at the right; on its own row when narrow.
                RowLayout {
                    // An empty row would add the row spacing under the answer.
                    visible: !!root.card.status || open.visible
                    Layout.fillWidth: true
                    Layout.row: parent.wraps ? 1 : 0
                    Layout.column: parent.wraps || root.card.reply ? 0 : 2
                    Layout.columnSpan: parent.wraps || root.card.reply ? 3 : 1
                    spacing: 12
                    Item { visible: !root.narrow; Layout.fillWidth: true }
                    RowLayout {
                        objectName: "invitationStatus"
                        visible: !!root.card.status
                        Layout.fillWidth: root.narrow
                        spacing: 6
                        Accessible.role: root.card.status?.tone === "danger" ? Accessible.AlertMessage : Accessible.StatusBar
                        Accessible.name: (root.card.status?.text ?? "").replace(/\*\*/g, "")
                        Loader {
                            active: !!root.card.status?.icon
                            visible: active
                            sourceComponent: root.card.status?.icon === "spinner" ? spinner : statusIcon
                        }
                        Label {
                            Layout.fillWidth: root.narrow
                            style: Theme.text.caption
                            elide: Text.ElideRight
                            textFormat: Text.StyledText
                            color: root.card.status?.tone === "danger" ? Theme.fg
                                : root.card.status?.tone === "busy" ? Theme.fgSubtle : Theme.fgMuted
                            text: root.rich(root.card.status?.text)
                        }
                    }
                    Button {
                        id: open
                        objectName: "invitationOpenCalendar"
                        visible: root.card.reply === true || root.card.openCal === true
                        size: "sm"
                        variant: "secondary"
                        icon.name: "calendar"
                        text: qsTr("Open in calendar")
                        onClicked: root.openCalendarClicked()
                    }
                }
            }
        }
    }

    Component {
        id: spinner
        Spinner { size: 12; decorative: true; color: Theme.fgSubtle }
    }
    Component {
        id: statusIcon
        Icon {
            // The spinner has its own component: this one is for an icon name.
            name: root.card.status?.icon === "spinner" ? "info" : root.card.status?.icon ?? "info"
            size: 14
            color: ({ success: Theme.success, danger: Theme.danger })[root.card.status?.tone] ?? Theme.fgMuted
        }
    }

    // One line of .inv__facts: an icon (or an account dot) and its text.
    component Fact: RowLayout {
        id: fact
        property string icon
        property int dot: 0
        property bool shown: true
        property bool linked: false
        property string text
        property color color: Theme.fg
        property color iconColor: Theme.fgMuted
        visible: shown
        Layout.fillWidth: true
        spacing: 8
        Item {
            Layout.alignment: Qt.AlignTop
            Layout.topMargin: 2
            implicitWidth: 14
            implicitHeight: 14
            Icon { anchors.centerIn: parent; visible: fact.dot === 0; name: fact.icon || "info"; size: 14; color: fact.iconColor }
            AccountMark { anchors.centerIn: parent; visible: fact.dot > 0; tone: Math.max(1, fact.dot) }
        }
        Label {
            Layout.fillWidth: true
            style: Theme.text.row
            wrapMode: Text.WordWrap
            textFormat: Text.StyledText
            linkColor: Theme.accent
            color: fact.color
            text: fact.text
            onLinkActivated: link => root.linkActivated(link)
            HoverHandler { enabled: fact.linked; cursorShape: parent.hoveredLink ? Qt.PointingHandCursor : Qt.ArrowCursor }
        }
    }
}
